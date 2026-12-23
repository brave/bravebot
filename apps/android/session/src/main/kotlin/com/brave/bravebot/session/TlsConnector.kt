// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.session

import com.brave.bravebot.core.AttemptPort
import com.brave.bravebot.core.ConnectionPort
import com.brave.bravebot.core.HostEndpoint
import com.brave.bravebot.core.LinePort
import com.brave.bravebot.core.OpenFailure
import com.brave.bravebot.core.OpenFailureKind
import com.brave.bravebot.core.OpenedLine
import com.brave.bravebot.core.PairingOpener
import com.brave.bravebot.core.PhoneIdentity
import com.brave.bravebot.core.TlsExporter
import java.io.EOFException
import java.io.IOException
import java.net.InetAddress
import java.net.ConnectException
import java.net.InetSocketAddress
import java.net.NoRouteToHostException
import java.net.Socket
import java.net.SocketException
import java.net.SocketTimeoutException
import java.net.UnknownHostException
import java.nio.charset.StandardCharsets
import java.security.cert.CertificateException
import java.util.concurrent.Executor
import java.util.concurrent.RejectedExecutionException
import javax.net.ssl.SSLContext
import javax.net.ssl.SSLException
import javax.net.ssl.SSLProtocolException
import javax.net.ssl.SSLSocket

/** How long each step of a connection may take, in milliseconds. */
class Limits(val connectMillis: Int = 10_000, val handshakeMillis: Int = 10_000)

/**
 * The one place the app opens a socket. It connects to the host with TLS 1.3 only, presents the
 * phone's identity as the client certificate, and accepts the host only where the core says its
 * certificate holds the pinned key. A connection is made for a link's attempt ([connect]) or for a
 * pairing ([open]); both end the same ways, and each way an attempt ends before the handshake is
 * reported to the core as a failure.
 *
 * Reads run on a thread of [workers], and what is read, and the end of the connection, are passed
 * to the core on [serial], which is the queue the core's deadlines run on, so they run one at a
 * time with each other.
 *
 * @param identity the phone's identity for the link's attempts, or none where its key is gone.
 * @param outcome told how each of the link's attempts ended: why it failed before its handshake
 * completed, or none once it connected, so the screen can say why the phone does not reach its host.
 */
