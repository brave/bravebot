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
import uniffi.bravebot_session_bindings.StoppedScreen
import uniffi.bravebot_session_bindings.Went

private val said = FakeSaid()

private fun row(id: ULong, text: String = "r$id") = ScreenRow(id, 1uL, ScreenRowBody.Reply(outside(text)))

private fun screen(
    empty: Boolean = false,
    suggestions: Boolean = false,
    working: Boolean = false,
    omitted: ULong = 0uL,
    workspace: String? = null,
    composer: ComposerScreen = ComposerScreen(ComposerControl.SEND, true, true, null),
    card: uniffi.bravebot_session_bindings.ScreenCard? = null,
    stopped: StoppedScreen? = null,
) = ChatScreen(
    title = null,
    workspace = workspace?.let { outside(it) },
    omitted = omitted,
    empty = empty,
    suggestions = suggestions,
    working = working,
    card = card,
    composer = composer,
    close = false,
    actor = null,
    calls = emptyList(),
    fresh = false,
    stopped = stopped,
)

class ChatModelTest {
    /**
     * The presenter gives the transcript as changes by position, so applying them in order must
     * give the rows it holds.
     */
    @Test
    fun changesInsertReplaceAndRemoveRowsByPosition() {
        val inserted = applyChanges(emptyList(), listOf(RowChange.Inserted(0uL, row(1uL)), RowChange.Inserted(1uL, row(2uL))))
        assertEquals(listOf(1uL, 2uL), inserted.map { it.id })
        val replaced = applyChanges(inserted, listOf(RowChange.Replaced(0uL, row(1uL, "new"))))
        assertEquals(ScreenRowBody.Reply(outside("new")), replaced[0].body)
        val removed = applyChanges(replaced, listOf(RowChange.Removed(0uL)))
        assertEquals(listOf(2uL), removed.map { it.id })
    }

    /** A change for a row the phone does not hold must not crash the screen. */
    @Test
    fun anInsertPastTheEndGoesLastAndAChangeToAMissingRowIsIgnored() {
        val rows = applyChanges(listOf(row(1uL)), listOf(RowChange.Inserted(9uL, row(2uL)), RowChange.Removed(9uL), RowChange.Replaced(9uL, row(3uL))))
        assertEquals(listOf(1uL, 2uL), rows.map { it.id })
    }

    /** Until the presenter gives a screen the app must draw only that it is not connected. */
    @Test
    fun beforeTheSessionGivesAScreenOnlyTheNotConnectedLineIsDrawn() {
        val state = chatState(ChatUi(null, emptyList()), said)
        assertEquals("link:NotPaired", state.notConnected.plain())
        assertNull(state.composer)
        assertNull(state.empty)
        assertTrue(state.rows.isEmpty())
    }

    /**
     * The suggestions are offered only where the presenter says so, and not to a session that
     * cannot use them.
     */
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

    /**
     * A session with rows is not empty, and the person must be told when earlier rows are no
     * longer kept.
     */
    @Test
    fun aSessionWithRowsIsNotEmptyAndSaysHowManyEarlierOnesAreGone() {
        val state = chatState(ChatUi(screen(omitted = 4uL), listOf(row(1uL))), said)
        assertNull(state.empty)
        assertEquals("omitted:4", state.omitted!!.plain())
        assertEquals(listOf(1L), state.rows.map { it.id })
        assertNull(chatState(ChatUi(screen(), emptyList()), said).omitted)
    }

    /** The working line says a turn runs, so it must disappear when the turn ends. */
    @Test
    fun theWorkingLineIsDrawnOnlyWhileATurnRuns() {
        assertEquals("label:WORKING", chatState(ChatUi(screen(working = true), emptyList()), said).working!!.plain())
        assertNull(chatState(ChatUi(screen(working = false), emptyList()), said).working)
    }

    /**
     * The composer's control and note come from the presenter's state alone, so the screen decides
     * nothing about what can be sent.
     */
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

    /** Cancel needs its hint for a screen reader, since the control is only a word. */
    @Test
    fun aRunningTurnOffersCancelWithItsHint() {
        val state = chatState(ChatUi(screen(composer = ComposerScreen(ComposerControl.CANCEL, false, false, null)), emptyList()), said)
        val composer = state.composer!!
        assertEquals("control:CANCEL", composer.controlName!!.plain())
        assertEquals("label:CANCEL_HINT", composer.cancelHint.plain())
    }

    /**
     * Saying each row's words calls into Rust, so a long transcript must not say them all again on
     * every change.
     */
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

    /**
     * A question the presenter has pending is drawn pinned above the composer, and a screen with
     * none draws no card, or an answered question would stay on screen.
     */
    @Test
    fun aPendingQuestionIsACardAndNoQuestionIsNone() {
        val card = uniffi.bravebot_session_bindings.ScreenCard(
            3uL,
            1uL,
            uniffi.bravebot_session_bindings.CardBody.Ask(emptyList(), false),
            uniffi.bravebot_session_bindings.CardAnswers(false, true, false, false),
        )
        assertEquals("asked:ASK", chatState(ChatUi(screen(card = card), emptyList()), said).card?.title?.plain())
        assertNull(chatState(ChatUi(screen(), emptyList()), said).card)
    }

