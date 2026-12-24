// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.ui

import com.brave.bravebot.core.ConnectionTrouble
import com.brave.bravebot.core.HeldSession
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.bravebot_session_bindings.CallState
import uniffi.bravebot_session_bindings.ChatListener
import uniffi.bravebot_session_bindings.ChatScreen
import uniffi.bravebot_session_bindings.ComposerControl
import uniffi.bravebot_session_bindings.ComposerScreen
import uniffi.bravebot_session_bindings.ConnectionScreen
import uniffi.bravebot_session_bindings.LinkState
import uniffi.bravebot_session_bindings.ListStatus
import uniffi.bravebot_session_bindings.NotAccepted
import uniffi.bravebot_session_bindings.PairingInput
import uniffi.bravebot_session_bindings.PairingLine
import uniffi.bravebot_session_bindings.PairingNote
import uniffi.bravebot_session_bindings.PairingProgress
import uniffi.bravebot_session_bindings.PairingScreen
import uniffi.bravebot_session_bindings.PairingStep
import uniffi.bravebot_session_bindings.PairingTone
import uniffi.bravebot_session_bindings.Problem
import uniffi.bravebot_session_bindings.ScreenCall
import uniffi.bravebot_session_bindings.SessionRow
import uniffi.bravebot_session_bindings.SessionState
import uniffi.bravebot_session_bindings.SessionsListener
import uniffi.bravebot_session_bindings.SessionsScreen

private class FakeHeld(override val id: String) : HeldSession {
    val events = mutableListOf<String>()
    var host = true
    var foreground: Boolean? = null

    override suspend fun send(text: String): Boolean {
        events += "send:$text"
        return true
    }

    override fun cancel() {
        events += "cancel"
    }

    override fun readToEnd(request: ULong) {
        events += "read:$request"
    }

    override fun edited() {
        events += "edited"
    }

    override suspend fun decide(request: ULong, approve: Boolean) {
        events += "decide:$request:$approve"
    }

    override fun choose(request: ULong, prompt: ULong, index: ULong) = Unit

    override fun typeAnswer(request: ULong, prompt: ULong, text: String) = Unit

    override suspend fun sendAnswers(request: ULong) = Unit

    override suspend fun decline(request: ULong) = Unit

    override suspend fun trust(trusted: Boolean) {
        events += "trust:$trusted"
    }

    override fun setForeground(foreground: Boolean) {
        this.foreground = foreground
    }

    /** When set, the close waits for it, as a close over a slow link does. */
    var closeGate: kotlinx.coroutines.CompletableDeferred<Unit>? = null

    override suspend fun closeOnHost(): Boolean {
        events += "closeOnHost"
        closeGate?.await()
        return host
    }

    override fun close() {
        events += "stopped"
    }
}

private class FakeDrawer(private val listener: SessionsListener) : HostDrawer {
    val held = mutableMapOf<String, FakeHeld>()
    val chats = mutableMapOf<String, ChatListener>()
    val events = mutableListOf<String>()

    /** The sessions the host says it can open; one not here cannot be opened. */
    var openable = mutableSetOf<String>()
    var late = false
    var count = 0

    /** Held in a pick until released, to let the connection end while the pick is under way. */
    var pickGate: java.util.concurrent.CountDownLatch? = null
    val picking = java.util.concurrent.CountDownLatch(1)

    override suspend fun refresh() {
        events += "refresh"
    }

    override fun opened() {
        events += "opened"
    }

    override suspend fun pick(id: String, chat: ChatListener): HeldSession? {
        events += "pick:$id"
        pickGate?.let {
            picking.countDown()
            it.await()
        }
        if (late || id !in openable) return null
        chats[id] = chat
        return FakeHeld(id).also { held[id] = it }
    }

    override suspend fun newSession(fresh: Boolean, chat: ChatListener): HeldSession? {
        events += "new:$fresh"
        val id = "n${++count}"
        chats[id] = chat
        return FakeHeld(id).also { held[id] = it }
    }

    override fun setForeground(foreground: Boolean) {
        events += "foreground:$foreground"
    }

    override fun stop() {
        events += "stop"
    }

    fun tell(screen: SessionsScreen) = listener.onSessions(screen)
}

private class Rules : ConnectionRules {
    override fun screen(link: LinkState, kept: Int, endedBeforeHandshake: Boolean): ConnectionScreen {
        val early = endedBeforeHandshake && link is LinkState.Waiting
        return ConnectionScreen(
            link,
            retry = link is LinkState.Waiting || link is LinkState.NotAccepted,
            pair = link == LinkState.NotPaired || link is LinkState.NotAccepted || early,
            discard = kept > 0 && (link is LinkState.NotAccepted || early),
        )
    }
}

