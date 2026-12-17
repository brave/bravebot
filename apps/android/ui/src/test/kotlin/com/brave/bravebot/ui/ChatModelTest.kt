// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.bravebot_session_bindings.ChatScreen
import uniffi.bravebot_session_bindings.ComposerControl
import uniffi.bravebot_session_bindings.ComposerNote
import uniffi.bravebot_session_bindings.ComposerScreen
import uniffi.bravebot_session_bindings.RowChange
import uniffi.bravebot_session_bindings.ScreenRow
import uniffi.bravebot_session_bindings.ScreenRowBody

private val said = FakeSaid()

private fun row(id: ULong, text: String = "r$id") = ScreenRow(id, 1uL, ScreenRowBody.Reply(outside(text)))

private fun screen(
    empty: Boolean = false,
    suggestions: Boolean = false,
    working: Boolean = false,
    omitted: ULong = 0uL,
    workspace: String? = null,
    composer: ComposerScreen = ComposerScreen(ComposerControl.SEND, true, true, null),
) = ChatScreen(
    title = null,
    workspace = workspace?.let { outside(it) },
    omitted = omitted,
    empty = empty,
    suggestions = suggestions,
    working = working,
    card = null,
    composer = composer,
    close = false,
    actor = null,
    calls = emptyList(),
    fresh = false,
)

class ChatModelTest {
    @Test
    fun changesInsertReplaceAndRemoveRowsByPosition() {
        val inserted = applyChanges(emptyList(), listOf(RowChange.Inserted(0uL, row(1uL)), RowChange.Inserted(1uL, row(2uL))))
        assertEquals(listOf(1uL, 2uL), inserted.map { it.id })
        val replaced = applyChanges(inserted, listOf(RowChange.Replaced(0uL, row(1uL, "new"))))
        assertEquals(ScreenRowBody.Reply(outside("new")), replaced[0].body)
        val removed = applyChanges(replaced, listOf(RowChange.Removed(0uL)))
        assertEquals(listOf(2uL), removed.map { it.id })
    }

    @Test
    fun anInsertPastTheEndGoesLastAndAChangeToAMissingRowIsIgnored() {
        val rows = applyChanges(listOf(row(1uL)), listOf(RowChange.Inserted(9uL, row(2uL)), RowChange.Removed(9uL), RowChange.Replaced(9uL, row(3uL))))
        assertEquals(listOf(1uL, 2uL), rows.map { it.id })
    }

    @Test
    fun beforeTheSessionGivesAScreenOnlyTheNotConnectedLineIsDrawn() {
        val state = chatState(ChatUi(null, emptyList()), said)
        assertEquals("link:NotPaired", state.notConnected.plain())
        assertNull(state.composer)
        assertNull(state.empty)
        assertTrue(state.rows.isEmpty())
    }

    @Test
    fun anEmptySessionSaysWhereItWorksAndOffersTheSuggestionsOnlyWhenAsked() {
        val withPrompts = chatState(ChatUi(screen(empty = true, suggestions = true, workspace = "shop"), emptyList()), said)
        val empty = withPrompts.empty!!
        assertEquals("readyIn:\u2068shop\u2069", empty.readyIn!!.plain())
        assertEquals("label:READY_LEDE", empty.lede.plain())
        assertEquals("label:SUGGESTIONS", empty.suggestionsHeading!!.plain())
        assertEquals(listOf("prompt:1", "prompt:2"), empty.suggestions.map { it.plain() })
        val without = chatState(ChatUi(screen(empty = true, suggestions = false), emptyList()), said).empty!!
        assertNull(without.suggestionsHeading)
        assertTrue(without.suggestions.isEmpty())
        assertNull(without.readyIn)
    }

    @Test
    fun aSessionWithRowsIsNotEmptyAndSaysHowManyEarlierOnesAreGone() {
        val state = chatState(ChatUi(screen(omitted = 4uL), listOf(row(1uL))), said)
        assertNull(state.empty)
        assertEquals("omitted:4", state.omitted!!.plain())
        assertEquals(listOf(1L), state.rows.map { it.id })
        assertNull(chatState(ChatUi(screen(), emptyList()), said).omitted)
    }

    @Test
    fun theWorkingLineIsDrawnOnlyWhileATurnRuns() {
        assertEquals("label:WORKING", chatState(ChatUi(screen(working = true), emptyList()), said).working!!.plain())
        assertNull(chatState(ChatUi(screen(working = false), emptyList()), said).working)
    }

    @Test
    fun theComposerNamesItsControlAndSaysWhySendingIsNotPossible() {
        val note = ComposerNote.WatchOnly
        val state = chatState(ChatUi(screen(composer = ComposerScreen(ComposerControl.NOT_OFFERED, false, false, note)), emptyList()), said)
        val composer = state.composer!!
        assertEquals(ComposerControl.NOT_OFFERED, composer.control)
        assertNull(composer.controlName)
        assertEquals("note:WatchOnly", composer.note!!.plain())
        assertEquals(false, composer.editable)
        val sending = chatState(ChatUi(screen(), emptyList()), said).composer!!
        assertEquals("control:SEND", sending.controlName!!.plain())
        assertNull(sending.note)
    }

    @Test
    fun aRunningTurnOffersCancelWithItsHint() {
        val state = chatState(ChatUi(screen(composer = ComposerScreen(ComposerControl.CANCEL, false, false, null)), emptyList()), said)
        val composer = state.composer!!
        assertEquals("control:CANCEL", composer.controlName!!.plain())
        assertEquals("label:CANCEL_HINT", composer.cancelHint.plain())
    }

    @Test
    fun theModelOnlyWorksOutTheRowsThatChanged() {
        val said = mutableListOf<uniffi.bravebot_session_bindings.Label>()
        val counting = object : Said by FakeSaid() {
            override fun label(label: uniffi.bravebot_session_bindings.Label): uniffi.bravebot_session_bindings.Text {
                said += label
                return FakeSaid().label(label)
            }
        }
        val model = ChatModel(counting)
        val withheld = ScreenRow(5uL, 1uL, ScreenRowBody.Withheld)
        model.onChat(screen(), listOf(RowChange.Inserted(0uL, withheld)))
        assertEquals(1, said.count { it == uniffi.bravebot_session_bindings.Label.WITHHELD })
        model.onChat(screen(), listOf(RowChange.Inserted(1uL, row(6uL))))
        // The second change says the withheld row's words no more: its lines are kept.
        assertEquals(1, said.count { it == uniffi.bravebot_session_bindings.Label.WITHHELD })
        assertEquals(listOf(5L, 6L), model.state.value.rows.map { it.id })
    }
}
