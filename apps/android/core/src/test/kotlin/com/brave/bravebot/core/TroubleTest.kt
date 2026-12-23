// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.core

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class TroubleTest {
    /** What the person can put right on the phone is told before what the host did, since no change on the computer helps. */
    @Test
    fun the_phones_own_state_is_told_before_the_way_the_attempt_failed() {
        assertEquals(ConnectionTrouble.NoSecureLock, troubleOf(false, false, OpenFailureKind.NotAccepted))
        assertEquals(ConnectionTrouble.LocalNetworkDenied, troubleOf(true, false, OpenFailureKind.Unreachable))
    }

    /** A refusal before the handshake and a missing route are told apart, since each has its own steps. */
    @Test
    fun a_refusal_and_a_missing_route_are_told_apart() {
        assertEquals(ConnectionTrouble.NotAccepted, troubleOf(true, true, OpenFailureKind.NotAccepted))
        assertEquals(ConnectionTrouble.NoRoute, troubleOf(true, true, OpenFailureKind.Unreachable))
    }

    /** A host with another key, a failed handshake and no failure at all are no trouble of these kinds. */
    @Test
    fun a_failure_that_has_no_walkthrough_tells_nothing() {
        assertNull(troubleOf(true, true, OpenFailureKind.KeyDiffers))
        assertNull(troubleOf(true, true, OpenFailureKind.Handshake))
        assertNull(troubleOf(true, true, null))
    }
}
