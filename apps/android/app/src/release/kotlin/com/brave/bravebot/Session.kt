// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot

import com.brave.bravebot.core.Running
import uniffi.bravebot_session_bindings.ChatListener

/** The release build has no session to show: it carries no recorded session and no host to reach yet. */
fun startSession(listener: ChatListener): Running? = null
