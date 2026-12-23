// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.core

/**
 * Two choices about the app's window: whether it is kept out of screenshots, screen recordings and
 * the recent-apps picture, and whether it is locked to portrait.
 *
 * A release build keeps its window out of them, since a transcript shown on the screen is content a
 * person has not agreed to share. A debug build does not, so a developer or an agent can see the
 * app running with a screenshot or a recording. A debug build carries the replay transport and a
 * shared test key, and is not distributed.
 */
object WindowPolicy {
    fun secure(debuggable: Boolean): Boolean = !debuggable

    /** The smallest width at which a display is a tablet's, and the width class's medium bound. */
    private const val TABLET_SMALLEST_WIDTH_DP = 600

    /**
     * Whether the app is locked to portrait. A phone is: turned, its transcript has no height once
     * the keyboard opens. A tablet, an unfolded foldable and a desktop window rotate.
     *
     * The size is the display area the window can fill, in pixels, and not the window's own bounds,
     * since a window that Android letterboxes into a narrow box, or a split-screen half, would
     * otherwise read as a phone and keep a tablet in portrait. It is the smaller side, which a turn
     * does not change, rounded to a whole dp as Android reports it. [density] is pixels per dp, so
     * the user's display size setting counts: a small tablet set to a larger display size is locked
     * like a phone.
     */
    fun portraitOnly(displayWidthPx: Int, displayHeightPx: Int, density: Float): Boolean =
        Math.round(minOf(displayWidthPx, displayHeightPx) / density) < TABLET_SMALLEST_WIDTH_DP
}
