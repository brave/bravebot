// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.session

import uniffi.bravebot_session_bindings.Backoff
import uniffi.bravebot_session_bindings.ClientSettings
import uniffi.bravebot_session_bindings.LinkListener
import uniffi.bravebot_session_bindings.ReadQueue
import uniffi.bravebot_session_bindings.ReplayHost

/**
 * A link over the recorded session, which the debug build shows with no host. It exists only in the
 * debug build, whose library carries the recording: the release build compiles none of this, and
 * its generated Kotlin has no [ReplayHost].
 */
fun replayHost(
    queue: ReadQueue,
    listener: LinkListener,
    settings: ClientSettings,
    backoff: Backoff,
): ReplayHost = ReplayHost(queue, listener, settings, backoff)
