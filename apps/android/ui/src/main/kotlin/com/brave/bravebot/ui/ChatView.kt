// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.ui

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.text.input.setTextAndPlaceCursorAtEnd
import androidx.compose.material3.Surface
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import com.brave.bravebot.core.ChatActions

/**
 * The chat screen: the conversation as a card on the window, and the composer under it. It draws
 * `state` and calls `actions`, and holds only what the person is typing. [insets] says whether it
 * keeps clear of the system bars and the keyboard itself, or sits in a screen that does.
 */
@Composable
fun ChatView(state: ChatState, actions: ChatActions, modifier: Modifier = Modifier, insets: Boolean = true) {
    val roles = LocalRoles.current
    // Held in memory only: it is not part of the saved state, which would write a draft out.
    val draft = remember { TextFieldState() }
    Column(
        modifier
            .fillMaxSize()
            .background(roles.surfaceApp)
            .then(if (insets) Modifier.safeDrawingPadding().imePadding() else Modifier),
    ) {
        Surface(
            modifier = Modifier.weight(1f).fillMaxWidth().padding(Space.m),
            shape = RoundedCornerShape(Space.card),
            color = roles.surfacePanel,
            border = BorderStroke(1.dp, roles.borderHairline),
        ) {
            val composer = state.composer
            if (composer == null) {
                Box(Modifier.fillMaxSize().padding(Space.xl)) {
                    RunsText(state.notConnected, Type.large, roles.inkSecondary)
                }
            } else {
                Transcript(state, draft)
            }
        }
        state.card?.let { ApprovalCard(it, actions, Modifier.padding(horizontal = Space.m)) }
        state.composer?.let { Composer(it, draft, actions) }
    }
}

@Composable
private fun Transcript(state: ChatState, draft: TextFieldState) {
    val roles = LocalRoles.current
    val list = rememberLazyListState()
    // The list holds the omitted note, the empty session, the rows and the working line, so the last
    // item is counted from all of them, and a change to the last row, which a reply that grows is,
    // scrolls as a new row does.
    val items = listOfNotNull(state.omitted, state.empty).size + state.rows.size + listOfNotNull(state.working).size
    LaunchedEffect(state.rows.lastOrNull(), state.rows.size, state.working != null) {
        if (state.rows.isNotEmpty()) list.animateScrollToItem(items - 1)
    }
    LazyColumn(
        state = list,
        modifier = Modifier.fillMaxSize().padding(horizontal = Space.l),
        contentPadding = PaddingValues(vertical = Space.l),
        verticalArrangement = Arrangement.spacedBy(Space.s),
    ) {
        state.omitted?.let {
            item(key = "omitted") {
                RunsText(it, Type.meta, roles.inkTertiary, Modifier.padding(top = Space.l))
            }
        }
        state.empty?.let { item(key = "empty") { EmptySession(it, draft) } }
        items(state.rows, key = { it.id }) { RowCard(it) }
        state.working?.let { item(key = "working") { RunsText(it, Type.meta, roles.inkTertiary) } }
    }
}

@Composable
private fun EmptySession(empty: EmptyState, draft: TextFieldState) {
    val roles = LocalRoles.current
    Column(
        Modifier.fillMaxWidth().padding(vertical = Space.xxl),
        verticalArrangement = Arrangement.spacedBy(Space.m),
    ) {
        empty.readyIn?.let { RunsText(it, Type.heading, roles.inkPrimary) }
        RunsText(empty.lede, Type.body, roles.inkSecondary)
        empty.suggestionsHeading?.let { RunsText(it, Type.meta, roles.inkTertiary) }
        for (prompt in empty.suggestions) {
            RunsText(
                prompt,
                Type.body,
                roles.inkLink,
                Modifier
                    .fillMaxWidth()
                    .background(roles.surfaceSelected, RoundedCornerShape(Space.control))
                    .clickable { draft.setTextAndPlaceCursorAtEnd(prompt.plain()) }
                    .padding(Space.l),
            )
        }
    }
}
