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
import java.net.ServerSocket
import java.net.Socket
import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executors
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import javax.net.ssl.SSLSocket
import org.junit.After
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

/** What an attempt of the link was told, in order. */
private class RecordingAttempt(private val matches: Boolean = true) : AttemptPort {
    val events = LinkedBlockingQueue<String>()
    val certificates = mutableListOf<ByteArray>()
    val received = LinkedBlockingQueue<ByteArray>()
    lateinit var line: LinePort

    override fun checkHost(certificate: ByteArray): Boolean {
        certificates += certificate
        return matches
    }

    override fun connected(line: LinePort): ConnectionPort {
        this.line = line
        events += "connected"
        return object : ConnectionPort {
            override fun receive(bytes: ByteArray) {
                received += bytes
            }

            override fun transportClosed(detail: String) {
                events += "closed: $detail"
            }
        }
    }

    override fun failed(detail: String) {
        events += "failed: $detail"
    }

    fun next(): String = events.poll(5, TimeUnit.SECONDS) ?: "nothing happened"
}

class TlsConnectorTest {
    private val phone = TestKey("phone")
    private val host = TestKey("host")
    private val serial = Executors.newSingleThreadExecutor()
    private val workers = Executors.newCachedThreadPool()
    private val closers = mutableListOf<AutoCloseable>()
    private val limits = Limits(connectMillis = 2_000, handshakeMillis = 500)

    @After
    fun tearDown() {
        closers.forEach { closer -> quietly { closer.close() } }
        serial.shutdownNow()
        workers.shutdownNow()
    }

    private fun connector(identity: TestKey? = phone) =
        TlsConnector({ identity }, { socket -> socket.session.id.copyOf(32) }, serial, workers, limits)

    private fun <T : AutoCloseable> own(closer: T): T = closer.also { closers += it }

    /** Serves each TLS connection with [serve] on a thread of its own, and returns the address. */
    private fun serve(protocols: Array<String> = arrayOf("TLSv1.3"), serve: (SSLSocket) -> Unit): String {
        val server = own(TestKey.server(host, protocols))
        Thread {
            while (!server.isClosed) {
                val client = try { server.accept() as SSLSocket } catch (_: Exception) { return@Thread }
                own(client)
                Thread { quietly { serve(client) } }.start()
            }
        }.start()
        return "127.0.0.1:${server.localPort}"
    }

    /** A host whose key matches the pin is connected to over TLS 1.3, with the phone's certificate as the client's. */
    @Test
    fun a_pinned_host_is_connected_to_with_the_phones_certificate() {
        val seen = LinkedBlockingQueue<Triple<String, ByteArray, String>>()
        val address = serve { client ->
            client.startHandshake()
            val line = client.inputStream.bufferedReader().readLine()
            seen += Triple(client.session.protocol, client.session.peerCertificates[0].encoded, line)
            client.outputStream.write("agent.ready\n".toByteArray())
            client.outputStream.flush()
        }
        val attempt = RecordingAttempt()
        connector().connect(address, attempt)
        assertEquals("connected", attempt.next())
        attempt.line.writeLine("hello")
        val (protocol, certificate, line) = seen.poll(5, TimeUnit.SECONDS)!!
        assertEquals("TLSv1.3", protocol)
        assertArrayEquals(phone.certificate, certificate)
        assertEquals("hello", line)
        assertArrayEquals(host.certificate, attempt.certificates.single())
        assertEquals("agent.ready\n", String(attempt.received.poll(5, TimeUnit.SECONDS)!!))
    }

    /** A host whose key the core says is not the pinned one ends the handshake, and nothing is connected. */
    @Test
    fun a_host_with_another_key_ends_the_handshake_and_is_never_connected() {
        val wrote = LinkedBlockingQueue<Boolean>()
        val address = serve { client ->
            quietly { client.startHandshake() }
            wrote += (try { client.inputStream.read() } catch (_: Exception) { -1 } >= 0)
        }
        val attempt = RecordingAttempt(matches = false)
        connector().connect(address, attempt)
        assertTrue(attempt.next().startsWith("failed: KeyDiffers"))
        assertNull(attempt.events.poll(300, TimeUnit.MILLISECONDS))
        assertEquals(false, wrote.poll(5, TimeUnit.SECONDS))
        assertArrayEquals(host.certificate, attempt.certificates.single())
    }

