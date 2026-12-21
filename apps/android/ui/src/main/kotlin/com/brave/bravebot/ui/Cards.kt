// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.ui

import com.brave.bravebot.core.ChatActions
import uniffi.bravebot_session_bindings.AmbientCard
import uniffi.bravebot_session_bindings.AskedKind
import uniffi.bravebot_session_bindings.CardBody
import uniffi.bravebot_session_bindings.ChangeLine
import uniffi.bravebot_session_bindings.FetchCard
import uniffi.bravebot_session_bindings.Label
import uniffi.bravebot_session_bindings.NotHereReason
import uniffi.bravebot_session_bindings.PromptAnswer
import uniffi.bravebot_session_bindings.PromptCard
import uniffi.bravebot_session_bindings.RunCard
import uniffi.bravebot_session_bindings.RunConfinement
import uniffi.bravebot_session_bindings.ScreenCard
import uniffi.bravebot_session_bindings.Segment
import uniffi.bravebot_session_bindings.TrustCard
import uniffi.bravebot_session_bindings.WayOut
import uniffi.bravebot_session_bindings.WriteCard

/** Which of the presenter's answers a card's two controls send. */
enum class Answer {
    /** A yes or a no to the question of the card's request. */
    Decide,

    /** The answers to the agent's questions, or declining them. */
    Questions,

    /** The startup question about trusting the directory, which has no request. */
    Trust,
}

/** What the presenter lets the person do with a card, and the words of the controls. */
data class CardAnswers(
    val offered: Boolean,
    /** Whether the answers are open at all: not while an answer is on its way, nor in the background. */
    val enabled: Boolean,
    /** Whether the yes waits until the card has been read to its end. */
    val afterReading: Boolean,
    val yesEnabled: Boolean,
    val approve: List<Run>?,
    val reject: List<Run>,
    /** Why the yes is not open yet, while the card is not read to its end. */
    val scrollHint: List<Run>?,
    val how: Answer = Answer.Decide,
)

/** One choice of one of the agent's questions, and whether the person has taken it. */
data class ChoiceState(
    val index: ULong,
    val label: List<Run>,
    val detail: List<Run>?,
    val taken: Boolean,
)

/** One of the agent's questions, with its choices and the person's typed answer so far. */
data class PromptState(
    val header: List<Run>,
    val question: List<Run>,
    val place: List<Run>?,
    val multiple: Boolean,
    val choices: List<ChoiceState>,
    /** What the person typed, which the card shows is what is sent; empty where they typed nothing. */
    val typed: String,
    /** The words that ask for a typed answer, which say it is instead of a choice where there are choices. */
    val typePrompt: List<Run>,
    /** What a screen reader says the typed field is for. */
    val fieldLabel: List<Run>,
) {
    /** Whether a choice is taken, which the presenter takes as the answer in place of what was typed. */
    val taken: Boolean get() = choices.any { it.taken }
}

/** The question pinned above the composer: what is asked, with the lines that say about what. */
data class CardState(
    val request: ULong?,
    val title: List<Run>,
    val lines: List<Line>,
    val untrusted: Boolean,
    val answers: CardAnswers,
    /** The agent's questions to answer, which only a card of questions has. */
    val prompts: List<PromptState> = emptyList(),
)

private fun meta(runs: List<Run>) = Line(Style.Meta, runs)

private fun body(runs: List<Run>) = Line(Style.Body, runs)

private fun strong(runs: List<Run>) = Line(Style.Strong, runs)

private fun code(runs: List<Run>) = Line(Style.Code, runs)