/** The presenter's pairing rules in the one place the host's screens use them: the line for a way a connection ends. */
private class Walkthroughs : PairingRules {
    override fun screen(input: PairingInput): PairingScreen {
        val ending = (input.progress as PairingProgress.Ended).ending
        val note = when (ending) {
            uniffi.bravebot_session_bindings.PairingEnding.NO_SECURE_LOCK -> PairingNote.NO_SECURE_LOCK
            uniffi.bravebot_session_bindings.PairingEnding.LOCAL_NETWORK_DENIED -> PairingNote.LOCAL_NETWORK_DENIED
            uniffi.bravebot_session_bindings.PairingEnding.NOT_ACCEPTED -> PairingNote.NOT_ACCEPTED
            uniffi.bravebot_session_bindings.PairingEnding.CLOSED_BEFORE_HANDSHAKE -> PairingNote.CLOSED_BEFORE_HANDSHAKE
            else -> PairingNote.NO_ROUTE
        }
        return PairingScreen(
            PairingLine(note, PairingTone.BAD),
            host = false,
            canPair = false,
            waiting = false,
            code = null,
            question = null,
            connected = false,
            settings = note == PairingNote.NO_SECURE_LOCK || note == PairingNote.LOCAL_NETWORK_DENIED,
        )
    }

    override fun tap(input: PairingInput) = PairingStep.Nothing

    override fun confirm(input: PairingInput) = PairingStep.Nothing
}

private class Device : DeviceActions {
    val events = mutableListOf<String>()

    override fun retry() {
        events += "retry"
    }

    var onDiscard: () -> Unit = {}

    override fun discardKept() {
        events += "discard"
        onDiscard()
    }

    override fun pair() {
        events += "pair"
    }

    override fun openSettings() {
        events += "settings"
    }
}

private fun row(id: String, selected: Boolean = false, answer: Boolean = false, stopped: Boolean = false) = SessionRow(
    id = id,
    title = outside("first prompt of $id"),
    workspace = outside("shop"),
    state = if (stopped) SessionState.STOPPED else if (answer) SessionState.NEEDS_YOUR_ANSWER else SessionState.READY,
    answer = answer,
    selected = selected,
)

private fun list(vararg rows: SessionRow, problem: Problem? = null) =
    SessionsScreen(ListStatus.LISTED, rows.toList(), newSession = true, workspaces = emptyList(), problem = problem)

private fun chatScreen(
    control: ComposerControl = ComposerControl.SEND,
    close: Boolean = true,
    actor: String? = null,
    calls: List<ScreenCall> = emptyList(),
    fresh: Boolean = false,
) = ChatScreen(
    title = outside("a title"),
    workspace = outside("shop"),
    omitted = 0uL,
    empty = false,
    suggestions = false,
    working = false,
    card = null,
    composer = ComposerScreen(control, true, true, null),
    close = close,
    actor = actor?.let { outside(it) },
    calls = calls,
    fresh = fresh,
    stopped = null,
)

private class Harness(
    limit: Int = 8,
    initial: LinkState = LinkState.Connected,
    /** How many times the connection gives no drawer before it gives one. */
    var unserved: Int = 0,
) {
    /** The sessions each drawer the host serves can open. */
    var openable: Set<String> = setOf("a", "b", "c")
    val link = MutableStateFlow(initial)
    var drawer: FakeDrawer? = null
    var trouble: ConnectionTrouble? = null
    var kept = 0
    var keptReads = 0
    val device = Device()
    val made = mutableListOf<FakeDrawer>()
    var asked = 0
    val model = HostModel(
        FakeSaid(),
        Rules(),
        Walkthroughs(),
        { listener, foreground ->
            if (asked++ < unserved) return@HostModel null
            FakeDrawer(listener).also {
                it.openable = openable.toMutableSet()
                it.events += "made:$foreground"
                drawer = it
                made += it
            }
        },
        link,
        { trouble },
        {
            keptReads++
            kept
        },
        device,
        CoroutineScope(Dispatchers.Unconfined),
        limit,
        retryMillis = 5,
    )

    fun pick(id: String) {
        model.pick(id)
        drawer!!.chats[id]?.onChat(chatScreen(), emptyList())
    }

    val state get() = model.state.value
}

class HostModelTest {
    /** Before the host has served a connection there is no list to ask and no session to show, and the screen says where the link stands. */
    @Test
    fun a_phone_that_is_not_connected_shows_where_the_link_stands_and_offers_what_the_rules_allow() {
        val harness = Harness(initial = LinkState.Waiting(1000uL, false))
        assertNull(harness.drawer)
        assertNull(harness.state.chat)
        assertEquals("link:Waiting", harness.state.link.status.plain())
        assertNotNull(harness.state.link.retry)
        assertNull(harness.state.link.discard)
    }

