// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot

import uniffi.bravebot_session_bindings.replayRecording

/**
 * The recorded session the debug build plays with no host. It exists only in the debug build,
 * whose library carries the recording: the release build compiles none of this, and its generated
 * Kotlin has no function for it.
 */
object ReplayRecording {
    fun json(): String = replayRecording()
}
