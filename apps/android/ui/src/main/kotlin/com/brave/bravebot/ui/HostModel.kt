// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.ui

import com.brave.bravebot.core.ChatActions
import com.brave.bravebot.core.ConnectionTrouble
import com.brave.bravebot.core.HeldSession
import com.brave.bravebot.core.RecentSessions
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Job
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import uniffi.bravebot_session_bindings.ChatListener
import uniffi.bravebot_session_bindings.ComposerControl
import uniffi.bravebot_session_bindings.LinkState
import uniffi.bravebot_session_bindings.PairingEnding
import uniffi.bravebot_session_bindings.PairingInput
import uniffi.bravebot_session_bindings.PairingProgress
import uniffi.bravebot_session_bindings.SessionsListener
import uniffi.bravebot_session_bindings.SessionsScreen

/** The sessions drawer of the host's connection, as the presenter works it: lists, opens and makes sessions. */
interface HostDrawer {
    suspend fun refresh()

    /** The drawer was opened, so what it said went wrong before goes. */
    fun opened()

    /**
     * Opens the session the person picked, telling [chat] its screen. None where it is the session
     * on screen, where a later pick replaced it, or where it could not be opened, which the drawer
     * then says.
     */
    suspend fun pick(id: String, chat: ChatListener): HeldSession?

    /** Makes a session, where [fresh] says the session on screen has nothing in it, which only closes the drawer. */
    suspend fun newSession(fresh: Boolean, chat: ChatListener): HeldSession?

    /** Whether the app is in the foreground, which the sessions opened from now on start with. */
    fun setForeground(foreground: Boolean)

    /** The connection the drawer is of ended: it stops telling. */
    fun stop()
}

/** Makes the drawer of the connection the host has served, and none where there is not one. */
fun interface HostAccess {
    suspend fun drawer(sessions: SessionsListener, foreground: Boolean): HostDrawer?
}

/** What the phone can do about its connection. */
interface DeviceActions {
    /** Try the connection now. */
    fun retry()

    /** Drop the sends kept with no answer, which the host may never answer. */
    fun discardKept()

    /** Show the pairing screen, to pair again. */
    fun pair()

    /** Open the phone's settings, where a missing secure lock screen and the local network permission are put right. */
    fun openSettings()
}

/** What the person can ask of the screens of a paired phone. A screen calls these and decides nothing else. */
interface HostCommands {
    fun openSessions()

    fun closeSessions()

    /** The sessions list is shown beside the conversation, as on a wide window: ask the host for the sessions again. */
    fun sessionsShown()

    fun openCalls()

    fun closeCalls()

    fun pick(id: String)

    fun newSession()

    fun closeSession()

    fun confirmClose()

    fun keepOpen()

    fun retry()

    fun discard()

    fun pair()

    fun openSettings()

    /** Back was pressed: closes Calls made or the sessions list if one is open, and says whether one was. */
    fun back(): Boolean
}

/** Everything the screens of a paired phone draw, with every word already said. */
data class HostState(
    val link: LinkLineState,
    val sessions: SessionsState,
    /** The session on screen, or none until one is opened. */
    val chat: ChatState?,
    /** The host's name for the session on screen, which a screen keys what it holds by (a draft, a scroll). */
    val sessionId: String? = null,
    val sessionsOpen: Boolean = false,
    val callsOpen: Boolean = false,
    /** Whether the person is being asked to confirm closing a session with a running turn. */
    val confirmingClose: Boolean = false,
)

/** The words of a walkthrough for [trouble], where a host that ended the connection before the handshake is told with the causes the phone cannot see, and whether the phone's settings put it right, from the presenter's pairing screen. */
fun troubleWords(trouble: ConnectionTrouble, rules: PairingRules, said: Said): Pair<List<Run>, Boolean>? {
    val ending = when (trouble) {
        ConnectionTrouble.NoSecureLock -> PairingEnding.NO_SECURE_LOCK
        ConnectionTrouble.LocalNetworkDenied -> PairingEnding.LOCAL_NETWORK_DENIED
        ConnectionTrouble.NotAccepted -> PairingEnding.CLOSED_BEFORE_HANDSHAKE
        ConnectionTrouble.NoRoute -> PairingEnding.NO_ROUTE
    }
    val screen = rules.screen(
        PairingInput(
            typed = false,
            readable = false,
            progress = PairingProgress.Ended(ending),
            secureLock = trouble != ConnectionTrouble.NoSecureLock,
            paired = true,
        ),
    )
    return screen.line?.let { said.pairing(it.note).runs() to screen.settings }
}