    /** Before the session gives a screen, only the line that says nothing is connected is drawn. */
    @Test
    fun aModelThatWasGivenNothingDrawsOnlyTheNotConnectedLine() {
        val state = ChatModel(said).state.value
        assertEquals("link:NotPaired", state.notConnected.plain())
        assertNull(state.card)
        assertNull(state.composer)
        assertNull(state.working)
        assertNull(state.omitted)
        assertNull(state.empty)
        assertTrue(state.rows.isEmpty())
    }

    /**
     * A question that is answered must leave the screen, and one that replaces it is a different
     * card, since the approval card is keyed by its request.
     */
    @Test
    fun aCardComesAndGoesAndAReplacementNamesItsOwnRequest() {
        fun pending(request: ULong) = uniffi.bravebot_session_bindings.ScreenCard(
            1uL,
            request,
            uniffi.bravebot_session_bindings.CardBody.Ask(emptyList(), false),
            uniffi.bravebot_session_bindings.CardAnswers(false, true, false, false),
        )
        val model = ChatModel(said)
        model.onChat(screen(card = pending(3uL)), emptyList())
        assertEquals(3uL, model.state.value.card!!.request)
        model.onChat(screen(card = pending(4uL)), emptyList())
        assertEquals(4uL, model.state.value.card!!.request)
        model.onChat(screen(), emptyList())
        assertNull(model.state.value.card)
    }

    /**
     * The words of a row that was removed are not kept, and a row put back is said again, so a row
     * is not held in memory after the presenter dropped it.
     */
    @Test
    fun aRemovedRowIsForgottenAndAReplacedRowIsSaidAgain() {
        val labels = mutableListOf<uniffi.bravebot_session_bindings.Label>()
        val counting = object : Said by FakeSaid() {
            override fun label(label: uniffi.bravebot_session_bindings.Label): uniffi.bravebot_session_bindings.Text {
                labels += label
                return FakeSaid().label(label)
            }
        }
        val model = ChatModel(counting)
        val withheld = ScreenRow(5uL, 1uL, ScreenRowBody.Withheld)
        model.onChat(screen(), listOf(RowChange.Inserted(0uL, withheld)))
        model.onChat(screen(), listOf(RowChange.Removed(0uL)))
        assertTrue(model.state.value.rows.isEmpty())
        model.onChat(screen(), listOf(RowChange.Inserted(0uL, withheld)))
        assertEquals(2, labels.count { it == uniffi.bravebot_session_bindings.Label.WITHHELD })
        model.onChat(screen(), listOf(RowChange.Replaced(0uL, row(5uL, "now a reply"))))
        assertEquals("\u2068now a reply\u2069", model.state.value.rows.single().lines.single().runs.plain())
    }

    /** What the screen says about the session follows each change, so a state that ended is not left drawn. */
    @Test
    fun theLinesAboutTheSessionFollowEachChange() {
        val model = ChatModel(said)
        model.onChat(screen(empty = true, suggestions = true, working = true, omitted = 2uL), emptyList())
        val first = model.state.value
        assertEquals(2, first.empty!!.suggestions.size)
        assertEquals("omitted:2", first.omitted!!.plain())
        assertEquals("label:WORKING", first.working!!.plain())
        model.onChat(screen(), listOf(RowChange.Inserted(0uL, row(1uL))))
        val later = model.state.value
        assertNull(later.empty)
        assertNull(later.omitted)
        assertNull(later.working)
        assertEquals(listOf(1L), later.rows.map { it.id })
    }

    /**
     * A session the host stopped this phone for is told at the head, with each thing that went past
     * and what to type on the computer, and the composer is the presenter's: shut, with its reason.
     */
    @Test
    fun aStoppedSessionSaysSoAtTheHeadAndTheComposerIsShutWithItsReason() {
        val stopped = StoppedScreen(listOf(Went.TRUSTED_PATHS, Went.UNKNOWN), outside("s1"))
        val shut = ComposerScreen(ComposerControl.SEND, false, false, ComposerNote.Stopped)
        val state = chatState(ChatUi(screen(composer = shut, stopped = stopped), emptyList()), said)
        val head = state.head!!.stopped!!
        assertEquals("label:STOPPED_TITLE", head.title.plain())
        assertEquals("label:STOPPED_PAST", head.past.plain())
        assertEquals(listOf("went:TRUSTED_PATHS", "went:UNKNOWN"), head.went.map { it.plain() })
        assertEquals("stoppedHow:\u2068s1\u2069", head.how!!.plain())
        val composer = state.composer!!
        assertEquals(false, composer.editable)
        assertEquals(false, composer.canSend)
        assertEquals("note:Stopped", composer.note!!.plain())
        // A session that is not stopped says nothing of it.
        assertNull(chatState(ChatUi(screen(), emptyList()), said).head!!.stopped)
    }
}
