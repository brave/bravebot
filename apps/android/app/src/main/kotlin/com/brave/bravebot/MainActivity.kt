// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot

import android.app.Activity
import android.os.Bundle
import android.view.Gravity
import android.view.WindowInsets
import android.view.WindowManager
import android.widget.FrameLayout
import android.widget.TextView
import com.brave.bravebot.core.WindowPolicy
import java.util.Locale
import uniffi.bravebot_session_bindings.ListStatus
import uniffi.bravebot_session_bindings.Piece
import uniffi.bravebot_session_bindings.listStatusMessage

/**
 * The app's one screen so far: a line of the phone's words, said in Rust in the device's language,
 * to show the build carries them.
 */
class MainActivity : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(null)
        if (WindowPolicy.secure(BuildConfig.DEBUG)) {
            window.setFlags(WindowManager.LayoutParams.FLAG_SECURE, WindowManager.LayoutParams.FLAG_SECURE)
        }
        // The window is laid out behind the system bars on Android 15 and later, so the line is
        // kept clear of them and of a display cutout, and it is as big as its text so its bounds are the words' own.
        val words = listStatusMessage(Locale.getDefault().toLanguageTag(), ListStatus.EMPTY)
            ?.pieces
            ?.joinToString("") { (it as? Piece.Words)?.text.orEmpty() }
        val line = TextView(this).apply { text = words }
        val root = FrameLayout(this).apply {
            addView(
                line,
                FrameLayout.LayoutParams(
                    FrameLayout.LayoutParams.WRAP_CONTENT,
                    FrameLayout.LayoutParams.WRAP_CONTENT,
                    Gravity.TOP or Gravity.START,
                ),
            )
            setOnApplyWindowInsetsListener { view, insets ->
                val bars = insets.getInsets(
                    WindowInsets.Type.systemBars() or WindowInsets.Type.displayCutout(),
                )
                view.setPadding(bars.left, bars.top, bars.right, bars.bottom)
                insets
            }
        }
        setContentView(root)
    }
}
