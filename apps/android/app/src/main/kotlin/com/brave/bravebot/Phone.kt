// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot

import android.content.Context
import android.os.Build
import com.brave.bravebot.core.KeptStorage
import com.brave.bravebot.core.PairingProcedure
import com.brave.bravebot.core.PairingResult
import com.brave.bravebot.core.SecureLockPolicy
import com.brave.bravebot.core.StorageRefused
import com.brave.bravebot.session.AndroidDeviceSecurity
import com.brave.bravebot.session.AndroidTlsExporter
import com.brave.bravebot.session.BindingsConnector
import com.brave.bravebot.session.BindingsPairingProtocol
import com.brave.bravebot.session.BindingsStorage
import com.brave.bravebot.session.EncryptedBlobStore
import com.brave.bravebot.session.ExecutorReadQueue
import com.brave.bravebot.session.KeystoreIdentities
import com.brave.bravebot.session.LinkStatus
import com.brave.bravebot.session.TlsConnector
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors
import uniffi.bravebot_session_bindings.Backoff
import uniffi.bravebot_session_bindings.ClientSettings
import uniffi.bravebot_session_bindings.Link

/**
 * The composition root: it makes the platform's implementations and gives each to the code that
 * uses it, so that code never knows which it has. The key policy is the one thing a build type
 * decides (see keyPolicy), and nothing here reads which build it is.
 */
class Phone(context: Context) : AutoCloseable {
    val security = AndroidDeviceSecurity(context)
    private val lock = SecureLockPolicy(security)
    private val identities = KeystoreIdentities(context, keyPolicy())
    private val kept = KeptStorage(EncryptedBlobStore.inApp(context), lock)
    private val storage = BindingsStorage(kept)
    private val serial: ExecutorService = Executors.newSingleThreadExecutor()
    private val workers: ExecutorService = Executors.newCachedThreadPool()
    private val queue = ExecutorReadQueue(serial)
    private val protocol = BindingsPairingProtocol(storage, queue, Build.MODEL.take(MAX_LABEL))
    private val tls = TlsConnector(::keptIdentity, AndroidTlsExporter(), serial, workers)
    private val procedure = PairingProcedure(lock, identities, tls, protocol)

    /** What the link says of itself, from the events the core tells. */
    val status = LinkStatus()

    private val link = Link(
        BindingsConnector(tls),
        storage,
        queue,
        status,
        ClientSettings(emptyList(), 30_000UL, 15_000UL),
        Backoff(1_000UL, 30_000UL, 60_000UL),
    )

    /** Pairs with the host an invitation names, calling [onCode] with the code to type on the host. */
    suspend fun pair(invitation: String, onCode: (String) -> Unit): PairingResult = procedure.pair(invitation, onCode)

    /** Reads an invitation, with no effect. */
    fun read(invitation: String) = protocol.read(invitation)

    /** The address of the host the phone is paired with, or none. */
    fun pairedAddress(): String? = try {
        kept.pairing()?.address
    } catch (_: StorageRefused) {
        null
    }

    private fun keptIdentity() = try {
        kept.pairing()?.let { identities.find(it.keyAlias, protocol.certificates()) }
    } catch (_: StorageRefused) {
        null
    }

    private var closed = false

    /** The app is in the foreground: connect to the paired host. */
    fun foreground() = whileOpen { link.foreground() }

    fun background() = whileOpen { link.background() }

    /** Try the connection again, as after a pairing. */
    fun retry() = whileOpen { link.retry() }

    // A call that comes after the link was let go of is dropped, not thrown at the thread that made it.
    @Synchronized
    private fun whileOpen(call: () -> Unit) {
        if (!closed) call()
    }

    @Synchronized
    override fun close() {
        if (closed) return
        closed = true
        link.background()
        link.close()
        workers.shutdownNow()
        serial.shutdown()
    }

    private companion object {
        const val MAX_LABEL = 40
    }
}
