// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot

import android.content.pm.ActivityInfo
import android.content.res.Configuration
import android.os.Bundle
import android.view.WindowManager
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import com.brave.bravebot.core.Language
import com.brave.bravebot.core.NoActions
import com.brave.bravebot.core.Running
import com.brave.bravebot.core.WindowPolicy
import com.brave.bravebot.ui.BindingsPairingRules
import com.brave.bravebot.ui.BindingsSaid
import com.brave.bravebot.ui.BraveTheme
import com.brave.bravebot.ui.ChatModel
import com.brave.bravebot.ui.ChatView
import com.brave.bravebot.ui.PairingModel
import com.brave.bravebot.ui.PairingView
import java.util.Locale
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel

/**
 * The app's screens: pairing, and in a debug build the recorded session. This is where the pieces
 * are wired together by hand, the device's language, the model the presenter tells, and the phone's
 * link, so the modules that draw and decide call no Android service of their own.
 */
class MainActivity : ComponentActivity() {
    private var phone: Phone? = null
    private var running: Running? = null
    private var recording by mutableStateOf<ChatModel?>(null)
    private var pairing: PairingModel? = null
    private var lockedOrientation: Int? = null
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val localNetwork = ActivityLocalNetwork(this)
    private val said = BindingsSaid(Language { Locale.getDefault().toLanguageTag() })

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(null)
        if (WindowPolicy.secure(BuildConfig.DEBUG)) {
            window.setFlags(WindowManager.LayoutParams.FLAG_SECURE, WindowManager.LayoutParams.FLAG_SECURE)
        }
        lockPhoneToPortrait()
        enableEdgeToEdge()
        val phone = Phone(applicationContext).also { this.phone = it }
        val model = PairingModel(
            said = said,
            rules = BindingsPairingRules,
            read = phone::read,
            pairWith = phone::pair,
            security = phone.security,
            localNetwork = localNetwork,
            pairedAddress = phone::pairedAddress,
            onPaired = phone::retry,
            scope = scope,
            link = phone.status.state,
        )
        pairing = model
        setContent {
            BraveTheme {
                val chat = recording
                if (chat == null) {
                    val state by model.state.collectAsState()
                    PairingView(state, model::typed, model::pair, model::replace, model::keep) { DebugActions(openRecordedSession = ::openRecording) }
                } else {
                    BackHandler { closeRecording() }
                    val state by chat.state.collectAsState()
                    ChatView(state, running ?: NoActions)
                }
            }
        }
    }

    /**
     * A phone stays in portrait and a tablet, an unfolded foldable or a desktop window rotates.
     * The size is read again whenever the configuration changes, since a foldable opened and
     * desktop mode change it with no new activity. It is the display's, not the window's: before
     * Android 16 a request honoured on a large display letterboxes the window, whose own size would
     * then read as a phone's. From Android 16, an app that targets it has the request ignored on a
     * display of 600 dp or more.
     */
    private fun lockPhoneToPortrait() {
        val display = windowManager.maximumWindowMetrics.bounds
        val wanted = if (WindowPolicy.portraitOnly(display.width(), display.height(), resources.displayMetrics.density)) {
            ActivityInfo.SCREEN_ORIENTATION_PORTRAIT
        } else {
            ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
        }
        // The setter is a call to the system, and the manifest hands this activity many kinds of
        // change, so it is made only when the answer changed from the last one made here.
        if (lockedOrientation != wanted) {
            lockedOrientation = wanted
            requestedOrientation = wanted
        }
    }

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        lockPhoneToPortrait()
    }

    private fun openRecording() {
        val chat = ChatModel(said)
        running = startSession(chat)
        recording = chat
    }

    private fun closeRecording() {
        running?.close()
        running = null
        recording = null
    }

    override fun onStart() {
        super.onStart()
        pairing?.refresh()
        running?.setForeground(true)
        phone?.foreground()
    }

    override fun onStop() {
        running?.setForeground(false)
        phone?.background()
        super.onStop()
    }

    override fun onDestroy() {
        scope.cancel()
        running?.close()
        phone?.close()
        super.onDestroy()
    }
}
