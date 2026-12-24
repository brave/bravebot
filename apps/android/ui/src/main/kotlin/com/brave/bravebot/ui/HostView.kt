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
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.key
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import com.brave.bravebot.core.ChatActions
import com.brave.bravebot.core.Panes
import com.brave.bravebot.core.panesFor

/** The width of the sessions list and of Calls made, as a pane beside the conversation or as a drawer. */
private val PaneWidth = 320.dp

/**
 * The screens of a paired phone: the conversation with the sessions list and Calls made. On a window
 * the size class calls Expanded the three sit side by side; on a narrower one the list and Calls made
 * are drawers over the conversation, and Back closes the one that is open first ([HostCommands.back]). It draws
 * [state], calls [commands] and [actions], and holds nothing else.
 */
@Composable
fun HostView(state: HostState, commands: HostCommands, actions: ChatActions, modifier: Modifier = Modifier) {
    val roles = LocalRoles.current
    // The window's own width, which is not the screen's in a split-screen window or on a folded phone.
    val density = LocalDensity.current
    val panes = panesFor((LocalWindowInfo.current.containerSize.width / density.density).toInt())
    // Beside the conversation the list and Calls made are always shown, so a drawer left open on a
    // narrow window is closed, and the list is asked for as a drawer is when it opens.
    LaunchedEffect(panes) {
        if (panes == Panes.Three) {
            commands.closeSessions()
            commands.closeCalls()
            commands.sessionsShown()
        }
    }
    Column(modifier.fillMaxSize().background(roles.surfaceApp).safeDrawingPadding()) {
        LinkBanner(state.link, commands)
        when (panes) {
            Panes.Three -> Row(Modifier.weight(1f).fillMaxWidth()) {
                Surface(Modifier.width(PaneWidth).fillMaxHeight(), color = roles.surfacePanel) { SessionsPane(state.sessions, commands) }
                Conversation(state, commands, actions, drawers = false, modifier = Modifier.weight(1f))
                Surface(Modifier.width(PaneWidth).fillMaxHeight(), color = roles.surfacePanel) {
                    state.chat?.calls?.let { CallsPane(it) }
                }
            }
            Panes.Drawers -> Box(Modifier.weight(1f).fillMaxWidth()) {
                Conversation(state, commands, actions, drawers = true, modifier = Modifier.fillMaxSize())
                if (state.sessionsOpen) {
                    SidePanel(start = true, onClose = commands::closeSessions) { SessionsPane(state.sessions, commands) }
                }
                if (state.callsOpen) {
                    SidePanel(start = false, onClose = commands::closeCalls) { state.chat?.calls?.let { CallsPane(it) } }
                }
            }
        }
    }
    // The question is whether closing should stop the running turn, so it is asked only while one runs.
    state.chat?.close?.takeIf { state.confirmingClose && it.running != null }?.let { close ->
        AlertDialog(
            onDismissRequest = commands::keepOpen,
            text = { close.running?.let { RunsText(it, Type.body, roles.inkPrimary) } },
            confirmButton = { TextButton(onClick = commands::confirmClose) { RunsText(close.label, Type.body, roles.errorInk) } },
            dismissButton = {
                TextButton(onClick = commands::keepOpen) { close.keep?.let { RunsText(it, Type.body, roles.inkPrimary) } }
            },
        )
    }
}

@Composable
private fun Conversation(state: HostState, commands: HostCommands, actions: ChatActions, drawers: Boolean, modifier: Modifier) {
    val roles = LocalRoles.current
    val sessionId = state.sessionId
    Column(modifier) {
        Head(state, commands, drawers)
        val chat = state.chat
        if (chat == null) {
            Box(Modifier.weight(1f).fillMaxWidth().padding(Space.xl)) {
                RunsText(state.link.status, Type.large, roles.inkSecondary)
            }
        } else {
            // What the screen holds, the draft and the scroll, belongs to one session: another session starts clean.
            key(sessionId) { ChatView(chat, actions, Modifier.weight(1f), insets = false) }
        }
    }
}

