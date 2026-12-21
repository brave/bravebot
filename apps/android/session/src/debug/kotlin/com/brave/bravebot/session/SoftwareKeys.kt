// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.session

import com.brave.bravebot.core.KeyPolicy

/**
 * The key policy of a debug build on an emulator, which has no hardware to hold a key and reports
 * one as held in software. It exists only in the debug build: the release build compiles none of
 * this, and contrib/check-android-apk.py fails where the release APK holds [MARKER] and where the
 * debug APK does not.
 */
object SoftwareKeys {
    const val MARKER = "bravebot-debug-software-keys"

    fun policy(): KeyPolicy = KeyPolicy.allowingSoftware()
}
