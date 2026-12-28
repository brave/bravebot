// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.session

import com.brave.bravebot.core.AttemptPort
import com.brave.bravebot.core.CertificateBuilder
import com.brave.bravebot.core.HostEndpoint
import com.brave.bravebot.core.ConnectionPort
import com.brave.bravebot.core.InvitationSummary
import com.brave.bravebot.core.KeptStorage
import com.brave.bravebot.core.LinePort
import com.brave.bravebot.core.OpenedLine
import com.brave.bravebot.core.PairingAttempt
import com.brave.bravebot.core.PairingProtocol
import com.brave.bravebot.core.PairingRecord
import com.brave.bravebot.core.PendingSend
import com.brave.bravebot.core.PhoneIdentity
import com.brave.bravebot.core.StorageRefused
import java.io.IOException
import java.util.concurrent.Executor
import java.util.concurrent.RejectedExecutionException
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import uniffi.bravebot_session_bindings.Attempt
import uniffi.bravebot_session_bindings.BindingException
import uniffi.bravebot_session_bindings.ClientSettings
import uniffi.bravebot_session_bindings.Connection
import uniffi.bravebot_session_bindings.Connector
import uniffi.bravebot_session_bindings.HostAddress
import uniffi.bravebot_session_bindings.KeptSend
import uniffi.bravebot_session_bindings.LinkEvent
import uniffi.bravebot_session_bindings.LinkListener
import uniffi.bravebot_session_bindings.LinkState
import uniffi.bravebot_session_bindings.PairingDetails
import uniffi.bravebot_session_bindings.PairingFlow
import uniffi.bravebot_session_bindings.PinCheck
import uniffi.bravebot_session_bindings.PlatformException
import uniffi.bravebot_session_bindings.QueuedTask
import uniffi.bravebot_session_bindings.ReadQueue
import uniffi.bravebot_session_bindings.Signer
import uniffi.bravebot_session_bindings.Storage
import uniffi.bravebot_session_bindings.Transport
import uniffi.bravebot_session_bindings.checkPin
import uniffi.bravebot_session_bindings.phoneCertificate
import uniffi.bravebot_session_bindings.readInvitation
import uniffi.bravebot_session_bindings.PairingRecord as BoundPairingRecord

// The adapters that join the plain interfaces of :core to the objects the Rust library gives and
// asks for. Each converts values and nothing else.

/** Runs what the core posts on [serial], one at a time and in order. */
class ExecutorReadQueue(private val serial: Executor) : ReadQueue {
    override fun post(task: QueuedTask) {
        // A wait can fall due as the app shuts down; a task for a queue that is closed is dropped.
        try {
            serial.execute { task.run() }
        } catch (_: RejectedExecutionException) {
        }
    }
}

/** The core's storage over the kept records, refusing as the records do. */
class BindingsStorage(private val kept: KeptStorage) : Storage {
    override fun keepPairing(record: BoundPairingRecord) =
        refusing { kept.keepPairing(PairingRecord(record.address, record.pin, record.label, record.keyAlias)) }

    override fun pairing(): BoundPairingRecord? = refusing {
        kept.pairing()?.let { BoundPairingRecord(it.address, it.pin, it.label, it.keyAlias) }
    }

    override fun keepSend(send: KeptSend) =
        refusing { kept.keepSend(PendingSend(send.messageId, send.text, send.instance, send.session)) }

    override fun forgetSend(messageId: String) = refusing { kept.forgetSend(messageId) }

    override fun keptSends(): List<KeptSend> =
        refusing { kept.keptSends().map { KeptSend(it.messageId, it.text, it.instance, it.session) } }

    private fun <T> refusing(call: () -> T): T = try {
        call()
    } catch (refused: StorageRefused) {
        throw PlatformException.Failed(refused.message.orEmpty())
    }
}

private fun endpointOf(address: HostAddress) = HostEndpoint(address.ip, address.port.toInt())

private fun addressOf(endpoint: HostEndpoint) = HostAddress(endpoint.ip, endpoint.port.toUShort())

/** The core's connector over [tls]. */
class BindingsConnector(private val tls: TlsConnector) : Connector {
    override fun connect(address: HostAddress, attempt: Attempt) = tls.connect(endpointOf(address), AttemptAdapter(attempt))
}

private class AttemptAdapter(private val attempt: Attempt) : AttemptPort {
    override fun checkHost(certificate: ByteArray) = attempt.checkHost(certificate)

    override fun connected(line: LinePort): ConnectionPort? =
        attempt.connected(TransportAdapter(line))?.let(::ConnectionAdapter)

    override fun failed(detail: String) = attempt.failed(detail)
}

private class TransportAdapter(private val line: LinePort) : Transport {
    override fun writeLine(line: String) = try {
        this.line.writeLine(line)
    } catch (failure: IOException) {
        throw PlatformException.Failed("the line was not written: ${failure.javaClass.simpleName}")
    }

    override fun closeConnection() = line.closeConnection()
}

private class ConnectionAdapter(private val connection: Connection) : ConnectionPort {
    override fun receive(bytes: ByteArray) = connection.receive(bytes)

    override fun transportClosed(detail: String) = connection.transportClosed(detail)
}

/** The pairing, as the core does it: [storage] keeps the record, and [queue] runs its deadlines. */
class BindingsPairingProtocol(
    private val storage: Storage,
    private val queue: ReadQueue,
    private val label: String?,
) : PairingProtocol {
    override fun read(text: String): InvitationSummary? = try {
        readInvitation(text).use {
            InvitationSummary(it.addresses().map(::endpointOf), it.addressTexts(), it.host(), it.keyStart())
        }
    } catch (_: BindingException) {
        null
    }

    override fun certificates() = CertificateBuilder { point, signWith ->
        phoneCertificate(point, object : Signer {
            override fun sign(message: ByteArray): ByteArray? = signWith(message)
        })
    }

    override fun hostMatches(certificate: ByteArray, pin: ByteArray) = checkPin(certificate, pin) == PinCheck.MATCHES

    override fun begin(text: String, address: HostEndpoint, identity: PhoneIdentity, opened: OpenedLine): PairingAttempt {
        val details = PairingDetails(addressOf(address), opened.exporter, identity.chain.first().encoded, opened.hostCertificate, label, identity.alias)
        val flow = readInvitation(text).use {
            PairingFlow.begin(it, details, TransportAdapter(opened.line), storage, queue, SETTINGS)
        }
        return object : PairingAttempt {
            override val code: String = flow.code()
            override val connection: ConnectionPort = ConnectionAdapter(flow.connection())

            override suspend fun paired(): PairingRecord {
                val record = flow.paired()
                return PairingRecord(record.address, record.pin, record.label, record.keyAlias)
            }
        }
    }

    private companion object {
        // No deadline: the host ends the pairing window. A blank line goes out well inside the
        // host's silence limit, so a person who is slow to type the code is not cut off.
        val SETTINGS = ClientSettings(emptyList(), null, 15_000UL)
    }
}

/** The state of the phone's link, from the events the core tells. */
class LinkStatus : LinkListener {
    private val current = MutableStateFlow<LinkState>(LinkState.NotPaired)
    val state: StateFlow<LinkState> = current

    override fun onEvent(event: LinkEvent) {
        if (event is LinkEvent.State) current.value = event.state
    }

    override fun onDiagnostic(message: String) = Unit
}
