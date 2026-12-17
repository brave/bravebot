// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.ui

import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.withStyle

/** How a mark is drawn: monospace on the warning ground, a style no word from outside can take. */
fun markStyle(roles: Roles): SpanStyle = SpanStyle(
    fontFamily = FontFamily.Monospace,
    color = roles.warningInk,
    background = roles.warningBg,
)

/** The text of `runs`, each mark in the style only a mark takes. */
fun annotated(runs: List<Run>, roles: Roles): AnnotatedString = buildAnnotatedString {
    for (run in runs) {
        when (run) {
            is Run.Plain -> append(run.text)
            is Run.Marked -> withStyle(markStyle(roles)) { append(run.text) }
        }
    }
}

/** `runs`, drawn as plain text with no link or markup read in it. */
@Composable
fun RunsText(
    runs: List<Run>,
    style: TextStyle,
    color: Color,
    modifier: Modifier = Modifier,
) {
    val roles = LocalRoles.current
    val text = remember(runs, roles) { annotated(runs, roles) }
    Text(text = text, style = style, color = color, modifier = modifier)
}