@Composable
private fun Head(state: HostState, commands: HostCommands, drawers: Boolean) {
    val roles = LocalRoles.current
    val chat = state.chat
    Column(Modifier.fillMaxWidth().padding(horizontal = Space.m, vertical = Space.s)) {
        // A row that wraps, so a large text size moves a button to the next line instead of breaking its words.
        FlowRow(verticalArrangement = Arrangement.Center, horizontalArrangement = Arrangement.spacedBy(Space.s)) {
            if (drawers) {
                TextButton(onClick = commands::openSessions) { RunsText(state.sessions.heading, Type.body, roles.inkLink) }
            }
            Box(Modifier.weight(1f))
            chat?.close?.let { close ->
                TextButton(onClick = commands::closeSession) { RunsText(close.label, Type.body, roles.errorInk) }
            }
            if (drawers && chat != null) {
                TextButton(onClick = commands::openCalls) { RunsText(chat.calls!!.heading, Type.body, roles.inkLink) }
            }
        }
        // The session's own name has the whole width, so a long first prompt wraps by words.
        Row(
            Modifier.fillMaxWidth().padding(horizontal = Space.m),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(Space.m),
        ) {
            Box(Modifier.weight(1f)) {
                chat?.head?.title?.let { RunsText(it, Type.bodyStrong, roles.inkPrimary) }
            }
            chat?.head?.project?.let { project ->
                Surface(
                    shape = RoundedCornerShape(Space.card),
                    color = Color.Transparent,
                    border = BorderStroke(1.dp, roles.borderSubtle),
                ) { RunsText(project, Type.meta, roles.inkSecondary, Modifier.padding(horizontal = Space.m, vertical = Space.chip)) }
            }
        }
        chat?.head?.actedLast?.let { RunsText(it, Type.meta, roles.inkTertiary, Modifier.padding(horizontal = Space.m)) }
        chat?.head?.stopped?.let { StoppedNotice(it) }
    }
}

/** What the host stopped this phone for, and the one thing to do on the computer. */
@Composable
private fun StoppedNotice(stopped: StoppedState) {
    val roles = LocalRoles.current
    Surface(
        modifier = Modifier.fillMaxWidth().padding(horizontal = Space.m, vertical = Space.s),
        shape = RoundedCornerShape(Space.card),
        color = Color.Transparent,
        border = BorderStroke(1.dp, roles.warningInk),
    ) {
        Column(Modifier.padding(Space.l), verticalArrangement = Arrangement.spacedBy(Space.s)) {
            RunsText(stopped.title, Type.bodyStrong, roles.warningInk)
            RunsText(stopped.past, Type.body, roles.inkSecondary)
            for (went in stopped.went) {
                // The mark is a child of its own, so a right-to-left layout puts it on the right of the phrase.
                Row(horizontalArrangement = Arrangement.spacedBy(Space.s)) {
                    RunsText(listOf<Run>(Run.Plain("\u2022")), Type.body, roles.inkPrimary)
                    RunsText(went, Type.body, roles.inkPrimary, Modifier.weight(1f))
                }
            }
            stopped.how?.let { RunsText(it, Type.body, roles.inkPrimary) }
        }
    }
}

/** A panel over the conversation, from the start or the end edge, with a scrim that closes it and Back closing it first. */
@Composable
private fun SidePanel(start: Boolean, onClose: () -> Unit, content: @Composable () -> Unit) {
    val roles = LocalRoles.current
    Box(Modifier.fillMaxSize()) {
        Box(Modifier.fillMaxSize().background(Color.Black.copy(alpha = 0.4f)).clickable(onClick = onClose))
        Surface(
            modifier = Modifier
                .align(if (start) Alignment.CenterStart else Alignment.CenterEnd)
                .fillMaxHeight()
                .widthIn(max = PaneWidth)
                .fillMaxWidth(0.85f),
            color = roles.surfacePanel,
            shape = RoundedCornerShape(Space.card),
            border = BorderStroke(1.dp, roles.borderHairline),
        ) { content() }
    }
}

