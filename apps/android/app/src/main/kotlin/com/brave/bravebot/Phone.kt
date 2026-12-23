// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot

import android.content.Context
import android.os.Build
import com.brave.bravebot.core.KeptStorage
import com.brave.bravebot.core.LinkControl
import com.brave.bravebot.core.LinkLifecycle
import com.brave.bravebot.core.OpenFailureKind
import com.brave.bravebot.core.PairingProcedure
import com.brave.bravebot.core.PairingResult
import com.brave.bravebot.core.SecureLockPolicy
import com.brave.bravebot.core.StorageRefused
import com.brave.bravebot.core.folderName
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
import uniffi.bravebot_session_bindings.Workspace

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
    @Volatile
    private var lastFailure: OpenFailureKind? = null
    private val tls = TlsConnector(::keptIdentity, AndroidTlsExporter(), serial, workers, outcome = { lastFailure = it })
    private val procedure = PairingProcedure(lock, identities, tls, protocol)

    /** What the link says of itself, from the events the core tells. */
    val status = LinkStatus()

    @Volatile
    private var link = makeLink()

    private fun makeLink() = Link(
        BindingsConnector(tls),
        storage,
        queue,
        status,
        ClientSettings(workspaces(), 30_000UL, 15_000UL),
        Backoff(1_000UL, 30_000UL, 60_000UL),
    )

    /** The folder on the host that sessions started here open in, as a workspace the client may open. */
    private fun workspaces(): List<Workspace> = workspace()?.let { listOf(Workspace(WORKSPACE_ID, folderName(it), it)) }.orEmpty()

    /** The folder the person typed when pairing, or none. */
    fun workspace(): String? = try {
        kept.workspace()
    } catch (_: StorageRefused) {
        null
    }

    /** The sessions of the host the phone is paired with, as the presenters give them. */
    val hostAccess = PresenterHostAccess({ link }, ::workspace)

    /** The life of the connection, which follows the app's. */
    private val lifecycle = LinkLifecycle(object : LinkControl {
        override fun foreground() = link.foreground()

        override fun background() = link.background()

        override fun retry() = link.retry()

        override fun close() = link.close()
    })

    /** Pairs with the host an invitation names, calling [onCode] with the code to type on the host. */
    suspend fun pair(invitation: String, folder: String, onCode: (String) -> Unit): PairingResult {
        val result = procedure.pair(invitation, onCode)
        if (result is PairingResult.Paired) {
            // The folder belongs to the pairing just made, which dropped the last one's.
            try {
                kept.keepWorkspace(folder)
            } catch (_: StorageRefused) {
                // Paired with no folder to open sessions in, which the person is told and can pair again to put right.
                return PairingResult.Failed
            }
            restart()
        }
        return result
    }

    /** Makes the link again, as when the folder changed, and connects it if the app is in the foreground. */
    @Synchronized
    private fun restart() {
        if (closed) return
        // Made before the old one is let go of, which takes a while (the folder is read under the Keystore key).
        val fresh = makeLink()
        // Under the lifecycle's lock, so a call from the app's life reaches the new link and never the destroyed one, and the app
        // leaving the foreground cannot come between the check and the connecting.
        val swapped = lifecycle.replacing { foreground ->
            val old = link
            old.background()
            link = fresh
            old.close()
            if (foreground) fresh.foreground()
        }
        if (!swapped) fresh.close()
    }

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

    @Volatile
    private var closed = false

    /** The app is in the foreground: connect to the paired host. */
    fun foreground() = lifecycle.start()

    /** The app left the foreground: the connection is closed, since a question is answered only in the foreground. */
    fun background() = lifecycle.stop()

    /** Try the connection again, as after a pairing. */
    fun retry() = lifecycle.retry()

    /** How many sends are kept with no answer. */
    fun keptCount(): Int = try {
        kept.keptSends().size
    } catch (_: StorageRefused) {
        0
    }

    /** Drops every send kept with no answer, which the host may never answer. */
    fun discardKept() {
        val sends = try {
            kept.keptSends()
        } catch (_: StorageRefused) {
            return
        }
        for (send in sends) {
            try {
                link.discard(send.messageId)
            } catch (_: Exception) {
                // A send the core no longer holds is already gone.
            }
        }
    }

    /** Why the last attempt to connect failed, as far as the platform said. */
    fun lastFailure(): OpenFailureKind? = lastFailure

    // With restart, which makes a link, so a link is never made after this has let go of the last.
    @Synchronized
    override fun close() {
        closed = true
        lifecycle.close()
        workers.shutdownNow()
        serial.shutdown()
    }

    private companion object {
        const val MAX_LABEL = 40
    }
}
