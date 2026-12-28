// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.core

/** An address and a port as the core parsed them: the bytes of the IP address, 4 or 16, and the port. */
class HostEndpoint(val ip: ByteArray, val port: Int) {
    override fun equals(other: Any?) = other is HostEndpoint && ip.contentEquals(other.ip) && port == other.port

    override fun hashCode() = ip.contentHashCode() * 31 + port
}

/**
 * What an invitation names, shown before the phone connects. [addressTexts] and [hostKeyStart] are
 * said by the core, as the host says them, for the person to compare with what the host shows.
 */
class InvitationSummary(
    val addresses: List<HostEndpoint>,
    val addressTexts: List<String>,
    val hostKeyHash: ByteArray,
    val hostKeyStart: String,
)

/** How a pairing ended. */
sealed interface PairingResult {
    data class Paired(val record: PairingRecord) : PairingResult

    /** The host refused the pairing, or ended it. It shows the reason where the person typed `pair`. */
    data object Refused : PairingResult

    /** The host's key is not the one the invitation names. Nothing was sent. */
    data object KeyDiffers : PairingResult

    data object NoSecureLock : PairingResult

    data object InvitationUnreadable : PairingResult

    /** The phone found no route to the host, or the host did not answer in time. */
    data object NoRoute : PairingResult

    /** The host refused, reset or closed the connection before the handshake. */
    data object NotAccepted : PairingResult

    data object LocalNetworkDenied : PairingResult

    data object KeyUnavailable : PairingResult

    data object Failed : PairingResult
}

/** What a pairing in progress holds. */
interface PairingAttempt {
    /** The six digits the person types on the host. */
    val code: String

    /** Waits for the host's answer and returns the record it kept. Throws where the host refused or the connection ended. */
    suspend fun paired(): PairingRecord

    /** The connection the pairing writes and reads on. */
    val connection: ConnectionPort
}

/** The core's pairing, as the procedure calls it. */
interface PairingProtocol {
    fun read(text: String): InvitationSummary?

    fun certificates(): CertificateBuilder

    fun hostMatches(certificate: ByteArray, pin: ByteArray): Boolean

    /** Asks to pair, as the first line of the connection [opened] holds. Throws where the core refuses. */
    fun begin(text: String, address: HostEndpoint, identity: PhoneIdentity, opened: OpenedLine): PairingAttempt
}

/**
 * Pairs the phone with a host, in this order: the lock screen, the invitation, a new key, the
 * connection (which goes on only if the host's key is the one the invitation names), the pairing's
 * first line, and the person typing the code on the host. Nothing is opened before the lock screen
 * and the invitation are accepted, and no line is written to a host whose key differs.
 */
class PairingProcedure(
    private val lock: SecureLockPolicy,
    private val identities: IdentityStore,
    private val opener: PairingOpener,
    private val protocol: PairingProtocol,
) {
    suspend fun pair(invitationText: String, onCode: (String) -> Unit): PairingResult {
        if (!lock.mayPair()) return PairingResult.NoSecureLock
        val invitation = protocol.read(invitationText) ?: return PairingResult.InvitationUnreadable
        val identity = try {
            identities.create(protocol.certificates())
        } catch (_: KeyRefused) {
            return PairingResult.KeyUnavailable
        }
        var result: PairingResult = PairingResult.NoRoute
        try {
            for (address in invitation.addresses) {
                result = pairAt(address, invitationText, invitation, identity, onCode)
                if (result != PairingResult.NoRoute && result != PairingResult.NotAccepted) break
            }
        } finally {
            if (result is PairingResult.Paired) {
                identities.forgetAllBut(identity.alias)
            } else {
                identities.forget(identity.alias)
            }
        }
        return result
    }

    private suspend fun pairAt(
        address: HostEndpoint,
        text: String,
        invitation: InvitationSummary,
        identity: PhoneIdentity,
        onCode: (String) -> Unit,
    ): PairingResult {
        val opened = try {
            opener.open(address, identity) { certificate -> protocol.hostMatches(certificate, invitation.hostKeyHash) }
        } catch (failure: OpenFailure) {
            return when (failure.kind) {
                OpenFailureKind.KeyDiffers -> PairingResult.KeyDiffers
                OpenFailureKind.Unreachable -> PairingResult.NoRoute
                OpenFailureKind.NotAccepted -> PairingResult.NotAccepted
                OpenFailureKind.LocalNetworkDenied -> PairingResult.LocalNetworkDenied
                OpenFailureKind.Handshake -> PairingResult.Failed
            }
        }
        opened.use {
            val attempt = try {
                protocol.begin(text, address, identity, opened)
            } catch (_: Exception) {
                return PairingResult.Failed
            }
            opened.startReading(attempt.connection)
            onCode(attempt.code)
            return try {
                PairingResult.Paired(attempt.paired())
            } catch (cancelled: kotlin.coroutines.cancellation.CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                PairingResult.Refused
            }
        }
    }
}
