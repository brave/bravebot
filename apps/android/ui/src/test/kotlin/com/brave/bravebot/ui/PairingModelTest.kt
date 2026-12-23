// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.ui

import com.brave.bravebot.core.HostEndpoint
import com.brave.bravebot.core.InvitationSummary
import com.brave.bravebot.core.LocalNetworkAccess
import com.brave.bravebot.core.PairingRecord
import com.brave.bravebot.core.PairingResult
import kotlin.coroutines.CoroutineContext
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineExceptionHandler
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.bravebot_session_bindings.LinkState
import uniffi.bravebot_session_bindings.PairingEnding
import uniffi.bravebot_session_bindings.PairingInput
import uniffi.bravebot_session_bindings.PairingLine
import uniffi.bravebot_session_bindings.PairingNote
import uniffi.bravebot_session_bindings.PairingProgress
import uniffi.bravebot_session_bindings.PairingQuestion
import uniffi.bravebot_session_bindings.PairingScreen
import uniffi.bravebot_session_bindings.PairingStep
import uniffi.bravebot_session_bindings.PairingTone

/**
 * The rules are the presenter's and are tested in Rust. These tests give the model rules that say
 * what they are told to, and check that the model draws what the rules say and does only what the
 * platform does: holds the field's text, asks for the permission, and starts the pairing on the
 * step the rules give.
 */
private class ScriptedRules : PairingRules {
    var screen: (PairingInput) -> PairingScreen = { input ->
        PairingScreen(null, input.readable, input.readable, false, null, null, input.paired, false)
    }
    var tap: (PairingInput) -> PairingStep = { if (it.paired) PairingStep.Ask else PairingStep.Start }
    val inputs = mutableListOf<PairingInput>()

    override fun screen(input: PairingInput): PairingScreen {
        inputs += input
        return screen.invoke(input)
    }

    override fun tap(input: PairingInput) = tap.invoke(input)

    override fun confirm(input: PairingInput) =
        if (input.progress is PairingProgress.Confirming) PairingStep.Start else PairingStep.Nothing
}

class PairingModelTest {
    private val summary = InvitationSummary(
        listOf(HostEndpoint(byteArrayOf(10, 0, 2, 2), 1)),
        listOf("10.0.2.2:1"),
        ByteArray(32),
        "01020304 05060708",
    )
    private fun words(state: PairingState) = state.note?.words?.plain()

    private fun facts(text: String = "good", progress: PairingProgress = PairingProgress.Idle, paired: String? = null) =
        PairingFacts(text, progress, true, LinkState.Connected, paired)

    /** What is drawn is what the rules say, said in the words of each message. */
    @Test
    fun the_state_is_the_screen_the_rules_give() {
        val rules = ScriptedRules()
        rules.screen = {
            PairingScreen(
                line = PairingLine(PairingNote.KEY_DIFFERS, PairingTone.BAD),
                host = true,
                canPair = false,
                waiting = true,
                code = "123456",
                question = PairingQuestion(PairingNote.REPLACE_QUESTION, PairingNote.REPLACE_CONFIRM, PairingNote.REPLACE_CANCEL),
                connected = true,
                settings = true,
            )
        }
        val state = pairingState(facts(paired = "10.0.2.2:1"), summary, FakeSaid(), rules)
        assertEquals("pairing:KEY_DIFFERS", words(state))
        assertEquals(PairingTone.BAD, state.note!!.tone)
        assertEquals("10.0.2.2:1", state.host!!.addresses)
        assertEquals("01020304 05060708", state.host.keyStart)
        assertFalse(state.canPair)
        assertEquals("pairing:WAITING", state.waiting!!.plain())
        assertEquals("123456", state.code!!.digits)
        assertEquals("pairing:REPLACE_QUESTION", state.question!!.ask.plain())
        assertEquals("pairing:REPLACE_CONFIRM", state.question.confirm.plain())
        assertEquals("pairing:REPLACE_CANCEL", state.question.cancel.plain())
        assertEquals("link:Connected", state.connected!!.status.plain())
        assertEquals("10.0.2.2:1", state.connected.address)
    }

