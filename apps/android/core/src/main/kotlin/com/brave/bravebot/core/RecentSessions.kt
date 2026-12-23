// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.core

/**
 * The sessions the person has opened on this phone, newest first, to return to. At most [limit] are
 * kept: the oldest past the bound is let go of on the phone and stays open on the host, where the
 * sessions list still shows it (decision 23). A session is closed on the host only when the person
 * asks, so dropping from this list never closes one.
 */
class RecentSessions<T : Any>(private val limit: Int, private val dropped: (String, T) -> Unit) {
    private val held = LinkedHashMap<String, T>()

    init {
        require(limit > 0) { "a list that keeps nothing cannot be returned to" }
    }

    /** The session with [id] was opened or returned to: it is the newest now. */
    @Synchronized
    fun opened(id: String, session: T) {
        val before = held.remove(id)
        if (before != null && before !== session) dropped(id, before)
        held[id] = session
        while (held.size > limit) {
            val oldest = held.entries.first()
            held.remove(oldest.key)
            dropped(oldest.key, oldest.value)
        }
    }

    @Synchronized
    fun find(id: String): T? = held[id]

    /** The session was closed on the host by the person: it is not kept, and not told as dropped. */
    @Synchronized
    fun closed(id: String): T? = held.remove(id)

    /** The ids, newest first. */
    @Synchronized
    fun ids(): List<String> = held.keys.toList().asReversed()

    /** Every session, newest first, emptied: the connection they were opened on has ended. */
    @Synchronized
    fun clear(): List<Pair<String, T>> {
        val all = held.entries.map { it.key to it.value }.asReversed()
        held.clear()
        return all
    }
}
