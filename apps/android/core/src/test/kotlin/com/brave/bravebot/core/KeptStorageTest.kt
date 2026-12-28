// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.core

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

/** A store that holds what it is given in memory and says what was written. */
class MemoryBlobs : SecureBlobStore {
    val held = java.util.concurrent.ConcurrentHashMap<String, ByteArray>()
    @Volatile var writes = 0

    override fun read(name: String) = held[name]

    override fun write(name: String, bytes: ByteArray) {
        writes++
        held[name] = bytes
    }

    override fun delete(name: String) {
        held.remove(name)
    }
}

class KeptStorageTest {
    private val blobs = MemoryBlobs()
    private var locked = true
    private val storage = KeptStorage(blobs, SecureLockPolicy { locked })
    private val record = PairingRecord("10.0.2.2:47811", ByteArray(32) { 9 }, null, "alias")
    private val send = PendingSend("m", "a typed message", "i", "s")

    /**
     * What the phone keeps is the pairing, the sends the core has not seen answered and the host's
     * folder, each under a blob of its own and nothing else: no transcript, no answer, no text the
     * host sent. Each blob holds exactly the fields the record names, so a field added to a record
     * is a change to this test.
     */
    @Test
    fun only_the_pairing_and_the_pending_sends_are_kept() {
        storage.keepPairing(record)
        storage.keepSend(send)
        storage.keepWorkspace("/work/shop")
        assertEquals(setOf(KeptStorage.PAIRING, KeptStorage.SENDS, KeptStorage.WORKSPACE), blobs.held.keys)
        assertEquals("/work/shop", storage.workspace())
        val pairing = String(blobs.held.getValue(KeptStorage.PAIRING), Charsets.ISO_8859_1)
        val sends = String(blobs.held.getValue(KeptStorage.SENDS), Charsets.ISO_8859_1)
        // The fields of the pairing: the host's address, the key hash it must have, the label and the key's name.
        assertEquals(record, RecordCodec.decodePairing(blobs.held.getValue(KeptStorage.PAIRING)))
        assertTrue("10.0.2.2:47811" in pairing && "alias" in pairing)
        // The fields of a send: the message id, the text typed, the host's run and the session. Nothing of a reply.
        assertEquals(listOf(send), RecordCodec.decodeSends(blobs.held.getValue(KeptStorage.SENDS)))
        assertTrue("a typed message" in sends)
        // The version byte and each field with its four-byte length, and no byte beyond them.
        val field = { text: String -> 4 + text.length }
        assertEquals(1 + field("10.0.2.2:47811") + (4 + 32) + 1 + field("alias"), blobs.held.getValue(KeptStorage.PAIRING).size)
        assertEquals(1 + 4 + field("m") + field("a typed message") + field("i") + field("s"), blobs.held.getValue(KeptStorage.SENDS).size)
        assertEquals(1 + field("/work/shop"), blobs.held.getValue(KeptStorage.WORKSPACE).size)
        assertEquals(record, storage.pairing())
        assertEquals(listOf(send), storage.keptSends())
    }

    /** The folder is kept for the pairing the phone holds only: a new pairing drops it with the sends, and an empty one keeps nothing. */
    @Test
    fun the_hosts_folder_goes_with_the_pairing_it_was_typed_for() {
        storage.keepWorkspace("/work/shop")
        storage.keepPairing(record)
        assertNull(storage.workspace())
        storage.keepWorkspace("/work/shop")
        storage.keepWorkspace("  ")
        assertNull(storage.workspace())
        assertFalse(KeptStorage.WORKSPACE in blobs.held.keys)
    }

    /** The folder is refused with the rest where the phone has no secure lock screen, since it names a place on the host. */
    @Test
    fun the_hosts_folder_is_refused_with_no_secure_lock() {
        locked = false
        assertThrows(StorageRefused::class.java) { storage.keepWorkspace("/work") }
        assertThrows(StorageRefused::class.java) { storage.workspace() }
        assertTrue(blobs.held.isEmpty())
    }

    /** Keeping a send again under its message id replaces it, and forgetting the last one leaves no blob. */
    @Test
    fun a_send_is_kept_once_and_forgotten_by_its_id() {
        storage.keepSend(send)
        storage.keepSend(send.copy(text = "edited"))
        assertEquals(listOf("edited"), storage.keptSends().map { it.text })
        storage.keepSend(PendingSend("n", "t", "i", "s"))
        storage.forgetSend("m")
        assertEquals(listOf("n"), storage.keptSends().map { it.messageId })
        storage.forgetSend("n")
        assertTrue(blobs.held.isEmpty())
        storage.forgetSend("never kept")
    }