/**
 * The screens of a phone paired with a host: the sessions list, the conversation, and Calls made.
 * It holds what is the platform's and decides no rule of the presenter's: the list and the pick come
 * from the [HostDrawer], what each screen says from the screens the presenter gives, and what is
 * offered for the link from [ConnectionRules]. What it does hold is which panes are open, which
 * sessions the phone keeps a view of (a bounded list, newest first, of which the oldest is let go
 * of and stays open on the host), and that a session is closed on the host only when the person
 * asks and, where a turn is running, confirms.
 *
 * The connection follows the app's life, so the drawer and every session opened on it are of one
 * connection. When it ends they are let go of, and the session that was on screen is opened again on
 * the next one, so the screen shows what the host holds now and not what the phone last saw.
 */
class HostModel(
    private val said: Said,
    private val rules: ConnectionRules,
    private val pairing: PairingRules,
    private val access: HostAccess,
    link: StateFlow<LinkState>,
    private val trouble: () -> ConnectionTrouble?,
    private val kept: () -> Int,
    private val device: DeviceActions,
    private val scope: CoroutineScope,
    limit: Int = OPENED_LIMIT,
    private val retryMillis: Long = RETRY_MILLIS,
) : SessionsListener, HostCommands {
    private class Entry(val held: HeldSession, val chat: ChatModel)

    private val recents = RecentSessions<Entry>(limit) { _, entry -> entry.held.close() }
    private val lock = Any()
    private var drawer: HostDrawer? = null
    private var current: Entry? = null
    private var currentId: String? = null
    // Nothing is connected until the first state arrives, so a state that is connected already connects.
    private var linkNow: LinkState = LinkState.Background
    private var listed: SessionsScreen? = null
    private var chatNow: ChatState? = null
    private var chatJob: Job? = null

    // Whether the session on screen was opened on the connection there is now. After the connection ends its presenter is
    // stopped, so its screen is drawn with nothing to tap until the session is opened again, which may never happen.
    private var live = false
    private var connecting: Job? = null

    // The sends kept with no answer, read from the sealed storage when the link changes or the app returns, and not on every
    // change to a screen, since reading them opens the file under the Keystore key.
    private var keptNow = 0
    private var foreground = true
    private val shown = MutableStateFlow(render(sessionsOpen = false, callsOpen = false, confirmingClose = false))

    /** What to draw now. */
    val state: StateFlow<HostState> = shown

    /** The session on screen, which a screen's actions are the actions of. */
    val actions: ChatActions = object : ChatActions {
        private fun held() = synchronized(lock) { current?.held }

        override suspend fun send(text: String) = held()?.send(text) ?: false

        override fun cancel() {
            held()?.cancel()
        }

        override fun readToEnd(request: ULong) {
            held()?.readToEnd(request)
        }

        override fun edited() {
            held()?.edited()
        }

        override suspend fun decide(request: ULong, approve: Boolean) {
            held()?.decide(request, approve)
        }

        override fun choose(request: ULong, prompt: ULong, index: ULong) {
            held()?.choose(request, prompt, index)
        }

        override fun typeAnswer(request: ULong, prompt: ULong, text: String) {
            held()?.typeAnswer(request, prompt, text)
        }

        override suspend fun sendAnswers(request: ULong) {
            held()?.sendAnswers(request)
        }

        override suspend fun decline(request: ULong) {
            held()?.decline(request)
        }

        override suspend fun trust(trusted: Boolean) {
            held()?.trust(trusted)
        }
    }

    init {
        scope.launch { link.collect { onLink(it) } }
    }

    override fun onSessions(screen: SessionsScreen) {
        synchronized(lock) { listed = screen }
        publish()
    }

    /** The sessions drawer was opened (or, on a wide window, is shown): ask the host for its sessions again. */
    override fun openSessions() {
        update { it.copy(sessionsOpen = true) }
        drawer?.opened()
        refresh()
    }

    override fun closeSessions() = update { it.copy(sessionsOpen = false) }

    override fun sessionsShown() {
        drawer?.opened()
        refresh()
    }

    override fun openCalls() = update { it.copy(callsOpen = true) }

    override fun closeCalls() = update { it.copy(callsOpen = false) }

    fun refresh() {
        val drawer = synchronized(lock) { drawer } ?: return
        scope.launch { drawer.refresh() }
    }

    /** The person picked a session in the list. */
    override fun pick(id: String) {
        val drawer = synchronized(lock) { drawer } ?: return
        scope.launch {
            val chat = ChatModel(said)
            val held = drawer.pick(id, chat)
            if (held != null) show(held, chat, drawer)
            closeListUnlessProblem()
        }
    }

    /** The person asked for a new session. */
    override fun newSession() {
        val drawer = synchronized(lock) { drawer } ?: return
        scope.launch {
            val chat = ChatModel(said)
            val fresh = synchronized(lock) { chatNow?.fresh ?: false }
            val held = drawer.newSession(fresh, chat)
            if (held != null) show(held, chat, drawer)
            closeListUnlessProblem()
        }
    }

    /**
     * The person chose Close on the session on screen. Where a turn is running they are asked first,
     * since closing stops it; otherwise the session is closed on the host.
     */
    override fun closeSession() {
        val asking = synchronized(lock) { chatNow?.close?.running != null }
        if (asking) update { it.copy(confirmingClose = true) } else closeOnHost()
    }

    override fun confirmClose() = closeOnHost()

    override fun keepOpen() = update { it.copy(confirmingClose = false) }

    override fun back(): Boolean {
        var handled = false
        update {
            handled = it.callsOpen || it.sessionsOpen
            // Calls made closes first, and the list stays where Calls made was open over it.
            it.copy(callsOpen = false, sessionsOpen = it.sessionsOpen && it.callsOpen)
        }
        return handled
    }

    override fun retry() = device.retry()

    override fun discard() {
        device.discardKept()
        refreshTrouble()
    }

    override fun pair() = device.pair()

    override fun openSettings() = device.openSettings()

    /** The app came to the foreground or left it, which decides whether a card's answers work. */
    fun setForeground(foreground: Boolean) {
        val held = synchronized(lock) {
            this.foreground = foreground
            drawer?.setForeground(foreground)
            recents.ids().mapNotNull { recents.find(it) }
        }
        held.forEach { it.held.setForeground(foreground) }
    }

    /** The app is going away: the connection's drawer and the sessions the phone watches are let go of. */
    fun close() {
        synchronized(lock) { connecting?.cancel() }
        disconnected()
    }

    /** Looks at what the platform knows of why the phone does not connect again, as when the app returns. */
    fun refreshTrouble() {
        keptNow = kept()
        publish()
    }

    private fun closeOnHost() {
        val entry = synchronized(lock) { current } ?: return
        update { it.copy(confirmingClose = false) }
        scope.launch {
            if (!entry.held.closeOnHost()) return@launch
            val job: Job?
            synchronized(lock) {
                recents.closed(entry.held.id)
                if (current === entry) {
                    current = null
                    currentId = null
                    chatNow = null
                    // Its collector only: after another session was opened the collector is that one's.
                    job = chatJob
                    chatJob = null
                } else {
                    job = null
                }
            }
            job?.cancel()
            entry.held.close()
            publish()
            drawer?.refresh()
        }
    }

    private fun closeListUnlessProblem() {
        val problem = synchronized(lock) { listed?.problem }
        if (problem == null) update { it.copy(sessionsOpen = false) }
    }

    private fun show(held: HeldSession, chat: ChatModel, from: HostDrawer) {
        val old: Job?
        val entry = Entry(held, chat)
        synchronized(lock) {
            // A session that arrives after the drawer it was opened by was let go of, because the
            // connection ended or the app is closing, is of a dead connection.
            if (linkNow != LinkState.Connected || drawer !== from) {
                held.close()
                return
            }
            recents.opened(held.id, entry)
            current = entry
            currentId = held.id
            live = true
            old = chatJob
        }
        old?.cancel()
        held.setForeground(synchronized(lock) { foreground })
        val job = scope.launch {
            chat.state.collect { chatState ->
                synchronized(lock) {
                    if (current !== entry) return@collect
                    chatNow = chatState
                }
                publish()
            }
        }
        synchronized(lock) { chatJob = job }
    }

    private suspend fun onLink(state: LinkState) {
        val was = synchronized(lock) { linkNow }
        synchronized(lock) { linkNow = state }
        keptNow = kept()
        publish()
        if (state == LinkState.Connected && was != LinkState.Connected) {
            // Its own job, since waiting for the host to serve the connection must not hold this
            // collector from applying the link's next state.
            // Held before it can run, so a close that comes at once finds it to cancel.
            val job = scope.launch(start = CoroutineStart.LAZY) { connect() }
            synchronized(lock) {
                connecting?.cancel()
                connecting = job
            }
            job.start()
        } else if (state != LinkState.Connected && was == LinkState.Connected) {
            synchronized(lock) {
                connecting?.cancel()
                connecting = null
            }
            disconnected()
        }
    }

    private suspend fun connect() {
        // A connection the host has not served yet, or one that ended while it was waited for, gives
        // no drawer. The link still says it is connected, so ask again until it says otherwise.
        var made: HostDrawer? = null
        while (made == null) {
            if (synchronized(lock) { linkNow } != LinkState.Connected) return
            made = access.drawer(this, synchronized(lock) { foreground })
            if (made == null) delay(retryMillis)
        }
        // The link may have left Connected while the drawer was being made, which cancelling this job
        // does not stop, so the drawer is taken only if the link is still connected, under the lock
        // the link's leaving takes. Otherwise it is of a dead connection and is let go of.
        var old: HostDrawer? = null
        val job = currentCoroutineContext()[Job]
        val again = synchronized(lock) {
            if (linkNow != LinkState.Connected || job?.isActive == false) {
                null
            } else {
                old = drawer
                drawer = made
                currentId ?: ""
            }
        }
        if (again == null) {
            made.stop()
            return
        }
        old?.stop()
        made.refresh()
        if (again.isNotEmpty()) {
            val chat = ChatModel(said)
            made.pick(again, chat)?.let { show(it, chat, made) }
        }
    }

    private fun disconnected() {
        val ended = synchronized(lock) {
            val made = drawer
            drawer = null
            live = false
            made to recents.clear()
        }
        ended.first?.stop()
        ended.second.forEach { it.second.held.close() }
        // A question about closing the session on screen was asked of the connection that ended.
        update { it.copy(confirmingClose = false) }
        publish()
    }

    private fun update(change: (HostState) -> HostState) {
        shown.update(change)
    }

    private fun publish() {
        shown.update { render(it.sessionsOpen, it.callsOpen, it.confirmingClose) }
    }

    private fun render(sessionsOpen: Boolean, callsOpen: Boolean, confirmingClose: Boolean): HostState {
        val (link, screen, chat) = synchronized(lock) { Triple(linkNow, listed, chatNow) }
        val open = synchronized(lock) { live }
        val sessionId = synchronized(lock) { currentId }
        val connected = link == LinkState.Connected
        val trouble = if (connected || link == LinkState.Background) null else trouble()
        val told = trouble?.let { troubleWords(it, pairing, said) }
        return HostState(
            link = linkLine(
                link,
                keptNow,
                rules,
                said,
                told?.first,
                told?.second ?: false,
                endedBeforeHandshake = trouble == ConnectionTrouble.NotAccepted,
            ),
            sessions = sessionsState(screen, said),
            sessionId = sessionId,
            // A card is answered on the connection that holds the question, so with none, or with a session of an earlier one, it is not offered.
            chat = if (connected && open) {
                chat
            } else {
                chat?.copy(
                    card = null,
                    close = null,
                    composer = chat.composer?.copy(canSend = false, control = ComposerControl.NOT_OFFERED),
                )
            },
            sessionsOpen = sessionsOpen,
            callsOpen = callsOpen,
            // The question asks whether to stop the running turn, so it is not asked once none runs.
            confirmingClose = confirmingClose && chat?.close?.running != null,
        )
    }

    companion object {
        /** How many sessions the phone keeps a view of, newest first. */
        const val OPENED_LIMIT = 8

        /** How long to wait before asking again for a drawer the connection could not give. */
        const val RETRY_MILLIS = 500L
    }
}
