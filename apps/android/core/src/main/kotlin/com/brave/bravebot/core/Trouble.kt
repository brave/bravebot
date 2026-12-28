// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.core

/** Why the phone cannot reach its host, as far as the platform says, so the screen can say what to do about it. */
enum class ConnectionTrouble {
    /** The phone has no secure lock screen, which the pairing and its keys need. */
    NoSecureLock,

    /** The app may not reach the local network. */
    LocalNetworkDenied,

    /**
     * The host refused, reset or closed the connection before the handshake. It is a host that is
     * off or unreachable, and also one restarted with a new key or that no longer holds this phone,
     * which accepts nothing until a phone is paired or pairing is open, so the phone never sees its key.
     */
    NotAccepted,

    /** No route to the host, or no answer in time. */
    NoRoute,
}

/**
 * The trouble to tell the person, from what the platform knows. The phone's own state comes first,
 * since nothing the host does can put it right: a missing secure lock screen, then a local network
 * permission that is off. Only then is the way the last attempt failed told. A failure that says
 * nothing more, such as a host with another key, is no trouble of this kind.
 */
fun troubleOf(hasSecureLock: Boolean, localNetworkGranted: Boolean, lastFailure: OpenFailureKind?): ConnectionTrouble? = when {
    !hasSecureLock -> ConnectionTrouble.NoSecureLock
    !localNetworkGranted -> ConnectionTrouble.LocalNetworkDenied
    lastFailure == OpenFailureKind.NotAccepted -> ConnectionTrouble.NotAccepted
    lastFailure == OpenFailureKind.Unreachable -> ConnectionTrouble.NoRoute
    else -> null
}