    /** Nothing kept reads as nothing, not as a failure. */
    @Test
    fun an_empty_storage_has_no_pairing_and_no_sends() {
        assertNull(storage.pairing())
        assertEquals(emptyList<PendingSend>(), storage.keptSends())
    }

    /** With no secure lock the phone refuses to keep a pairing, to use a kept one, and to touch a pending send. */
    @Test
    fun a_phone_with_no_secure_lock_refuses_every_call_and_writes_nothing() {
        storage.keepPairing(record)
        storage.keepSend(send)
        val before = blobs.held.mapValues { it.value.copyOf() }
        val writes = blobs.writes
        locked = false
        assertThrows(StorageRefused::class.java) { storage.keepPairing(record) }
        assertThrows(StorageRefused::class.java) { storage.pairing() }
        assertThrows(StorageRefused::class.java) { storage.keepSend(send) }
        assertThrows(StorageRefused::class.java) { storage.forgetSend("m") }
        assertThrows(StorageRefused::class.java) { storage.keptSends() }
        assertEquals(writes, blobs.writes)
        assertEquals(before.keys, blobs.held.keys)
        for ((name, bytes) in before) assertArrayEquals(bytes, blobs.held.getValue(name))
    }

    /** A kept pairing is usable again once the phone has a lock, since refusing deleted nothing. */
    @Test
    fun the_kept_pairing_survives_a_time_with_no_lock() {
        storage.keepPairing(record)
        locked = false
        assertThrows(StorageRefused::class.java) { storage.pairing() }
        locked = true
        assertEquals(record, storage.pairing())
    }

    /** A blob this version did not write is a refusal the core can tell the person, not a crash or a guess. */
    @Test
    fun a_kept_record_that_cannot_be_read_is_refused() {
        blobs.held[KeptStorage.PAIRING] = byteArrayOf(9, 9)
        blobs.held[KeptStorage.SENDS] = byteArrayOf()
        assertThrows(StorageRefused::class.java) { storage.pairing() }
        assertThrows(StorageRefused::class.java) { storage.keptSends() }
        assertThrows(StorageRefused::class.java) { storage.keepSend(send) }
    }

    /** The lock policy asks the platform each time, so a lock removed later is noticed. */
    @Test
    fun the_lock_is_asked_on_every_call() {
        val policy = SecureLockPolicy { locked }
        assertTrue(policy.mayPair() && policy.mayUseKeptPairing())
        locked = false
        assertFalse(policy.mayPair() || policy.mayUseKeptPairing())
    }

    /** Sends kept and forgotten from several threads, as the core does from its caller and its read queue, are not lost or brought back. */
    @Test
    fun sends_kept_and_forgotten_at_once_are_neither_lost_nor_brought_back() {
        val threads = (0 until 8).map { thread ->
            Thread {
                for (n in 0 until 40) {
                    val id = "t$thread-$n"
                    storage.keepSend(PendingSend(id, "x", "i", "s"))
                    if (n % 2 == 0) storage.forgetSend(id)
                }
            }
        }
        threads.forEach { it.start() }
        threads.forEach { it.join() }
        val kept = storage.keptSends().map { it.messageId }.toSet()
        val expected = (0 until 8).flatMap { t -> (0 until 40).filter { it % 2 == 1 }.map { "t$t-$it" } }.toSet()
        assertEquals(expected, kept)
    }

    /** A new pairing drops the sends kept for the host before it. */
    @Test
    fun a_new_pairing_drops_the_kept_sends() {
        storage.keepPairing(record)
        storage.keepSend(send)
        storage.keepPairing(PairingRecord(record.address, record.pin, record.label, "other"))
        assertEquals(emptyList<PendingSend>(), storage.keptSends())
        assertEquals(setOf(KeptStorage.PAIRING), blobs.held.keys)
    }

    /** Pairing again over sends that cannot be opened leaves a storage that keeps sends, not one that fails every one. */
    @Test
    fun pairing_again_over_an_unreadable_sends_blob_lets_sends_be_kept() {
        storage.keepPairing(record)
        blobs.held[KeptStorage.SENDS] = byteArrayOf(9, 9, 9)
        assertThrows(StorageRefused::class.java) { storage.keepSend(send) }
        storage.keepPairing(record)
        storage.keepSend(send)
        assertEquals(listOf(send), storage.keptSends())
    }
}