    /** What the rules do not show is not drawn, even where the platform holds it. */
    @Test
    fun what_the_rules_leave_out_is_not_drawn() {
        val rules = ScriptedRules()
        rules.screen = { PairingScreen(null, false, false, false, null, null, false, false) }
        val state = pairingState(facts(paired = "10.0.2.2:1"), summary, FakeSaid(), rules)
        assertNull(state.host)
        assertNull(state.note)
        assertNull(state.waiting)
        assertNull(state.code)
        assertNull(state.question)
        assertNull(state.connected)
    }

    /** The rules are told what the platform knows: the text, the invitation's reading, the progress, the lock and the pairing held. */
    @Test
    fun the_rules_are_given_the_facts() {
        val input = inputOf(facts(text = "  ", paired = "a"), null)
        assertEquals(PairingInput(typed = false, readable = false, progress = PairingProgress.Idle, secureLock = true, paired = true), input)
        val read = inputOf(facts(text = "good"), summary)
        assertTrue(read.typed && read.readable && !read.paired)
    }

    /** Each way a pairing ends has the ending the presenter names. */
    @Test
    fun each_result_has_its_own_ending() {
        val record = PairingRecord("a", ByteArray(32), null, "k")
        val expected = listOf(
            PairingResult.Paired(record) to PairingEnding.PAIRED,
            PairingResult.Refused to PairingEnding.REFUSED,
            PairingResult.KeyDiffers to PairingEnding.KEY_DIFFERS,
            PairingResult.NoSecureLock to PairingEnding.NO_SECURE_LOCK,
            PairingResult.InvitationUnreadable to PairingEnding.INVITATION_UNREADABLE,
            PairingResult.NoRoute to PairingEnding.NO_ROUTE,
            PairingResult.NotAccepted to PairingEnding.NOT_ACCEPTED,
            PairingResult.LocalNetworkDenied to PairingEnding.LOCAL_NETWORK_DENIED,
            PairingResult.KeyUnavailable to PairingEnding.KEY_UNAVAILABLE,
            PairingResult.Failed to PairingEnding.FAILED,
        )
        for ((result, ending) in expected) assertEquals("$result", ending, endingOf(result))
        // The one ending no pairing has is the connection's own, for a computer that ended it before the handshake.
        assertEquals(PairingEnding.entries.toSet() - PairingEnding.CLOSED_BEFORE_HANDSHAKE, expected.map { it.second }.toSet())
    }

    private class Network(var granted: Boolean, var answer: Boolean) : LocalNetworkAccess {
        var asked = 0

        override fun granted() = granted

        override suspend fun request(): Boolean {
            asked++
            return answer
        }
    }

    /** Holds each coroutine until [runAll], as a thread pool does between a tap and the work it starts. */
    private class Queued : CoroutineDispatcher() {
        val tasks = mutableListOf<Runnable>()

        override fun dispatch(context: CoroutineContext, block: Runnable) {
            tasks += block
        }

        fun runAll() {
            while (tasks.isNotEmpty()) tasks.removeAt(0).run()
        }
    }

