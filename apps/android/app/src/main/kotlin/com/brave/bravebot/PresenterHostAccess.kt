// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot

import com.brave.bravebot.core.HeldSession
import com.brave.bravebot.core.folderName
import com.brave.bravebot.core.untilServed
import com.brave.bravebot.ui.HostAccess
import com.brave.bravebot.ui.HostDrawer
import java.util.concurrent.atomic.AtomicBoolean
import kotlinx.coroutines.CoroutineScope
import kotlin.coroutines.cancellation.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.bravebot_session_bindings.ChatListener
import uniffi.bravebot_session_bindings.ChatPresenter
import uniffi.bravebot_session_bindings.Connection
import uniffi.bravebot_session_bindings.Link
import uniffi.bravebot_session_bindings.SessionHandle
import uniffi.bravebot_session_bindings.SessionsListener
import uniffi.bravebot_session_bindings.SessionsPresenter

private const val SERVED_WITHIN_MILLIS = 15_000L
private const val SERVED_POLL_MILLIS = 100L

/** The id the one folder the person named has in the client's settings. */
const val WORKSPACE_ID = "workspace"

/**
 * The host's sessions as the presenters give them, made on the connection the host has served. It
 * only joins the presenters to the interfaces the screens call, and converts nothing else: which
 * list is shown and which pick goes on screen is the presenter's.
 */
class PresenterHostAccess(private val link: () -> Link, private val workspace: () -> String?) : HostAccess {
    override suspend fun drawer(sessions: SessionsListener, foreground: Boolean): HostDrawer? {
        // The link says it is connected when the handshake is done, and the host serves the
        // connection a moment later, so what is asked of it waits for that, within a bound. The
        // link and its connection are read again each time: the app may have left and come back
        // meanwhile, or paired again and made another link, and the one it holds now is the one to ask.
        val (link, connection) = untilServed(SERVED_WITHIN_MILLIS, SERVED_POLL_MILLIS) {
            val link = link()
            link.connection()?.takeIf { it.ready() }?.let { link to it }
        } ?: return null
        val answers = try {
            connection.instance().answers
        } catch (_: Exception) {
            return null
        }
        val name = workspace()?.let(::folderName)
        return PresenterDrawer(link, connection, answers, name, foreground, sessions)
    }
}

private class PresenterDrawer(
    private val link: Link,
    connection: Connection,
    private val answers: List<String>,
    /** The name of the folder sessions started here open in, or none where the phone has no folder. */
    private val workspaceName: String?,
    @Volatile private var foreground: Boolean,
    listener: SessionsListener,
) : HostDrawer {
    private val presenter = SessionsPresenter(
        connection,
        if (workspaceName != null) listOf(WORKSPACE_ID) else emptyList(),
        answers,
        null,
        listener,
    )
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)

    // A call that comes after the connection ended and the presenter was destroyed does nothing: a
    // tap can reach here in the moment between the model letting go of the drawer and the call.
    @Volatile
    private var stopped = false

    private inline fun <T> live(otherwise: T, call: () -> T): T {
        if (stopped) return otherwise
        return try {
            call()
        } catch (cancelled: CancellationException) {
            // A cancellation is an IllegalStateException too, and ends the caller as it always does.
            throw cancelled
        } catch (_: IllegalStateException) {
            otherwise
        }
    }

    override suspend fun refresh() = live(Unit) { presenter.refresh() }

    override fun opened() = live(Unit) { presenter.opened() }

    override suspend fun pick(id: String, chat: ChatListener): HeldSession? =
        live(null) { presenter.pick(id)?.let { held(it, chat, null) } }

    override suspend fun newSession(fresh: Boolean, chat: ChatListener): HeldSession? {
        if (workspaceName == null) return null
        return live(null) { presenter.newSession(WORKSPACE_ID, fresh)?.let { held(it, chat, workspaceName) } }
    }

    override fun setForeground(foreground: Boolean) {
        this.foreground = foreground
    }

    override fun stop() {
        stopped = true
        scope.cancel()
        presenter.destroy()
    }

    /**
     * A session on screen. Its project is shown as the [workspace] it is given, which is the folder's name for a
     * session made here and none for one picked from the list, whose folder the phone does not know.
     */
    private fun held(handle: SessionHandle, chat: ChatListener, workspace: String?): HeldSession {
        return PresenterSession(handle, ChatPresenter(link, handle, answers, workspace, null, foreground, chat), scope)
    }
}

/** One session on screen: the chat presenter's actions, and closing it on the host only where the person asked. */
private class PresenterSession(
    private val handle: SessionHandle,
    private val presenter: ChatPresenter,
    private val scope: CoroutineScope,
) : HeldSession {
    private val stopped = AtomicBoolean(false)

    override val id: String = handle.id()

    // The core writes to the socket from the thread that polls its future, and the platform refuses a
    // write on the main thread, from which the screens call, so each call that may write runs off it.
    private suspend fun <T> off(call: suspend () -> T): T = withContext(Dispatchers.IO) { call() }

    override suspend fun send(text: String) = off { presenter.send(text) }

    override fun cancel() {
        scope.launch { presenter.cancel() }
    }

    override fun readToEnd(request: ULong) = presenter.readToEnd(request)

    override fun edited() = presenter.edited()

    override suspend fun decide(request: ULong, approve: Boolean) = off { presenter.decide(request, approve) }

    override fun choose(request: ULong, prompt: ULong, index: ULong) = presenter.choose(request, prompt, index)

    override fun typeAnswer(request: ULong, prompt: ULong, text: String) = presenter.typeAnswer(request, prompt, text)

    override suspend fun sendAnswers(request: ULong) = off { presenter.sendAnswers(request) }

    override suspend fun decline(request: ULong) = off { presenter.decline(request) }

    override suspend fun trust(trusted: Boolean) = off { presenter.trust(trusted) }

    override fun setForeground(foreground: Boolean) = presenter.setForeground(foreground)

    override suspend fun closeOnHost(): Boolean = off { presenter.closeOnHost() }

    /** Stops watching the session. The host keeps it. */
    override fun close() {
        if (stopped.compareAndSet(false, true)) presenter.stop()
    }
}
