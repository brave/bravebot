// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.core

import java.security.PrivateKey
import java.security.cert.X509Certificate
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

private fun ep(port: Int) = HostEndpoint(byteArrayOf(10, 0, 2, 2), port)

private class FakeIdentity(override val alias: String) : PhoneIdentity {
    override val holding = KeyHolding.TrustedEnvironment
    override val publicPoint = ByteArray(65)
    override val privateKey: PrivateKey get() = error("the key is not used")
    override val chain: List<X509Certificate> = emptyList()
}

private class FakeIdentities(private val refuse: Boolean = false) : IdentityStore {
    val made = mutableListOf<String>()
    val forgotten = mutableListOf<String>()
    val keptOnly = mutableListOf<String>()

    override fun create(certificates: CertificateBuilder): PhoneIdentity {
        if (refuse) throw KeyRefused("no key")
        return FakeIdentity("key-${made.size + 1}").also { made += it.alias }
    }

    override fun find(alias: String, certificates: CertificateBuilder): PhoneIdentity? = null

    override fun forget(alias: String) {
        forgotten += alias
    }

    override fun forgetAllBut(alias: String) {
        keptOnly += alias
    }
}

private class FakeOpened(val written: MutableList<String>) : OpenedLine {
    var closed = false
    var reading: ConnectionPort? = null
    override val hostCertificate = byteArrayOf(1, 2, 3)
    override val exporter = ByteArray(32)
    override val line = object : LinePort {
        override fun writeLine(line: String) {
            written += line
        }

        override fun closeConnection() {
            closed = true
        }
    }

    override fun startReading(connection: ConnectionPort) {
        reading = connection
    }

    override fun close() {
        closed = true
    }
}

private class FakeOpener(private val outcomes: List<Any>) : PairingOpener {
    val opened = mutableListOf<String>()
    val lines = mutableListOf<FakeOpened>()
    val written = mutableListOf<String>()

    override fun open(address: HostEndpoint, identity: PhoneIdentity, hostMatches: (ByteArray) -> Boolean): OpenedLine {
        opened += "${address.ip.joinToString(".") { (it.toInt() and 255).toString() }}:${address.port}"
        when (val outcome = outcomes[opened.size - 1]) {
            is OpenFailure -> throw outcome
            else -> {
                if (!hostMatches(byteArrayOf(1, 2, 3))) throw OpenFailure(OpenFailureKind.KeyDiffers, "differs")
                return FakeOpened(written).also { lines += it }
            }
        }
    }
}

private class FakeProtocol(
    private val summary: InvitationSummary? = InvitationSummary(listOf(ep(1), ep(2)), listOf("10.0.2.2:1", "10.0.2.2:2"), ByteArray(32), "00000000 00000000"),
    private val matches: Boolean = true,
    private val answer: () -> PairingRecord = { PairingRecord("10.0.2.2:1", ByteArray(32), null, "key-1") },
    private val beginFails: Boolean = false,
) : PairingProtocol {
    val checked = mutableListOf<ByteArray>()

    override fun read(text: String) = summary

    override fun certificates() = CertificateBuilder { _, _ -> ByteArray(0) }

    override fun hostMatches(certificate: ByteArray, pin: ByteArray): Boolean {
        checked += pin
        return matches
    }

    override fun begin(text: String, address: HostEndpoint, identity: PhoneIdentity, opened: OpenedLine): PairingAttempt {
        if (beginFails) error("the core refused")
        opened.line.writeLine("pair.begin for ${address.port}")
        return object : PairingAttempt {
            override val code = "123456"
            override val connection = object : ConnectionPort {
                override fun receive(bytes: ByteArray) = Unit

                override fun transportClosed(detail: String) = Unit
            }

            override suspend fun paired() = answer()
        }
    }
}

class PairingProcedureTest {
    private var locked = true
    private val identities = FakeIdentities()
    private fun procedure(opener: PairingOpener, protocol: PairingProtocol, store: IdentityStore = identities) =
        PairingProcedure(SecureLockPolicy { locked }, store, opener, protocol)

    private fun pair(procedure: PairingProcedure, codes: MutableList<String> = mutableListOf()) =
        runBlocking { procedure.pair("bravebot://pair?x", codes::add) }

    /** A phone with no secure lock opens nothing, makes no key and reads no invitation. */
    @Test
    fun no_secure_lock_stops_the_pairing_before_anything_is_made_or_opened() {
        locked = false
        val opener = FakeOpener(emptyList())
        assertEquals(PairingResult.NoSecureLock, pair(procedure(opener, FakeProtocol())))
        assertTrue(opener.opened.isEmpty())
        assertTrue(identities.made.isEmpty())
    }

    /** An invitation the core cannot read makes no key and opens nothing. */
    @Test
    fun an_unreadable_invitation_makes_no_key() {
        val opener = FakeOpener(emptyList())
        assertEquals(PairingResult.InvitationUnreadable, pair(procedure(opener, FakeProtocol(summary = null))))
        assertTrue(opener.opened.isEmpty() && identities.made.isEmpty())
    }

