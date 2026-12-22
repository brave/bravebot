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
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineExceptionHandler
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlin.coroutines.CoroutineContext
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.bravebot_session_bindings.LinkState

class PairingModelTest {
    private val said = FakeSaid()
    private val invitation = "link-1"
    private val summary = InvitationSummary(listOf(HostEndpoint(byteArrayOf(-64, -88, 4, 35), 47811)), listOf("192.168.4.35:47811"), ByteArray(32) { (it + 1).toByte() }, "01020304 05060708")
    private fun read(text: String) = if (text == invitation) summary else null
    private fun words(state: PairingState) = state.note?.words?.plain()

    private fun input(
        text: String = "",
        progress: Progress = Progress.Idle,
        lock: Boolean = true,
        link: LinkState = LinkState.NotPaired,
        paired: String? = null,
    ) = PairingInput(text, progress, lock, link, paired)

    /** Before anything is typed the screen asks for the invitation and offers nothing. */
    @Test
    fun an_empty_screen_asks_for_the_invitation() {
        val state = pairingState(input(), said, ::read)
        assertEquals("pairing:INVITATION_LABEL", state.invitationLabel.plain())
        assertNull(state.host)
        assertNull(state.note)
        assertFalse(state.canPair)
    }

    /** An invitation that reads shows the host's address and the start of its key hash before any connection, and offers Pair. */
    @Test
    fun a_readable_invitation_shows_the_address_and_the_key_hash_start() {
        val state = pairingState(input(invitation), said, ::read)
        val host = state.host!!
        assertEquals("192.168.4.35:47811", host.addresses)
        assertEquals("01020304 05060708", host.keyStart)
        assertTrue(state.canPair)
        assertNull(state.note)
    }

    /** Text that is not an invitation is said to be one, shows no host and cannot be paired. */
    @Test
    fun an_unreadable_invitation_is_said_and_shows_no_host() {
        val state = pairingState(input("nonsense"), said, ::read)
        assertEquals("pairing:INVITATION_UNREADABLE", words(state))
        assertNull(state.host)
        assertFalse(state.canPair)
    }

    /** A phone with no secure lock screen is told so and cannot pair, even with a good invitation or a kept pairing. */
    @Test
    fun no_secure_lock_stops_pairing_and_hides_a_kept_pairing() {
        val state = pairingState(input(invitation, lock = false, link = LinkState.Connected, paired = "10.0.2.2:1"), said, ::read)
        assertEquals("pairing:NO_SECURE_LOCK", words(state))
        assertFalse(state.canPair)
        assertNull(state.connected)
    }

    /** While a pairing waits the screen shows its code and what it waits for, and cannot start another. */
    @Test
    fun a_pairing_shows_its_code_and_cannot_be_started_again() {
        val before = pairingState(input(invitation, Progress.Pairing(null)), said, ::read)
        assertEquals("pairing:WAITING", before.waiting!!.plain())
        assertNull(before.code)
        val state = pairingState(input(invitation, Progress.Pairing("123456")), said, ::read)
        assertEquals("123456", state.code!!.digits)
        assertEquals("pairing:CODE_INSTRUCTION", state.code.label.plain())
        assertFalse(state.canPair)
    }

    /** Each way a pairing ends is its own words, in the tone that says whether it worked. */
    @Test
    fun each_result_is_said_in_its_own_words() {
        val record = PairingRecord("192.168.4.35:47811", ByteArray(32), null, "k")
        val expected = listOf(
            PairingResult.Paired(record) to ("PAIRED" to NoteTone.Good),
            PairingResult.Refused to ("REFUSED" to NoteTone.Bad),
            PairingResult.KeyDiffers to ("KEY_DIFFERS" to NoteTone.Bad),
            PairingResult.NoSecureLock to ("NO_SECURE_LOCK" to NoteTone.Bad),
            PairingResult.InvitationUnreadable to ("INVITATION_UNREADABLE" to NoteTone.Bad),
            PairingResult.NoRoute to ("NO_ROUTE" to NoteTone.Bad),
            PairingResult.LocalNetworkDenied to ("LOCAL_NETWORK_DENIED" to NoteTone.Bad),
            PairingResult.KeyUnavailable to ("KEY_UNAVAILABLE" to NoteTone.Bad),
            PairingResult.Failed to ("FAILED" to NoteTone.Bad),
        )
        for ((result, say) in expected) {
            val note = pairingState(input(invitation, Progress.Ended(result)), said, ::read).note!!
            assertEquals("pairing:${say.first}", note.words.plain())
            assertEquals(say.first, say.second, note.tone)
        }
    }

    /** A paired phone shows the state of its link and the host's address. */
    @Test
    fun a_paired_phone_shows_its_link_and_the_host() {
        val state = pairingState(input(link = LinkState.Connected, paired = "192.168.4.35:47811"), said, ::read)
        val connected = state.connected!!
        assertEquals("link:Connected", connected.status.plain())
        assertEquals("192.168.4.35:47811", connected.address)
        assertNull(pairingState(input(), said, ::read).connected)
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
    ) {
        val crashes = mutableListOf<Throwable>()
        var codes = mutableListOf<String>()
        var paired = 0
        var address: String? = null
        val link = MutableStateFlow<LinkState>(LinkState.NotPaired)
        val summary = InvitationSummary(listOf(HostEndpoint(byteArrayOf(10, 0, 2, 2), 1)), listOf("10.0.2.2:1"), ByteArray(32), "00000000 00000000")
        val pairedWith = mutableListOf<String>()
        val model = PairingModel(
            said = FakeSaid(),
            read = { if (it == "good") summary else null },
            pairWith = { text, onCode ->
                pairedWith += text
                if (fails) error("the pairing broke")
                onCode("654321")
                result.await()
            },
            security = { lock },
            localNetwork = network,
            pairedAddress = { address },
            onPaired = {
                paired++
                if (pairedFails) error("the link was let go of")
            },
            scope = CoroutineScope(dispatcher + CoroutineExceptionHandler { _, failure -> crashes += failure }),
            link = link,
        )
    }

