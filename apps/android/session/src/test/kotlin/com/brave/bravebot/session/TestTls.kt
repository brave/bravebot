// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.session

import com.brave.bravebot.core.KeyHolding
import com.brave.bravebot.core.PhoneIdentity
import com.brave.bravebot.core.PublicPoint
import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.net.ServerSocket
import java.net.Socket
import java.security.KeyPair
import java.security.KeyPairGenerator
import java.security.KeyStore
import java.security.PrivateKey
import java.security.Signature
import java.security.cert.CertificateFactory
import java.security.cert.X509Certificate
import java.security.interfaces.ECPublicKey
import java.security.spec.ECGenParameterSpec
import javax.net.ssl.KeyManagerFactory
import javax.net.ssl.SSLContext
import javax.net.ssl.SSLEngine
import javax.net.ssl.SSLServerSocket
import javax.net.ssl.TrustManager
import javax.net.ssl.X509ExtendedTrustManager

/** A host's trust in a client: any certificate, since the host pins the key it was paired with in its registry. */
object AnyClient : X509ExtendedTrustManager() {
    override fun checkClientTrusted(chain: Array<X509Certificate>?, authType: String?) = Unit

    override fun checkClientTrusted(chain: Array<X509Certificate>?, authType: String?, socket: Socket?) = Unit

    override fun checkClientTrusted(chain: Array<X509Certificate>?, authType: String?, engine: SSLEngine?) = Unit

    override fun checkServerTrusted(chain: Array<X509Certificate>?, authType: String?) = Unit

    override fun checkServerTrusted(chain: Array<X509Certificate>?, authType: String?, socket: Socket?) = Unit

    override fun checkServerTrusted(chain: Array<X509Certificate>?, authType: String?, engine: SSLEngine?) = Unit

    override fun getAcceptedIssuers(): Array<X509Certificate> = emptyArray()
}

/** Runs [step] and goes on whether it fails or not, for the end of a test server's connection. */
fun quietly(step: () -> Unit) {
    try {
        step()
    } catch (_: Exception) {
    }
}

/** A P-256 key and a self-signed certificate for it, as the phone's and a host's are. */
class TestKey(override val alias: String = "test-key") : PhoneIdentity {
    private val pair: KeyPair = KeyPairGenerator.getInstance("EC").apply { initialize(ECGenParameterSpec("secp256r1")) }.generateKeyPair()
    override val holding = KeyHolding.TrustedEnvironment
    override val publicPoint: ByteArray = (pair.public as ECPublicKey).let { PublicPoint.of(it.w.affineX, it.w.affineY) }
    override val privateKey: PrivateKey = pair.private
    override val chain: List<X509Certificate> = listOf(selfSigned(pair))

    val certificate: ByteArray get() = chain.first().encoded

    companion object {
        private fun tlv(tag: Int, content: ByteArray): ByteArray {
            val out = ByteArrayOutputStream()
            out.write(tag)
            val n = content.size
            when {
                n < 128 -> out.write(n)
                n < 256 -> { out.write(0x81); out.write(n) }
                else -> { out.write(0x82); out.write(n shr 8); out.write(n and 0xFF) }
            }
            out.write(content)
            return out.toByteArray()
        }

        private fun seq(vararg parts: ByteArray) = tlv(0x30, parts.reduce { a, b -> a + b })

        private fun selfSigned(pair: KeyPair): X509Certificate {
            val ecdsaSha256 = seq(tlv(0x06, byteArrayOf(0x2A, 0x86.toByte(), 0x48, 0xCE.toByte(), 0x3D, 0x04, 0x03, 0x02)))
            val name = seq(tlv(0x31, seq(tlv(0x06, byteArrayOf(0x55, 0x04, 0x03)), tlv(0x0C, "test".toByteArray()))))
            val validity = seq(tlv(0x17, "200101000000Z".toByteArray()), tlv(0x17, "490101000000Z".toByteArray()))
            val tbs = seq(
                tlv(0xA0, tlv(0x02, byteArrayOf(2))),
                tlv(0x02, byteArrayOf(1)),
                ecdsaSha256,
                name,
                validity,
                name,
                pair.public.encoded,
            )
            val signature = Signature.getInstance("SHA256withECDSA").run {
                initSign(pair.private)
                update(tbs)
                sign()
            }
            val der = seq(tbs, ecdsaSha256, tlv(0x03, byteArrayOf(0) + signature))
            return CertificateFactory.getInstance("X.509").generateCertificate(ByteArrayInputStream(der)) as X509Certificate
        }

        /** A server socket that speaks TLS with [key], asks for the client's certificate and takes any. */
        fun server(key: TestKey, protocols: Array<String> = arrayOf("TLSv1.3")): SSLServerSocket {
            val keystore = KeyStore.getInstance("PKCS12").apply {
                load(null)
                setKeyEntry("host", key.privateKey, CharArray(0), key.chain.toTypedArray())
            }
            val keys = KeyManagerFactory.getInstance(KeyManagerFactory.getDefaultAlgorithm()).apply { init(keystore, CharArray(0)) }
            val context = SSLContext.getInstance("TLS").apply {
                init(keys.keyManagers, arrayOf<TrustManager>(AnyClient), null)
            }
            val socket = context.serverSocketFactory.createServerSocket(0) as SSLServerSocket
            socket.enabledProtocols = protocols
            socket.needClientAuth = true
            return socket
        }

        /** The loopback address and [port], as the core hands an address over. */
        fun loopback(port: Int) = com.brave.bravebot.core.HostEndpoint(byteArrayOf(127, 0, 0, 1), port)

        /** A port nothing listens on. */
        fun closedPort(): Int = ServerSocket(0).use { it.localPort }
    }
}
