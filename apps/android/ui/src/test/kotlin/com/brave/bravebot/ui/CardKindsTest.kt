// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.bravebot_session_bindings.AmbientCard
import uniffi.bravebot_session_bindings.CardAnswers as BoundAnswers
import uniffi.bravebot_session_bindings.CardBody
import uniffi.bravebot_session_bindings.ChoiceCard
import uniffi.bravebot_session_bindings.FetchCard
import uniffi.bravebot_session_bindings.PromptAnswer
import uniffi.bravebot_session_bindings.PromptCard
import uniffi.bravebot_session_bindings.RunCard
import uniffi.bravebot_session_bindings.RunConfinement
import uniffi.bravebot_session_bindings.ScreenCard
import uniffi.bravebot_session_bindings.StageCard
import uniffi.bravebot_session_bindings.TrustCard

private val said = FakeSaid()

private const val FSI = "⁨"
private const val PDI = "⁩"

private fun c(text: String) = "$FSI$text$PDI"

private fun card(
    body: CardBody,
    request: ULong? = 5uL,
    offered: Boolean = true,
    enabled: Boolean = true,
    afterReading: Boolean = true,
    yesEnabled: Boolean = true,
) = ScreenCard(1uL, request, body, BoundAnswers(offered, enabled, afterReading, yesEnabled))

private fun CardState.words() = lines.map { it.runs.plain() }

private fun run(
    plan: String? = null,
    stage: StageCard = StageCard(outside("git add a"), outside("git"), outside("/usr/bin/git")),
    writes: List<String> = emptyList(),
    stdin: String? = null,
    protected: Boolean = false,
    releasesPrivate: Boolean = false,
    privateValue: Boolean = false,
    scopes: List<String> = emptyList(),
    ambient: List<AmbientCard> = emptyList(),
    confinement: RunConfinement = RunConfinement.Confined(
        outside("Limited to"),
        listOf(outside("/work")),
        listOf(outside("No network.")),
    ),
    unconfined: String? = null,
) = RunCard(
    summary = outside("Stage"),
    line = outside("git add a"),
    plan = plan?.let { outside(it) },
    stages = listOf(stage),
    directory = outside("/work"),
    writes = writes.map { outside(it) },
    protected = protected,
    stdin = stdin?.let { outside(it) },
    releasesPrivate = releasesPrivate,
    privateValue = privateValue,
    requestedScopes = scopes.map { outside(it) },
    ambient = ambient,
    confinement = confinement,
    unconfined = unconfined?.let { outside(it) },
)

private fun prompt(
    choices: List<ChoiceCard> = listOf(
        ChoiceCard(0uL, outside("main"), outside("the default")),
        ChoiceCard(1uL, outside("a branch"), null),
    ),
    answer: PromptAnswer = PromptAnswer.Unanswered,
    multiple: Boolean = false,
) = PromptCard(outside("Branch"), outside("Where?"), multiple, outside("1 of 2"), false, choices, answer)

class CardKindsTest {
    /**
     * A command is asked as it was written, what it will start and where, so a yes is about the
     * command that runs and not a summary of it.
     */
    @Test
    fun aCommandSaysWhatItRunsWhereAndWhatConfinesIt() {
        val state = cardOf(card(CardBody.Run(run())), said)
        assertEquals("asked:RUN", state.title.plain())
        assertEquals(
            listOf(
                c("Stage"),
                "label:RUN_AS_WRITTEN",
                c("git add a"),
                "programs:1",
                c("git add a"),
                "label:RUN_NAME",
                c("git"),
                "label:RUN_RESOLVES_TO",
                c("/usr/bin/git"),
                "label:RUN_DIRECTORY",
                c("/work"),
                c("Limited to"),
                c("/work"),
                c("No network."),
                "label:RUN_COVERS_ONCE",
            ),
            state.words(),
        )
        assertEquals(Answer.Decide, state.answers.how)
        assertEquals("label:APPROVE_ONCE", state.answers.approve?.plain())
        assertEquals("label:REJECT", state.answers.reject.plain())
        assertEquals(5uL, state.request)
    }

