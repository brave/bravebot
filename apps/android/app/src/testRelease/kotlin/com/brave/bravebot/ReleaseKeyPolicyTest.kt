// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot

import com.brave.bravebot.core.KeyHolding
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ReleaseKeyPolicyTest {
    /** The release build refuses a key the platform reports as held in software, and takes the two hardware holdings. */
    @Test
    fun the_release_build_refuses_a_key_held_in_software() {
        assertFalse(keyPolicy().admits(KeyHolding.Software))
        assertTrue(keyPolicy().admits(KeyHolding.StrongBox))
        assertTrue(keyPolicy().admits(KeyHolding.TrustedEnvironment))
    }
}
