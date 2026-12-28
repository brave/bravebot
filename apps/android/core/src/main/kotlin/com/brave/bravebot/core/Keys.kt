// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.core

import java.math.BigInteger
import java.security.PrivateKey
import java.security.cert.X509Certificate

/** Where the platform says a key is held. */
enum class KeyHolding {
    /** A separate secure chip. */
    StrongBox,

    /** The phone's trusted execution environment. */
    TrustedEnvironment,

    /** The operating system's own memory, which an emulator reports. */
    Software,
}

/**
 * Which keys the app accepts as its own. A release build accepts only keys held in hardware.
 * Accepting a key held in software exists for a debug build, which is meant for an emulator that has
 * no hardware to hold one. Nothing here checks that the build runs on one. The only way to ask for
 * it is [allowingSoftware], which no source that a release build compiles may name except this file,
 * which defines it (contrib/check-android-modules.py reads for it).
 */
class KeyPolicy private constructor(private val software: Boolean) {
    fun admits(holding: KeyHolding): Boolean = holding != KeyHolding.Software || software

    companion object {
        val HARDWARE_ONLY = KeyPolicy(false)

        fun allowingSoftware() = KeyPolicy(true)
    }
}

/** The phone's key was refused or could not be made. */
class KeyRefused(message: String) : Exception(message)

/** The phone's identity: its certificate and the key the TLS stack signs with. */
interface PhoneIdentity {
    /** The name the platform keeps the key under, which the pairing record keeps. */
    val alias: String

    val holding: KeyHolding

    /** The key's public half as an uncompressed P-256 point, which the certificate is built around. */
    val publicPoint: ByteArray

    /** The private key. It is a handle: the platform keeps the key itself and does not return it. */
    val privateKey: PrivateKey

    /** The phone's certificate, which is the whole chain, since the certificate is self-signed. */
    val chain: List<X509Certificate>
}

/**
 * Makes the phone's certificate around a public point, asking [sign] for the signature over the
 * bytes the certificate covers. The core does it, so the certificate is encoded once.
 */
fun interface CertificateBuilder {
    fun build(publicPoint: ByteArray, sign: (ByteArray) -> ByteArray?): ByteArray
}

/** Makes, finds and drops the phone's key. */
interface IdentityStore {
    /** A new key and its certificate. Throws [KeyRefused] where no key the policy admits can be made. */
    fun create(certificates: CertificateBuilder): PhoneIdentity

    /** The identity of the key kept under [alias], or none where the platform no longer holds it. */
    fun find(alias: String, certificates: CertificateBuilder): PhoneIdentity?

    /** Drops the key kept under [alias], if there is one. */
    fun forget(alias: String)

    /** Drops every key the app made except the one kept under [alias]. */
    fun forgetAllBut(alias: String)
}

/** The encodings of a P-256 public key. */
object PublicPoint {
    const val SIZE = 65

    /** The uncompressed point of the key with coordinates [x] and [y]: 0x04, then each in 32 bytes. */
    fun of(x: BigInteger, y: BigInteger): ByteArray {
        require(x.signum() >= 0 && y.signum() >= 0) { "a coordinate is not negative" }
        return byteArrayOf(0x04) + fixed(x) + fixed(y)
    }

    private fun fixed(value: BigInteger): ByteArray {
        val bytes = value.toByteArray()
        // A positive value's encoding may begin with a zero byte that carries no part of it.
        val trimmed = if (bytes.size > 32 && bytes[0] == 0.toByte()) bytes.copyOfRange(1, bytes.size) else bytes
        require(trimmed.size <= 32) { "a coordinate of a P-256 key is at most 32 bytes" }
        return ByteArray(32 - trimmed.size) + trimmed
    }
}