    private class Harness(
        val network: Network = Network(granted = true, answer = true),
        var lock: Boolean = true,
        val result: CompletableDeferred<PairingResult> = CompletableDeferred(),
        val dispatcher: CoroutineDispatcher = Dispatchers.Unconfined,
        val fails: Boolean = false,
        val pairedFails: Boolean = false,
        var address: String? = null,
    ) {
        val rules = ScriptedRules()
        val crashes = mutableListOf<Throwable>()
        var paired = 0
        val link = MutableStateFlow<LinkState>(LinkState.NotPaired)
        val summary = InvitationSummary(listOf(HostEndpoint(byteArrayOf(10, 0, 2, 2), 1)), listOf("10.0.2.2:1"), ByteArray(32), "00000000 00000000")
        val pairedWith = mutableListOf<String>()
        val workspaces = mutableListOf<String>()
        var opened = 0
        val model = PairingModel(
            said = FakeSaid(),
            rules = rules,
            read = { if (it == "good") summary else null },
            pairWith = { text, workspace, onCode ->
                pairedWith += text
                workspaces += workspace
                if (fails) error("the pairing broke")
                onCode("654321")
                result.await()
            },
            security = { lock },
            localNetwork = network,
            pairedAddress = { address },
            keptWorkspace = { "/kept" },
            openSettings = { opened++ },
            onPaired = {
                paired++
                if (pairedFails) error("the link was let go of")
            },
            scope = CoroutineScope(dispatcher + CoroutineExceptionHandler { _, failure -> crashes += failure }),
            link = link,
        )
    }

    /** The person's tap starts the pairing where the rules say start, shows the code while the host waits, and tells the link once paired. */
    @Test
    fun a_tap_pairs_on_the_start_step_and_tells_the_link_once_paired() {
        val h = Harness()
        h.model.typed("good")
        h.model.pair()
        assertEquals(listOf("good"), h.pairedWith)
        assertTrue(h.rules.inputs.any { it.progress == PairingProgress.Pairing("654321") })
        h.result.complete(PairingResult.Paired(PairingRecord("10.0.2.2:1", ByteArray(32), null, "k")))
        assertEquals(PairingProgress.Ended(PairingEnding.PAIRED), h.rules.inputs.last().progress)
        assertEquals(1, h.paired)
    }

    /** The folder the person types is passed to the pairing, trimmed, and a phone that holds one starts with it in the field. */
    @Test
    fun the_hosts_folder_is_typed_and_kept_with_the_pairing() {
        val h = Harness()
        assertEquals("/kept", h.model.state.value.workspace)
        h.model.typed("good")
        h.model.typedWorkspace("  /work/shop ")
        assertEquals("  /work/shop ", h.model.state.value.workspace)
        h.model.pair()
        assertEquals(listOf("/work/shop"), h.workspaces)
    }

    /** The settings are offered where the rules say they put the line right, and choosing them opens the phone's settings. */
    @Test
    fun the_settings_are_offered_where_the_rules_offer_them() {
        val h = Harness()
        assertNull(h.model.state.value.settings)
        h.rules.screen = { PairingScreen(PairingLine(PairingNote.NO_SECURE_LOCK, PairingTone.BAD), false, false, false, null, null, false, true) }
        h.model.typed("x")
        assertEquals("label:OPEN_SETTINGS", h.model.state.value.settings!!.plain())
        h.model.settings()
        assertEquals(1, h.opened)
    }

    /** A pairing is held and the person is asked: nothing is paired until they say yes, and no leaves it as it was. */
    @Test
    fun a_held_pairing_is_replaced_only_after_a_yes() {
        val h = Harness(address = "10.0.2.2:9")
        h.model.typed("good")
        h.model.pair()
        assertTrue(h.pairedWith.isEmpty())
        assertEquals(PairingProgress.Confirming, h.rules.inputs.last().progress)
        h.model.keep()
        assertTrue(h.pairedWith.isEmpty())
        assertEquals(PairingProgress.Idle, h.rules.inputs.last().progress)
        h.model.pair()
        h.model.replace()
        assertEquals(listOf("good"), h.pairedWith)
        assertEquals(0, h.paired)
    }

    /** Typing while the question shows is not an answer: the question goes, and a later yes replaces nothing. */
    @Test
    fun typing_while_the_question_waits_dismisses_it() {
        val h = Harness(address = "10.0.2.2:9")
        h.model.typed("good")
        h.model.pair()
        assertEquals(PairingProgress.Confirming, h.rules.inputs.last().progress)
        h.model.typed("other")
        assertEquals(PairingProgress.Idle, h.rules.inputs.last().progress)
        assertNull(h.model.state.value.question)
        h.model.replace()
        assertTrue(h.pairedWith.isEmpty())
    }

