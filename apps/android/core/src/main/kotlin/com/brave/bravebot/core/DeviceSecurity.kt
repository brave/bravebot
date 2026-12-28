// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.core

/** What the platform says about how the phone is protected. */
fun interface DeviceSecurity {
    /** Whether the phone has a PIN, pattern, password or biometric lock screen. */
    fun hasSecureLock(): Boolean
}

/**
 * What the phone's lock screen decides. A phone with no secure lock is never locked, so the
 * encryption that needs an unlocked device protects nothing on it. The app therefore neither pairs
 * nor uses a pairing it kept while the phone has none, and says so.
 */
class SecureLockPolicy(private val security: DeviceSecurity) {
    fun mayPair(): Boolean = security.hasSecureLock()

    fun mayUseKeptPairing(): Boolean = security.hasSecureLock()
}

/**
 * Whether the app may reach the local network, which Android 17 and later gate behind a permission
 * the person grants. An earlier release gates nothing, so it reports the access as granted.
 */
interface LocalNetworkAccess {
    fun granted(): Boolean

    /** Asks the person, if the platform asks, and says whether the access is granted. */
    suspend fun request(): Boolean
}
