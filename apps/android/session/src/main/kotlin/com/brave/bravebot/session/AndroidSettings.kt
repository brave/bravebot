// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.session

import android.app.admin.DevicePolicyManager
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.provider.Settings

/** Opens the phone's own settings, where a walkthrough's missing secure lock screen and denied local network permission are put right. */
class AndroidSettings(private val context: Context) {
    /** The screen that sets a PIN, pattern or password. */
    fun openLockSettings() = open(Intent(DevicePolicyManager.ACTION_SET_NEW_PASSWORD))

    /** The app's own settings, where its permissions are. */
    fun openAppSettings() =
        open(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", context.packageName, null)))

    private fun open(intent: Intent) {
        try {
            context.startActivity(intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        } catch (_: android.content.ActivityNotFoundException) {
            // A phone with no such screen has nothing to open, and the walkthrough's words still say what to do.
        }
    }
}
