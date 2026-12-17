// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.ui

import uniffi.bravebot_session_bindings.Label
import uniffi.bravebot_session_bindings.PromptShown
import uniffi.bravebot_session_bindings.ScreenCall
import uniffi.bravebot_session_bindings.ScreenRow
import uniffi.bravebot_session_bindings.ScreenRowBody

/** How a line of a row is set. */
enum class Style { Body, Strong, Meta, Code }

/** What kind of row it is, which decides how its card looks. */
enum class Tone { Prompt, Reply, Narration, Quarantine, Approval, Error, Activity, Notice }

/** What a line of a changed file says was done to it. */
enum class Change { None, Added, Removed }

/**
 * One line of a row, as the runs to draw and how to set them. A line of a change says what was
 * done to it, and its `description` is that said in words for a screen reader, since the colour is
 * not read out.
 */
data class Line(
    val style: Style,
    val runs: List<Run>,
    val change: Change = Change.None,
    val description: String? = null,
)

/** A row of the transcript, ready to draw: its stable id, its kind, and its lines. */
data class UiRow(val id: Long, val tone: Tone, val lines: List<Line>)

private fun body(runs: List<Run>) = Line(Style.Body, runs)

private fun strong(runs: List<Run>) = Line(Style.Strong, runs)

private fun meta(runs: List<Run>) = Line(Style.Meta, runs)

private fun code(runs: List<Run>) = Line(Style.Code, runs)

private fun call(call: ScreenCall, said: Said): List<Line> {
    val lines = mutableListOf(body(call.verb.runs() + Run.Plain(" ") + call.target.runs()))
    call.note?.let { lines += meta(it.runs()) }
    call.why?.let { lines += meta(it.runs()) }
    if (call.untrusted) lines += meta(said.label(Label.FROM_OUTSIDE).runs())
    lines += meta(said.callState(call.state).runs())
    return lines
}

/**
 * What to draw for `row`. Each line is a piece of text the bindings said or content the presenter
 * marked, so nothing here is a word, and what a row says follows from its kind and state alone.
 */
fun rowOf(row: ScreenRow, said: Said): UiRow {
    val id = row.id.toLong()
    return when (val body = row.body) {
        is ScreenRowBody.Prompt -> UiRow(id, Tone.Prompt, prompt(body.prompt, said))
        is ScreenRowBody.Narration -> UiRow(id, Tone.Narration, listOf(body(body.text.runs())))
        is ScreenRowBody.Reply -> UiRow(id, Tone.Reply, listOf(body(body.text.runs())))
        is ScreenRowBody.Quarantined -> UiRow(
            id,
            Tone.Quarantine,
            buildList {
                add(meta(said.label(Label.QUARANTINE_HEADING).runs()))
                add(meta(said.label(Label.QUARANTINE_LABEL).runs()))
                add(strong(body.label.runs()))
                add(meta(said.label(Label.QUARANTINE_ORIGIN).runs()))
                add(body(body.origin.runs()))
                for (line in body.preview) add(code(line.runs()))
                add(meta(said.preview(body.preview.size.toULong(), body.lines).runs()))
                add(meta(said.reach(body.reach).runs()))
            },
        )
        is ScreenRowBody.Approval -> UiRow(
            id,
            Tone.Approval,
            buildList {
                add(strong(said.askedKind(body.kind).runs()))
                body.detail?.let { add(body(it.runs())) }
                add(meta(said.approvalState(body.state).runs()))
            },
        )
        is ScreenRowBody.Failed -> UiRow(
            id,
            Tone.Error,
            buildList {
                add(strong(said.failure(body.cancelled).runs()))
                body.sentence?.let { add(body(it.runs())) }
                body.account?.let { add(meta(it.runs())) }
                body.accountCommand?.let { add(code(it.runs())) }
            },
        )
        is ScreenRowBody.Activity -> UiRow(id, Tone.Activity, call(body.call, said))
        is ScreenRowBody.Withheld -> UiRow(id, Tone.Notice, listOf(meta(said.label(Label.WITHHELD).runs())))
        is ScreenRowBody.Unreadable -> UiRow(id, Tone.Notice, listOf(meta(said.unreadable(body.kind).runs())))
    }
}

private fun prompt(prompt: PromptShown, said: Said): List<Line> = when (prompt) {
    is PromptShown.Said -> buildList {
        add(body(prompt.text.runs()))
        prompt.address?.let { add(meta(it.runs())) }
    }
    is PromptShown.Attached -> listOf(meta(said.attached(prompt.path).runs()))
    is PromptShown.Watch -> listOf(
        meta(said.watch(prompt.number, prompt.path).runs()),
        meta(said.label(Label.PROMPT_AUTOMATIC).runs()),
    )
    is PromptShown.Consolidation -> listOf(
        meta(said.label(Label.PROMPT_CONSOLIDATION).runs()),
        meta(said.label(Label.PROMPT_AUTOMATIC).runs()),
    )
    is PromptShown.Vetted -> listOf(meta(said.vetted(prompt.reference).runs()))
    is PromptShown.Message -> buildList {
        add(strong(prompt.heading.runs()))
        add(meta(prompt.label.runs()))
        prompt.text?.let { add(body(it.runs())) }
        prompt.kept?.let { add(meta(it.runs())) }
    }
}
