// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.core

import java.io.IOException
import javax.net.ssl.SSLSocket

/**
 * The shapes the Rust client's connection objects have, as plain interfaces, so the code that opens
 * a connection can be tested without the Rust library. The bindings' own objects are joined to
 * these by small adapters.
 */

/** One attempt of the link to connect, as the connector sees it. */
interface AttemptPort {
    /** Whether the host's certificate holds the pinned key. */
    fun checkHost(certificate: ByteArray): Boolean

    /** The handshake completed. Returns where to pass what is read, or none for an attempt that is over. */
    fun connected(line: LinePort): ConnectionPort?

    /** The attempt ended before its handshake completed, or the handshake was refused. */
    fun failed(detail: String)
}

/** Where what the connection reads goes. Both are called one at a time, on the serial queue. */
interface ConnectionPort {
    fun receive(bytes: ByteArray)

    fun transportClosed(detail: String)
}

/** The connection's lines. */
interface LinePort {
    /** Writes [line] and a newline. Throws where the line was not written. */
    @Throws(IOException::class)
    fun writeLine(line: String)

    /** Closes the connection and returns at once. It does nothing for one that already ended. */
    fun closeConnection()
}

/** Gives the core the TLS exporter value of a connected socket. */
fun interface TlsExporter {
    /** The 32 bytes both ends took from this connection's TLS session. */
    fun export(socket: SSLSocket): ByteArray
}

/** How a connection failed before it could be used. */
enum class OpenFailureKind {
    /** The host's key is not the pinned one. */
    KeyDiffers,

    /** No route was found to the host, or it did not answer in time. */
    Unreachable,

    /** The host refused the connection, reset it or closed it before the handshake. */
    NotAccepted,

    /** The platform's TLS stack refused to go on, for a reason other than the pin. */
    Handshake,

    /** The app may not reach the local network. */
    LocalNetworkDenied,
}

class OpenFailure(val kind: OpenFailureKind, val detail: String) : Exception(detail)

/** A connection made for a pairing, which is read until it ends. */
interface OpenedLine : AutoCloseable {
    val hostCertificate: ByteArray

    /** The exporter value of this connection. */
    val exporter: ByteArray

    val line: LinePort

    /** Starts reading, passing what is read to [connection] on the serial queue. */
    fun startReading(connection: ConnectionPort)
}

/** Opens a TLS connection for a pairing. */
fun interface PairingOpener {
    /** Throws [OpenFailure]. [hostMatches] is asked with the host's certificate and says whether to go on. */
    fun open(address: HostEndpoint, identity: PhoneIdentity, hostMatches: (ByteArray) -> Boolean): OpenedLine
}