    /** Once the host serves the connection the drawer is made and asks for the sessions, and the list the presenter gives is what is drawn. */
    @Test
    fun a_served_connection_asks_for_the_sessions_and_draws_the_list_the_presenter_gives() {
        val harness = Harness()
        harness.drawer!!.tell(list(row("a"), row("b", selected = true, answer = true)))
        assertEquals(listOf("made:true", "refresh"), harness.drawer!!.events)
        val rows = harness.state.sessions.rows
        assertEquals(listOf("a", "b"), rows.map { it.id })
        assertEquals("session:NEEDS_YOUR_ANSWER", rows[1].state.plain())
        assertEquals("label:SESSION_ANSWER", rows[1].answer!!.plain())
        assertNull(rows[0].answer)
        assertTrue(rows[1].selected)
        assertEquals("label:NEW_SESSION", harness.state.sessions.newSession!!.plain())
    }

    /** A pick puts the session on screen and closes the list, and the conversation is the one the presenter tells. */
    @Test
    fun picking_a_session_shows_it_and_closes_the_list() {
        val harness = Harness()
        harness.model.openSessions()
        assertTrue(harness.state.sessionsOpen)
        assertTrue("opened" in harness.drawer!!.events)
        harness.pick("a")
        assertFalse(harness.state.sessionsOpen)
        assertEquals("a title", harness.state.chat!!.head!!.title!!.plain().filterNot { it == '\u2068' || it == '\u2069' })
    }

    /** The screen keys what it holds, a draft and a scroll, by the session on screen, so each pick changes the key and no draft crosses to another session. */
    @Test
    fun the_session_on_screen_is_named_so_a_draft_does_not_cross_to_another() {
        val harness = Harness()
        assertNull(harness.state.sessionId)
        harness.pick("a")
        assertEquals("a", harness.state.sessionId)
        harness.pick("b")
        assertEquals("b", harness.state.sessionId)
        harness.model.closeSession()
        assertNull(harness.state.sessionId)
    }

    /**
     * The link says it is connected before the host has served the connection, and a connection that
     * ended while it was waited for gives no drawer. The model asks again while the link says it is
     * connected, so the list is not left on "Listing sessions" until the next trip to the background.
     */
    @Test
    fun a_connection_that_gives_no_drawer_is_asked_again_until_it_does() {
        val harness = Harness(unserved = 3)
        val until = System.nanoTime() + 5_000_000_000
        while (harness.drawer == null && System.nanoTime() < until) Thread.sleep(5)
        assertNotNull(harness.drawer)
        assertEquals("made:true", harness.drawer!!.events.first())
    }

    /**
     * A host that never serves the connection must not hold the screen from following the link:
     * once the link leaves Connected the screen says so, offers what it offers there, and the asking
     * for a drawer stops.
     */
    @Test
    fun a_connection_the_host_never_serves_does_not_hold_the_screen_from_following_the_link() {
        val harness = Harness(unserved = Int.MAX_VALUE)
        // The model asks again while the link is Connected, which shows it would have gone on asking.
        val until = System.nanoTime() + 5_000_000_000
        while (harness.asked <= 1 && System.nanoTime() < until) Thread.sleep(5)
        assertTrue("the connection was never asked for a drawer again while Connected", harness.asked > 1)
        harness.link.value = LinkState.Waiting(1000uL, false)
        assertEquals("link:Waiting", harness.state.link.status.plain())
        assertNotNull(harness.state.link.retry)
        // The asking that was under way when the link changed may still finish. Nothing is raised when the loop
        // stops asking, so these delays only give the 5 ms retry loop time to ask again if it were going to.
        Thread.sleep(50)
        val asked = harness.asked
        Thread.sleep(100)
        assertEquals("the asking went on after the link left Connected", asked, harness.asked)
    }