    /** A pairing shows its code, keeps the new key and drops the older ones. */
    @Test
    fun a_pairing_shows_the_code_and_keeps_only_its_key() {
        val opener = FakeOpener(listOf(Unit))
        val codes = mutableListOf<String>()
        val result = pair(procedure(opener, FakeProtocol()), codes)
        assertTrue(result is PairingResult.Paired)
        assertEquals(listOf("123456"), codes)
        assertEquals(listOf("pair.begin for 1"), opener.written)
        assertEquals(listOf("key-1"), identities.keptOnly)
        assertTrue(identities.forgotten.isEmpty())
        assertTrue(opener.lines.single().closed)
    }

    /** A host whose key is not the one the invitation names is told nothing, and the new key is dropped. */
    @Test
    fun a_host_with_another_key_is_sent_nothing() {
        val opener = FakeOpener(listOf(Unit))
        assertEquals(PairingResult.KeyDiffers, pair(procedure(opener, FakeProtocol(matches = false))))
        assertTrue(opener.written.isEmpty())
        assertEquals(listOf("key-1"), identities.forgotten)
        assertTrue(identities.keptOnly.isEmpty())
    }

    /** The next address of an invitation is tried when one cannot be reached, and a mismatch stops the search. */
    @Test
    fun the_next_address_is_tried_only_where_the_last_could_not_be_reached() {
        val unreachable = OpenFailure(OpenFailureKind.Unreachable, "refused")
        val second = FakeOpener(listOf(unreachable, Unit))
        assertTrue(pair(procedure(second, FakeProtocol())) is PairingResult.Paired)
        assertEquals(listOf("10.0.2.2:1", "10.0.2.2:2"), second.opened)
        val all = FakeOpener(listOf(unreachable, unreachable))
        assertEquals(PairingResult.NoRoute, pair(procedure(all, FakeProtocol())))
        assertEquals(2, all.opened.size)
        val refused = OpenFailure(OpenFailureKind.NotAccepted, "refused")
        val refusing = FakeOpener(listOf(refused, refused))
        assertEquals(PairingResult.NotAccepted, pair(procedure(refusing, FakeProtocol())))
        assertEquals(2, refusing.opened.size)
        val differs = FakeOpener(listOf(OpenFailure(OpenFailureKind.KeyDiffers, "differs"), Unit))
        assertEquals(PairingResult.KeyDiffers, pair(procedure(differs, FakeProtocol())))
        assertEquals(1, differs.opened.size)
    }

    /** Each way the connection fails is the result the screen says, and a key the platform will not make is its own. */
    @Test
    fun each_failure_to_open_and_each_refusal_of_a_key_is_its_own_result() {
        for ((kind, expected) in listOf(
            OpenFailureKind.LocalNetworkDenied to PairingResult.LocalNetworkDenied,
            OpenFailureKind.Handshake to PairingResult.Failed,
            OpenFailureKind.Unreachable to PairingResult.NoRoute,
            OpenFailureKind.NotAccepted to PairingResult.NotAccepted,
        )) {
            val opener = FakeOpener(listOf(OpenFailure(kind, "x"), OpenFailure(kind, "x")))
            assertEquals(kind.name, expected, pair(procedure(opener, FakeProtocol())))
        }
        assertEquals(PairingResult.KeyUnavailable, pair(procedure(FakeOpener(emptyList()), FakeProtocol(), FakeIdentities(refuse = true))))
    }

    /** A host that refuses or ends the pairing is a refusal, a core that will not begin is a failure, and both close the line. */
    @Test
    fun a_refused_pairing_and_a_pairing_the_core_will_not_begin_close_the_connection() {
        val refused = FakeOpener(listOf(Unit))
        assertEquals(PairingResult.Refused, pair(procedure(refused, FakeProtocol(answer = { error("refused") }))))
        assertTrue(refused.lines.single().closed)
        assertEquals(listOf("key-1"), identities.forgotten)
        val broken = FakeOpener(listOf(Unit))
        assertEquals(PairingResult.Failed, pair(procedure(broken, FakeProtocol(beginFails = true))))
        assertTrue(broken.lines.single().closed)
        assertFalse(broken.lines.single().reading != null)
    }

    /** The pin the host's certificate is held to is the invitation's hash, not anything the host sent. */
    @Test
    fun the_host_is_held_to_the_hash_the_invitation_names() {
        val pin = ByteArray(32) { 7 }
        val protocol = FakeProtocol(summary = InvitationSummary(listOf(ep(1)), listOf("10.0.2.2:1"), pin, "07070707 07070707"))
        pair(procedure(FakeOpener(listOf(Unit)), protocol))
        assertEquals(1, protocol.checked.size)
        assertTrue(protocol.checked.single().contentEquals(pin))
    }
}
