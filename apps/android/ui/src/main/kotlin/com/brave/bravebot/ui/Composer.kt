// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.text.input.delete
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import com.brave.bravebot.core.ChatActions
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.launch
import uniffi.bravebot_session_bindings.ComposerControl

/**
 * The composer: the line that says why sending is not possible or what failed, a message box, and
 * the control at its corner, which sends, or stops a turn that is running. The draft is held by
 * the caller in memory and is never saved.
 */
@Composable
fun Composer(
    composer: ComposerState,
    draft: TextFieldState,
    actions: ChatActions,
    modifier: Modifier = Modifier,
) {
    val roles = LocalRoles.current
    val scope = rememberCoroutineScope()
    // The presenter decides what a change to the text means, such as that the line about a refused send was about text that is no longer there.
    LaunchedEffect(draft) { snapshotFlow { draft.text.toString() }.drop(1).collect { actions.edited() } }
    Column(modifier.fillMaxWidth().padding(Space.m), verticalArrangement = Arrangement.spacedBy(Space.s)) {
        composer.note?.let { RunsText(it, Type.meta, roles.inkSecondary) }
        Row(
            Modifier
                .fillMaxWidth()
                .background(if (composer.editable) roles.surfacePanel else roles.surfaceSunken, RoundedCornerShape(Space.field))
                .padding(start = Space.l, top = Space.s, bottom = Space.s, end = Space.s),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(Space.m),
        ) {
            val label = composer.label.plain()
            Box(Modifier.weight(1f)) {
                if (draft.text.isEmpty()) {
                    RunsText(composer.placeholder, Type.body, if (composer.editable) roles.inkTertiary else roles.inkDisabled)
                }
                BasicTextField(
                    state = draft,
                    enabled = composer.editable,
                    textStyle = Type.body.copy(color = if (composer.editable) roles.inkPrimary else roles.inkDisabled),
                    cursorBrush = SolidColor(roles.accentFill),
                    modifier = Modifier.fillMaxWidth().semantics { contentDescription = label },
                )
            }
            val name = composer.controlName
            if (composer.control != ComposerControl.NOT_OFFERED && name != null) {
                val stopping = composer.control == ComposerControl.CANCEL
                val enabled = stopping || (composer.canSend && draft.text.isNotBlank())
                val hint = composer.cancelHint.plain()
                Button(
                    onClick = {
                        if (stopping) {
                            actions.cancel()
                        } else {
                            val text = draft.text.toString()
                            // The text leaves the box only once the host has accepted it, and only
                            // that much of it, so what was typed meanwhile stays.
                            scope.launch {
                                if (actions.send(text)) {
                                    draft.edit {
                                        if (asCharSequence().startsWith(text)) delete(0, text.length)
                                    }
                                }
                            }
                        }
                    },
                    enabled = enabled,
                    colors = ButtonDefaults.buttonColors(
                        containerColor = roles.accentFill,
                        contentColor = roles.accentOn,
                    ),
                    modifier = Modifier.widthIn(min = 88.dp).then(
                        if (stopping) Modifier.semantics { contentDescription = hint } else Modifier,
                    ),
                ) {
                    RunsText(name, Type.body, if (enabled) roles.accentOn else roles.inkDisabled)
                }
            }
        }
    }
}
