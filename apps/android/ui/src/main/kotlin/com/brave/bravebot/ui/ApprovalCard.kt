// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.ui

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.text.input.clearText
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Checkbox
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Surface
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import com.brave.bravebot.core.ChatActions
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.launch

/**
 * The question pinned above the composer while it waits: what is asked and the lines that say about
 * what, which scroll inside the card, and the answers below them, which do not.
 *
 * The yes opens only when the presenter says so, and the presenter waits until the person has read
 * the card to its end, which only this screen can measure. Nothing here answers for the person: no
 * answer is a default, none takes focus, and a tap sends one answer for the request on screen.
 */
@Composable
fun ApprovalCard(card: CardState, actions: ChatActions, modifier: Modifier = Modifier) {
    // A question that replaces another is a new card: it is read from its top and not from where
    // the last one was left, or its yes could open on a card nobody has read.
    key(card.request) { CardContent(card, actions, modifier) }
}

@Composable
private fun CardContent(card: CardState, actions: ChatActions, modifier: Modifier) {
    val roles = LocalRoles.current
    val scroll = rememberScrollState()
    val scope = rememberCoroutineScope()
    val request = card.request
    // Read to its end: nothing is left to scroll to, which is at once for a card that fits.
    val atEnd by remember { derivedStateOf { !scroll.canScrollForward } }
    LaunchedEffect(request, atEnd, card.answers.afterReading) {
        if (atEnd && request != null && card.answers.afterReading) actions.readToEnd(request)
    }
    Surface(
        modifier = modifier.fillMaxWidth(),
        shape = RoundedCornerShape(Space.card),
        color = roles.surfacePanel,
        border = BorderStroke(1.dp, if (card.untrusted) roles.warningInk else roles.borderSubtle),
    ) {
        Column(Modifier.padding(Space.l), verticalArrangement = Arrangement.spacedBy(Space.s)) {
            Column(
                Modifier.heightIn(max = 280.dp).verticalScroll(scroll),
                verticalArrangement = Arrangement.spacedBy(Space.s),
            ) {
                RunsText(card.title, Type.bodyStrong, roles.inkPrimary)
                for (line in card.lines) LineView(line, roles.inkPrimary)
                for ((place, prompt) in card.prompts.withIndex()) {
                    PromptView(card, prompt, place, actions)
                }
            }
            card.answers.scrollHint?.let { RunsText(it, Type.meta, roles.inkTertiary) }
            val approve = card.answers.approve
            if (card.answerable && approve != null) {
                Row(
                    Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(Space.m, Alignment.End),
                ) {
                    OutlinedButton(
                        onClick = { scope.launch { card.answer(actions, yes = false) } },
                        enabled = card.answers.enabled,
                    ) {
                        RunsText(
                            card.answers.reject,
                            Type.body,
                            if (card.answers.enabled) roles.inkPrimary else roles.inkDisabled,
                        )
                    }
                    Button(
                        onClick = { scope.launch { card.answer(actions, yes = true) } },
                        enabled = card.answers.yesEnabled,
                        colors = ButtonDefaults.buttonColors(
                            containerColor = roles.accentFill,
                            contentColor = roles.accentOn,
                        ),
                    ) {
                        RunsText(
                            approve,
                            Type.body,
                            if (card.answers.yesEnabled) roles.accentOn else roles.inkDisabled,
                        )
                    }
                }
            }
        }
    }
}

/**
 * One of the agent's questions: what it asks, its choices, and a field for a typed answer. Taking a
 * choice and typing are two ways to one answer, and the presenter holds which one the person gave.
 */
@Composable
private fun PromptView(card: CardState, prompt: PromptState, place: Int, actions: ChatActions) {
    val roles = LocalRoles.current
    val enabled = card.answers.enabled
    Column(verticalArrangement = Arrangement.spacedBy(Space.s)) {
        RunsText(prompt.header, Type.bodyStrong, roles.inkPrimary)
        RunsText(prompt.question, Type.body, roles.inkPrimary)
        prompt.place?.let { RunsText(it, Type.meta, roles.inkTertiary) }
        for (choice in prompt.choices) {
            ChoiceView(choice, prompt.multiple, enabled) { card.choose(actions, place, choice) }
        }
        RunsText(prompt.typePrompt, Type.meta, roles.inkTertiary)
        // A plain remember: the Compose helper that makes a text field state saves the text for the system.
        val typed = remember { TextFieldState(prompt.typed) }
        val taken = prompt.taken
        // Taking a choice drops what was typed, so the field does not keep words that are not sent.
        LaunchedEffect(taken) { if (taken && typed.text.isNotEmpty()) typed.clearText() }
        LaunchedEffect(card.request, place) {
            snapshotFlow { typed.text.toString() }.drop(1).collect { card.typeAnswer(actions, place, it) }
        }
        val label = prompt.fieldLabel.plain()
        BasicTextField(
            state = typed,
            enabled = enabled,
            textStyle = Type.body.copy(color = roles.inkPrimary),
            cursorBrush = SolidColor(roles.accentFill),
            modifier = Modifier
                .fillMaxWidth()
                .background(roles.surfaceSunken, RoundedCornerShape(Space.control))
                .padding(Space.m)
                .semantics { contentDescription = label },
        )
    }
}

@Composable
private fun ChoiceView(choice: ChoiceState, multiple: Boolean, enabled: Boolean, onTake: () -> Unit) {
    val roles = LocalRoles.current
    Row(
        Modifier
            .fillMaxWidth()
            .selectable(
                selected = choice.taken,
                enabled = enabled,
                role = if (multiple) Role.Checkbox else Role.RadioButton,
                onClick = onTake,
            ),
        horizontalArrangement = Arrangement.spacedBy(Space.m),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (multiple) {
            Checkbox(checked = choice.taken, onCheckedChange = null, enabled = enabled)
        } else {
            RadioButton(selected = choice.taken, onClick = null, enabled = enabled)
        }
        Column(Modifier.weight(1f)) {
            RunsText(choice.label, Type.body, if (enabled) roles.inkPrimary else roles.inkDisabled)
            choice.detail?.let { RunsText(it, Type.meta, roles.inkTertiary) }
        }
    }
}
