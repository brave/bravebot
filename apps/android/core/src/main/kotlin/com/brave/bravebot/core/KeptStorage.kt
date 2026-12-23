// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.core

/** Named values kept on the device, unreadable while it is locked. */
interface SecureBlobStore {
    fun read(name: String): ByteArray?

    fun write(name: String, bytes: ByteArray)

    fun delete(name: String)
}

/** The storage refused: the phone has no secure lock, or a record is not one this version wrote. */
class StorageRefused(message: String) : Exception(message)

/**
 * The records the phone keeps, over a [SecureBlobStore]: the pairing and the sends the core has not
 * seen answered, which the core asks the platform to keep, and the folder on the host that sessions
 * started from this phone open in, which the person typed when pairing. Each call holds one lock, since the core keeps a send from the thread that sends and forgets it from the read queue, and a send is a read, a change and a write of the whole list. They are the only three things kept: a blob is named for each,
 * and nothing else is written. The phone's secure lock decides every call, since a phone with none
 * is never locked and the blobs would be readable by anyone holding it.
 */
class KeptStorage(private val blobs: SecureBlobStore, private val lock: SecureLockPolicy) {
    @Synchronized
    fun keepPairing(record: PairingRecord) {
        require(lock.mayPair())
        blobs.write(PAIRING, RecordCodec.encode(record))
        // A new pairing drops every send kept for the host before it, whether or not they can be
        // read: a send the storage cannot open would otherwise fail every later keepSend. The folder
        // is the old host's too, so it goes: the person types the new host's folder as they pair.
        blobs.delete(SENDS)
        blobs.delete(WORKSPACE)
    }

    /** The folder on the host that sessions started from this phone open in, for the pairing the phone holds. */
    @Synchronized
    fun keepWorkspace(directory: String) {
        require(lock.mayUseKeptPairing())
        if (directory.isBlank()) blobs.delete(WORKSPACE) else blobs.write(WORKSPACE, RecordCodec.encodeText(directory))
    }

    @Synchronized
    fun workspace(): String? {
        require(lock.mayUseKeptPairing())
        val bytes = blobs.read(WORKSPACE) ?: return null
        return decoding { RecordCodec.decodeText(bytes) }
    }

    @Synchronized
    fun pairing(): PairingRecord? {
        require(lock.mayUseKeptPairing())
        val bytes = blobs.read(PAIRING) ?: return null
        return decoding { RecordCodec.decodePairing(bytes) }
    }

    @Synchronized
    fun keepSend(send: PendingSend) {
        require(lock.mayUseKeptPairing())
        blobs.write(SENDS, RecordCodec.encode(sends().filter { it.messageId != send.messageId } + send))
    }

    @Synchronized
    fun forgetSend(messageId: String) {
        require(lock.mayUseKeptPairing())
        val kept = sends()
        if (kept.none { it.messageId == messageId }) return
        val rest = kept.filter { it.messageId != messageId }
        if (rest.isEmpty()) blobs.delete(SENDS) else blobs.write(SENDS, RecordCodec.encode(rest))
    }

    @Synchronized
    fun keptSends(): List<PendingSend> {
        require(lock.mayUseKeptPairing())
        return sends()
    }

    private fun sends(): List<PendingSend> {
        val bytes = blobs.read(SENDS) ?: return emptyList()
        return decoding { RecordCodec.decodeSends(bytes) }
    }

    private fun <T> decoding(read: () -> T): T = try {
        read()
    } catch (corrupt: CorruptRecord) {
        throw StorageRefused("a kept record cannot be read: ${corrupt.message}")
    }

    private fun require(allowed: Boolean) {
        if (!allowed) throw StorageRefused("the phone has no secure lock screen")
    }

    companion object {
        const val PAIRING = "pairing"
        const val SENDS = "sends"
        const val WORKSPACE = "workspace"
    }
}