    /** A yes where no question waits, and a no where none waits, start and change nothing. */
    @Test
    fun an_answer_with_no_question_waiting_does_nothing() {
        val h = Harness(address = "10.0.2.2:9")
        h.model.typed("good")
        h.model.replace()
        h.model.keep()
        assertTrue(h.pairedWith.isEmpty())
        assertEquals(PairingProgress.Idle, h.rules.inputs.last().progress)
    }

    /** A step that ends the tap ends the pairing there, with nothing asked of the platform. */
    @Test
    fun an_end_step_ends_the_pairing_and_asks_nothing() {
        val h = Harness(lock = false)
        h.rules.tap = { PairingStep.End(PairingEnding.NO_SECURE_LOCK) }
        h.model.typed("good")
        h.model.pair()
        assertTrue(h.pairedWith.isEmpty())
        assertEquals(0, h.network.asked)
        assertEquals(PairingProgress.Ended(PairingEnding.NO_SECURE_LOCK), h.rules.inputs.last().progress)
        h.lock = true
        h.model.refresh()
        assertEquals(PairingProgress.Idle, h.rules.inputs.last().progress)
    }

    /** The local network permission is asked for once, before anything is opened, and a refusal ends the pairing. */
    @Test
    fun a_missing_local_network_permission_is_asked_for_and_a_refusal_ends_it() {
        val denied = Harness(network = Network(granted = false, answer = false))
        denied.model.typed("good")
        denied.model.pair()
        assertEquals(1, denied.network.asked)
        assertTrue(denied.pairedWith.isEmpty())
        assertEquals(PairingProgress.Ended(PairingEnding.LOCAL_NETWORK_DENIED), denied.rules.inputs.last().progress)
        val allowed = Harness(network = Network(granted = false, answer = true))
        allowed.model.typed("good")
        allowed.model.pair()
        assertEquals(listOf("good"), allowed.pairedWith)
    }

    /** A second tap before the first one's work has started, as on a thread pool, starts nothing. */
    @Test
    fun a_second_tap_before_the_work_starts_starts_nothing() {
        val queued = Queued()
        val h = Harness(dispatcher = queued)
        h.rules.tap = { if (it.progress is PairingProgress.Idle) PairingStep.Start else PairingStep.Nothing }
        h.model.typed("good")
        h.model.pair()
        h.model.pair()
        queued.runAll()
        assertEquals(listOf("good"), h.pairedWith)
    }

    /** Typing while a pairing waits changes nothing. */
    @Test
    fun typing_while_a_pairing_waits_changes_nothing() {
        val h = Harness()
        h.model.typed("good")
        h.model.pair()
        h.model.typed("other")
        assertEquals("good", h.model.state.value.text)
        assertNotNull(h.rules.inputs.last().progress as? PairingProgress.Pairing)
    }

    /** A pairing that throws ends as a failure, not as a crash. */
    @Test
    fun a_pairing_that_throws_ends_as_a_failure() {
        val h = Harness(fails = true)
        h.model.typed("good")
        h.model.pair()
        assertEquals(PairingProgress.Ended(PairingEnding.FAILED), h.rules.inputs.last().progress)
        assertEquals(0, h.paired)
    }

    /** A link that cannot be told does not turn a pairing that worked into a crash. */
    @Test
    fun a_link_that_cannot_be_told_does_not_undo_a_pairing() {
        val h = Harness(pairedFails = true)
        h.model.typed("good")
        h.model.pair()
        h.result.complete(PairingResult.Paired(PairingRecord("10.0.2.2:1", ByteArray(32), null, "k")))
        assertEquals(PairingProgress.Ended(PairingEnding.PAIRED), h.rules.inputs.last().progress)
        assertEquals(1, h.paired)
        assertTrue(h.crashes.toString(), h.crashes.isEmpty())
    }
}
