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
        val runs = Text(listOf(content("a" to false, "\u202e" to true, "b" to false))).runs()
        assertEquals(listOf(Run.Plain("${FSI}a"), Run.Marked("\u202e"), Run.Plain("b$PDI")), runs)
    }

    @Test
    fun contentThatSpellsAMarkIsNotMadeOne() {
        val runs = Text(listOf(content("\\u{202e}" to false))).runs()
        assertEquals(listOf(Run.Plain("$FSI\\u{202e}$PDI")), runs)
    }

    @Test
    fun eachPieceOfContentHasItsOwnIsolate() {
        val runs = Text(listOf(content("a" to false), words(" and "), content("b" to false))).runs()
        assertEquals(listOf(Run.Plain("${FSI}a$PDI and ${FSI}b$PDI")), runs)
    }

    @Test
    fun contentAloneIsSetBetweenOneIsolate() {
        val runs = listOf(Segment("a", false), Segment("\u202e", true)).runs()
        assertEquals(listOf(Run.Plain("${FSI}a"), Run.Marked("\u202e"), Run.Plain(PDI)), runs)
    }

    @Test
    fun theWordsOfRunsAreOneStringWithTheMarksInPlace() {
        val runs = Text(listOf(words("x "), content("a" to false, "\u202e" to true))).runs()
        assertEquals("x ${FSI}a\u202e$PDI", runs.plain())
    }

    @Test
    fun noPiecesAreNoRuns() {
        assertEquals(emptyList<Run>(), Text(emptyList()).runs())
    }
}
