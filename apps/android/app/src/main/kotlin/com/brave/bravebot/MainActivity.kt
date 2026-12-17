// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot

import android.os.Bundle
import android.view.WindowManager
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import com.brave.bravebot.core.Language
import com.brave.bravebot.core.NoActions
import com.brave.bravebot.core.Running
import com.brave.bravebot.core.WindowPolicy
import com.brave.bravebot.ui.BindingsSaid
import com.brave.bravebot.ui.BraveTheme
import com.brave.bravebot.ui.ChatModel
import com.brave.bravebot.ui.ChatView
import java.util.Locale

/**
 * The app's one screen: the chat. This is where the pieces are wired together by hand, the
 * device's language, the model the presenter tells, and the session it is told by, so the modules
 * that draw and decide call no Android service of their own.
 */
class MainActivity : ComponentActivity() {
    private var running: Running? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(null)
        if (WindowPolicy.secure(BuildConfig.DEBUG)) {
            window.setFlags(WindowManager.LayoutParams.FLAG_SECURE, WindowManager.LayoutParams.FLAG_SECURE)
        }
        enableEdgeToEdge()
        val model = ChatModel(BindingsSaid(Language { Locale.getDefault().toLanguageTag() }))
        val session = startSession(model)
        running = session
        setContent {
            BraveTheme {
                val state by model.state.collectAsState()
                ChatView(state, session ?: NoActions)
            }
        }
    }

    override fun onStart() {
        super.onStart()
        running?.setForeground(true)
    }

    override fun onStop() {
        running?.setForeground(false)
        super.onStop()
    }

    override fun onDestroy() {
        running?.close()
        super.onDestroy()
    }
}
