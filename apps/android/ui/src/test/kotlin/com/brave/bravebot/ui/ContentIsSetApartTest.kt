// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.bravebot_session_bindings.AmbientCard
import uniffi.bravebot_session_bindings.ApprovalState
import uniffi.bravebot_session_bindings.AskedKind
import uniffi.bravebot_session_bindings.CallState
import uniffi.bravebot_session_bindings.CardAnswers as BoundAnswers
import uniffi.bravebot_session_bindings.CardBody
import uniffi.bravebot_session_bindings.ChangeLine
import uniffi.bravebot_session_bindings.ChoiceCard
import uniffi.bravebot_session_bindings.Confidentiality
import uniffi.bravebot_session_bindings.FetchCard
import uniffi.bravebot_session_bindings.Integrity
import uniffi.bravebot_session_bindings.Intent
import uniffi.bravebot_session_bindings.LabelAxes
import uniffi.bravebot_session_bindings.PromptAnswer
import uniffi.bravebot_session_bindings.PromptCard
import uniffi.bravebot_session_bindings.PromptShown
import uniffi.bravebot_session_bindings.Reach
import uniffi.bravebot_session_bindings.RemarkCard
import uniffi.bravebot_session_bindings.RowKind
import uniffi.bravebot_session_bindings.RunCard
import uniffi.bravebot_session_bindings.RunConfinement
import uniffi.bravebot_session_bindings.ScreenCall
import uniffi.bravebot_session_bindings.ScreenCard
import uniffi.bravebot_session_bindings.ScreenRow
import uniffi.bravebot_session_bindings.ScreenRowBody
import uniffi.bravebot_session_bindings.Segment
import uniffi.bravebot_session_bindings.StageCard
import uniffi.bravebot_session_bindings.TrustCard
import uniffi.bravebot_session_bindings.WriteCard

private val said = FakeSaid()

private const val FSI = "\u2068"
private const val PDI = "\u2069"

/** Markup and a link as text, a mark the presenter made, and right-to-left words. */
private const val MARKUP = "<b>[a](https://x.test)</b>"
private const val MARK = "‹U+202E›"
private val hostile = listOf(Segment(MARKUP, false), Segment(MARK, true), Segment("שלום", false))

/** Every character that changes the direction text is drawn in. */
private val DIRECTION_CONTROLS = ("\u202A\u202B\u202C\u202D\u202E\u2066\u2067\u2068\u2069\u061C\u200E\u200F").toSet()

private fun List<Line>.runs() = flatMap { it.runs }

/**
 * Content is drawn between direction isolates, so a direction control in it cannot reorder words
 * around it. Only the isolates this app adds may remain in a plain run.
 */
private fun assertSetApart(what: String, lines: List<Line>, slots: Int) {
    val runs = lines.runs()
    val marked = runs.filterIsInstance<Run.Marked>()
    assertEquals("$what: each piece of content keeps its mark", List(slots) { MARK }, marked.map { it.text })
    val plain = runs.filterIsInstance<Run.Plain>().joinToString("") { it.text }
    assertEquals("$what: isolates opened", slots, plain.count { it == '\u2068' })
    assertEquals("$what: isolates closed", slots, plain.count { it == '\u2069' })
    assertEquals(
        "$what: markup and a link in content are kept as the text they are",
        slots,
        Regex(Regex.escape(MARKUP)).findAll(plain).count(),
    )
    val loose = plain.filter { it in DIRECTION_CONTROLS && it != '\u2068' && it != '\u2069' }
    assertEquals("$what: the app adds no direction control but its isolates", "", loose)
}

private fun card(body: CardBody) = ScreenCard(1uL, 3uL, body, BoundAnswers(true, true, false, true))

private fun row(body: ScreenRowBody) = ScreenRow(7uL, 1uL, body)

private fun call() = ScreenCall(hostile, hostile, hostile, hostile, true, CallState.DONE)

private val axes = LabelAxes(Integrity.UNTRUSTED, Confidentiality.PUBLIC)

class ContentIsSetApartTest {
    /**
     * A person must never take content for the app's words or have it reorder them, whichever kind of
     * row carries it, so each place a row holds content is checked, with the number of places. The
     * models keep markup as the text it is; that the screen reads none is RunsTextTest's.
     */
    @Test
    fun contentOfEveryKindOfRowIsSetApartMarkedAndNotReadAsMarkup() {
        val rows = listOf(
            Triple("said prompt", ScreenRowBody.Prompt(PromptShown.Said(hostile, hostile)), 2),
            Triple("attached prompt", ScreenRowBody.Prompt(PromptShown.Attached(hostile)), 1),
            Triple("watch prompt", ScreenRowBody.Prompt(PromptShown.Watch(2uL, hostile)), 1),
            Triple("consolidation prompt", ScreenRowBody.Prompt(PromptShown.Consolidation), 0),
            Triple("vetted prompt", ScreenRowBody.Prompt(PromptShown.Vetted(hostile)), 1),
            Triple(
                "message prompt",
                ScreenRowBody.Prompt(PromptShown.Message(hostile, hostile, hostile, hostile)),
                4,
            ),
            Triple("narration", ScreenRowBody.Narration(hostile), 1),
            Triple("reply", ScreenRowBody.Reply(hostile), 1),
            Triple(
                "quarantine",
                ScreenRowBody.Quarantined(hostile, axes, hostile, Reach.NOT_THE_PLANNER, listOf(hostile, hostile), 9uL),
                4,
            ),
            Triple("approval", ScreenRowBody.Approval(AskedKind.WRITE, hostile, ApprovalState.WAITING), 1),
            Triple("failure", ScreenRowBody.Failed(false, hostile, hostile, hostile), 3),
            Triple("activity", ScreenRowBody.Activity(call()), 4),
            Triple("withheld", ScreenRowBody.Withheld, 0),
            Triple("unreadable", ScreenRowBody.Unreadable(RowKind.REPLY), 0),
        )
        for ((what, body, slots) in rows) assertSetApart(what, rowOf(row(body), said).lines, slots)
    }

