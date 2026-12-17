// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.ui

import org.junit.Assert.assertEquals
import org.junit.Test
import uniffi.bravebot_session_bindings.Piece
import uniffi.bravebot_session_bindings.Segment
import uniffi.bravebot_session_bindings.Text

private const val FSI = "\u2068"
private const val PDI = "\u2069"

// A mark is the mark the presenter writes for a character that could reorder or hide text, never
// the character itself: U+202E is drawn as the visible text ‹U+202E›.
private fun words(text: String) = Piece.Words(text)

private fun content(vararg segments: Pair<String, Boolean>) =
    Piece.Content(segments.map { Segment(it.first, it.second) })

class RunsTest {
    @Test
    fun wordsAreDrawnAsWritten() {
        assertEquals(listOf(Run.Plain("No sessions yet.")), Text(listOf(words("No sessions yet."))).runs())
    }

    @Test
    fun contentFromOutsideIsSetBetweenAnIsolateAndItsEnd() {
        val runs = Text(listOf(words("Ready in "), content("shop" to false))).runs()
        assertEquals(listOf(Run.Plain("Ready in ${FSI}shop$PDI")), runs)
    }

    @Test
    fun aMarkStaysAMarkAndPlainContentAroundItStaysPlain() {
        val runs = Text(listOf(content("a" to false, "\u2039U+202E\u203A" to true, "b" to false))).runs()
        assertEquals(listOf(Run.Plain("${FSI}a"), Run.Marked("\u2039U+202E\u203A"), Run.Plain("b$PDI")), runs)
    }

    @Test
    fun contentThatSpellsAMarkIsNotMadeOne() {
        // Text that spells a mark itself is text: only the presenter's mark is a mark.
        val runs = Text(listOf(content("\u2039U+202E\u203A" to false))).runs()
        assertEquals(listOf(Run.Plain("$FSI\u2039U+202E\u203A$PDI")), runs)
    }

    @Test
    fun eachPieceOfContentHasItsOwnIsolate() {
        val runs = Text(listOf(content("a" to false), words(" and "), content("b" to false))).runs()
        assertEquals(listOf(Run.Plain("${FSI}a$PDI and ${FSI}b$PDI")), runs)
    }

    @Test
    fun contentAloneIsSetBetweenOneIsolate() {
        val runs = listOf(Segment("a", false), Segment("\u2039U+202E\u203A", true)).runs()
        assertEquals(listOf(Run.Plain("${FSI}a"), Run.Marked("\u2039U+202E\u203A"), Run.Plain(PDI)), runs)
    }

    @Test
    fun theWordsOfRunsAreOneStringWithTheMarksInPlace() {
        val runs = Text(listOf(words("x "), content("a" to false, "\u2039U+202E\u203A" to true))).runs()
        assertEquals("x ${FSI}a\u2039U+202E\u203A$PDI", runs.plain())
    }

    @Test
    fun noPiecesAreNoRuns() {
        assertEquals(emptyList<Run>(), Text(emptyList()).runs())
    }
}
