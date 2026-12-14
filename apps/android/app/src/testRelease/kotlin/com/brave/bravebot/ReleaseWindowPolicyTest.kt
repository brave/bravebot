// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ReleaseWindowPolicyTest {
    /** A release build keeps the window out of screenshots, as the build type says it is not debug. */
    @Test
    fun the_release_build_keeps_its_window_out_of_screenshots() {
        assertFalse("the release build is marked debuggable", BuildConfig.DEBUG)
        assertTrue(WindowPolicy.secure(BuildConfig.DEBUG))
    }
}
