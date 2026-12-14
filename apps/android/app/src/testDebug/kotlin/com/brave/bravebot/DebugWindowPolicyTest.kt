// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class DebugWindowPolicyTest {
    /** A debug build can be screenshotted, so a developer or an agent can see the app running. */
    @Test
    fun the_debug_build_can_be_screenshotted() {
        assertTrue("the debug build is not marked debuggable", BuildConfig.DEBUG)
        assertFalse(WindowPolicy.secure(BuildConfig.DEBUG))
    }
}
