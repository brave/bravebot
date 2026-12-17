// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.ui

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Surface
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.unit.dp

/** The conversation reads at the large size, and the text inside a card at the body size. */
private fun Style.textStyle(inConversation: Boolean): TextStyle = when (this) {
    Style.Body -> if (inConversation) Type.large else Type.body
    Style.Strong -> Type.bodyStrong
    Style.Meta -> Type.meta
    Style.Code -> Type.code
}

private val CONVERSATION = setOf(Tone.Prompt, Tone.Reply, Tone.Narration)

/**
 * One line: its runs in its style, and a changed line on the ground of what was done to it. A line
 * of a change also carries its words for a screen reader, since a ground is not read out.
 */
@Composable
fun LineView(line: Line, ink: Color, inConversation: Boolean = false) {
    val roles = LocalRoles.current
    val (ground, tint) = when (line.change) {
        Change.Added -> roles.successBg to roles.successInk
        Change.Removed -> roles.errorBg to roles.errorInk
        Change.None -> Color.Transparent to ink
    }
    val description = line.description
    RunsText(
        line.runs,
        line.style.textStyle(inConversation),
        tint,
        Modifier
            .fillMaxWidth()
            .background(ground)
            .then(if (description != null) Modifier.semantics { contentDescription = description } else Modifier),
    )
}

/** One row of the transcript: its lines, in the card its kind has. */
@Composable
fun RowCard(row: UiRow, modifier: Modifier = Modifier) {
    val roles = LocalRoles.current
    val (fill, edge, ink) = when (row.tone) {
        Tone.Prompt -> Triple(roles.surfaceSelected, roles.surfaceSelected, roles.inkPrimary)
        Tone.Quarantine -> Triple(roles.surfaceSunken, roles.warningInk, roles.inkPrimary)
        Tone.Approval -> Triple(roles.surfaceSunken, roles.borderSubtle, roles.inkPrimary)
        Tone.Error -> Triple(roles.errorBg, roles.errorInk, roles.errorInk)
        Tone.Activity, Tone.Notice -> Triple(Color.Transparent, Color.Transparent, roles.inkSecondary)
        Tone.Reply, Tone.Narration -> Triple(Color.Transparent, Color.Transparent, roles.inkPrimary)
    }
    Surface(
        modifier = modifier.fillMaxWidth(),
        shape = RoundedCornerShape(Space.card),
        color = fill,
        border = if (edge == Color.Transparent) null else BorderStroke(1.dp, edge),
    ) {
        Column(
            Modifier.padding(if (fill == Color.Transparent) 0.dp else Space.l),
            verticalArrangement = Arrangement.spacedBy(Space.s),
        ) {
            for (line in row.lines) {
                val color = if (line.style == Style.Meta && row.tone != Tone.Error) roles.inkTertiary else ink
                LineView(line, color, row.tone in CONVERSATION)
            }
        }
    }
}
