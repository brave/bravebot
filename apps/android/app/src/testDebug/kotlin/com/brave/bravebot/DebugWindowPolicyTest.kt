// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot

import com.brave.bravebot.core.WindowPolicy
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class DebugWindowPolicyTest {
    /**
     * The policy of a debug build leaves the window open to screenshots, so a developer or an agent can
     * see the app running. That the activity follows it is checked on a device.
     */
    @Test
    fun the_debug_build_can_be_screenshotted() {
        assertTrue("the debug build is not marked debuggable", BuildConfig.DEBUG)
        assertFalse(WindowPolicy.secure(BuildConfig.DEBUG))
    }
}
