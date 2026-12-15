// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot

import com.brave.bravebot.core.WindowPolicy
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ReleaseWindowPolicyTest {
    /**
     * The policy of a release build keeps the window out of screenshots. That the activity applies it
     * is not tested here: `make check-android-device` checks it on a device.
     */
    @Test
    fun the_release_build_keeps_its_window_out_of_screenshots() {
        assertFalse("the release build is marked debuggable", BuildConfig.DEBUG)
        assertTrue(WindowPolicy.secure(BuildConfig.DEBUG))
    }
}
