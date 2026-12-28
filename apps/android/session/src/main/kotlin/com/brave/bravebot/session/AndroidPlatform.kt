// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.session

import android.app.KeyguardManager
import android.content.Context
import android.net.ssl.SSLSockets
import com.brave.bravebot.core.DeviceSecurity
import com.brave.bravebot.core.TlsExporter
import uniffi.bravebot_session_bindings.exporterContext
import uniffi.bravebot_session_bindings.exporterLabel

/** Whether the phone has a PIN, pattern, password or biometric lock screen. */
class AndroidDeviceSecurity(context: Context) : DeviceSecurity {
    private val keyguard = context.getSystemService(KeyguardManager::class.java)

    override fun hasSecureLock(): Boolean = keyguard.isDeviceSecure
}

/** The TLS exporter value the platform's stack gives, for the label and the context the core names. */
class AndroidTlsExporter : TlsExporter {
    override fun export(socket: javax.net.ssl.SSLSocket): ByteArray =
        SSLSockets.exportKeyingMaterial(socket, exporterLabel(), exporterContext(), EXPORTER_LENGTH)
            ?: throw javax.net.ssl.SSLException("the platform gave no exporter value")

    private companion object {
        const val EXPORTER_LENGTH = 32
    }
}
