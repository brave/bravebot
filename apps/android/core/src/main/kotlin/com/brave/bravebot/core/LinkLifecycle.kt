// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.core

/** What the app does to the phone's connection to the host. The platform's link implements it. */
interface LinkControl {
    /** Connect to the paired host, and keep trying while the app stays in the foreground. */
    fun foreground()

    /** Close the connection and stop trying. */
    fun background()

    /** Try again now, as after a pairing or when the person asks. */
    fun retry()

    /** Let go of the link for good. */
    fun close()
}

/**
 * The life of the connection follows the app's: it is open only while the app is in the foreground,
 * since the phone answers questions only there (decision 8), and it is closed when the app leaves
 * it and made again when the app returns. A call that comes after the lifecycle was closed is
 * dropped and not thrown at the thread that made it, since a timer or a screen can still be running
 * as the app shuts down.
 */
class LinkLifecycle(private val link: LinkControl) {
    private var closed = false
    private var inForeground = false

    /** The app came to the foreground. */
    @Synchronized
    fun start() {
        if (closed) return
        inForeground = true
        link.foreground()
    }

    /** The app left the foreground. The connection is closed before the call returns. */
    @Synchronized
    fun stop() {
        if (closed) return
        inForeground = false
        link.background()
    }

    /** Try the connection again. It is tried only while the app is in the foreground. */
    @Synchronized
    fun retry() {
        if (closed || !inForeground) return
        link.retry()
    }

    /**
     * Runs [swap] with whether the app is in the foreground, holding the lifecycle's lock, and says
     * whether it ran: it does not once the lifecycle is closed. For a link made again while the app
     * is shown. The old link is let go of and the new one stored inside [swap], so a call from the
     * app's life, which waits for the lock, reaches the new link and never the old one after it was
     * destroyed, and the app cannot leave the foreground between the check and the connecting.
     */
    @Synchronized
    fun replacing(swap: (foreground: Boolean) -> Unit): Boolean {
        if (closed) return false
        swap(inForeground)
        return true
    }

    /** Whether the app is in the foreground and the connection may be open. */
    @Synchronized
    fun foreground(): Boolean = inForeground && !closed

    /** The app is shutting down: the connection is closed and the link let go of. */
    @Synchronized
    fun close() {
        if (closed) return
        closed = true
        inForeground = false
        link.background()
        link.close()
    }
}
