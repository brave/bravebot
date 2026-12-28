// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot

import com.brave.bravebot.core.KeyHolding
import org.junit.Assert.assertTrue
import org.junit.Test

class DebugKeyPolicyTest {
    /** The debug build takes a key held in software, so an emulator, which has no hardware, can pair. */
    @Test
    fun the_debug_build_takes_a_key_held_in_software() {
        for (holding in KeyHolding.entries) assertTrue(keyPolicy().admits(holding))
    }
}
