// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.ui

import com.brave.bravebot.core.ChatActions
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Test
import uniffi.bravebot_session_bindings.AskedKind
import uniffi.bravebot_session_bindings.CardAnswers as BoundAnswers
import uniffi.bravebot_session_bindings.CardBody
import uniffi.bravebot_session_bindings.ChoiceCard
import uniffi.bravebot_session_bindings.FetchCard
import uniffi.bravebot_session_bindings.NotHereReason
import uniffi.bravebot_session_bindings.PromptAnswer
import uniffi.bravebot_session_bindings.PromptCard
import uniffi.bravebot_session_bindings.ScreenCard
import uniffi.bravebot_session_bindings.TrustCard
import uniffi.bravebot_session_bindings.WayOut

/** What a card asked of the session, in order, as words. */
private class Calls : ChatActions {
    val said = mutableListOf<String>()

    override suspend fun send(text: String): Boolean = false.also { said += "send" }

    override fun cancel() {
        said += "cancel"
    }

    override fun readToEnd(request: ULong) {
        said += "readToEnd $request"
    }

    override fun edited() {
        said += "edited"
    }

    override suspend fun decide(request: ULong, approve: Boolean) {
        said += "decide $request $approve"
    }

    override fun choose(request: ULong, prompt: ULong, index: ULong) {
        said += "choose $request $prompt $index"
    }

    override fun typeAnswer(request: ULong, prompt: ULong, text: String) {
        said += "type $request $prompt $text"
    }

    override suspend fun sendAnswers(request: ULong) {
        said += "sendAnswers $request"
    }

    override suspend fun decline(request: ULong) {
        said += "decline $request"
    }

    override suspend fun trust(trusted: Boolean) {
        said += "trust $trusted"
    }
}

private val said = FakeSaid()

private fun prompt(answer: PromptAnswer = PromptAnswer.Unanswered) = PromptCard(
    outside("Branch"),
    outside("Where?"),
    false,
    null,
    true,
    listOf(ChoiceCard(5uL, outside("a"), null), ChoiceCard(7uL, outside("b"), null)),
    answer,
)

private fun fetch() = CardBody.Fetch(FetchCard(outside("s"), outside("h"), outside("u"), null, emptyList(), false, false))

private fun stateOf(body: CardBody, request: ULong?) =
    cardOf(ScreenCard(1uL, request, body, BoundAnswers(true, true, false, true)), said)

private fun calls(state: CardState, yes: Boolean): List<String> {
    val calls = Calls()
    runBlocking { state.answer(calls, yes) }
    return calls.said
}

/**
 * A control of a card sends one answer, for the request the card is of and by the way its kind is
 * answered, so a tap that reaches the wrong call is a wrong answer to a question the person was
 * asked.
 */
class CardAnswersTest {
    @Test
    fun aYesOrANoToAFetchIsADecisionForItsRequest() {
        val state = stateOf(fetch(), 9uL)
        assertEquals(listOf("decide 9 true"), calls(state, yes = true))
        assertEquals(listOf("decide 9 false"), calls(state, yes = false))
    }

    @Test
    fun theSendAndTheDeclineOfTheAgentsQuestionsAreForTheirRequest() {
        val state = stateOf(CardBody.Ask(emptyList(), true), 4uL)
        assertEquals(listOf("sendAnswers 4"), calls(state, yes = true))
        assertEquals(listOf("decline 4"), calls(state, yes = false))
    }

    @Test
    fun theTrustAnswerHasNoRequestAndIsNotADecision() {
        val state = stateOf(CardBody.Trust(TrustCard(outside("/work"), null, null)), null)
        assertEquals(listOf("trust true"), calls(state, yes = true))
        assertEquals(listOf("trust false"), calls(state, yes = false))
    }

    /** A card with no request that is not the trust question has nothing to answer for. */
    @Test
    fun aCardOfNoRequestThatIsNotTrustAnswersNothing() {
        assertEquals(emptyList<String>(), calls(stateOf(fetch(), null), yes = true))
        assertEquals(emptyList<String>(), calls(stateOf(CardBody.Ask(emptyList(), true), null), yes = false))
    }

    /** Taking a choice and typing tell the presenter by the choice's own index and the question's place, and send nothing. */
    @Test
    fun aChoiceAndATypedAnswerAreToldToThePresenterByTheirOwnIndexAndPlace() {
        val state = stateOf(CardBody.Ask(listOf(prompt(), prompt()), false), 4uL)
        val calls = Calls()
        state.choose(calls, 1, state.prompts[1].choices[1])
        state.typeAnswer(calls, 0, "mine")
        assertEquals(listOf("choose 4 1 7", "type 4 0 mine"), calls.said)
    }

    @Test
    fun nothingIsToldToThePresenterForACardWithNoRequest() {
        val state = stateOf(CardBody.Ask(listOf(prompt()), false), null)
        val calls = Calls()
        state.choose(calls, 0, state.prompts[0].choices[0])
        state.typeAnswer(calls, 0, "mine")
        assertEquals(emptyList<String>(), calls.said)
    }

    /** The trust question has no request and is still answerable, which a card of another kind with none is not. */
    @Test
    fun aCardIsAnswerableByItsKindAndRequest() {
        assertEquals(true, stateOf(CardBody.Trust(TrustCard(outside("/work"), null, null)), null).answerable)
        assertEquals(true, stateOf(fetch(), 3uL).answerable)
        assertEquals(false, stateOf(fetch(), null).answerable)
        val here = ScreenCard(1uL, 3uL, CardBody.NotHere(AskedKind.RUN, NotHereReason.NOT_THIS_DEVICE, WayOut.CANCEL_THE_TURN), BoundAnswers(false, true, false, false))
        assertEquals(false, cardOf(here, said).answerable)
    }

    @Test
    fun aQuestionSaysWhetherAChoiceIsTaken() {
        val none = stateOf(CardBody.Ask(listOf(prompt()), false), 4uL).prompts[0]
        assertEquals(false, none.taken)
        val chosen = stateOf(CardBody.Ask(listOf(prompt(answer = PromptAnswer.Chosen(listOf(7uL)))), true), 4uL).prompts[0]
        assertEquals(true, chosen.taken)
    }
}