    /**
     * A drawer made as the link drops is of a dead connection: it is let go of and not kept, and a
     * session opened on it is not shown, since cancelling the job that made it does not stop a call
     * that is running.
     */
    @Test
    fun a_drawer_made_after_the_link_dropped_is_let_go_of_and_not_kept() {
        val link = MutableStateFlow<LinkState>(LinkState.Connected)
        val gate = java.util.concurrent.CountDownLatch(1)
        val release = java.util.concurrent.CountDownLatch(1)
        var late: FakeDrawer? = null
        val model = HostModel(
            FakeSaid(),
            Rules(),
            Walkthroughs(),
            { listener, _ ->
                gate.countDown()
                release.await()
                FakeDrawer(listener).also { late = it }
            },
            link,
            { null },
            { 0 },
            Device(),
            CoroutineScope(Dispatchers.IO),
            retryMillis = 5,
        )
        assertTrue(gate.await(5, java.util.concurrent.TimeUnit.SECONDS))
        link.value = LinkState.Waiting(1000uL, false)
        val until = System.nanoTime() + 5_000_000_000
        while (model.state.value.link.status.plain() != "link:Waiting" && System.nanoTime() < until) Thread.sleep(5)
        release.countDown()
        while (late == null && System.nanoTime() < until) Thread.sleep(5)
        val dead = late!!
        while ("stop" !in dead.events && System.nanoTime() < until) Thread.sleep(5)
        assertTrue("stop" in dead.events)
        assertFalse("refresh" in dead.events)
        model.pick("a")
        assertFalse(dead.events.any { it.startsWith("pick") })
    }

    /** The same where the app is going away and the link has not changed: the drawer made meanwhile is let go of. */
    @Test
    fun a_drawer_made_while_the_app_closes_is_let_go_of() {
        val link = MutableStateFlow<LinkState>(LinkState.Connected)
        val gate = java.util.concurrent.CountDownLatch(1)
        val release = java.util.concurrent.CountDownLatch(1)
        var late: FakeDrawer? = null
        val model = HostModel(
            FakeSaid(), Rules(), Walkthroughs(),
            { listener, _ ->
                gate.countDown()
                release.await()
                FakeDrawer(listener).also { late = it }
            },
            link, { null }, { 0 }, Device(), CoroutineScope(Dispatchers.IO), retryMillis = 5,
        )
        assertTrue(gate.await(5, java.util.concurrent.TimeUnit.SECONDS))
        model.close()
        release.countDown()
        val until = System.nanoTime() + 5_000_000_000
        while ((late == null || "stop" !in late!!.events) && System.nanoTime() < until) Thread.sleep(5)
        assertTrue("stop" in late!!.events)
        assertFalse("refresh" in late!!.events)
    }

    /**
     * A pick that returns after the drawer it was made on was let go of, because the app closed, gives
     * a session of a dead connection: it is stopped and not shown or kept.
     */
    @Test
    fun a_session_that_arrives_after_its_drawer_was_let_go_of_is_stopped_not_shown() {
        val harness = Harness()
        val release = java.util.concurrent.CountDownLatch(1)
        harness.drawer!!.pickGate = release
        Thread { harness.model.pick("a") }.start()
        assertTrue(harness.drawer!!.picking.await(5, java.util.concurrent.TimeUnit.SECONDS))
        harness.model.close()
        release.countDown()
        val until = System.nanoTime() + 5_000_000_000
        while (harness.drawer!!.held["a"]?.events?.contains("stopped") != true && System.nanoTime() < until) Thread.sleep(5)
        assertEquals(listOf("stopped"), harness.drawer!!.held["a"]!!.events)
        assertNull(harness.state.sessionId)
    }

    /** A pick that a later pick replaced, or that is the session on screen, shows nothing new: the session stays. */
    @Test
    fun a_pick_that_gives_no_session_leaves_the_one_on_screen() {
        val harness = Harness()
        harness.pick("a")
        harness.drawer!!.late = true
        harness.model.pick("b")
        assertNotNull(harness.state.chat)
        assertFalse(harness.drawer!!.held.containsKey("b"))
    }

    /** A session that cannot be opened is said in the list, which stays open so the person reads it. */
    @Test
    fun a_pick_that_failed_keeps_the_list_open_to_say_why() {
        val harness = Harness()
        harness.model.openSessions()
        harness.drawer!!.tell(list(row("x"), problem = Problem.Failed))
        harness.model.pick("x")
        assertTrue(harness.state.sessionsOpen)
        assertEquals("problem:Failed", harness.state.sessions.problem!!.plain())
    }

    /** A new session asked for on a session with nothing in it is told so the presenter only closes the drawer. */
    @Test
    fun a_new_session_says_whether_the_one_on_screen_is_fresh() {
        val harness = Harness()
        harness.model.newSession()
        harness.drawer!!.chats["n1"]!!.onChat(chatScreen(fresh = true), emptyList())
        harness.model.newSession()
        assertEquals(listOf("new:false", "new:true"), harness.drawer!!.events.filter { it.startsWith("new") })
    }

