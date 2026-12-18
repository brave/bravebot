// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.ui

import uniffi.bravebot_session_bindings.AskedKind
import uniffi.bravebot_session_bindings.CardBody
import uniffi.bravebot_session_bindings.ChangeLine
import uniffi.bravebot_session_bindings.Label
import uniffi.bravebot_session_bindings.NotHereReason
import uniffi.bravebot_session_bindings.ScreenCard
import uniffi.bravebot_session_bindings.WayOut
import uniffi.bravebot_session_bindings.WriteCard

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
)

/** The question pinned above the composer: what is asked, with the lines that say about what. */
data class CardState(
    val request: ULong?,
    val title: List<Run>,
    val lines: List<Line>,
    val untrusted: Boolean,
    val answers: CardAnswers,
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

/**
 * What to draw for `card`. Only a write is drawn whole here: another kind of question is named and
 * offers no answer, so a person is never given a control for a card this screen cannot show.
 */
fun cardOf(card: ScreenCard, said: Said): CardState {
    val write = (card.body as? CardBody.Write)?.card
    val title = when (val kind = card.body) {
        is CardBody.Write -> said.askedKind(AskedKind.WRITE)
        is CardBody.Run -> said.askedKind(AskedKind.RUN)
        is CardBody.Fetch -> said.askedKind(AskedKind.FETCH)
        is CardBody.Ask -> said.askedKind(AskedKind.ASK)
        is CardBody.NotHere -> said.askedKind(kind.kind)
        is CardBody.Trust -> said.label(Label.TRUST_TITLE)
    }.runs()
    val offered = write != null && card.answers.offered
    val why = when (val body = card.body) {
        is CardBody.NotHere -> body.why to body.wayOut
        is CardBody.Write -> null
        // No turn has started while trust is asked, so there is none to cancel.
        is CardBody.Trust -> NotHereReason.NOT_THIS_DEVICE to WayOut.NEW_SESSION
        else -> NotHereReason.NOT_THIS_DEVICE to WayOut.CANCEL_THE_TURN
    }
    return CardState(
        request = card.request,
        title = title,
        lines = write?.let { writeLines(it, said) }
            ?: why?.let { (reason, way) -> listOf(meta(said.notHere(reason).runs()), body(said.wayOut(way).runs())) }.orEmpty(),
        untrusted = write?.untrusted == true,
        answers = CardAnswers(
            offered = offered,
            enabled = card.answers.enabled,
            afterReading = card.answers.afterReading,
            yesEnabled = card.answers.yesEnabled,
            approve = if (offered) said.label(Label.APPROVE_WRITE).runs() else null,
            reject = said.label(Label.REJECT).runs(),
            scrollHint = if (offered && card.answers.enabled && card.answers.afterReading && !card.answers.yesEnabled) {
                said.label(Label.SCROLL).runs()
            } else {
                null
            },
        ),
    )
}
