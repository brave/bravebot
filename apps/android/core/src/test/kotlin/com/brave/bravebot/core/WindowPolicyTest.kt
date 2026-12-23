// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.core

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class WindowPolicyTest {
    /** A build that is not debuggable keeps its window out of screenshots. */
    @Test
    fun a_build_that_is_not_debuggable_is_secure() {
        assertTrue(WindowPolicy.secure(debuggable = false))
    }

    /** A debuggable build can be screenshotted, so a developer or an agent can see the app running. */
    @Test
    fun a_debuggable_build_is_not_secure() {
        assertFalse(WindowPolicy.secure(debuggable = true))
    }

    /** A phone, whose smaller side is under 600 dp in either turn, stays in portrait. */
    @Test
    fun a_display_narrower_than_a_tablet_is_locked_to_portrait() {
        assertTrue(WindowPolicy.portraitOnly(1080, 2400, density = 2.625f))
        assertTrue(WindowPolicy.portraitOnly(2400, 1080, density = 2.625f))
        assertTrue(WindowPolicy.portraitOnly(1198, 2000, density = 2f))
    }

    /** A tablet, an unfolded foldable or a desktop window rotates freely. */
    @Test
    fun a_display_of_a_tablet_or_wider_rotates() {
        assertFalse(WindowPolicy.portraitOnly(1200, 2000, density = 2f))
        assertFalse(WindowPolicy.portraitOnly(1600, 2560, density = 2f))
        // 1278 px at 2.13 is just under 600 dp, which Android reports as a smallest width of 600.
        assertFalse(WindowPolicy.portraitOnly(1278, 2000, density = 2.13f))
        assertFalse(WindowPolicy.portraitOnly(2560, 1600, density = 2f))
    }
}