    /** Each thing a command reaches, writes or is lent is drawn only where there is one. */
    @Test
    fun whatACommandReachesWritesOrIsLentIsDrawnWhereThereIsOne() {
        val state = cardOf(
            card(
                CardBody.Run(
                    run(
                        plan = "git add --all",
                        stage = StageCard(outside("zz"), outside("zz"), outside("")),
                        writes = listOf("/work/a"),
                        stdin = "yes",
                        protected = true,
                        releasesPrivate = true,
                        privateValue = true,
                        scopes = listOf("npm"),
                        ambient = listOf(AmbientCard(outside("a toolchain"), outside("cargo"))),
                        confinement = RunConfinement.NotConfined(outside("It runs with your access.")),
                        unconfined = "No sandbox was asked for",
                    ),
                ),
            ),
            said,
        )
        assertEquals(
            listOf(
                c("Stage"),
                "label:RUN_AS_WRITTEN",
                c("git add a"),
                "label:RUN_PLAN",
                c("git add --all"),
                "programs:1",
                c("zz"),
                "label:RUN_NAME",
                c("zz"),
                "label:RUN_NOT_RESOLVED",
                "label:RUN_DIRECTORY",
                c("/work"),
                "label:RUN_WRITES",
                c("/work/a"),
                "label:RUN_INPUT",
                c("yes"),
                "label:RUN_PROTECTED",
                "label:RUN_PRIVATE_DATA",
                "label:PRIVATE_VALUE",
                "label:LENT",
                c("npm"),
                "label:AMBIENT",
                "ambient:${c("a toolchain")}${c("cargo")}",
                "label:RUN_NOT_CONFINED",
                c("It runs with your access."),
                c("No sandbox was asked for"),
                "label:RUN_COVERS_ONCE",
            ),
            state.words(),
        )
    }

    /** A yes to a command waits for the card to be read, as a write does, and says why. */
    @Test
    fun aCommandsYesWaitsForTheReadingAndSaysWhy() {
        val waiting = cardOf(card(CardBody.Run(run()), yesEnabled = false), said).answers
        assertEquals("label:SCROLL", waiting.scrollHint?.plain())
        assertFalse(waiting.yesEnabled)
        assertNull(cardOf(card(CardBody.Run(run()), yesEnabled = true), said).answers.scrollHint)
    }

    /** What a yes agrees to talk to is drawn apart from the address as sent, which may differ. */
    @Test
    fun aFetchSaysWhereItConnectsAndTheAddressAsSent() {
        val fetch = FetchCard(
            summary = outside("Get the page"),
            host = outside("releases.example.net"),
            url = outside("https://docs.example.dev@releases.example.net/2.4"),
            redirectedFrom = outside("https://old.example.net/2.4"),
            ambient = listOf(AmbientCard(outside("a credential"), outside("token"))),
            maySession = true,
            privateValue = true,
        )
        val state = cardOf(card(CardBody.Fetch(fetch)), said)
        assertEquals("asked:FETCH", state.title.plain())
        assertEquals(
            listOf(
                c("Get the page"),
                "label:FETCH_CONNECTS_TO",
                c("releases.example.net"),
                "label:FETCH_ADDRESS",
                c("https://docs.example.dev@releases.example.net/2.4"),
                "label:FETCH_REDIRECTED",
                c("https://old.example.net/2.4"),
                "label:PRIVATE_VALUE",
                "label:AMBIENT",
                "ambient:${c("a credential")}${c("token")}",
                "label:FETCH_CAPTION",
            ),
            state.words(),
        )
        assertEquals("label:APPROVE_FETCH", state.answers.approve?.plain())
        assertEquals(Answer.Decide, state.answers.how)
        val plain = FetchCard(outside("s"), outside("h"), outside("u"), null, emptyList(), false, false)
        assertEquals(
            listOf(c("s"), "label:FETCH_CONNECTS_TO", c("h"), "label:FETCH_ADDRESS", c("u"), "label:FETCH_CAPTION"),
            cardOf(card(CardBody.Fetch(plain)), said).words(),
        )
    }

    /**
     * The agent's questions are answered by choosing or typing, which the presenter holds, so the
     * card shows what it holds and sends nothing of its own.
     */
    @Test
    fun theAgentsQuestionsShowTheChoicesTheTypedAnswerAndWhatIsTaken() {
        val chosen = prompt(answer = PromptAnswer.Chosen(listOf(1uL)))
        val typed = prompt(choices = emptyList(), answer = PromptAnswer.Typed("my own"))
        val state = cardOf(
            card(CardBody.Ask(listOf(chosen, typed), true), afterReading = false),
            said,
        )
        assertEquals("asked:ASK", state.title.plain())
        assertEquals(listOf("questions:2", "label:ASK_HINT"), state.words())
        assertEquals(Answer.Questions, state.answers.how)
        assertEquals("label:ASK_SEND", state.answers.approve?.plain())
        assertEquals("label:ASK_DECLINE", state.answers.reject.plain())
        assertNull(state.answers.scrollHint)
        val first = state.prompts[0]
        assertEquals(c("Branch"), first.header.plain())
        assertEquals(c("Where?"), first.question.plain())
        assertEquals(c("1 of 2"), first.place?.plain())
        assertEquals(listOf(false, true), first.choices.map { it.taken })
        assertEquals(c("the default"), first.choices[0].detail?.plain())
        assertNull(first.choices[1].detail)
        assertEquals("label:ASK_TYPE_OWN", first.typePrompt.plain())
        assertEquals("", first.typed)
        assertEquals("own:${c("Branch")}", first.fieldLabel.plain())
        val second = state.prompts[1]
        assertEquals("my own", second.typed)
        assertTrue(second.choices.isEmpty())
        assertEquals("label:ASK_TYPE", second.typePrompt.plain())
    }