    /** The head says who acted last and what each call was, so a person sees another device's action. */
    @Test
    fun the_head_names_the_client_that_acted_last_and_calls_made_lists_each_call() {
        val harness = Harness()
        harness.model.pick("a")
        val calls = listOf(
            ScreenCall(outside("Read"), outside("package.json"), null, null, false, CallState.DONE),
            ScreenCall(outside("Fetch"), outside("example.org"), null, null, true, CallState.RUNNING),
            ScreenCall(outside("Run"), outside("make"), null, null, false, CallState.FAILED),
        )
        harness.drawer!!.chats["a"]!!.onChat(chatScreen(actor = "desk", calls = calls), emptyList())
        val chat = harness.state.chat!!
        assertEquals("actedLast:desk", chat.head!!.actedLast!!.plain().filterNot { it == '\u2068' || it == '\u2069' })
        assertEquals(3, chat.calls!!.calls.size)
        assertTrue(chat.calls.calls[1].running)
        assertEquals("label:FROM_OUTSIDE", chat.calls.calls[1].fromOutside!!.plain())
        assertNull(chat.calls.calls[0].fromOutside)
        assertTrue(chat.calls.calls[2].failed)
        assertNull(chat.calls.none)
    }

    /** With no calls the pane says there are none, rather than drawing nothing. */
    @Test
    fun calls_made_says_when_there_are_none() {
        val harness = Harness()
        harness.pick("a")
        assertEquals("label:NO_CALLS", harness.state.chat!!.calls!!.none!!.plain())
    }

    /** Where the presenter does not offer Close, the screen has no Close, as for a connection that may not close. */
    @Test
    fun close_is_offered_only_where_the_presenter_offers_it() {
        val harness = Harness()
        harness.model.pick("a")
        harness.drawer!!.chats["a"]!!.onChat(chatScreen(close = false), emptyList())
        assertNull(harness.state.chat!!.close)
        harness.drawer!!.chats["a"]!!.onChat(chatScreen(close = true), emptyList())
        assertEquals("label:CLOSE", harness.state.chat!!.close!!.label.plain())
    }

    /** With no turn running, Close closes the session on the host at once and the list is asked for again. */
    @Test
    fun closing_a_session_with_no_turn_running_closes_it_on_the_host() {
        val harness = Harness()
        harness.pick("a")
        val held = harness.drawer!!.held["a"]!!
        harness.model.closeSession()
        assertEquals(listOf("closeOnHost", "stopped"), held.events)
        assertNull(harness.state.chat)
        assertEquals("refresh", harness.drawer!!.events.last())
    }

    /**
     * A close that comes back after the person opened another session closes the first and leaves the
     * second as it was: its screen goes on following its session.
     */
    @Test
    fun a_close_that_returns_after_another_session_was_opened_leaves_that_session_following_its_own() {
        val harness = Harness()
        harness.pick("a")
        val gate = kotlinx.coroutines.CompletableDeferred<Unit>()
        harness.drawer!!.held["a"]!!.closeGate = gate
        harness.model.closeSession()
        harness.pick("b")
        gate.complete(Unit)
        assertEquals("b", harness.state.sessionId)
        harness.drawer!!.chats["b"]!!.onChat(chatScreen(actor = "desk"), emptyList())
        assertEquals("actedLast:desk", harness.state.chat!!.head!!.actedLast!!.plain().filterNot { it == '\u2068' || it == '\u2069' })
    }

    /** The question asks whether closing should stop the running turn, so it goes when the turn ends and does not come back as an empty dialog. */
    @Test
    fun a_close_question_goes_when_the_turn_it_asks_about_ends() {
        val harness = Harness()
        harness.pick("a")
        harness.drawer!!.chats["a"]!!.onChat(chatScreen(control = ComposerControl.CANCEL), emptyList())
        harness.model.closeSession()
        assertTrue(harness.state.confirmingClose)
        harness.drawer!!.chats["a"]!!.onChat(chatScreen(), emptyList())
        assertFalse(harness.state.confirmingClose)
    }

    /** A question about closing, left open when the connection ended, is not asked again when the session is opened on the next. */
    @Test
    fun a_close_question_is_dropped_when_the_connection_ends() {
        val harness = Harness()
        harness.pick("a")
        harness.drawer!!.chats["a"]!!.onChat(chatScreen(control = ComposerControl.CANCEL), emptyList())
        harness.model.closeSession()
        assertTrue(harness.state.confirmingClose)
        harness.link.value = LinkState.Waiting(1000uL, false)
        assertFalse(harness.state.confirmingClose)
    }