class TlsConnector(
    private val identity: () -> PhoneIdentity?,
    private val exporter: TlsExporter,
    private val serial: Executor,
    private val workers: Executor,
    private val limits: Limits = Limits(),
    private val outcome: (OpenFailureKind?) -> Unit = {},
) : PairingOpener {
    /** Connects for one attempt of the link and returns at once. */
    fun connect(address: HostEndpoint, attempt: AttemptPort) {
        workers.execute {
            val held = try {
                identity()
            } catch (failure: Exception) {
                // Not the network's doing, so an earlier attempt's failure is not left to be told for this one.
                outcome(null)
                attempt.failed("the phone's key could not be read: ${failure.javaClass.simpleName}")
                return@execute
            }
            if (held == null) {
                outcome(null)
                attempt.failed("the phone's key is not held")
                return@execute
            }
            val shaken = try {
                handshake(address, held, attempt::checkHost)
            } catch (failure: OpenFailure) {
                outcome(failure.kind)
                attempt.failed("${failure.kind}: ${failure.detail}")
                return@execute
            }
            outcome(null)
            val line = SocketLine(shaken.socket)
            val connection = attempt.connected(line)
            if (connection == null) {
                line.closeConnection()
                return@execute
            }
            read(shaken.socket, connection)
        }
    }

    /** Connects for a pairing. Blocks until the handshake completes or fails. */
    override fun open(address: HostEndpoint, identity: PhoneIdentity, hostMatches: (ByteArray) -> Boolean): OpenedLine {
        val shaken = handshake(address, identity, hostMatches)
        val value = try {
            exporter.export(shaken.socket)
        } catch (failure: Exception) {
            closeQuietly(shaken.socket)
            throw OpenFailure(OpenFailureKind.Handshake, "the exporter value is not given: ${failure.javaClass.simpleName}")
        }
        return PairingLine(shaken.socket, shaken.hostCertificate, value)
    }

    private class Shaken(val socket: SSLSocket, val hostCertificate: ByteArray)

    private fun handshake(address: HostEndpoint, identity: PhoneIdentity, hostMatches: (ByteArray) -> Boolean): Shaken {
        val host = try {
            InetAddress.getByAddress(address.ip)
        } catch (_: UnknownHostException) {
            throw OpenFailure(OpenFailureKind.Handshake, "the address is not 4 or 16 bytes")
        }
        val port = address.port
        val trust = PinnedTrust(hostMatches)
        val raw = Socket()
        var tls: SSLSocket? = null
        var connected = false
        try {
            raw.connect(InetSocketAddress(host, port), limits.connectMillis)
            connected = true
            val context = SSLContext.getInstance("TLSv1.3")
            context.init(arrayOf(PhoneKeyManager(identity)), arrayOf(trust), null)
            tls = context.socketFactory.createSocket(raw, host.hostAddress, port, true) as SSLSocket
            tls.enabledProtocols = arrayOf("TLSv1.3")
            tls.soTimeout = limits.handshakeMillis
            tls.startHandshake()
            tls.soTimeout = 0
            return Shaken(tls, trust.hostCertificate ?: throw OpenFailure(OpenFailureKind.Handshake, "the host sent no certificate"))
        } catch (failure: Exception) {
            closeQuietly(tls ?: raw)
            if (failure is OpenFailure) throw failure
            // A host whose key the core refused ends the handshake, and the platform reports that as any failure of it.
            if (trust.refusedHost) throw OpenFailure(OpenFailureKind.KeyDiffers, "the host's key is not the pinned one")
            throw OpenFailure(kindOf(failure, connected), "${failure.javaClass.simpleName}: ${failure.message.orEmpty().take(MAX_DETAIL)}")
        }
    }

    /** Reads until the connection ends, passing each read and then the end to the core on the serial queue. */
    private fun read(socket: SSLSocket, connection: ConnectionPort) {
        val buffer = ByteArray(READ_SIZE)
        val detail = try {
            val input = socket.inputStream
            while (true) {
                val count = input.read(buffer)
                if (count < 0) break
                val bytes = buffer.copyOf(count)
                post { connection.receive(bytes) }
            }
            "the host closed the connection"
        } catch (failure: IOException) {
            "the connection ended: ${failure.javaClass.simpleName}"
        }
        closeQuietly(socket)
        post { connection.transportClosed(detail) }
    }

    /** Runs [task] on the serial queue, or drops it where the queue is shut down, as the app closes. */
    private fun post(task: () -> Unit) {
        try {
            serial.execute(task)
        } catch (_: RejectedExecutionException) {
        }
    }

    private inner class PairingLine(
        private val socket: SSLSocket,
        override val hostCertificate: ByteArray,
        override val exporter: ByteArray,
    ) : OpenedLine {
        override val line: LinePort = SocketLine(socket)

        override fun startReading(connection: ConnectionPort) {
            workers.execute { read(socket, connection) }
        }

        override fun close() = closeQuietly(socket)
    }

    /** The lines of a connected socket. */
    private class SocketLine(private val socket: SSLSocket) : LinePort {
        private val writing = Any()

        override fun writeLine(line: String) {
            val bytes = (line + "\n").toByteArray(StandardCharsets.UTF_8)
            synchronized(writing) {
                val out = socket.outputStream
                out.write(bytes)
                out.flush()
            }
        }

        override fun closeConnection() = closeQuietly(socket)
    }

    internal companion object {
        const val READ_SIZE = 8192
        const val MAX_DETAIL = 120

        fun closeQuietly(socket: Socket) {
            try {
                socket.close()
            } catch (_: IOException) {
            }
        }

        /** What a ConnectException says when the network or the route, and not the host, is why there was no connection. */
        private val NETWORK_WORDS = listOf("unreachable", "timed out", "ETIMEDOUT", "EHOSTUNREACH", "ENETUNREACH", "No route to host")

        /**
         * Where a failure leaves the connection: a protocol or certificate refusal is the handshake, a
         * wait that ran out before the host was reached is the network, and once the host was
         * reached, silence from it is a host that did not accept the connection.
         */
        internal fun kindOf(failure: Exception, connected: Boolean = false): OpenFailureKind {
            var cause: Throwable? = failure
            while (cause != null) {
                if (cause is SSLProtocolException || cause is CertificateException) return OpenFailureKind.Handshake
                cause = cause.cause?.takeIf { it !== cause }
            }
            if (failure is SSLException && failure.message.orEmpty().contains("alert", ignoreCase = true)) return OpenFailureKind.Handshake
            // No answer in time, or no route, is the network. A refusal, a reset or a close is the host.
            if (failure is SocketTimeoutException) return if (connected) OpenFailureKind.NotAccepted else OpenFailureKind.Unreachable
            if (failure is NoRouteToHostException) return OpenFailureKind.Unreachable
            if (failure is ConnectException) {
                // A connect with a limit that fails after it began is raised from the platform as a ConnectException
                // whose message ends in the errno's own words, such as "isConnected failed: EHOSTUNREACH (No route to host)".
                val why = failure.message.orEmpty()
                val network = NETWORK_WORDS.any { why.contains(it, ignoreCase = true) }
                return if (network) OpenFailureKind.Unreachable else OpenFailureKind.NotAccepted
            }
            if (failure is SocketException || failure is EOFException || failure is SSLException) return OpenFailureKind.NotAccepted
            return OpenFailureKind.Unreachable
        }
    }
}
