// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot

import com.brave.bravebot.core.Running
import com.brave.bravebot.session.replayHost
import java.util.concurrent.Executors
import java.util.concurrent.RejectedExecutionException
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicReference
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch
import uniffi.bravebot_session_bindings.Backoff
import uniffi.bravebot_session_bindings.ChatListener
import uniffi.bravebot_session_bindings.ChatPresenter
import uniffi.bravebot_session_bindings.ClientSettings
import uniffi.bravebot_session_bindings.LinkEvent
import uniffi.bravebot_session_bindings.LinkListener
import uniffi.bravebot_session_bindings.QueuedTask
import uniffi.bravebot_session_bindings.ReadQueue

/** Runs what the core posts, one task at a time and in order, off the main thread. */
private class SingleThreadQueue : ReadQueue {
    private val executor = Executors.newSingleThreadExecutor()

    override fun post(task: QueuedTask) {
        // A timer can fire as the session closes; a task for a queue that is shut down is dropped.
        try {
            executor.execute { task.run() }
        } catch (_: RejectedExecutionException) {
        }
    }

    fun shutdown() = executor.shutdown()
}

private class QuietLink : LinkListener {
    override fun onEvent(event: LinkEvent) = Unit

    override fun onDiagnostic(message: String) = Unit
}

/**
 * Starts the recorded session the debug build carries, with no host, and tells `listener` what the
 * chat screen shows. It is the debug build's only session: the release build has none.
 */
fun startSession(listener: ChatListener): Running? {
    val queue = SingleThreadQueue()
    val host = replayHost(queue, QuietLink(), ClientSettings(emptyList(), null, null), Backoff(1000u, 30000u, 60000u))
    val link = host.link()
    link.foreground()
    val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    val presenter = AtomicReference<ChatPresenter?>(null)
    val inForeground = AtomicBoolean(true)
    val closed = AtomicBoolean(false)
    scope.launch {
        val connection = link.connection() ?: return@launch
        val session = connection.attach("s1")
        if (closed.get()) return@launch
        presenter.set(ChatPresenter(link, session, listOf("confirm", "run", "fetch", "ask"), "recording", null, inForeground.get(), listener))
        // A session closed while the presenter was being made stops it here: close() found none.
        if (closed.get()) {
            presenter.get()?.stop()
            return@launch
        }
        // A change of foreground while the presenter was being made is told to it now.
        presenter.get()?.setForeground(inForeground.get())
        host.advance()
    }
    return object : Running {
        override suspend fun send(text: String): Boolean = presenter.get()?.send(text) ?: false

        override fun readToEnd(request: ULong) {
            presenter.get()?.readToEnd(request)
        }

        override fun edited() {
            presenter.get()?.edited()
        }

        override suspend fun decide(request: ULong, approve: Boolean) {
            presenter.get()?.decide(request, approve)
            // The recording has one answer, so it plays the same lines whichever the person gives:
            // a rejected write reads as written here, which a real host would not say.
            host.advance()
        }

        override fun choose(request: ULong, prompt: ULong, index: ULong) {
            presenter.get()?.choose(request, prompt, index)
        }

        override fun typeAnswer(request: ULong, prompt: ULong, text: String) {
            presenter.get()?.typeAnswer(request, prompt, text)
        }

        override suspend fun sendAnswers(request: ULong) {
            presenter.get()?.sendAnswers(request)
            host.advance()
        }

        override suspend fun decline(request: ULong) {
            presenter.get()?.decline(request)
            host.advance()
        }

        // The recording asks no trust question: a session asks it before its first turn.
        override suspend fun trust(trusted: Boolean) {
            presenter.get()?.trust(trusted)
        }

        override fun cancel() {
            scope.launch { presenter.get()?.cancel() }
        }

        override fun setForeground(foreground: Boolean) {
            inForeground.set(foreground)
            if (foreground) link.foreground() else link.background()
            presenter.get()?.setForeground(foreground)
        }

        override fun close() {
            closed.set(true)
            presenter.get()?.stop()
            link.background()
            scope.cancel()
            queue.shutdown()
        }
    }
}