    /** With a turn running, Close asks first, since closing stops it; keeping it open closes nothing. */
    @Test
    fun closing_a_session_with_a_turn_running_asks_first_and_keeping_it_closes_nothing() {
        val harness = Harness()
        harness.model.pick("a")
        harness.drawer!!.chats["a"]!!.onChat(chatScreen(control = ComposerControl.CANCEL), emptyList())
        val held = harness.drawer!!.held["a"]!!
        harness.model.closeSession()
        assertTrue(harness.state.confirmingClose)
        assertTrue(held.events.isEmpty())
        harness.model.keepOpen()
        assertFalse(harness.state.confirmingClose)
        assertTrue(held.events.isEmpty())
        harness.model.closeSession()
        harness.model.confirmClose()
        assertEquals(listOf("closeOnHost", "stopped"), held.events)
        assertFalse(harness.state.confirmingClose)
    }

    /** A host that did not close the session leaves it on screen, so the phone never shows a session closed that the host holds. */
    @Test
    fun a_close_the_host_did_not_make_leaves_the_session_on_screen() {
        val harness = Harness()
        harness.pick("a")
        harness.drawer!!.held["a"]!!.host = false
        harness.model.closeSession()
        assertNotNull(harness.state.chat)
        assertEquals(listOf("closeOnHost"), harness.drawer!!.held["a"]!!.events)
    }

    /** Past the bound the oldest session is let go of on the phone and is never closed on the host. */
    @Test
    fun the_oldest_session_past_the_bound_is_stopped_and_not_closed_on_the_host() {
        val harness = Harness(limit = 2)
        harness.pick("a")
        harness.pick("b")
        harness.pick("c")
        val held = harness.drawer!!.held
        assertEquals(listOf("stopped"), held["a"]!!.events)
        assertTrue(held["b"]!!.events.isEmpty())
        assertTrue(held.values.none { "closeOnHost" in it.events })
    }

    /** The session on screen answers what the screen asks, and a screen with no session sends nothing. */
    @Test
    fun the_actions_are_the_session_on_screens() = runBlocking {
        val harness = Harness()
        assertFalse(harness.model.actions.send("hello"))
        harness.pick("a")
        assertTrue(harness.model.actions.send("hello"))
        harness.model.actions.decide(7uL, true)
        harness.model.actions.cancel()
        assertEquals(listOf("send:hello", "decide:7:true", "cancel"), harness.drawer!!.held["a"]!!.events)
    }

    /** A change to the message field is told to the session on screen, whose presenter decides what it means for the line about a refused send, and a screen with no session tells none. */
    @Test
    fun an_edit_of_the_message_field_is_told_to_the_session_on_screen() {
        val harness = Harness()
        harness.model.actions.edited()
        harness.pick("a")
        harness.model.actions.edited()
        assertEquals(listOf("edited"), harness.drawer!!.held["a"]!!.events)
    }

    /** When the app leaves the foreground the connection ends: the sessions are stopped, no card is offered, and the session on screen is shown from what the host holds when the phone connects again. */
    @Test
    fun leaving_the_foreground_stops_the_sessions_and_returning_opens_the_one_on_screen_again() {
        val harness = Harness()
        harness.pick("a")
        val before = harness.drawer!!
        val first = before.held["a"]!!
        harness.link.value = LinkState.Background
        assertEquals("stop", before.events.last())
        assertEquals(listOf("stopped"), first.events)
        assertNotNull(harness.state.chat)
        assertNull(harness.state.chat!!.card)
        assertFalse(harness.state.chat!!.composer!!.canSend)
        assertEquals("link:Background", harness.state.link.status.plain())
        harness.link.value = LinkState.Connected
        val after = harness.drawer!!
        assertTrue(before !== after)
        assertEquals(listOf("made:true", "refresh", "pick:a"), after.events)
        assertTrue(after.held["a"] !== first)
    }

    /** A session the phone closed itself is not opened again on the next connection. */
    @Test
    fun a_closed_session_is_not_opened_again_on_the_next_connection() {
        val harness = Harness()
        harness.pick("a")
        harness.model.closeSession()
        harness.link.value = LinkState.Background
        harness.link.value = LinkState.Connected
        assertEquals(listOf("made:true", "refresh"), harness.drawer!!.events)
    }

    /** The foreground is told to the sessions the phone holds and to the drawer, so a card's answers work only where the app is shown. */
    @Test
    fun the_foreground_reaches_every_session_the_phone_holds() {
        val harness = Harness()
        harness.pick("a")
        harness.pick("b")
        harness.model.setForeground(false)
        assertEquals(false, harness.drawer!!.held["a"]!!.foreground)
        assertEquals(false, harness.drawer!!.held["b"]!!.foreground)
        assertEquals("foreground:false", harness.drawer!!.events.last())
    }

