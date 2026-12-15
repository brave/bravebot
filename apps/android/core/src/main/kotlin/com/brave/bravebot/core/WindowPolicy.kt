// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.core

/**
 * Whether the app's window is kept out of screenshots, screen recordings and the recent-apps
 * picture.
 *
 * A release build keeps it out, since a transcript shown on the screen is content a person has not
 * agreed to share. A debug build does not, so a developer or an agent can see the app running with
 * a screenshot or a recording. A debug build carries the replay transport and a shared test key,
 * and is not distributed.
 */
object WindowPolicy {
    fun secure(debuggable: Boolean): Boolean = !debuggable
}