    /** The person's tap pairs, the code shows while the host waits, and the result is said and the link is told to connect. */
    @Test
    fun a_tap_pairs_and_tells_the_link_once_paired() {
        val h = Harness()
        h.model.typed("good")
        h.model.pair()
        assertEquals("654321", h.model.state.value.code!!.digits)
        assertEquals(listOf("good"), h.pairedWith)
        h.address = "10.0.2.2:1"
        h.result.complete(PairingResult.Paired(PairingRecord("10.0.2.2:1", ByteArray(32), null, "k")))
        assertEquals("pairing:PAIRED", words(h.model.state.value))
        assertEquals(1, h.paired)
        h.link.value = LinkState.Connected
        assertEquals("link:Connected", h.model.state.value.connected!!.status.plain())
    }

    /** A refused pairing does not tell the link anything, and typing again clears the answer. */
    @Test
    fun a_refused_pairing_tells_the_link_nothing() {
        val h = Harness()
        h.model.typed("good")
        h.model.pair()
        h.result.complete(PairingResult.Refused)
        assertEquals("pairing:REFUSED", words(h.model.state.value))
        assertEquals(0, h.paired)
        h.model.typed("good2")
        assertNull(h.model.state.value.note?.takeIf { it.words.plain() == "pairing:REFUSED" })
    }

    /** No secure lock pairs nothing: nothing is asked of the person, the platform or the host. */
    @Test
    fun a_tap_on_a_phone_with_no_secure_lock_opens_nothing() {
        val h = Harness(lock = false)
        h.model.typed("good")
        h.model.pair()
        assertEquals("pairing:NO_SECURE_LOCK", words(h.model.state.value))
        assertTrue(h.pairedWith.isEmpty())
        assertEquals(0, h.network.asked)
        h.lock = true
        h.model.refresh()
        assertNull(h.model.state.value.note)
    }

    /** An invitation that does not read pairs nothing. */
    @Test
    fun a_tap_with_an_unreadable_invitation_opens_nothing() {
        val h = Harness()
        h.model.typed("nonsense")
        h.model.pair()
        assertTrue(h.pairedWith.isEmpty())
        assertEquals("pairing:INVITATION_UNREADABLE", words(h.model.state.value))
    }

    /** A local network permission is asked for once, before anything is opened, and a refusal is said. */
    @Test
    fun a_missing_local_network_permission_is_asked_for_and_a_refusal_is_said() {
        val denied = Harness(network = Network(granted = false, answer = false))
        denied.model.typed("good")
        denied.model.pair()
        assertEquals(1, denied.network.asked)
        assertTrue(denied.pairedWith.isEmpty())
        assertEquals("pairing:LOCAL_NETWORK_DENIED", words(denied.model.state.value))
        val allowed = Harness(network = Network(granted = false, answer = true))
        allowed.model.typed("good")
        allowed.model.pair()
        assertEquals(listOf("good"), allowed.pairedWith)
    }

    /** A second tap while a pairing waits starts nothing, and typing then changes nothing. */
    @Test
    fun a_second_tap_while_pairing_starts_nothing() {
        val h = Harness()
        h.model.typed("good")
        h.model.pair()
        h.model.pair()
        h.model.typed("other")
        assertEquals(listOf("good"), h.pairedWith)
        assertEquals("good", h.model.state.value.text)
        assertNotNull(h.model.state.value.code)
    }

    /** A second tap before the first one's work has started, as on a thread pool, starts nothing. */
    @Test
    fun a_second_tap_before_the_work_starts_starts_nothing() {
        val queued = Queued()
        val h = Harness(dispatcher = queued)
        h.model.typed("good")
        h.model.pair()
        assertFalse(h.model.state.value.canPair)
        h.model.pair()
        queued.runAll()
        assertEquals(listOf("good"), h.pairedWith)
    }

    /** A pairing that throws ends as a failure the screen says, not as a crash. */
    @Test
    fun a_pairing_that_throws_is_said_as_a_failure() {
        val h = Harness(fails = true)
        h.model.typed("good")
        h.model.pair()
        assertEquals("pairing:FAILED", words(h.model.state.value))
        assertEquals(0, h.paired)
        assertTrue(h.model.state.value.canPair)
    }

    /** A link that was let go of as the pairing ended does not turn a pairing that worked into a crash. */
    @Test
    fun a_link_that_cannot_be_told_does_not_undo_a_pairing() {
        val h = Harness(pairedFails = true)
        h.model.typed("good")
        h.model.pair()
        h.result.complete(PairingResult.Paired(PairingRecord("10.0.2.2:1", ByteArray(32), null, "k")))
        assertEquals("pairing:PAIRED", words(h.model.state.value))
        assertEquals(1, h.paired)
        assertTrue(h.crashes.toString(), h.crashes.isEmpty())
    }
}