    /** A walkthrough is told where the platform says why, and the settings are offered only for the two lines they put right. */
    @Test
    fun each_walkthrough_is_told_with_the_settings_only_where_they_help() {
        val harness = Harness(initial = LinkState.Waiting(1000uL, false))
        for ((trouble, words, settings) in listOf(
            Triple(ConnectionTrouble.NotAccepted, "pairing:CLOSED_BEFORE_HANDSHAKE", false),
            Triple(ConnectionTrouble.NoRoute, "pairing:NO_ROUTE", false),
            Triple(ConnectionTrouble.LocalNetworkDenied, "pairing:LOCAL_NETWORK_DENIED", true),
            Triple(ConnectionTrouble.NoSecureLock, "pairing:NO_SECURE_LOCK", true),
        )) {
            harness.trouble = trouble
            harness.model.refreshTrouble()
            assertEquals(trouble.name, words, harness.state.link.why!!.plain())
            assertEquals(trouble.name, settings, harness.state.link.openSettings != null)
        }
        harness.trouble = null
        harness.model.refreshTrouble()
        assertNull(harness.state.link.why)
    }

    /**
     * A computer that ended the connection before the handshake may be off, restarted with a new key or
     * no longer holding this phone, which the phone cannot tell apart, so the words name them all and
     * Pair and Discard are offered, as the presenter's rules say. No other trouble offers them, since
     * a missing route or permission is put right on the phone.
     */
    @Test
    fun a_connection_ended_before_the_handshake_offers_pair_and_discard() {
        val harness = Harness(initial = LinkState.Waiting(1000uL, false))
        harness.kept = 2
        harness.model.refreshTrouble()
        assertNull(harness.state.link.pair)
        for (other in listOf(ConnectionTrouble.NoRoute, ConnectionTrouble.LocalNetworkDenied, ConnectionTrouble.NoSecureLock)) {
            harness.trouble = other
            harness.model.refreshTrouble()
            assertNull(other.name, harness.state.link.pair)
            assertNull(other.name, harness.state.link.discard)
        }
        harness.trouble = ConnectionTrouble.NotAccepted
        harness.model.refreshTrouble()
        assertEquals("pairing:CLOSED_BEFORE_HANDSHAKE", harness.state.link.why!!.plain())
        assertNotNull(harness.state.link.retry)
        assertNotNull(harness.state.link.pair)
        assertNotNull(harness.state.link.discard)
    }

    /** Discard drops the sends kept, so the button goes at once and not at the link's next change. */
    @Test
    fun discarding_the_kept_sends_takes_the_button_away_at_once() {
        val harness = Harness(initial = LinkState.NotAccepted(NotAccepted.NO_LONGER_ACCEPTED))
        harness.kept = 2
        harness.model.refreshTrouble()
        assertNotNull(harness.state.link.discard)
        harness.device.onDiscard = { harness.kept = 0 }
        harness.model.discard()
        assertEquals(listOf("discard"), harness.device.events)
        assertNull(harness.state.link.discard)
    }

    /** A host whose key is not the pinned one is told by the link, whose words and offers are the presenter's, and the phone's own record of the host is not touched by it: only Pair, which asks first, replaces it. */
    @Test
    fun a_host_with_another_key_is_told_by_the_link_and_changes_nothing_the_phone_holds() {
        val harness = Harness(initial = LinkState.NotAccepted(NotAccepted.NOT_THE_PAIRED_HOST))
        harness.kept = 1
        harness.model.refreshTrouble()
        assertEquals("link:NotAccepted", harness.state.link.status.plain())
        assertNull(harness.state.link.why)
        assertNotNull(harness.state.link.retry)
        assertNotNull(harness.state.link.pair)
        assertNotNull(harness.state.link.discard)
        assertEquals(emptyList<String>(), harness.device.events)
    }

    /** A connection that works, or one the app closed on purpose, is told no trouble, however the last attempt went. */
    @Test
    fun a_connected_or_backgrounded_phone_is_told_no_trouble() {
        val harness = Harness()
        harness.trouble = ConnectionTrouble.NoRoute
        harness.model.refreshTrouble()
        assertNull(harness.state.link.why)
        harness.link.value = LinkState.Background
        assertNull(harness.state.link.why)
    }

    /**
     * What is kept with no answer is read from the sealed storage when the link changes or the app
     * returns, and not each time the conversation changes, which a streamed reply does for every word.
     */
    @Test
    fun the_kept_sends_are_not_read_for_each_change_to_the_conversation() {
        val harness = Harness()
        harness.pick("a")
        val before = harness.keptReads
        repeat(20) { harness.drawer!!.chats["a"]!!.onChat(chatScreen(), emptyList()) }
        assertEquals(before, harness.keptReads)
        harness.model.refreshTrouble()
        assertEquals(before + 1, harness.keptReads)
    }

