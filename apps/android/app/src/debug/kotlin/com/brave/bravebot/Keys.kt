// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot

import com.brave.bravebot.core.KeyPolicy
import com.brave.bravebot.session.SoftwareKeys

/** A debug build accepts a key the platform reports as held in software, which an emulator does. */
fun keyPolicy(): KeyPolicy = SoftwareKeys.policy()