/** The lines of a write: its path and effect, what it changes, and what the person should weigh. */
private fun writeLines(write: WriteCard, said: Said): List<Line> = buildList {
    add(strong(said.intent(write.intent).runs()))
    add(meta(said.label(Label.WRITE_PATH).runs()))
    add(body(write.path.runs()))
    add(meta(said.label(Label.WRITE_EFFECT).runs()))
    add(body(said.effect(write.existing).runs()))
    add(body(said.counts(write.added, write.removed, write.exact).runs()))
    if (write.untrusted) {
        add(strong(said.label(Label.UNTRUSTED_HEADING).runs()))
        add(meta(said.label(Label.UNTRUSTED_DETAIL).runs()))
    }
    if (write.writtenSinceCheckout) add(meta(said.label(Label.SINCE_CHECKOUT).runs()))
    if (write.credentials.isNotEmpty()) {
        add(strong(said.label(Label.CREDENTIALS).runs()))
        for (credential in write.credentials) add(code(credential.runs()))
    }
    write.lineEndings?.let {
        add(meta(said.label(Label.LINE_ENDINGS).runs()))
        add(body(it.runs()))
    }
    if (write.hidden > 0uL) {
        add(strong(said.hidden(write.hidden).runs()))
        write.hiddenNote?.let { add(body(it.runs())) }
    }
    write.remark?.let { remark ->
        add(strong(said.remark(remark.lines).runs()))
        add(meta(remark.label.runs()))
        for (line in remark.preview) add(code(line.runs()))
    }
    for (change in write.changes) {
        add(
            when (change) {
                is ChangeLine.Added -> Line(
                    Style.Code,
                    change.text.runs(),
                    Change.Added,
                    said.addedLine(change.text).runs().plain(),
                )
                is ChangeLine.Removed -> Line(
                    Style.Code,
                    change.text.runs(),
                    Change.Removed,
                    said.removedLine(change.text).runs().plain(),
                )
                is ChangeLine.Kept -> Line(
                    Style.Code,
                    change.text.runs(),
                    Change.None,
                    said.keptLine(change.text).runs().plain(),
                )
                is ChangeLine.Elided -> meta(said.elided(change.lines).runs())
            },
        )
    }
}

private fun ambientLines(ambient: List<AmbientCard>, said: Said): List<Line> = buildList {
    if (ambient.isEmpty()) return@buildList
    add(meta(said.label(Label.AMBIENT).runs()))
    for (entry in ambient) add(body(said.ambientEntry(entry.authority, entry.named).runs()))
}

private fun List<Segment>.blank() = all { it.text.isBlank() }

/** The lines of a command: what it is, what it runs, where, what it writes and what it reaches. */
private fun runLines(run: RunCard, said: Said): List<Line> = buildList {
    add(strong(run.summary.runs()))
    add(meta(said.label(Label.RUN_AS_WRITTEN).runs()))
    add(code(run.line.runs()))
    run.plan?.let {
        add(meta(said.label(Label.RUN_PLAN).runs()))
        add(code(it.runs()))
    }
    if (run.stages.isNotEmpty()) {
        add(meta(said.programs(run.stages.size.toULong()).runs()))
        for (stage in run.stages) {
            add(code(stage.display.runs()))
            add(meta(said.label(Label.RUN_NAME).runs()))
            add(body(stage.program.runs()))
            if (stage.runs.blank()) {
                add(meta(said.label(Label.RUN_NOT_RESOLVED).runs()))
            } else {
                add(meta(said.label(Label.RUN_RESOLVES_TO).runs()))
                add(body(stage.runs.runs()))
            }
        }
    }
    add(meta(said.label(Label.RUN_DIRECTORY).runs()))
    add(body(run.directory.runs()))
    if (run.writes.isNotEmpty()) {
        add(meta(said.label(Label.RUN_WRITES).runs()))
        for (path in run.writes) add(body(path.runs()))
    }
    run.stdin?.let {
        add(meta(said.label(Label.RUN_INPUT).runs()))
        add(code(it.runs()))
    }
    if (run.protected) add(strong(said.label(Label.RUN_PROTECTED).runs()))
    if (run.releasesPrivate) add(strong(said.label(Label.RUN_PRIVATE_DATA).runs()))
    if (run.privateValue) add(meta(said.label(Label.PRIVATE_VALUE).runs()))
    if (run.requestedScopes.isNotEmpty()) {
        add(meta(said.label(Label.LENT).runs()))
        for (scope in run.requestedScopes) add(body(scope.runs()))
    }
    addAll(ambientLines(run.ambient, said))
    when (val confinement = run.confinement) {
        is RunConfinement.Confined -> {
            add(strong(confinement.heading.runs()))
            for (directory in confinement.directories) add(code(directory.runs()))
            for (sentence in confinement.sentences) add(body(sentence.runs()))
        }
        is RunConfinement.NotConfined -> {
            add(strong(said.label(Label.RUN_NOT_CONFINED).runs()))
            add(body(confinement.sentence.runs()))
        }
    }
    run.unconfined?.let { add(body(it.runs())) }
    add(meta(said.label(Label.RUN_COVERS_ONCE).runs()))
}