    /** A question that takes more than one choice says so, so the card draws boxes and not a single pick. */
    @Test
    fun aQuestionOfSeveralChoicesKeepsEachOneTaken() {
        val state = cardOf(
            card(CardBody.Ask(listOf(prompt(multiple = true, answer = PromptAnswer.Chosen(listOf(0uL, 1uL)))), true)),
            said,
        )
        assertTrue(state.prompts.single().multiple)
        assertEquals(listOf(true, true), state.prompts.single().choices.map { it.taken })
    }

    /**
     * The presenter holds the send of the agent's questions shut until some question has an answer
     * and says so in the card's answers, so the card shows the yes as it is given.
     */
    @Test
    fun theSendOfTheQuestionsFollowsThePresenter() {
        val shut = cardOf(
            card(CardBody.Ask(listOf(prompt()), false), afterReading = false, yesEnabled = false),
            said,
        )
        assertFalse(shut.answers.yesEnabled)
        assertTrue(shut.answers.enabled)
        assertNull(shut.answers.scrollHint)
        val open = cardOf(
            card(CardBody.Ask(listOf(prompt(answer = PromptAnswer.Chosen(listOf(0uL)))), true), afterReading = false),
            said,
        )
        assertTrue(open.answers.yesEnabled)
    }

    /**
     * The trust card draws its two buttons only where it is answerable, and every state in which it is
     * draws the directory and what each answer does, so the buttons never stand without them. Where
     * the presenter offers no answer the directory and the words are drawn and the buttons are not,
     * so there is no control that does anything before the directory is shown ([TRUST-23]).
     */
    @Test
    fun theTrustCardsButtonsNeverStandWithoutTheDirectoryAndWhatEachAnswerDoes() {
        val trust = TrustCard(outside("/work"), null, null)
        val shown = listOf(c("/work"), "label:TRUST_YES_EXPLAINED", "label:TRUST_NO_EXPLAINED")
        for (offered in listOf(true, false)) {
            val state = cardOf(
                ScreenCard(1uL, null, CardBody.Trust(trust), BoundAnswers(offered, offered, false, offered)),
                said,
            )
            assertEquals("offered=$offered", offered, state.answerable)
            assertTrue("offered=$offered", state.words().containsAll(shown))
        }
    }

    /** The startup question has no request, says what a yes keeps, and what each answer means. */
    @Test
    fun theTrustQuestionSaysWhichDirectoryWhatIsKeptAndWhatEachAnswerMeans() {
        val trust = TrustCard(outside("/work"), outside("/home/.bravebot/trust.jsonl"), outside("A yes also runs commands."))
        val state = cardOf(card(CardBody.Trust(trust), request = null, afterReading = false), said)
        assertEquals("label:TRUST_TITLE", state.title.plain())
        assertEquals(
            listOf(
                "label:TRUST_QUESTION",
                "label:TRUST_DIRECTORY",
                c("/work"),
                "label:TRUST_KEPT_IN",
                c("/home/.bravebot/trust.jsonl"),
                "label:TRUST_KEPT_EXPLAINED",
                c("A yes also runs commands."),
                "label:TRUST_YES_EXPLAINED",
                "label:TRUST_NO_EXPLAINED",
            ),
            state.words(),
        )
        assertNull(state.request)
        assertEquals(Answer.Trust, state.answers.how)
        assertEquals("label:TRUST_YES", state.answers.approve?.plain())
        assertEquals("label:TRUST_NO", state.answers.reject.plain())
        val unkept = cardOf(card(CardBody.Trust(TrustCard(outside("/work"), null, null)), request = null), said)
        assertEquals(
            listOf(
                "label:TRUST_QUESTION",
                "label:TRUST_DIRECTORY",
                c("/work"),
                "label:TRUST_NOT_KEPT",
                "label:TRUST_YES_EXPLAINED",
                "label:TRUST_NO_EXPLAINED",
            ),
            unkept.words(),
        )
    }
}
