// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.session

import com.brave.bravebot.core.AttemptPort
import com.brave.bravebot.core.ConnectionPort
import com.brave.bravebot.core.LinePort
import com.brave.bravebot.core.OpenFailure
import com.brave.bravebot.core.OpenFailureKind
import com.brave.bravebot.core.OpenedLine
import com.brave.bravebot.core.PairingOpener
import com.brave.bravebot.core.PhoneIdentity
import com.brave.bravebot.core.TlsExporter
import java.io.IOException
import java.net.InetAddress
import java.net.InetSocketAddress
import java.net.Socket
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
 */
class TlsConnector(
    private val identity: () -> PhoneIdentity?,
    private val exporter: TlsExporter,
    private val serial: Executor,
    private val workers: Executor,
    private val limits: Limits = Limits(),
) : PairingOpener {
    /** Connects for one attempt of the link and returns at once. */
    fun connect(address: String, attempt: AttemptPort) {
        workers.execute {
            val held = try {
                identity()
            } catch (failure: Exception) {
                attempt.failed("the phone's key could not be read: ${failure.javaClass.simpleName}")
                return@execute
            }
            if (held == null) {
                attempt.failed("the phone's key is not held")
                return@execute
            }
            val shaken = try {
                handshake(address, held, attempt::checkHost)
            } catch (failure: OpenFailure) {
                attempt.failed("${failure.kind}: ${failure.detail}")
                return@execute
            }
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
    override fun open(address: String, identity: PhoneIdentity, hostMatches: (ByteArray) -> Boolean): OpenedLine {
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

    private fun handshake(address: String, identity: PhoneIdentity, hostMatches: (ByteArray) -> Boolean): Shaken {
        val (host, port) = split(address)
        val trust = PinnedTrust(hostMatches)
        val raw = Socket()
        var tls: SSLSocket? = null
        try {
            raw.connect(InetSocketAddress(host, port), limits.connectMillis)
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
            throw OpenFailure(kindOf(failure), "${failure.javaClass.simpleName}: ${failure.message.orEmpty().take(MAX_DETAIL)}")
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
        private const val OCTET = "(25[0-5]|2[0-4]\\d|1\\d\\d|[1-9]?\\d)"
        private val IPV4 = Regex("$OCTET(\\.$OCTET){3}")
        private val GROUP = Regex("[0-9a-fA-F]{1,4}")

        /** Whether [host] is an IPv6 address written out: hex groups, one `::` at most, 8 groups where there is none, and an IPv4 address as the last 2. */
        fun isIpv6(host: String): Boolean {
            if (host.count { it == ':' } < 2 || host.contains(":::")) return false
            val pieces = host.split("::")
            if (pieces.size > 2) return false
            var groups = 0
            for ((index, piece) in pieces.withIndex()) {
                if (piece.isEmpty()) continue
                val parts = piece.split(":")
                for ((at, part) in parts.withIndex()) {
                    val last = index == pieces.size - 1 && at == parts.size - 1
                    when {
                        GROUP.matches(part) -> groups += 1
                        last && IPV4.matches(part) -> groups += 2
                        else -> return false
                    }
                }
            }
            return if (pieces.size == 2) groups <= 7 else groups == 8
        }

        fun closeQuietly(socket: Socket) {
            try {
                socket.close()
            } catch (_: IOException) {
            }
        }

        /** The address and the port of `1.2.3.4:5` or `[::1]:5`. Only a numeric address is accepted, so no name is looked up. */
        fun split(address: String): Pair<InetAddress, Int> {
            val colon = address.lastIndexOf(':')
            val port = address.substring(colon + 1).toIntOrNull()
            val host = address.substring(0, maxOf(colon, 0)).removePrefix("[").removeSuffix("]")
            val bracketed = address.startsWith("[")
            val numeric = if (bracketed) isIpv6(host) else IPV4.matches(host)
            if (colon < 0 || port == null || port !in 1..65535 || !numeric) {
                throw OpenFailure(OpenFailureKind.Handshake, "the address is not an address and a port")
            }
            return try {
                InetAddress.getByName(host) to port
            } catch (_: java.net.UnknownHostException) {
                throw OpenFailure(OpenFailureKind.Handshake, "the address is not an address and a port")
            }
        }

        /** Where a failure leaves the connection: a protocol or certificate refusal is the handshake, anything else an end. */
        fun kindOf(failure: Exception): OpenFailureKind {
            var cause: Throwable? = failure
            while (cause != null) {
                if (cause is SSLProtocolException || cause is CertificateException) return OpenFailureKind.Handshake
                cause = cause.cause?.takeIf { it !== cause }
            }
            if (failure is SSLException && failure.message.orEmpty().contains("alert", ignoreCase = true)) return OpenFailureKind.Handshake
            return OpenFailureKind.Unreachable
        }
    }
}
