// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.core

/** How the screens are laid out: as drawers over the conversation, or as three panes side by side. */
enum class Panes {
    /** The sessions list and Calls made are drawers that slide over the conversation. */
    Drawers,

    /** The sessions list, the conversation and Calls made sit side by side. */
    Three,
}

/**
 * The layout for a window [widthDp] wide, from the platform's window size classes: a window of
 * 840 dp or more is Expanded, which has the room for three panes, and a narrower one keeps the
 * drawers. The width is the window's, not the screen's, so a split-screen window or a folded phone
 * gets the layout that fits it.
 */
fun panesFor(widthDp: Int): Panes = if (widthDp >= EXPANDED_DP) Panes.Three else Panes.Drawers

/** The width at which the platform's window size class turns Expanded. */
const val EXPANDED_DP = 840
