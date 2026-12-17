// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.ui

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import com.brave.bravebot.core.Language
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import uniffi.bravebot_session_bindings.CardAnswers as BoundAnswers
import uniffi.bravebot_session_bindings.CardBody
import uniffi.bravebot_session_bindings.ChangeLine
import uniffi.bravebot_session_bindings.Intent
import uniffi.bravebot_session_bindings.ScreenCard
import uniffi.bravebot_session_bindings.Segment
import uniffi.bravebot_session_bindings.WriteCard

private val english = BindingsSaid(Language { "en-US" })

private fun lines(count: Int) = (1..count).map { ChangeLine.Added(listOf(Segment("line number $it", false))) }

private fun write(changes: List<ChangeLine>) = WriteCard(
    intent = Intent.CREATE,
    path = listOf(Segment("notes.md", false)),
    existing = false,
    added = changes.size.toULong(),
    removed = 0uL,
    exact = true,
    changes = changes,
    credentials = emptyList(),
    lineEndings = null,
    writtenSinceCheckout = false,
    remark = null,
    untrusted = false,
    hidden = 0uL,
    hiddenNote = null,
)

private fun stateOf(
    changes: List<ChangeLine> = lines(1),
    enabled: Boolean = true,
    afterReading: Boolean = false,
    yesEnabled: Boolean = true,
    request: ULong = 7uL,
) = cardOf(
    ScreenCard(3uL, request, CardBody.Write(write(changes)), BoundAnswers(true, enabled, afterReading, yesEnabled)),
    english,
)

class ApprovalCardTest {
    @get:Rule
    val compose = createComposeRule()

    private fun show(card: CardState, actions: Recorder) {
        compose.setContent { BraveTheme { ApprovalCard(card, actions) } }
    }

    private fun approve(card: CardState) = card.answers.approve!!.plain()

    private fun reject(card: CardState) = card.answers.reject.plain()

    /**
     * A card that is only shown must answer nothing: an answer is the person's, so it is sent by a
     * tap and by nothing else.
     */
    @Test
    fun drawingACardAnswersNothing() {
        val card = stateOf()
        val actions = Recorder()
        show(card, actions)
        compose.onNodeWithText(card.title.plain()).assertExists()
        compose.waitForIdle()
        assertEquals(emptyList<Pair<ULong, Boolean>>(), actions.decided)
    }

    /** The yes is one answer for the request on screen, so a tap must not send it for another. */
    @Test
    fun approvingSendsOneYesForTheRequestOnScreen() {
        val card = stateOf()
        val actions = Recorder()
        show(card, actions)
        compose.onNodeWithText(approve(card)).assertIsEnabled().performClick()
        compose.waitForIdle()
        assertEquals(listOf(7uL to true), actions.decided)
    }

    /** Rejecting is as available as approving, and says no for the same request. */
    @Test
    fun rejectingSendsOneNoForTheRequestOnScreen() {
        val card = stateOf()
        val actions = Recorder()
        show(card, actions)
        compose.onNodeWithText(reject(card)).assertIsEnabled().performClick()
        compose.waitForIdle()
        assertEquals(listOf(7uL to false), actions.decided)
    }

    /**
     * The presenter holds the yes shut until the card is read to its end. A yes the person can tap
     * before reading what it approves is the approval this card exists to prevent.
     */
    @Test
    fun theYesStaysShutWhileThePresenterHoldsIt() {
        val card = stateOf(afterReading = true, yesEnabled = false)
        val actions = Recorder()
        show(card, actions)
        compose.onNodeWithText(approve(card)).assertIsNotEnabled().performClick()
        compose.waitForIdle()
        assertEquals(emptyList<Pair<ULong, Boolean>>(), actions.decided)
        compose.onNodeWithText(card.answers.scrollHint!!.plain()).assertExists()
    }

    /** While an answer is on its way, a second tap must not send another. */
    @Test
    fun bothAnswersAreShutWhileAnAnswerIsOnItsWay() {
        val card = stateOf(enabled = false, yesEnabled = false)
        show(card, Recorder())
        compose.onNodeWithText(approve(card)).assertIsNotEnabled()
        compose.onNodeWithText(reject(card)).assertIsNotEnabled()
    }

    /** A card that fits on the screen has nothing left to read, so its yes must not wait for a scroll. */
    @Test
    fun aCardThatFitsIsReadToItsEndAtOnce() {
        val card = stateOf(afterReading = true, yesEnabled = false)
        val actions = Recorder()
        show(card, actions)
        compose.waitForIdle()
        assertEquals(listOf(7uL), actions.read.distinct())
    }

    /**
     * A card longer than its space is read to its end only when it has been scrolled there, which
     * is the one thing the presenter cannot see for itself.
     */
    @Test
    fun aLongCardIsNotReadToItsEndUntilItIsScrolledThere() {
        val card = stateOf(changes = lines(60), afterReading = true, yesEnabled = false)
        val actions = Recorder()
        show(card, actions)
        compose.waitForIdle()
        assertEquals(emptyList<ULong>(), actions.read)
        compose.onNodeWithText("line number 60", substring = true).performScrollTo()
        compose.waitForIdle()
        assertEquals(listOf(7uL), actions.read.distinct())
    }

    /**
     * A question that replaces another is a new card and is read from its top. If it kept the last
     * card's scroll position, its yes could open on a card nobody has read.
     */
    @Test
    fun aQuestionThatReplacesAnotherIsNotReadBecauseTheLastOneWas() {
        val actions = Recorder()
        var card by mutableStateOf(stateOf(changes = lines(60), afterReading = true, yesEnabled = false))
        compose.setContent { BraveTheme { ApprovalCard(card, actions) } }
        compose.onNodeWithText("line number 60", substring = true).performScrollTo()
        compose.waitForIdle()
        assertEquals(listOf(7uL), actions.read.distinct())
        card = stateOf(changes = lines(60), afterReading = true, yesEnabled = false, request = 8uL)
        compose.waitForIdle()
        assertEquals(emptyList<ULong>(), actions.read.filter { it == 8uL })
    }

    /** A card whose yes does not wait for reading must not say it does. */
    @Test
    fun aCardThatNeedsNoReadingIsNotToldItWasRead() {
        val card = stateOf(afterReading = false)
        val actions = Recorder()
        show(card, actions)
        compose.waitForIdle()
        assertEquals(emptyList<ULong>(), actions.read)
    }
}
