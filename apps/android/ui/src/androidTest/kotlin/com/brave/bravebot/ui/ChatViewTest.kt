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
import com.brave.bravebot.core.ChatActions
import com.brave.bravebot.core.Language
import com.brave.bravebot.core.NoActions
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Rule
import org.junit.Test
import uniffi.bravebot_session_bindings.ComposerControl
import uniffi.bravebot_session_bindings.Label
import uniffi.bravebot_session_bindings.LinkState
import uniffi.bravebot_session_bindings.chatFixtures

private class Recorder : ChatActions {
    val sent = mutableListOf<String>()
    var cancelled = 0
    var accepts = true

    override suspend fun send(text: String): Boolean {
        sent += text
        return accepts
    }

    override fun cancel() {
        cancelled++
    }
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

    @Test
    fun beforeASessionIsGivenTheNotPairedLineIsDrawnAndNoComposer() {
        show(chatState(ChatUi(null, emptyList()), english))
        compose.onNodeWithText(words(english.link(LinkState.NotPaired).runs())).assertExists()
        compose.onNodeWithContentDescription(words(english.label(Label.COMPOSER_LABEL).runs())).assertDoesNotExist()
    }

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

    @Test
    fun sendIsDisabledWhenThePresenterDoesNotAllowItEvenWithTextTyped() {
        // A send in flight, or a field that takes no text, gives a Send control that cannot send.
        val state = stateOf("composer-idle").let { it.copy(composer = it.composer!!.copy(canSend = false)) }
        show(state)
        compose.onNodeWithContentDescription(words(state.composer!!.label)).performTextInput("fix the bug")
        compose.onNodeWithText(words(state.composer.controlName!!)).assertIsNotEnabled()
    }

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

    @Test
    fun sendIsNotOfferedAsEnabledWithNothingTyped() {
        val state = stateOf("composer-idle")
        show(state)
        compose.onNodeWithText(words(state.composer!!.controlName!!)).assertIsNotEnabled()
    }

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

    @Test
    fun theWordsAreInTheLanguageAskedFor() {
        val state = chatState(ChatUi(null, emptyList()), said("fr"))
        show(state)
        compose.onNodeWithText(words(said("fr").link(LinkState.NotPaired).runs())).assertExists()
        assertNotEquals(words(state.notConnected), words(english.link(LinkState.NotPaired).runs()))
    }

    @Test
    fun aComposerThatCannotBeEditedTakesNoText() {
        val state = stateOf("composer-idle").let { it.copy(composer = it.composer!!.copy(editable = false)) }
        show(state)
        compose.onNodeWithContentDescription(words(state.composer!!.label)).assertIsNotEnabled()
    }
}
