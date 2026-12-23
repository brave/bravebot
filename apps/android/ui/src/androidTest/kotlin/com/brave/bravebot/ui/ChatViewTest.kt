// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.ui

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTextReplacement
import com.brave.bravebot.core.ChatActions
import com.brave.bravebot.core.Language
import com.brave.bravebot.core.NoActions
import kotlinx.coroutines.CompletableDeferred
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Rule
import org.junit.Test
import uniffi.bravebot_session_bindings.ComposerControl
import uniffi.bravebot_session_bindings.Label
import uniffi.bravebot_session_bindings.LinkState
import uniffi.bravebot_session_bindings.chatFixtures

internal class Recorder : ChatActions {
    val sent = mutableListOf<String>()
    var cancelled = 0
    var accepts = true

    /** When set, a send waits for it before it answers, as a send over a slow link does. */
    var hold: CompletableDeferred<Unit>? = null

    override suspend fun send(text: String): Boolean {
        sent += text
        hold?.await()
        return accepts
    }

    override fun cancel() {
        cancelled++
    }

    val read = mutableListOf<ULong>()
    val decided = mutableListOf<Pair<ULong, Boolean>>()

    override fun readToEnd(request: ULong) {
        read += request
    }

    override fun edited() = Unit

    override suspend fun decide(request: ULong, approve: Boolean) {
        decided += request to approve
    }

    override fun choose(request: ULong, prompt: ULong, index: ULong) = Unit

    override fun typeAnswer(request: ULong, prompt: ULong, text: String) = Unit

    override suspend fun sendAnswers(request: ULong) = Unit

    override suspend fun decline(request: ULong) = Unit

    override suspend fun trust(trusted: Boolean) = Unit
}

private fun said(tag: String) = BindingsSaid(Language { tag })

class ChatViewTest {
    @get:Rule
    val compose = createComposeRule()

    private val english = said("en-US")

    private fun show(state: ChatState, actions: ChatActions = NoActions) {
        compose.setContent { BraveTheme { ChatView(state, actions) } }
    }

    private fun fixture(name: String) = chatFixtures().first { it.name == name }

    private fun stateOf(name: String, said: Said = english): ChatState {
        val fixture = fixture(name)
        return chatState(ChatUi(fixture.screen, fixture.rows), said)
    }

    private fun words(runs: List<Run>) = runs.plain()

    /**
     * A phone with no session must say so and offer nothing to type into, or a person could write
     * a message that goes nowhere.
     */
    @Test
    fun beforeASessionIsGivenTheNotPairedLineIsDrawnAndNoComposer() {
        show(chatState(ChatUi(null, emptyList()), english))
        compose.onNodeWithText(words(english.link(LinkState.NotPaired).runs())).assertExists()
        compose.onNodeWithContentDescription(words(english.label(Label.COMPOSER_LABEL).runs())).assertDoesNotExist()
    }

    /**
     * Each state the presenter can put the chat screen in must draw, with its composer reachable
     * by screen reader, so no state is a blank or a crash on a phone.
     */
    @Test
    fun everyFixtureDrawsWithItsComposerLabel() {
        val fixtures = chatFixtures()
        var state by mutableStateOf(chatState(ChatUi(fixtures.first().screen, fixtures.first().rows), english))
        compose.setContent { BraveTheme { ChatView(state, NoActions) } }
        for (fixture in fixtures) {
            state = chatState(ChatUi(fixture.screen, fixture.rows), english)
            compose.waitForIdle()
            compose.onNodeWithContentDescription(words(state.composer!!.label)).assertExists()
        }
    }

    /**
     * The starter prompts are only a way to fill the box: tapping one must not send anything, so
     * the person reads it and decides.
     */
    @Test
    fun anEmptySessionOffersItsPromptsAndTappingOneFillsTheComposer() {
        val empty = chatFixtures().firstOrNull { it.screen.suggestions && it.screen.empty }
        requireNotNull(empty) { "no fixture is an empty session that offers prompts" }
        val state = chatState(ChatUi(empty.screen, empty.rows), english)
        show(state)
        val prompt = words(state.empty!!.suggestions.first())
        compose.onAllNodesWithText(prompt).assertCountEquals(1)
        compose.onNodeWithText(prompt).performClick()
        // The prompt is drawn once as a suggestion and now once more as the text in the box.
        compose.onAllNodesWithText(prompt).assertCountEquals(2)
    }

    /**
     * What the person typed must reach the session exactly as typed, and the box must empty only
     * once the host has it, so nothing is sent twice or lost.
     */
    @Test
    fun sendingGivesTheTextToTheActionsAndClearsTheBox() {
        val state = stateOf("composer-idle")
        val actions = Recorder()
        show(state, actions)
        val box = compose.onNodeWithContentDescription(words(state.composer!!.label))
        box.performTextInput("fix the bug")
        compose.onNodeWithText(words(state.composer.controlName!!)).assertIsEnabled().performClick()
        compose.waitForIdle()
        assertEquals(listOf("fix the bug"), actions.sent)
        compose.onNodeWithText("fix the bug").assertDoesNotExist()
    }

    /**
     * The presenter alone knows that a send is in flight or the field takes no text, so Send must
     * follow its answer even when the box holds text.
     */
    @Test
    fun sendIsDisabledWhenThePresenterDoesNotAllowItEvenWithTextTyped() {
        // A send in flight, or a field that takes no text, gives a Send control that cannot send.
        val state = stateOf("composer-idle").let { it.copy(composer = it.composer!!.copy(canSend = false)) }
        show(state)
        compose.onNodeWithContentDescription(words(state.composer!!.label)).performTextInput("fix the bug")
        compose.onNodeWithText(words(state.composer.controlName!!)).assertIsNotEnabled()
    }

