// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot

import androidx.compose.runtime.Composable

/** A release build offers nothing here: it carries no recorded session. */
@Composable
@Suppress("UNUSED_PARAMETER")
fun DebugActions(openRecordedSession: () -> Unit) = Unit
