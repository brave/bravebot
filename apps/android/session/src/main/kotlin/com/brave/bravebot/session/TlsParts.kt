// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.session

import com.brave.bravebot.core.PhoneIdentity
import java.net.Socket
import java.security.Principal
import java.security.PrivateKey
import java.security.cert.CertificateException
import java.security.cert.X509Certificate
import java.util.concurrent.atomic.AtomicBoolean
import javax.net.ssl.SSLEngine
import javax.net.ssl.X509ExtendedKeyManager
import javax.net.ssl.X509ExtendedTrustManager

/** Presents the phone's identity as the client certificate, whatever the host asks for. */
class PhoneKeyManager(private val identity: PhoneIdentity) : X509ExtendedKeyManager() {
    override fun getClientAliases(keyType: String?, issuers: Array<Principal>?) = arrayOf(ALIAS)

    override fun chooseClientAlias(keyTypes: Array<String>?, issuers: Array<Principal>?, socket: Socket?) = ALIAS

    override fun chooseEngineClientAlias(keyTypes: Array<String>?, issuers: Array<Principal>?, engine: SSLEngine?) = ALIAS

    override fun getServerAliases(keyType: String?, issuers: Array<Principal>?): Array<String>? = null

    override fun chooseServerAlias(keyType: String?, issuers: Array<Principal>?, socket: Socket?): String? = null

    override fun getCertificateChain(alias: String?): Array<X509Certificate>? =
        if (alias == ALIAS) identity.chain.toTypedArray() else null

    override fun getPrivateKey(alias: String?): PrivateKey? = if (alias == ALIAS) identity.privateKey else null

    private companion object {
        const val ALIAS = "phone"
    }
}

/**
 * Accepts the host only if [hostMatches] says its certificate holds the pinned key, which the core
 * decides. No certificate authority is asked, and no name is checked. It remembers that it refused,
 * since the platform reports a refused handshake as a plain failure of the handshake.
 */
class PinnedTrust(private val hostMatches: (ByteArray) -> Boolean) : X509ExtendedTrustManager() {
    private val refused = AtomicBoolean(false)
    @Volatile
    var hostCertificate: ByteArray? = null
        private set

    /** Whether the host's key was not the pinned one. */
    val refusedHost: Boolean get() = refused.get()

    private fun check(chain: Array<X509Certificate>?) {
        val certificate = chain?.firstOrNull()?.encoded ?: throw CertificateException("the host sent no certificate")
        hostCertificate = certificate
        if (!hostMatches(certificate)) {
            refused.set(true)
            throw CertificateException("the host's key is not the pinned one")
        }
    }

    override fun checkServerTrusted(chain: Array<X509Certificate>?, authType: String?) = check(chain)

    override fun checkServerTrusted(chain: Array<X509Certificate>?, authType: String?, socket: Socket?) = check(chain)

    override fun checkServerTrusted(chain: Array<X509Certificate>?, authType: String?, engine: SSLEngine?) = check(chain)

    override fun checkClientTrusted(chain: Array<X509Certificate>?, authType: String?) = refuseClient()

    override fun checkClientTrusted(chain: Array<X509Certificate>?, authType: String?, socket: Socket?) = refuseClient()

    override fun checkClientTrusted(chain: Array<X509Certificate>?, authType: String?, engine: SSLEngine?) = refuseClient()

    override fun getAcceptedIssuers(): Array<X509Certificate> = emptyArray()

    private fun refuseClient(): Nothing = throw CertificateException("this phone is a client and trusts no client")
}
