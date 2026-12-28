// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.core

import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Test

class ServedTest {
    /** The attempt is made again until it gives something, so a connection the host serves a moment later is found. */
    @Test
    fun it_waits_until_the_attempt_gives_something() = runBlocking {
        var tries = 0
        val found = untilServed(withinMillis = 1_000, pollMillis = 1) { if (++tries < 4) null else "served" }
        assertEquals("served", found)
        assertEquals(4, tries)
    }

    /** A link let go of while the connection is waited for, as when the person pairs again, throws on its next call; the next attempt reads the link that replaced it. */
    @Test
    fun a_link_let_go_of_meanwhile_is_not_a_failure_and_the_next_attempt_is_made() = runBlocking {
        var tries = 0
        val found = untilServed(withinMillis = 1_000, pollMillis = 1) {
            if (++tries == 1) throw IllegalStateException("object has already been destroyed") else "served"
        }
        assertEquals("served", found)
    }

    /** It gives up after the bound, with nothing. */
    @Test
    fun it_gives_up_after_the_bound() = runBlocking {
        assertNull(untilServed<String>(withinMillis = 20, pollMillis = 5) { null })
    }

    /** Anything else is a fault to see, not to wait out. */
    @Test
    fun another_failure_is_passed_on() {
        assertThrows(UnsupportedOperationException::class.java) {
            runBlocking { untilServed<String>(withinMillis = 20, pollMillis = 5) { throw UnsupportedOperationException() } }
        }
    }
}
