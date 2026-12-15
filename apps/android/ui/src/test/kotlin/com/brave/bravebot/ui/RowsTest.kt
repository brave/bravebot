// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.bravebot_session_bindings.ApprovalState
import uniffi.bravebot_session_bindings.AskedKind
import uniffi.bravebot_session_bindings.CallState
import uniffi.bravebot_session_bindings.Confidentiality
import uniffi.bravebot_session_bindings.Integrity
import uniffi.bravebot_session_bindings.LabelAxes
import uniffi.bravebot_session_bindings.PromptShown
import uniffi.bravebot_session_bindings.Reach
import uniffi.bravebot_session_bindings.RowKind
import uniffi.bravebot_session_bindings.ScreenCall
import uniffi.bravebot_session_bindings.ScreenRow
import uniffi.bravebot_session_bindings.ScreenRowBody

private val said = FakeSaid()

private fun row(body: ScreenRowBody, id: ULong = 7uL) = ScreenRow(id, 1uL, body)

private fun UiRow.words() = lines.map { it.runs.plain() }

private const val FSI = "\u2068"
private const val PDI = "\u2069"

class RowsTest {
    @Test
    fun aPromptIsTheWordsTheyTypedAndWhoItWasAddressedTo() {
        val shown = rowOf(row(ScreenRowBody.Prompt(PromptShown.Said(outside("fix it"), outside("reviewer")))), said)
        assertEquals(Tone.Prompt, shown.tone)
        assertEquals(listOf("${FSI}fix it$PDI", "${FSI}reviewer$PDI"), shown.words())
        assertEquals(listOf(Style.Body, Style.Meta), shown.lines.map { it.style })
    }

    @Test
    fun aRowIsKeptByItsStableId() {
        assertEquals(7L, rowOf(row(ScreenRowBody.Withheld), said).id)
    }

    @Test
    fun anAttachedFileAWatchAndAVettedReferenceAreSaidWithTheirContent() {
        val attached = rowOf(row(ScreenRowBody.Prompt(PromptShown.Attached(outside("a.txt")))), said)
        assertEquals(listOf("attached:${FSI}a.txt$PDI"), attached.words())
        val watch = rowOf(row(ScreenRowBody.Prompt(PromptShown.Watch(3uL, outside("b.txt")))), said)
        assertEquals(listOf("watch:3:${FSI}b.txt$PDI", "label:PROMPT_AUTOMATIC"), watch.words())
        val vetted = rowOf(row(ScreenRowBody.Prompt(PromptShown.Vetted(outside("ref")))), said)
        assertEquals(listOf("vetted:${FSI}ref$PDI"), vetted.words())
    }

    @Test
    fun aTurnTheAppStartedSaysItWasAutomatic() {
        val consolidation = rowOf(row(ScreenRowBody.Prompt(PromptShown.Consolidation)), said)
        assertEquals(listOf("label:PROMPT_CONSOLIDATION", "label:PROMPT_AUTOMATIC"), consolidation.words())
        val said = rowOf(row(ScreenRowBody.Prompt(PromptShown.Said(outside("hi"), null))), said)
        assertEquals(listOf("${FSI}hi$PDI"), said.words())
    }

    @Test
    fun narrationAndReplyAreTheContentAlone() {
        assertEquals(listOf("${FSI}note$PDI"), rowOf(row(ScreenRowBody.Narration(outside("note"))), said).words())
        val reply = rowOf(row(ScreenRowBody.Reply(outside("done"))), said)
        assertEquals(Tone.Reply, reply.tone)
        assertEquals(listOf("${FSI}done$PDI"), reply.words())
    }

    @Test
    fun quarantinedContentSaysWhatItIsWhereItCameFromAndWhoReadIt() {
        val quarantined = rowOf(
            row(
                ScreenRowBody.Quarantined(
                    label = outside("page"),
                    axes = LabelAxes(Integrity.UNTRUSTED, Confidentiality.PUBLIC),
                    origin = outside("example.com"),
                    reach = Reach.NO_MODEL,
                    preview = listOf(outside("line one"), outside("line two")),
                    lines = 40uL,
                ),
            ),
            said,
        )
        assertEquals(Tone.Quarantine, quarantined.tone)
        assertEquals(
            listOf(
                "label:QUARANTINE_HEADING",
                "label:QUARANTINE_LABEL",
                "${FSI}page$PDI",
                "label:QUARANTINE_ORIGIN",
                "${FSI}example.com$PDI",
                "${FSI}line one$PDI",
                "${FSI}line two$PDI",
                "preview:2/40",
                "reach:NO_MODEL",
            ),
            quarantined.words(),
        )
        assertEquals(Style.Code, quarantined.lines[5].style)
    }

    @Test
    fun anApprovalNamesWhatWasAskedAndHowItStands() {
        val approval = rowOf(
            row(ScreenRowBody.Approval(AskedKind.WRITE, outside("notes.md"), ApprovalState.APPROVED)),
            said,
        )
        assertEquals(Tone.Approval, approval.tone)
        assertEquals(listOf("asked:WRITE", "${FSI}notes.md$PDI", "approval:APPROVED"), approval.words())
    }

    @Test
    fun aFailureSaysWhetherItWasCancelledAndKeepsItsDetail() {
        val failed = rowOf(
            row(ScreenRowBody.Failed(true, outside("stopped"), outside("acct"), outside("login"))),
            said,
        )
        assertEquals(Tone.Error, failed.tone)
        assertEquals(
            listOf("failure:true", "${FSI}stopped$PDI", "${FSI}acct$PDI", "${FSI}login$PDI"),
            failed.words(),
        )
        assertEquals(Style.Code, failed.lines.last().style)
    }

    @Test
    fun aCallFromOutsideSaysSoAndHowItEnded() {
        val call = ScreenCall(outside("read"), outside("a.txt"), null, outside("why"), true, CallState.DONE)
        val shown = rowOf(row(ScreenRowBody.Activity(call)), said)
        assertEquals(Tone.Activity, shown.tone)
        assertEquals(
            listOf("${FSI}read$PDI ${FSI}a.txt$PDI", "${FSI}why$PDI", "label:FROM_OUTSIDE", "call:DONE"),
            shown.words(),
        )
    }

    @Test
    fun aCallNotFromOutsideDoesNotSaySo() {
        val call = ScreenCall(outside("run"), outside("ls"), null, null, false, CallState.RUNNING)
        assertTrue(rowOf(row(ScreenRowBody.Activity(call)), said).words().none { it == "label:FROM_OUTSIDE" })
    }

    @Test
    fun aWithheldRowAndAnUnreadableRowAreNotices() {
        assertEquals(listOf("label:WITHHELD"), rowOf(row(ScreenRowBody.Withheld), said).words())
        val unreadable = rowOf(row(ScreenRowBody.Unreadable(RowKind.REPLY)), said)
        assertEquals(Tone.Notice, unreadable.tone)
        assertEquals(listOf("unreadable:REPLY"), unreadable.words())
    }
}
