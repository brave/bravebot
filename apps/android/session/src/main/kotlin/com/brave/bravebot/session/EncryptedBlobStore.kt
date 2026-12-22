// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.session

import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import com.brave.bravebot.core.SecureBlobStore
import com.brave.bravebot.core.StorageRefused
import java.io.File
import java.nio.file.Files
import java.nio.file.StandardCopyOption
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/** Seals and opens the bytes of one named blob. A blob sealed under one name does not open under another. */
interface BlobCipher {
    fun seal(name: String, plain: ByteArray): ByteArray

    /** Throws [StorageRefused] where the bytes were not sealed here under [name], or cannot be opened now. */
    fun open(name: String, sealed: ByteArray): ByteArray
}

/**
 * The one place the app writes a file. Each blob is a file in [directory], named for the blob and
 * holding the bytes [cipher] sealed, so the file holds nothing readable. The directory is the app's
 * own and is left out of backup and device transfer, which the caller chooses. A blob is written
 * to a file of its own and moved over the old one, so a write that is cut off leaves the old blob.
 */
class EncryptedBlobStore(private val directory: File, private val cipher: BlobCipher) : SecureBlobStore {
    override fun read(name: String): ByteArray? {
        val file = fileOf(name)
        if (!file.exists()) return null
        return cipher.open(name, file.readBytes())
    }

    @Synchronized
    override fun write(name: String, bytes: ByteArray) {
        val file = fileOf(name)
        directory.mkdirs()
        val temporary = File(directory, "$name.new")
        temporary.writeBytes(cipher.seal(name, bytes))
        Files.move(temporary.toPath(), file.toPath(), StandardCopyOption.ATOMIC_MOVE, StandardCopyOption.REPLACE_EXISTING)
    }

    override fun delete(name: String) {
        fileOf(name).delete()
    }

    companion object {
        /**
         * The store in the app's own directory that backup and device transfer leave out, sealed
         * under the Keystore key that needs an unlocked device.
         */
        fun inApp(context: android.content.Context): EncryptedBlobStore =
            EncryptedBlobStore(File(context.noBackupFilesDir, "kept"), KeystoreCipher())
    }

    private fun fileOf(name: String): File {
        require(name.isNotEmpty() && name.all { it.isLowerCase() || it == '-' }) { "a blob has a plain name" }
        return File(directory, name)
    }
}

/**
 * Seals under an AES-256 key the Keystore holds and does not export, which it uses only while the
 * device is unlocked, so a locked phone cannot read the blobs.
 */
class KeystoreCipher(private val alias: String = ALIAS) : BlobCipher {
    private val keystore: KeyStore = KeyStore.getInstance(PROVIDER).apply { load(null) }

    override fun seal(name: String, plain: ByteArray): ByteArray = try {
        val cipher = Cipher.getInstance(TRANSFORM).apply {
            init(Cipher.ENCRYPT_MODE, key())
            updateAAD(name.toByteArray(Charsets.UTF_8))
        }
        cipher.iv + cipher.doFinal(plain)
    } catch (failure: Exception) {
        throw StorageRefused("the record cannot be sealed: ${failure.javaClass.simpleName}")
    }

    override fun open(name: String, sealed: ByteArray): ByteArray = try {
        require(sealed.size > IV_SIZE) { "the record is too short" }
        val cipher = Cipher.getInstance(TRANSFORM).apply {
            init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(TAG_BITS, sealed, 0, IV_SIZE))
            updateAAD(name.toByteArray(Charsets.UTF_8))
        }
        cipher.doFinal(sealed, IV_SIZE, sealed.size - IV_SIZE)
    } catch (failure: Exception) {
        throw StorageRefused("the record cannot be opened: ${failure.javaClass.simpleName}")
    }

    @Synchronized
    private fun key(): SecretKey {
        (keystore.getKey(alias, null) as? SecretKey)?.let { return it }
        val spec = KeyGenParameterSpec.Builder(alias, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
            .setKeySize(256)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setUnlockedDeviceRequired(true)
            .build()
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, PROVIDER).apply { init(spec) }.generateKey()
    }

    companion object {
        const val ALIAS = "bravebot-kept-records"
        private const val PROVIDER = "AndroidKeyStore"
        private const val TRANSFORM = "AES/GCM/NoPadding"
        const val IV_SIZE = 12
        const val TAG_BITS = 128
    }
}
