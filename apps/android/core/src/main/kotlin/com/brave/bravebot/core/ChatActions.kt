// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.core

/** What the person can ask of the session on screen. A screen calls these and decides nothing else. */
interface ChatActions {
    /**
     * Sends `text` as the person's next message, and says whether the host accepted it. The screen
     * takes the text off its field only then, so a message that was not sent is not lost.
     */
    suspend fun send(text: String): Boolean

    /** Asks the running turn to stop. */
    fun cancel()

    /** Says the person has read the card of `request` to its end, which opens its yes. */
    fun readToEnd(request: ULong)

    /**
     * Says the text in the message field changed. The presenter decides what that means: the line
     * about a send the host refused goes, since it was about the text that was there.
     */
    fun edited()

    /** Answers the question of `request`: yes to approve it, no to reject it. */
    suspend fun decide(request: ULong, approve: Boolean)

    /** Takes or drops choice `index` of question `prompt` of the agent's questions of `request`. */
    fun choose(request: ULong, prompt: ULong, index: ULong)

    /** Says the person's typed answer to question `prompt` of the agent's questions of `request` is now `text`. */
    fun typeAnswer(request: ULong, prompt: ULong, text: String)

    /** Sends the answers the card shows to the agent's questions of `request`. */
    suspend fun sendAnswers(request: ULong)

    /** Declines the agent's questions of `request`, which answers none of them. */
    suspend fun decline(request: ULong)

    /** Answers the question a session opens with, whether to trust its directory. */
    suspend fun trust(trusted: Boolean)
}

/** The session the application holds open, and the life of its connection. */
interface Running : ChatActions, AutoCloseable {
    /** Tells the session whether the app is in the foreground, which decides whether it keeps its link. */
    fun setForeground(foreground: Boolean)
}

/** The actions of a screen with no session: it has nothing to send to and nothing to stop. */
object NoActions : ChatActions {
    override suspend fun send(text: String) = false

    override fun cancel() = Unit

    override fun readToEnd(request: ULong) = Unit

    override fun edited() = Unit

    override suspend fun decide(request: ULong, approve: Boolean) = Unit

    override fun choose(request: ULong, prompt: ULong, index: ULong) = Unit

    override fun typeAnswer(request: ULong, prompt: ULong, text: String) = Unit

    override suspend fun sendAnswers(request: ULong) = Unit

    override suspend fun decline(request: ULong) = Unit

    override suspend fun trust(trusted: Boolean) = Unit
}

/**
 * A session of the host the phone holds a view of. Closing it with [close] stops the phone
 * watching it and nothing more: the host keeps it, and other clients keep it (decision 23).
 */
interface HeldSession : Running {
    /** The host's name for the session. */
    val id: String

    /** Closes the session on the host, which the person asked for. True where the host closed it. */
    suspend fun closeOnHost(): Boolean
}