@Composable
private fun SessionsPane(state: SessionsState, commands: HostCommands) {
    val roles = LocalRoles.current
    Column(Modifier.fillMaxSize().padding(Space.l), verticalArrangement = Arrangement.spacedBy(Space.m)) {
        RunsText(state.heading, Type.heading, roles.inkPrimary)
        state.newSession?.let { label ->
            Button(onClick = commands::newSession) { RunsText(label, Type.body, Color.Unspecified) }
        }
        state.status?.let { RunsText(it, Type.body, roles.inkSecondary) }
        state.problem?.let { RunsText(it, Type.body, roles.errorInk) }
        LazyColumn(verticalArrangement = Arrangement.spacedBy(Space.s)) {
            items(state.rows, key = { it.id }) { row ->
                val name = (row.title ?: row.state).plain()
                Column(
                    Modifier
                        .fillMaxWidth()
                        .background(if (row.selected) roles.surfaceSelected else Color.Transparent, RoundedCornerShape(Space.control))
                        .selectable(selected = row.selected, role = Role.Button, onClick = { commands.pick(row.id) })
                        .semantics { contentDescription = name }
                        .padding(Space.l),
                ) {
                    row.title?.let { RunsText(it, Type.body, roles.inkPrimary) }
                    Row(horizontalArrangement = Arrangement.spacedBy(Space.m)) {
                        row.project?.let { RunsText(it, Type.meta, roles.inkTertiary) }
                        if (row.stopped) {
                            RunsText(row.state, Type.metaStrong, roles.warningInk)
                        } else {
                            RunsText(row.state, Type.meta, roles.inkTertiary)
                        }
                        row.answer?.let { RunsText(it, Type.metaStrong, roles.warningInk) }
                    }
                }
            }
        }
    }
}

@Composable
private fun CallsPane(state: CallsState) {
    val roles = LocalRoles.current
    Column(Modifier.fillMaxSize().padding(Space.l), verticalArrangement = Arrangement.spacedBy(Space.m)) {
        RunsText(state.heading, Type.heading, roles.inkPrimary)
        state.none?.let { RunsText(it, Type.body, roles.inkSecondary) }
        LazyColumn(verticalArrangement = Arrangement.spacedBy(Space.m)) {
            items(state.calls) { call ->
                val ink = if (call.failed) roles.errorInk else roles.inkPrimary
                Column(verticalArrangement = Arrangement.spacedBy(Space.s)) {
                    RunsText(call.verb + Run.Plain("(") + call.target + Run.Plain(")"), Type.code, ink)
                    call.note?.let { RunsText(it, Type.meta, roles.inkSecondary) }
                    call.why?.let { RunsText(it, Type.meta, roles.inkSecondary) }
                    Row(horizontalArrangement = Arrangement.spacedBy(Space.m)) {
                        RunsText(call.state, if (call.running) Type.metaStrong else Type.meta, if (call.running) roles.infoInk else roles.inkTertiary)
                        call.fromOutside?.let { RunsText(it, Type.metaStrong, roles.warningInk) }
                    }
                }
            }
        }
    }
}

/** Where the link to the host stands, and what the person may do about it. Nothing is drawn while it is connected. */
@Composable
private fun LinkBanner(link: LinkLineState, commands: HostCommands) {
    if (link.connected) return
    val roles = LocalRoles.current
    Column(
        Modifier.fillMaxWidth().background(roles.surfaceSunken).padding(Space.l),
        verticalArrangement = Arrangement.spacedBy(Space.s),
    ) {
        RunsText(link.status, Type.bodyStrong, roles.inkPrimary)
        link.why?.let { RunsText(it, Type.body, roles.inkSecondary) }
        Row(horizontalArrangement = Arrangement.spacedBy(Space.m)) {
            link.retry?.let { OutlinedButton(onClick = commands::retry) { RunsText(it, Type.body, roles.inkPrimary) } }
            link.pair?.let { Button(onClick = commands::pair) { RunsText(it, Type.body, Color.Unspecified) } }
            link.openSettings?.let { OutlinedButton(onClick = commands::openSettings) { RunsText(it, Type.body, roles.inkPrimary) } }
            link.discard?.let { OutlinedButton(onClick = commands::discard) { RunsText(it, Type.body, roles.errorInk) } }
        }
    }
}