    /**
     * The screen of a session the phone watched on an earlier connection is not live: its presenter
     * was stopped, so a tap on Send, Cancel, Close or a card reaches nothing and says nothing. It is drawn
     * with no card, no Send, no Cancel and no Close from the moment the connection ends until the session is
     * opened again, which does not happen where the host no longer has it or has not yet served the
     * connection, even though the link says Connected.
     */
    @Test
    fun a_session_of_an_earlier_connection_offers_nothing_until_it_is_opened_again() {
        val harness = Harness()
        harness.pick("a")
        harness.drawer!!.chats["a"]!!.onChat(chatScreen(control = ComposerControl.CANCEL), emptyList())
        assertEquals(ComposerControl.CANCEL, harness.state.chat!!.composer!!.control)
        // The host serves no drawer for a while after the link comes back.
        harness.unserved = Int.MAX_VALUE
        harness.link.value = LinkState.Waiting(1000uL, false)
        harness.link.value = LinkState.Connected
        assertFalse(harness.state.chat!!.composer!!.canSend)
        assertEquals(ComposerControl.NOT_OFFERED, harness.state.chat!!.composer!!.control)
        assertNull(harness.state.chat!!.close)
        harness.model.close()
        // The drawer comes, and the session is no longer there to open.
        val gone = Harness()
        gone.pick("a")
        gone.link.value = LinkState.Waiting(1000uL, false)
        gone.link.value = LinkState.Connected
        gone.drawer!!.chats["a"]!!.onChat(chatScreen(), emptyList())
        gone.openable = setOf("b", "c")
        gone.link.value = LinkState.Waiting(1000uL, false)
        gone.link.value = LinkState.Connected
        assertFalse(gone.state.chat!!.composer!!.canSend)
        assertEquals(ComposerControl.NOT_OFFERED, gone.state.chat!!.composer!!.control)
        assertNull(gone.state.chat!!.close)
    }

    /** A list shown beside the conversation is asked for and told it was opened, as a drawer is. */
    @Test
    fun a_list_shown_beside_the_conversation_is_asked_for_as_a_drawer_is() {
        val harness = Harness()
        harness.model.sessionsShown()
        assertEquals(listOf("made:true", "refresh", "opened", "refresh"), harness.drawer!!.events)
        assertFalse(harness.state.sessionsOpen)
    }

    /** Closing the model lets go of the drawer and of the sessions the phone watches, and closes none of them on the host. */
    @Test
    fun closing_the_model_stops_the_drawer_and_the_watched_sessions() {
        val harness = Harness()
        harness.pick("a")
        harness.model.close()
        assertEquals("stop", harness.drawer!!.events.last())
        assertEquals(listOf("stopped"), harness.drawer!!.held["a"]!!.events)
    }

    /** Back closes Calls made first, then the sessions list, and says whether it closed one, so the system's Back goes on where none was open. */
    @Test
    fun back_closes_the_open_panes_one_at_a_time() {
        val harness = Harness()
        assertFalse(harness.model.back())
        harness.model.openSessions()
        harness.model.openCalls()
        assertTrue(harness.model.back())
        assertTrue(harness.state.sessionsOpen)
        assertFalse(harness.state.callsOpen)
        assertTrue(harness.model.back())
        assertFalse(harness.state.sessionsOpen)
        assertFalse(harness.model.back())
    }

    /** A pairing the host no longer accepts says so, offers to try again and to pair, and offers to drop the sends that will never be answered. */
    @Test
    fun a_revoked_pairing_says_it_is_no_longer_accepted_and_offers_the_way_forward() {
        val harness = Harness(initial = LinkState.NotAccepted(NotAccepted.NO_LONGER_ACCEPTED))
        harness.kept = 2
        harness.model.refreshTrouble()
        val link = harness.state.link
        assertEquals("link:NotAccepted", link.status.plain())
        assertNotNull(link.retry)
        assertNotNull(link.discard)
        assertEquals("pairing:PAIR", link.pair!!.plain())
        harness.model.retry()
        harness.model.discard()
        harness.model.pair()
        harness.model.openSettings()
        assertEquals(listOf("retry", "discard", "pair", "settings"), harness.device.events)
    }

    /** The row of a session the host stopped this phone in says Stopped in place of its state, and the others say their own. */
    @Test
    fun theRowOfAStoppedSessionSaysSo() {
        val state = sessionsState(list(row("a", stopped = true), row("b")), FakeSaid())
        assertEquals("session:STOPPED", state.rows[0].state.plain())
        assertEquals(true, state.rows[0].stopped)
        assertEquals("session:READY", state.rows[1].state.plain())
        assertEquals(false, state.rows[1].stopped)
    }
}
