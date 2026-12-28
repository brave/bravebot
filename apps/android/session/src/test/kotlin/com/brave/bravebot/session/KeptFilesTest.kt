// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.session

import com.brave.bravebot.core.KeyHolding
import com.brave.bravebot.core.KeptStorage
import com.brave.bravebot.core.PairingRecord
import com.brave.bravebot.core.PendingSend
import com.brave.bravebot.core.SecureLockPolicy
import com.brave.bravebot.core.StorageRefused
import java.io.File
import java.security.SecureRandom
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/** The cipher of the Keystore with a key held in memory, since the Keystore is not on the JVM. */
private class MemoryCipher(private val key: SecretKey = KeyGenerator.getInstance("AES").apply { init(256) }.generateKey()) : BlobCipher {
    override fun seal(name: String, plain: ByteArray): ByteArray {
        val iv = ByteArray(KeystoreCipher.IV_SIZE).also(SecureRandom()::nextBytes)
        val cipher = Cipher.getInstance("AES/GCM/NoPadding").apply {
            init(Cipher.ENCRYPT_MODE, key, GCMParameterSpec(KeystoreCipher.TAG_BITS, iv))
            updateAAD(name.toByteArray())
        }
        return iv + cipher.doFinal(plain)
    }

    override fun open(name: String, sealed: ByteArray): ByteArray = try {
        val cipher = Cipher.getInstance("AES/GCM/NoPadding").apply {
            init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(KeystoreCipher.TAG_BITS, sealed, 0, KeystoreCipher.IV_SIZE))
            updateAAD(name.toByteArray())
        }
        cipher.doFinal(sealed, KeystoreCipher.IV_SIZE, sealed.size - KeystoreCipher.IV_SIZE)
    } catch (failure: Exception) {
        throw StorageRefused("cannot be opened")
    }
}

class KeptFilesTest {
    @get:Rule
    val folder = TemporaryFolder()

    private val record = PairingRecord("192.168.4.35:47811", ByteArray(32) { 5 }, "a phone", "bravebot-phone-key-1")
    private val send = PendingSend("m-1", "a secret typed message", "i", "s")

    private fun store(cipher: BlobCipher = MemoryCipher()) = EncryptedBlobStore(File(folder.root, "kept"), cipher)

    /** A blob is read back as it was written, and the file holds none of it in the clear. */
    @Test
    fun a_blob_is_sealed_in_its_file() {
        val blobs = store()
        blobs.write("pairing", "192.168.4.35:47811 a secret".toByteArray())
        assertEquals("192.168.4.35:47811 a secret", String(blobs.read("pairing")!!))
        val file = File(folder.root, "kept/pairing").readBytes()
        assertFalse(String(file, Charsets.ISO_8859_1).contains("192.168"))
        assertFalse(String(file, Charsets.ISO_8859_1).contains("secret"))
    }

    /** What the storage keeps on disk is the two blobs, with no temporary file left over, and what it reads is what it kept. */
    @Test
    fun the_files_are_the_two_records_and_nothing_else() {
        val kept = KeptStorage(store(), SecureLockPolicy { true })
        kept.keepPairing(record)
        kept.keepSend(send)
        kept.keepSend(send.copy(messageId = "m-2"))
        assertEquals(setOf("pairing", "sends"), File(folder.root, "kept").list()!!.toSet())
        assertEquals(record, kept.pairing())
        assertEquals(listOf("m-1", "m-2"), kept.keptSends().map { it.messageId })
        for (file in File(folder.root, "kept").listFiles()!!) {
            assertFalse(String(file.readBytes(), Charsets.ISO_8859_1).contains("secret"))
        }
        kept.forgetSend("m-1")
        kept.forgetSend("m-2")
        assertEquals(setOf("pairing"), File(folder.root, "kept").list()!!.toSet())
    }

    /** A blob moved to another name, cut short or changed does not open, so it is a refusal, not wrong data. */
    @Test
    fun a_blob_that_was_moved_or_changed_is_refused() {
        val blobs = store()
        blobs.write("pairing", byteArrayOf(1, 2, 3))
        val sealed = File(folder.root, "kept/pairing").readBytes()
        File(folder.root, "kept/sends").writeBytes(sealed)
        assertThrows(StorageRefused::class.java) { blobs.read("sends") }
        File(folder.root, "kept/pairing").writeBytes(sealed.copyOf(sealed.size - 1))
        assertThrows(StorageRefused::class.java) { blobs.read("pairing") }
        File(folder.root, "kept/pairing").writeBytes(sealed.also { it[it.size - 1] = (it[it.size - 1] + 1).toByte() })
        assertThrows(StorageRefused::class.java) { blobs.read("pairing") }
    }

    /** Blobs sealed under another key (the Keystore key was lost) are not read, so the pairing is treated as none. */
    @Test
    fun blobs_sealed_under_a_lost_key_are_refused() {
        KeptStorage(store(MemoryCipher()), SecureLockPolicy { true }).keepPairing(record)
        val other = KeptStorage(store(MemoryCipher()), SecureLockPolicy { true })
        assertThrows(StorageRefused::class.java) { other.pairing() }
    }

    /** A blob that was never written reads as none, and a delete of one is not an error. */
    @Test
    fun a_missing_blob_is_none() {
        val blobs = store()
        assertNull(blobs.read("pairing"))
        blobs.delete("pairing")
    }

    /** A name that is not a plain one never leaves the directory. */
    @Test
    fun a_blob_name_cannot_leave_the_directory() {
        assertThrows(IllegalArgumentException::class.java) { store().write("../escape", byteArrayOf(1)) }
        assertThrows(IllegalArgumentException::class.java) { store().read("") }
        assertTrue(folder.root.list()!!.isEmpty())
    }

    /** A write that is replaced keeps the whole of the newer bytes. */
    @Test
    fun a_second_write_replaces_the_first() {
        val blobs = store()
        blobs.write("sends", byteArrayOf(1))
        blobs.write("sends", byteArrayOf(2, 3))
        assertArrayEquals(byteArrayOf(2, 3), blobs.read("sends"))
    }

    /** The level the Keystore reports is the holding the policy sees, and one it does not name counts as software. */
    @Test
    fun a_level_the_platform_does_not_name_is_held_in_software() {
        assertEquals(KeyHolding.StrongBox, KeyHoldings.of(KeyHoldings.STRONGBOX))
        assertEquals(KeyHolding.TrustedEnvironment, KeyHoldings.of(KeyHoldings.TRUSTED_ENVIRONMENT))
        assertEquals(KeyHolding.TrustedEnvironment, KeyHoldings.of(KeyHoldings.UNKNOWN_SECURE))
        assertEquals(KeyHolding.Software, KeyHoldings.of(KeyHoldings.SOFTWARE))
        assertEquals(KeyHolding.Software, KeyHoldings.of(KeyHoldings.UNKNOWN))
        assertEquals(KeyHolding.Software, KeyHoldings.of(99))
    }
}
