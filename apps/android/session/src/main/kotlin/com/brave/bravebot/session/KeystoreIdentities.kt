// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.session

import android.content.Context
import android.content.pm.PackageManager
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyInfo
import android.security.keystore.KeyProperties
import android.security.keystore.StrongBoxUnavailableException
import com.brave.bravebot.core.CertificateBuilder
import com.brave.bravebot.core.IdentityStore
import com.brave.bravebot.core.KeyHolding
import com.brave.bravebot.core.KeyPolicy
import com.brave.bravebot.core.KeyRefused
import com.brave.bravebot.core.PhoneIdentity
import com.brave.bravebot.core.PublicPoint
import java.io.ByteArrayInputStream
import java.security.KeyFactory
import java.security.KeyPairGenerator
import java.security.KeyStore
import java.security.PrivateKey
import java.security.Signature
import java.security.cert.CertificateFactory
import java.security.cert.X509Certificate
import java.security.interfaces.ECPublicKey
import java.security.spec.ECGenParameterSpec
import java.util.UUID

/** Where the platform says a key is held, by the level the Keystore reports. */
object KeyHoldings {
    // The values of android.security.keystore.KeyProperties.SECURITY_LEVEL_*, which a test on the
    // JVM cannot read from the platform's stub.
    const val UNKNOWN = -2
    const val UNKNOWN_SECURE = -1
    const val SOFTWARE = 0
    const val TRUSTED_ENVIRONMENT = 1
    const val STRONGBOX = 2

    /** A level the platform does not name is taken as software, since hardware is not shown. */
    fun of(level: Int): KeyHolding = when (level) {
        STRONGBOX -> KeyHolding.StrongBox
        TRUSTED_ENVIRONMENT, UNKNOWN_SECURE -> KeyHolding.TrustedEnvironment
        else -> KeyHolding.Software
    }
}

/**
 * The phone's TLS key in the Android Keystore: an EC P-256 key that is not exported, held in
 * StrongBox where the phone has it and otherwise in the trusted environment. It allows the NONE
 * digest as well as SHA-256, since the platform's TLS client signs with NONE and a key that allows
 * SHA-256 alone is refused with INCOMPATIBLE_DIGEST. [policy] decides whether a key the platform
 * reports as held in software is kept.
 */
class KeystoreIdentities(context: Context, private val policy: KeyPolicy) : IdentityStore {
    private val hasStrongBox = context.packageManager.hasSystemFeature(PackageManager.FEATURE_STRONGBOX_KEYSTORE)
    private val keystore: KeyStore = KeyStore.getInstance(PROVIDER).apply { load(null) }

    override fun create(certificates: CertificateBuilder): PhoneIdentity {
        val alias = PREFIX + UUID.randomUUID()
        try {
            val pair = try {
                generate(alias, strongBox = hasStrongBox)
            } catch (_: StrongBoxUnavailableException) {
                generate(alias, strongBox = false)
            }
            val holding = holdingOf(pair.private)
            if (!policy.admits(holding)) throw KeyRefused("the platform holds the key in software")
            return identity(alias, pair.private, pair.public as ECPublicKey, holding, certificates)
        } catch (failure: Exception) {
            // Whatever went wrong, the key just made is not kept, and the core is told it was refused.
            if (keystore.containsAlias(alias)) keystore.deleteEntry(alias)
            if (failure is KeyRefused) throw failure
            throw KeyRefused("the platform could not make the key: ${failure.javaClass.simpleName}")
        }
    }

    override fun find(alias: String, certificates: CertificateBuilder): PhoneIdentity? {
        if (!alias.startsWith(PREFIX)) return null
        return try {
            val key = keystore.getKey(alias, null) as? PrivateKey ?: return null
            val public = keystore.getCertificate(alias)?.publicKey as? ECPublicKey ?: return null
            val holding = holdingOf(key)
            if (policy.admits(holding)) identity(alias, key, public, holding, certificates) else null
        } catch (_: Exception) {
            // A key the platform will not use, or a certificate it will not sign, is a key that is not held.
            null
        }
    }

    override fun forget(alias: String) {
        if (alias.startsWith(PREFIX) && keystore.containsAlias(alias)) keystore.deleteEntry(alias)
    }

    override fun forgetAllBut(alias: String) {
        for (other in keystore.aliases().toList()) {
            if (other.startsWith(PREFIX) && other != alias) keystore.deleteEntry(other)
        }
    }

    private fun generate(alias: String, strongBox: Boolean): java.security.KeyPair {
        val spec = KeyGenParameterSpec.Builder(alias, KeyProperties.PURPOSE_SIGN)
            .setAlgorithmParameterSpec(ECGenParameterSpec("secp256r1"))
            .setDigests(KeyProperties.DIGEST_NONE, KeyProperties.DIGEST_SHA256)
            .setIsStrongBoxBacked(strongBox)
            .build()
        return KeyPairGenerator.getInstance(KeyProperties.KEY_ALGORITHM_EC, PROVIDER).apply { initialize(spec) }.generateKeyPair()
    }

    private fun holdingOf(key: PrivateKey): KeyHolding {
        val info = KeyFactory.getInstance(key.algorithm, PROVIDER).getKeySpec(key, KeyInfo::class.java)
        return KeyHoldings.of(info.securityLevel)
    }

    private fun identity(
        alias: String,
        key: PrivateKey,
        public: ECPublicKey,
        holding: KeyHolding,
        certificates: CertificateBuilder,
    ): PhoneIdentity {
        val point = PublicPoint.of(public.w.affineX, public.w.affineY)
        val der = certificates.build(point) { message ->
            try {
                Signature.getInstance("SHA256withECDSA").run {
                    initSign(key)
                    update(message)
                    sign()
                }
            } catch (_: Exception) {
                null
            }
        }
        val certificate = CertificateFactory.getInstance("X.509").generateCertificate(ByteArrayInputStream(der)) as X509Certificate
        return KeystoreIdentity(alias, holding, point, key, listOf(certificate))
    }

    private class KeystoreIdentity(
        override val alias: String,
        override val holding: KeyHolding,
        override val publicPoint: ByteArray,
        override val privateKey: PrivateKey,
        override val chain: List<X509Certificate>,
    ) : PhoneIdentity

    private companion object {
        const val PROVIDER = "AndroidKeyStore"
        const val PREFIX = "bravebot-phone-key-"
    }
}