    /**
     * A message the host refused must stay in the box, or the person loses a long prompt to a
     * dropped link and has to type it again.
     */
    @Test
    fun aMessageTheHostDidNotAcceptStaysInTheBox() {
        val state = stateOf("composer-idle")
        val actions = Recorder().apply { accepts = false }
        show(state, actions)
        compose.onNodeWithContentDescription(words(state.composer!!.label)).performTextInput("fix the bug")
        compose.onNodeWithText(words(state.composer.controlName!!)).performClick()
        compose.waitForIdle()
        assertEquals(listOf("fix the bug"), actions.sent)
        compose.onNodeWithText("fix the bug").assertExists()
    }

    /**
     * A person keeps typing while a send waits on the host, and what they typed after the sent
     * text must not be lost when the host accepts it.
     */
    @Test
    fun textTypedWhileASendWaitsStaysInTheBoxWhenItIsAccepted() {
        val state = stateOf("composer-idle")
        val hold = CompletableDeferred<Unit>()
        val actions = Recorder().apply { this.hold = hold }
        show(state, actions)
        val box = compose.onNodeWithContentDescription(words(state.composer!!.label))
        box.performTextInput("fix the bug")
        compose.onNodeWithText(words(state.composer.controlName!!)).performClick()
        compose.waitForIdle()
        box.performTextInput(" and add a test")
        hold.complete(Unit)
        compose.waitForIdle()
        assertEquals(listOf("fix the bug"), actions.sent)
        compose.onNodeWithText(" and add a test").assertExists()
    }

    /**
     * If the draft is no longer what was sent, such as after the person replaced it while the send
     * waited, the box must be left alone, or an accepted send would delete words that were never
     * sent.
     */
    @Test
    fun aDraftReplacedWhileASendWaitsIsLeftAloneWhenItIsAccepted() {
        val state = stateOf("composer-idle")
        val hold = CompletableDeferred<Unit>()
        val actions = Recorder().apply { this.hold = hold }
        show(state, actions)
        val box = compose.onNodeWithContentDescription(words(state.composer!!.label))
        box.performTextInput("fix the bug")
        compose.onNodeWithText(words(state.composer.controlName!!)).performClick()
        compose.waitForIdle()
        box.performTextReplacement("something else entirely")
        hold.complete(Unit)
        compose.waitForIdle()
        compose.onNodeWithText("something else entirely").assertExists()
    }

    /** A blank message is not a message, so Send stays disabled until the box holds text. */
    @Test
    fun sendIsNotOfferedAsEnabledWithNothingTyped() {
        val state = stateOf("composer-idle")
        show(state)
        compose.onNodeWithText(words(state.composer!!.controlName!!)).assertIsNotEnabled()
    }

    /**
     * While a turn runs the person must be able to stop it from the composer, and stopping must
     * not send anything.
     */
    @Test
    fun aRunningTurnOffersCancelAndCancelStopsIt() {
        val running = chatFixtures().firstOrNull { it.screen.composer.control == ComposerControl.CANCEL }
        requireNotNull(running) { "no fixture has a running turn" }
        val state = chatState(ChatUi(running.screen, running.rows), english)
        val actions = Recorder()
        show(state, actions)
        compose.onNodeWithText(words(state.composer!!.controlName!!)).assertIsEnabled().performClick()
        assertEquals(1, actions.cancelled)
        assertEquals(emptyList<String>(), actions.sent)
    }

    /**
     * A person who cannot send must be told why, and must not be offered a control that does
     * nothing.
     */
    @Test
    fun aComposerThatCannotSendSaysWhyAndHasNoSendControl() {
        val blocked = chatFixtures().firstOrNull { it.screen.composer.note != null && it.screen.composer.control == ComposerControl.NOT_OFFERED }
        requireNotNull(blocked) { "no fixture is a composer that cannot send and says why" }
        val state = chatState(ChatUi(blocked.screen, blocked.rows), english)
        // A control name the composer was never given for a control that is not offered is not drawn.
        val forced = state.copy(composer = state.composer!!.copy(controlName = listOf(Run.Plain("Forced send"))))
        show(forced)
        compose.onNodeWithText(words(state.composer.note!!)).assertExists()
        compose.onNodeWithText("Forced send").assertDoesNotExist()
    }

    /**
     * The screen draws the words in the language the app names, so a French phone is not shown
     * English.
     */
    @Test
    fun theWordsAreInTheLanguageAskedFor() {
        val state = chatState(ChatUi(null, emptyList()), said("fr"))
        show(state)
        compose.onNodeWithText(words(said("fr").link(LinkState.NotPaired).runs())).assertExists()
        assertNotEquals(words(state.notConnected), words(english.link(LinkState.NotPaired).runs()))
    }

    /**
     * A composer the presenter has closed to typing must take no text, or a draft could build up
     * that can never be sent.
     */
    @Test
    fun aComposerThatCannotBeEditedTakesNoText() {
        val state = stateOf("composer-idle").let { it.copy(composer = it.composer!!.copy(editable = false)) }
        show(state)
        compose.onNodeWithContentDescription(words(state.composer!!.label)).assertIsNotEnabled()
    }
}
