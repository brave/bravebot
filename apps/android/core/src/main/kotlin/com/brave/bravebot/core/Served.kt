// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.core

import kotlinx.coroutines.delay

/**
 * Makes [attempt] until it gives something, waiting [pollMillis] between attempts, and gives up with
 * none after [withinMillis]. For a connection the host serves a moment after the link says it is
 * connected. A call on a link that was let go of meanwhile, as when the person pairs again, throws
 * [IllegalStateException]; that is no answer, and the next attempt reads the link that replaced it.
 */
suspend fun <T : Any> untilServed(withinMillis: Long, pollMillis: Long, attempt: () -> T?): T? {
    var waited = 0L
    while (true) {
        val found = try {
            attempt()
        } catch (_: IllegalStateException) {
            null
        }
        if (found != null || waited >= withinMillis) return found
        delay(pollMillis)
        waited += pollMillis
    }
}