    /** Nothing listening is a failure of the attempt, with no connection. */
    @Test
    fun a_refused_connection_is_a_failed_attempt() {
        val attempt = RecordingAttempt()
        connector().connect("127.0.0.1:${TestKey.closedPort()}", attempt)
        assertTrue(attempt.next().startsWith("failed: Unreachable"))
    }

    /** A host that accepts the connection and never speaks TLS is given up on at the handshake's limit. */
    @Test
    fun a_host_that_does_not_answer_is_a_failed_attempt_at_the_limit() {
        val silent = own(ServerSocket(0))
        val held = mutableListOf<Socket>()
        Thread { held += silent.accept() }.start()
        val attempt = RecordingAttempt()
        val started = System.nanoTime()
        connector().connect("127.0.0.1:${silent.localPort}", attempt)
        assertTrue(attempt.next().startsWith("failed: Unreachable"))
        assertTrue(System.nanoTime() - started < TimeUnit.SECONDS.toNanos(4))
        held.forEach { it.close() }
    }

    /** A host that closes the connection before the handshake is a failed attempt. */
    @Test
    fun a_connection_closed_before_the_handshake_is_a_failed_attempt() {
        val closing = own(ServerSocket(0))
        Thread { quietly { closing.accept().close() } }.start()
        val attempt = RecordingAttempt()
        connector().connect("127.0.0.1:${closing.localPort}", attempt)
        assertTrue(attempt.next().startsWith("failed: "))
        assertTrue(attempt.certificates.isEmpty())
    }

    /** After the host's first line, a closed connection is passed to the core as the end of an open one. */
    @Test
    fun a_connection_closed_after_the_hosts_first_line_is_told_as_closed_after_it() {
        val address = serve { client ->
            client.startHandshake()
            client.outputStream.write("first\n".toByteArray())
            client.outputStream.flush()
            client.close()
        }
        val attempt = RecordingAttempt()
        connector().connect(address, attempt)
        assertEquals("connected", attempt.next())
        assertEquals("first\n", String(attempt.received.poll(5, TimeUnit.SECONDS)!!))
        assertTrue(attempt.next().startsWith("closed: "))
    }

    /** A host that speaks TLS 1.2 only is not connected to. */
    @Test
    fun a_host_that_speaks_only_tls_1_2_is_not_connected_to() {
        val address = serve(arrayOf("TLSv1.2")) { quietly { it.startHandshake() } }
        val attempt = RecordingAttempt()
        connector().connect(address, attempt)
        assertTrue(attempt.next().startsWith("failed: "))
    }

    /** A phone whose key is gone fails the attempt before it opens a socket. */
    @Test
    fun a_missing_key_fails_the_attempt_before_anything_is_opened() {
        val attempt = RecordingAttempt()
        connector(identity = null).connect("127.0.0.1:${TestKey.closedPort()}", attempt)
        assertEquals("failed: the phone's key is not held", attempt.next())
    }

    /** An address that is not a number and a port is refused with no lookup. */
    @Test
    fun an_address_that_is_a_name_is_refused() {
        val attempt = RecordingAttempt()
        connector().connect("example.com:443", attempt)
        assertTrue(attempt.next().startsWith("failed: Handshake"))
    }

    /** A pairing connection gives the host's certificate and the exporter value, and reads what the host sends. */
    @Test
    fun a_pairing_connection_gives_the_exporter_and_the_hosts_certificate() {
        val address = serve { client ->
            client.startHandshake()
            client.outputStream.write("{\"ok\":true}\n".toByteArray())
            client.outputStream.flush()
        }
        val opened = own(connector().open(address, phone) { true })
        assertArrayEquals(host.certificate, opened.hostCertificate)
        assertEquals(32, opened.exporter.size)
        val connection = object : ConnectionPort {
            val bytes = LinkedBlockingQueue<ByteArray>()

            override fun receive(bytes: ByteArray) {
                this.bytes += bytes
            }

            override fun transportClosed(detail: String) = Unit
        }
        opened.startReading(connection)
        assertEquals("{\"ok\":true}\n", String(connection.bytes.poll(5, TimeUnit.SECONDS)!!))
    }

