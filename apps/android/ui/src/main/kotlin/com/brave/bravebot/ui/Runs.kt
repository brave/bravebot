// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.ui

import uniffi.bravebot_session_bindings.Piece
import uniffi.bravebot_session_bindings.Segment
import uniffi.bravebot_session_bindings.Text

/** A run of text to draw: words, or a mark that stands for a character that must not be drawn as itself. */
sealed interface Run {
    data class Plain(val text: String) : Run

    data class Marked(val text: String) : Run
}

private const val FIRST_STRONG_ISOLATE = "\u2068"
private const val POP_DIRECTIONAL_ISOLATE = "\u2069"

/**
 * The runs a text is drawn from. The words of the catalog are plain. Each piece of content from the
 * agent or from outside is set between a direction isolate and its end, so a right-to-left path
 * cannot reorder the words around it, and a segment the presenter marked stays a mark: content that
 * spells one does not become one.
 */
fun Text.runs(): List<Run> {
    val out = mutableListOf<Run>()
    for (piece in pieces) {
        when (piece) {
            is Piece.Words -> out.plain(piece.text)
            is Piece.Content -> {
                out.plain(FIRST_STRONG_ISOLATE)
                out.segments(piece.segments)
                out.plain(POP_DIRECTIONAL_ISOLATE)
            }
        }
    }
    return out
}

/** Content from outside, without words around it, as runs between one direction isolate. */
fun List<Segment>.runs(): List<Run> {
    val out = mutableListOf<Run>()
    out.plain(FIRST_STRONG_ISOLATE)
    out.segments(this)
    out.plain(POP_DIRECTIONAL_ISOLATE)
    return out
}

/** The text of runs as one plain string, a mark's text in its place: a name for a screen reader, or text for a field. */
fun List<Run>.plain(): String = joinToString("") {
    when (it) {
        is Run.Plain -> it.text
        is Run.Marked -> it.text
    }
}

private fun MutableList<Run>.plain(text: String) {
    if (text.isEmpty()) return
    val last = lastOrNull()
    if (last is Run.Plain) this[lastIndex] = Run.Plain(last.text + text) else this += Run.Plain(text)
}

private fun MutableList<Run>.segments(segments: List<Segment>) {
    for (segment in segments) {
        if (segment.escaped) this += Run.Marked(segment.text) else plain(segment.text)
    }
}
