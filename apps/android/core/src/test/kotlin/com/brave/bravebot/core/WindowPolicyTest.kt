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
}
