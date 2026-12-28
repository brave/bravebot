// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot

import androidx.compose.runtime.Composable
import com.brave.bravebot.ui.SecondaryButton

/** What only a debug build offers: the recorded session, which needs no host. The words are not translated. */
@Composable
fun DebugActions(openRecordedSession: () -> Unit) {
    SecondaryButton("Debug build: open the recorded session", openRecordedSession)
}