    /** Where content is absent, the words around it say so and nothing is drawn as a mark. */
    @Test
    fun anAbsentOptionalPartDrawsNothingInItsPlace() {
        val failed = rowOf(row(ScreenRowBody.Failed(true, null, null, null)), said)
        assertEquals(listOf("failure:true"), failed.lines.map { it.runs.plain() })
        val approval = rowOf(row(ScreenRowBody.Approval(AskedKind.RUN, null, ApprovalState.WAITING)), said)
        assertEquals(2, approval.lines.size)
        val message = rowOf(row(ScreenRowBody.Prompt(PromptShown.Message(hostile, hostile, null, null))), said)
        assertEquals(2, message.lines.size)
    }

    /**
     * A card holds the content a person is asked about, so its path, changes and warnings are each set
     * apart, and the spoken description of a changed line holds the same mark.
     */
    @Test
    fun contentOfAWriteCardIsSetApartMarkedAndNotReadAsMarkup() {
        val write = WriteCard(
            intent = Intent.CREATE,
            path = hostile,
            existing = false,
            added = 1uL,
            removed = 1uL,
            exact = true,
            changes = listOf(ChangeLine.Added(hostile), ChangeLine.Removed(hostile), ChangeLine.Kept(hostile)),
            credentials = listOf(hostile),
            lineEndings = hostile,
            writtenSinceCheckout = true,
            remark = RemarkCard(listOf(hostile), 1uL, hostile, axes),
            untrusted = true,
            hidden = 2uL,
            hiddenNote = hostile,
        )
        val state = cardOf(ScreenCard(3uL, 1uL, CardBody.Write(write), BoundAnswers(true, true, false, true)), said)
        assertSetApart("write card", state.lines, 9)
        val described = state.lines.mapNotNull { it.description }
        assertEquals(3, described.size)
        for (description in described) {
            assertTrue(description.contains(MARK))
            assertTrue(description.contains("$FSI$MARKUP"))
            assertTrue(description.endsWith(PDI))
        }
    }

    /** A command holds the most content of any card, and each piece is set apart. */
    @Test
    fun contentOfACommandCardIsSetApartMarkedAndNotReadAsMarkup() {
        val run = RunCard(
            summary = hostile,
            line = hostile,
            plan = hostile,
            stages = listOf(StageCard(hostile, hostile, hostile)),
            directory = hostile,
            writes = listOf(hostile),
            protected = true,
            stdin = hostile,
            releasesPrivate = true,
            privateValue = true,
            requestedScopes = listOf(hostile),
            ambient = listOf(AmbientCard(hostile, hostile)),
            confinement = RunConfinement.Confined(hostile, listOf(hostile), listOf(hostile)),
            unconfined = hostile,
        )
        assertSetApart("run card", cardOf(card(CardBody.Run(run)), said).lines, 16)
        val open = run.copy(confinement = RunConfinement.NotConfined(hostile))
        assertSetApart("unconfined run card", cardOf(card(CardBody.Run(open)), said).lines, 14)
    }

    @Test
    fun contentOfAFetchCardIsSetApartMarkedAndNotReadAsMarkup() {
        val fetch = FetchCard(hostile, hostile, hostile, hostile, listOf(AmbientCard(hostile, hostile)), true, true)
        assertSetApart("fetch card", cardOf(card(CardBody.Fetch(fetch)), said).lines, 6)
    }

    @Test
    fun contentOfTheTrustCardIsSetApartMarkedAndNotReadAsMarkup() {
        val trust = TrustCard(hostile, hostile, hostile)
        assertSetApart("trust card", cardOf(card(CardBody.Trust(trust)).copy(request = null), said).lines, 3)
    }

    /** The agent's questions and choices are content too, drawn in their own parts of the card. */
    @Test
    fun contentOfTheAgentsQuestionsIsSetApartMarkedAndNotReadAsMarkup() {
        val prompt = PromptCard(
            hostile,
            hostile,
            false,
            hostile,
            true,
            listOf(ChoiceCard(0uL, hostile, hostile)),
            PromptAnswer.Unanswered,
        )
        val state = cardOf(card(CardBody.Ask(listOf(prompt), false)), said)
        val shown = state.prompts.single()
        val parts = listOf(shown.header, shown.question, shown.place!!, shown.choices.single().label, shown.choices.single().detail!!, shown.fieldLabel)
        assertSetApart("ask card", parts.map { Line(Style.Body, it) }, 6)
    }
}