    /** A pairing is never opened to a host whose key is not the one the invitation names. */
    @Test
    fun a_pairing_connection_to_another_key_fails_as_a_different_key() {
        val address = serve { quietly { it.startHandshake() } }
        val failure = assertThrows(OpenFailure::class.java) { connector().open(address, phone) { false } }
        assertEquals(OpenFailureKind.KeyDiffers, failure.kind)
    }

    /** A pairing to a port nothing listens on fails as unreachable. */
    @Test
    fun a_pairing_connection_that_is_refused_fails_as_unreachable() {
        val failure = assertThrows(OpenFailure::class.java) {
            connector().open("127.0.0.1:${TestKey.closedPort()}", phone) { true }
        }
        assertEquals(OpenFailureKind.Unreachable, failure.kind)
    }

    /** An identity that cannot be read fails the attempt, not the thread that made it. */
    @Test
    fun an_identity_that_cannot_be_read_fails_the_attempt() {
        val attempt = RecordingAttempt()
        TlsConnector({ error("the keystore refused") }, { ByteArray(32) }, serial, workers, limits)
            .connect("127.0.0.1:${TestKey.closedPort()}", attempt)
        assertTrue(attempt.next().startsWith("failed: the phone's key could not be read"))
    }

    /** Addresses that are not a number and a port, in any shape, are refused before a lookup. */
    @Test
    fun an_address_that_only_looks_numeric_is_refused() {
        for (address in listOf("cafe.be:443", "1.2.3.4.5:1", "999.1.1.1:1", "010.0.0.1:1", "[cafe:be]:1", "[cafe]:1", "[1:2:3]:1", "[1::2::3]:1", "[:::::]:1", "[1:2:3:4:5:6:7:8:9]:1", "[::1::]:1", "1.2.3.4:0", "1.2.3.4", "[1.2.3.4]:1", "[::zz]:1")) {
            val failure = assertThrows(address, OpenFailure::class.java) { connector().open(address, phone) { true } }
            assertEquals(address, OpenFailureKind.Handshake, failure.kind)
        }
    }

    /** A bracketed IPv6 address is read as an address, so a refusal there is a refused connection. */
    @Test
    fun an_ipv6_address_is_read_as_an_address() {
        val failure = assertThrows(OpenFailure::class.java) { connector().open("[::1]:${TestKey.closedPort()}", phone) { true } }
        assertEquals(OpenFailureKind.Unreachable, failure.kind)
    }

    /** Each way of writing an IPv6 address out is read, and each way of not is refused. */
    @Test
    fun ipv6_addresses_are_read_by_their_grammar() {
        val valid = listOf("::1", "::", "1::", "fe80::1", "1:2:3:4:5:6:7:8", "1:2:3:4:5:6:1.2.3.4", "::ffff:192.168.0.1")
        val invalid = listOf("1:2:3", "1::2::3", ":::", "1:2:3:4:5:6:7:8:9", "12345::1", "::1.2.3", "g::1", "1:2:3:4:5:6:7::8", "::1::", ":1")
        for (host in valid) assertTrue(host, TlsConnector.isIpv6(host))
        for (host in invalid) assertFalse(host, TlsConnector.isIpv6(host))
    }

    /** A connection that ends after the app has shut its queue down ends quietly on the read thread. */
    @Test
    fun a_read_that_ends_after_the_queue_is_shut_down_throws_nothing() {
        val uncaught = LinkedBlockingQueue<Throwable>()
        val loud = Executors.newCachedThreadPool { task -> Thread(task).also { it.setUncaughtExceptionHandler { _, e -> uncaught += e } } }
        val shutDown = CountDownLatch(1)
        val address = serve { client ->
            client.startHandshake()
            // The host closes only once the queue has been shut down, so the end of the read is posted to a closed queue.
            shutDown.await(10, TimeUnit.SECONDS)
            client.close()
        }
        val attempt = RecordingAttempt()
        TlsConnector({ phone }, { ByteArray(32) }, serial, loud, limits).connect(address, attempt)
        assertEquals("connected", attempt.next())
        serial.shutdown()
        shutDown.countDown()
        // The read task is the connect task, so it has ended when the pool has no task left.
        loud.shutdown()
        assertTrue("the read did not end", loud.awaitTermination(10, TimeUnit.SECONDS))
        assertNull(uncaught.poll())
    }
}
