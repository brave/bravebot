// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot

import android.content.pm.PackageManager
import android.os.Build
import androidx.activity.ComponentActivity
import androidx.activity.result.contract.ActivityResultContracts
import com.brave.bravebot.core.LocalNetworkAccess
import kotlin.coroutines.resume
import kotlinx.coroutines.suspendCancellableCoroutine

/**
 * The local network permission, which Android 17 and later ask the person for before an app reaches
 * a host on the same network. An earlier release asks nothing, so the access is granted there.
 */
class ActivityLocalNetwork(private val activity: ComponentActivity) : LocalNetworkAccess {
    private var answer: ((Boolean) -> Unit)? = null
    private val launcher = activity.registerForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        answer?.invoke(granted)
        answer = null
    }

    override fun granted(): Boolean =
        Build.VERSION.SDK_INT < FIRST_RELEASE_THAT_ASKS ||
            activity.checkSelfPermission(PERMISSION) == PackageManager.PERMISSION_GRANTED

    override suspend fun request(): Boolean = suspendCancellableCoroutine { continuation ->
        answer = { granted -> continuation.resume(granted) }
        continuation.invokeOnCancellation { answer = null }
        // The request is made from the main thread, whichever thread asks.
        activity.runOnUiThread {
            // The activity may have been destroyed since the request was made, which unregisters the launcher.
            if (!activity.isDestroyed) launcher.launch(PERMISSION)
        }
    }

    companion object {
        const val PERMISSION = "android.permission.ACCESS_LOCAL_NETWORK"
        const val FIRST_RELEASE_THAT_ASKS = 37
    }
}
