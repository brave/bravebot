// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class RunsTextTest {
    /**
     * Only a mark takes the mark's style, so content cannot be drawn to look like one of the app's
     * own warnings, and nothing is read as a link or as markup.
     */
    @Test
    fun onlyAMarkTakesTheMarkStyleAndNothingIsALink() {
        val text = annotated(
            listOf(Run.Plain("a <b>bold</b> https://example.test "), Run.Marked("‹U+202E›"), Run.Plain(" b")),
            LightRoles,
        )
        assertEquals("a <b>bold</b> https://example.test ‹U+202E› b", text.text)
        assertEquals(1, text.spanStyles.size)
        val span = text.spanStyles.single()
        assertEquals(markStyle(LightRoles), span.item)
        assertEquals("‹U+202E›", text.text.substring(span.start, span.end))
        assertTrue(text.getLinkAnnotations(0, text.length).isEmpty())
    }

    /** A mark has to look the same in the dark theme as in the light one: a style, never plain text. */
    @Test
    fun aMarkIsStyledInTheDarkThemeToo() {
        val text = annotated(listOf(Run.Marked("‹U+0085›")), DarkRoles)
        assertEquals(markStyle(DarkRoles), text.spanStyles.single().item)
    }
}