/** The lines of an address to fetch: where it connects, the address as sent, and what a yes covers. */
private fun fetchLines(fetch: FetchCard, said: Said): List<Line> = buildList {
    add(strong(fetch.summary.runs()))
    add(meta(said.label(Label.FETCH_CONNECTS_TO).runs()))
    add(body(fetch.host.runs()))
    add(meta(said.label(Label.FETCH_ADDRESS).runs()))
    add(code(fetch.url.runs()))
    fetch.redirectedFrom?.let {
        add(meta(said.label(Label.FETCH_REDIRECTED).runs()))
        add(code(it.runs()))
    }
    if (fetch.privateValue) add(meta(said.label(Label.PRIVATE_VALUE).runs()))
    addAll(ambientLines(fetch.ambient, said))
    add(meta(said.label(Label.FETCH_CAPTION).runs()))
}

/** The lines of the startup question: which directory, what a yes keeps, and what each answer means. */
private fun trustLines(trust: TrustCard, said: Said): List<Line> = buildList {
    add(strong(said.label(Label.TRUST_QUESTION).runs()))
    add(meta(said.label(Label.TRUST_DIRECTORY).runs()))
    add(body(trust.directory.runs()))
    val keeping = trust.keeping
    if (keeping == null) {
        add(meta(said.label(Label.TRUST_NOT_KEPT).runs()))
    } else {
        add(meta(said.label(Label.TRUST_KEPT_IN).runs()))
        add(body(keeping.runs()))
        add(meta(said.label(Label.TRUST_KEPT_EXPLAINED).runs()))
    }
    trust.confinedLines?.let { add(body(it.runs())) }
    add(meta(said.label(Label.TRUST_YES_EXPLAINED).runs()))
    add(meta(said.label(Label.TRUST_NO_EXPLAINED).runs()))
}

private fun promptState(prompt: PromptCard, said: Said): PromptState {
    val taken = (prompt.answer as? PromptAnswer.Chosen)?.indices.orEmpty()
    return PromptState(
        header = prompt.header.runs(),
        question = prompt.question.runs(),
        place = prompt.place?.runs(),
        multiple = prompt.multiple,
        choices = prompt.choices.map { choice ->
            ChoiceState(choice.index, choice.label.runs(), choice.detail?.runs(), choice.index in taken)
        },
        typed = (prompt.answer as? PromptAnswer.Typed)?.text.orEmpty(),
        typePrompt = said.label(if (prompt.choices.isEmpty()) Label.ASK_TYPE else Label.ASK_TYPE_OWN).runs(),
        fieldLabel = said.ownAnswer(prompt.header).runs(),
    )
}

