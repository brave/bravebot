// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.core

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

class PanesTest {
    /** A phone in portrait and a folded one keep the drawers, since three panes would leave each too narrow to read. */
    @Test
    fun a_window_narrower_than_expanded_keeps_the_drawers() {
        assertEquals(Panes.Drawers, panesFor(360))
        assertEquals(Panes.Drawers, panesFor(600))
        assertEquals(Panes.Drawers, panesFor(EXPANDED_DP - 1))
    }

    /** A tablet, or a phone unfolded to a wide window, has the room for the list, the conversation and Calls made together. */
    @Test
    fun an_expanded_window_shows_three_panes() {
        assertEquals(Panes.Three, panesFor(EXPANDED_DP))
        assertEquals(Panes.Three, panesFor(1280))
    }
}

class LinkLifecycleTest {
    private class Recorder : LinkControl {
        val calls = mutableListOf<String>()

        override fun foreground() {
            calls += "foreground"
        }

        override fun background() {
            calls += "background"
        }

        override fun retry() {
            calls += "retry"
        }

        override fun close() {
            calls += "close"
        }
    }

    /** The connection is open in the foreground only: leaving closes it, and coming back connects again. */
    @Test
    fun the_connection_closes_when_the_app_leaves_the_foreground_and_connects_again_on_return() {
        val link = Recorder()
        val lifecycle = LinkLifecycle(link)
        lifecycle.start()
        assertTrue(lifecycle.foreground())
        lifecycle.stop()
        assertFalse(lifecycle.foreground())
        lifecycle.start()
        assertEquals(listOf("foreground", "background", "foreground"), link.calls)
    }

    /** A try again from the screen of an app that is in the background would open a connection no question could be answered on, so it opens none. */
    @Test
    fun a_retry_in_the_background_connects_nothing() {
        val link = Recorder()
        val lifecycle = LinkLifecycle(link)
        lifecycle.start()
        lifecycle.stop()
        lifecycle.retry()
        assertEquals(listOf("foreground", "background"), link.calls)
        lifecycle.start()
        lifecycle.retry()
        assertEquals("retry", link.calls.last())
    }

    /**
     * A link made again while the app is shown is swapped in under the lifecycle's lock, which tells
     * the swap whether the app is in the foreground at that moment, so a pairing that finishes as
     * the person presses Home leaves nothing connected. It is not run after the lifecycle was closed.
     */
    @Test
    fun a_new_link_is_swapped_in_knowing_whether_the_app_is_in_the_foreground() {
        val lifecycle = LinkLifecycle(Recorder())
        val told = mutableListOf<Boolean>()
        assertTrue(lifecycle.replacing { told += it })
        lifecycle.start()
        assertTrue(lifecycle.replacing { told += it })
        lifecycle.stop()
        assertTrue(lifecycle.replacing { told += it })
        lifecycle.close()
        assertFalse(lifecycle.replacing { told += it })
        assertEquals(listOf(false, true, false), told)
    }

    /**
     * While the old link is let go of and the new one stored, a call from the app's life waits, so it
     * reaches the new link and never the old one that was destroyed.
     */
    @Test
    fun a_call_from_the_apps_life_waits_while_the_link_is_swapped() {
        val link = Recorder()
        val lifecycle = LinkLifecycle(link)
        lifecycle.start()
        val inside = java.util.concurrent.CountDownLatch(1)
        val stopped = java.util.concurrent.CountDownLatch(1)
        val other = Thread {
            inside.await()
            lifecycle.stop()
            stopped.countDown()
        }
        other.start()
        lifecycle.replacing {
            inside.countDown()
            assertFalse(stopped.await(200, java.util.concurrent.TimeUnit.MILLISECONDS))
            link.calls += "swapped"
        }
        other.join()
        assertEquals(listOf("foreground", "swapped", "background"), link.calls)
    }

    /** Shutting down closes the connection first and then lets go of the link, and nothing a late call does reaches it. */
    @Test
    fun a_call_after_the_app_shut_down_is_dropped() {
        val link = Recorder()
        val lifecycle = LinkLifecycle(link)
        lifecycle.start()
        lifecycle.close()
        lifecycle.start()
        lifecycle.stop()
        lifecycle.retry()
        lifecycle.close()
        assertEquals(listOf("foreground", "background", "close"), link.calls)
        assertFalse(lifecycle.foreground())
    }
}

class RecentSessionsTest {
    /** The newest session is first, and returning to one makes it the newest. */
    @Test
    fun the_newest_session_is_first_and_returning_to_one_moves_it_up() {
        val recent = RecentSessions<String>(3) { _, _ -> }
        recent.opened("a", "A")
        recent.opened("b", "B")
        recent.opened("a", "A")
        assertEquals(listOf("a", "b"), recent.ids())
    }

    /** Past the bound the oldest is let go of on the phone and nothing more: it is told as dropped, never as closed. */
    @Test
    fun the_oldest_past_the_bound_is_dropped_and_not_closed() {
        val dropped = mutableListOf<String>()
        val recent = RecentSessions<String>(2) { id, _ -> dropped += id }
        recent.opened("a", "A")
        recent.opened("b", "B")
        recent.opened("c", "C")
        assertEquals(listOf("a"), dropped)
        assertEquals(listOf("c", "b"), recent.ids())
        assertNull(recent.find("a"))
    }

    /** A session the person closed is not kept, and is not told as dropped, since the caller closed it. */
    @Test
    fun a_closed_session_leaves_the_list_without_being_dropped() {
        val dropped = mutableListOf<String>()
        val recent = RecentSessions<String>(2) { id, _ -> dropped += id }
        recent.opened("a", "A")
        assertEquals("A", recent.closed("a"))
        assertTrue(dropped.isEmpty())
        assertTrue(recent.ids().isEmpty())
    }

    /** A new object for a session already held replaces it, and the one it replaces is let go of. */
    @Test
    fun a_session_opened_again_with_a_new_object_drops_the_old_one() {
        val dropped = mutableListOf<String>()
        val recent = RecentSessions<String>(2) { _, session -> dropped += session }
        val first = "first"
        recent.opened("a", first)
        recent.opened("a", first)
        assertTrue(dropped.isEmpty())
        recent.opened("a", "second")
        assertEquals(listOf("first"), dropped)
        assertSame("second", recent.find("a"))
    }

    /** A connection that ended takes every session opened on it, newest first, and leaves none. */
    @Test
    fun clearing_gives_every_session_newest_first() {
        val recent = RecentSessions<String>(3) { _, _ -> }
        recent.opened("a", "A")
        recent.opened("b", "B")
        assertEquals(listOf("b" to "B", "a" to "A"), recent.clear())
        assertTrue(recent.ids().isEmpty())
    }

    /** A bound of zero would keep nothing to return to, so it is refused. */
    @Test
    fun a_bound_of_zero_is_refused() {
        assertThrows(IllegalArgumentException::class.java) { RecentSessions<String>(0) { _, _ -> } }
    }
}
