// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.KeyboardType
import uniffi.bravebot_session_bindings.PairingTone

/**
 * The pairing screen: a field for the invitation the host shows, the host's address and the start of
 * its key hash once the invitation reads, a button, the code to type on the host, and how the pairing
 * ended. It holds no words: it draws [state]. [extra] is drawn at the bottom, for what only a debug
 * build offers.
 */
@Composable
fun PairingView(
    state: PairingState,
    onTyped: (String) -> Unit,
    onPair: () -> Unit,
    onReplace: () -> Unit,
    onKeep: () -> Unit,
    onWorkspace: (String) -> Unit,
    onSettings: () -> Unit,
    modifier: Modifier = Modifier,
    extra: @Composable () -> Unit = {},
) {
    val roles = LocalRoles.current
    Column(
        modifier
            .fillMaxSize()
            .safeDrawingPadding()
            .verticalScroll(rememberScrollState())
            .padding(Space.xl),
        verticalArrangement = Arrangement.spacedBy(Space.l),
    ) {
        val label = state.invitationLabel.plain()
        OutlinedTextField(
            value = state.text,
            onValueChange = onTyped,
            label = { Text(label) },
            keyboardOptions = KeyboardOptions(autoCorrectEnabled = false, keyboardType = KeyboardType.Ascii),
            modifier = Modifier.fillMaxWidth().semantics { contentDescription = label },
        )
        RunsText(state.hint, Type.meta, roles.inkSecondary)
        val workspaceLabel = state.workspaceLabel.plain()
        OutlinedTextField(
            value = state.workspace,
            onValueChange = onWorkspace,
            label = { Text(workspaceLabel) },
            singleLine = true,
            keyboardOptions = KeyboardOptions(autoCorrectEnabled = false, keyboardType = KeyboardType.Ascii),
            modifier = Modifier.fillMaxWidth().semantics { contentDescription = workspaceLabel },
        )
        RunsText(state.workspaceHint, Type.meta, roles.inkSecondary)
        state.host?.let { host ->
            Labelled(host.addressLabel, host.addresses)
            Labelled(host.keyLabel, host.keyStart)
        }
        Button(onClick = onPair, enabled = state.canPair) { RunsText(state.pairLabel, Type.body, Color.Unspecified) }
        state.question?.let { question ->
            RunsText(question.ask, Type.body, roles.inkPrimary)
            Row(horizontalArrangement = Arrangement.spacedBy(Space.m)) {
                Button(onClick = onReplace) { RunsText(question.confirm, Type.body, Color.Unspecified) }
                OutlinedButton(onClick = onKeep) { RunsText(question.cancel, Type.body, roles.inkPrimary) }
            }
        }
        state.waiting?.let { RunsText(it, Type.body, roles.inkSecondary) }
        state.code?.let { code ->
            RunsText(code.label, Type.body, roles.inkPrimary)
            Text(code.digits, style = Type.heading, color = roles.inkPrimary)
        }
        state.note?.let { note ->
            val ink = when (note.tone) {
                PairingTone.PLAIN -> roles.inkPrimary
                PairingTone.GOOD -> roles.successInk
                PairingTone.BAD -> roles.errorInk
            }
            RunsText(note.words, Type.body, ink)
        }
        state.settings?.let { OutlinedButton(onClick = onSettings) { RunsText(it, Type.body, roles.inkPrimary) } }
        state.connected?.let { connected ->
            RunsText(connected.status, Type.bodyStrong, roles.inkPrimary)
            Labelled(connected.addressLabel, connected.address)
        }
        extra()
    }
}

@Composable
private fun Labelled(label: List<Run>, value: String) {
    val roles = LocalRoles.current
    Column(verticalArrangement = Arrangement.spacedBy(Space.s)) {
        RunsText(label, Type.meta, roles.inkSecondary)
        Text(value, style = Type.code, color = roles.inkPrimary)
    }
}

/** A secondary button with [label] as its words, for what a build adds below the pairing screen. */
@Composable
fun SecondaryButton(label: String, onClick: () -> Unit) {
    OutlinedButton(onClick = onClick) { Text(label) }
}