/** What to draw for `card`: every kind of question this screen answers, and a note for one it cannot. */
fun cardOf(card: ScreenCard, said: Said): CardState {
    val body = card.body
    val title = when (body) {
        is CardBody.Write -> said.askedKind(AskedKind.WRITE)
        is CardBody.Run -> said.askedKind(AskedKind.RUN)
        is CardBody.Fetch -> said.askedKind(AskedKind.FETCH)
        is CardBody.Ask -> said.askedKind(AskedKind.ASK)
        is CardBody.NotHere -> said.askedKind(body.kind)
        is CardBody.Trust -> said.label(Label.TRUST_TITLE)
    }.runs()
    val lines = when (body) {
        is CardBody.Write -> writeLines(body.card, said)
        is CardBody.Run -> runLines(body.card, said)
        is CardBody.Fetch -> fetchLines(body.card, said)
        is CardBody.Trust -> trustLines(body.card, said)
        is CardBody.Ask -> listOf(
            meta(said.questions(body.prompts.size.toULong()).runs()),
            meta(said.label(Label.ASK_HINT).runs()),
        )
        is CardBody.NotHere -> listOf(
            meta(said.notHere(body.why).runs()),
            body(said.wayOut(body.wayOut).runs()),
        )
    }
    val offered = card.answers.offered && body !is CardBody.NotHere
    val how = when (body) {
        is CardBody.Ask -> Answer.Questions
        is CardBody.Trust -> Answer.Trust
        else -> Answer.Decide
    }
    val yes = when (body) {
        is CardBody.Write -> Label.APPROVE_WRITE
        is CardBody.Run -> Label.APPROVE_ONCE
        is CardBody.Fetch -> Label.APPROVE_FETCH
        is CardBody.Ask -> Label.ASK_SEND
        is CardBody.Trust -> Label.TRUST_YES
        is CardBody.NotHere -> null
    }
    val no = when (body) {
        is CardBody.Ask -> Label.ASK_DECLINE
        is CardBody.Trust -> Label.TRUST_NO
        else -> Label.REJECT
    }
    return CardState(
        request = card.request,
        title = title,
        lines = lines,
        untrusted = (body as? CardBody.Write)?.card?.untrusted == true,
        answers = CardAnswers(
            offered = offered,
            enabled = card.answers.enabled,
            afterReading = card.answers.afterReading,
            // The agent's questions are sent only once some question has an answer, which the presenter
            // says in the card and not in the control, since declining needs none.
            yesEnabled = card.answers.yesEnabled && ((body as? CardBody.Ask)?.answered ?: true),
            approve = if (offered && yes != null) said.label(yes).runs() else null,
            reject = said.label(no).runs(),
            scrollHint = if (offered && card.answers.enabled && card.answers.afterReading && !card.answers.yesEnabled) {
                said.label(Label.SCROLL).runs()
            } else {
                null
            },
            how = how,
        ),
        prompts = (body as? CardBody.Ask)?.prompts?.map { promptState(it, said) }.orEmpty(),
    )
}

/**
 * Sends the answer a control of this card stands for, to the request the card is of and by the way
 * the card is answered: a yes or a no, the agent's answers or declining them, or the trust answer,
 * which has no request. A card with no request that is not the trust question answers nothing.
 */
internal suspend fun CardState.answer(actions: ChatActions, yes: Boolean) {
    val request = request
    when (answers.how) {
        Answer.Trust -> actions.trust(yes)
        Answer.Decide -> if (request != null) actions.decide(request, yes)
        Answer.Questions -> if (request != null) {
            if (yes) actions.sendAnswers(request) else actions.decline(request)
        }
    }
}

/** Whether this card draws its two controls: it offers answers, has words for the yes, and has a request to answer for unless it is the trust question. */
internal val CardState.answerable: Boolean
    get() = answers.offered && answers.approve != null && (answers.how == Answer.Trust || request != null)

/** Tells the presenter the person took or dropped `choice` of question `prompt`, which sends nothing. */
internal fun CardState.choose(actions: ChatActions, prompt: Int, choice: ChoiceState) {
    val request = request ?: return
    actions.choose(request, prompt.toULong(), choice.index)
}

/** Tells the presenter the person's typed answer to question `prompt` is now `text`, which sends nothing. */
internal fun CardState.typeAnswer(actions: ChatActions, prompt: Int, text: String) {
    val request = request ?: return
    actions.typeAnswer(request, prompt.toULong(), text)
}
