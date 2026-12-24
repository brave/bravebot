// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.ui

import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.update
import uniffi.bravebot_session_bindings.CallState
import uniffi.bravebot_session_bindings.ChatListener
import uniffi.bravebot_session_bindings.ChatScreen
import uniffi.bravebot_session_bindings.ComposerControl
import uniffi.bravebot_session_bindings.Label
import uniffi.bravebot_session_bindings.LinkState
import uniffi.bravebot_session_bindings.RowChange
import uniffi.bravebot_session_bindings.ScreenCall
import uniffi.bravebot_session_bindings.ScreenRow

/** The chat screen the presenter gave and the rows it holds, as the bindings give them. */
data class ChatUi(val screen: ChatScreen?, val rows: List<ScreenRow>)

/** The rows after `changes`, which the presenter gives as inserts, replacements and removals by position. */
fun applyChanges(rows: List<ScreenRow>, changes: List<RowChange>): List<ScreenRow> {
    val out = rows.toMutableList()
    for (change in changes) {
        when (change) {
            is RowChange.Inserted -> out.add(change.at.toInt().coerceAtMost(out.size), change.row)
            is RowChange.Replaced -> if (change.at.toInt() < out.size) out[change.at.toInt()] = change.row
            is RowChange.Removed -> if (change.at.toInt() < out.size) out.removeAt(change.at.toInt())
        }
    }
    return out
}

/** The empty session: where it works, what to ask, and the prompts it offers. */
data class EmptyState(
    val readyIn: List<Run>?,
    val lede: List<Run>,
    val suggestionsHeading: List<Run>?,
    val suggestions: List<List<Run>>,
)

/** The composer and the line above it. */
data class ComposerState(
    val control: ComposerControl,
    val controlName: List<Run>?,
    val cancelHint: List<Run>,
    val editable: Boolean,
    val canSend: Boolean,
    val label: List<Run>,
    val placeholder: List<Run>,
    val note: List<Run>?,
)

/**
 * A session the host stopped this phone for: its title, the line that leads into what went past, each
 * thing that went past, and the one thing the person does on the computer, where the session is known.
 */
data class StoppedState(
    val title: List<Run>,
    val past: List<Run>,
    val went: List<List<Run>>,
    val how: List<Run>?,
)

/** What the head of the conversation says: the session, the project it works in, who acted last, and a stop. */
data class HeadState(
    val title: List<Run>?,
    val project: List<Run>?,
    val actedLast: List<Run>?,
    val stopped: StoppedState? = null,
)

/** One call the turn made, as Calls made lists it. */
data class CallRowState(
    val verb: List<Run>,
    val target: List<Run>,
    val note: List<Run>?,
    val why: List<Run>?,
    val state: List<Run>,
    val running: Boolean,
    val failed: Boolean,
    val fromOutside: List<Run>?,
)

/** Calls made: its heading, the calls in order, and the words that say there are none. */
data class CallsState(val heading: List<Run>, val calls: List<CallRowState>, val none: List<Run>?)

/**
 * The Close action, offered where the presenter offers it. [running] is the words that say closing
 * stops the turn that is running, and [keep] the answer that leaves the session open, both only
 * while a turn runs, since closing then asks first.
 */
data class CloseState(val label: List<Run>, val running: List<Run>?, val keep: List<Run>?)

/** Everything the chat screen draws, with every word already said. */
data class ChatState(
    val notConnected: List<Run>,
    val omitted: List<Run>?,
    val empty: EmptyState?,
    val rows: List<UiRow>,
    val working: List<Run>?,
    val card: CardState?,
    val composer: ComposerState?,
    val head: HeadState? = null,
    val calls: CallsState? = null,
    val close: CloseState? = null,
    /** Whether the session has nothing in it yet, so a new session asked for only closes the drawer. */
    val fresh: Boolean = false,
)

/**
 * What to draw for `ui`, with the words `said` gives, and `row` making each row's lines. A screen the
 * session has not given yet draws only what says so.
 */
fun chatState(ui: ChatUi, said: Said, row: (ScreenRow) -> UiRow = { rowOf(it, said) }): ChatState {
    val screen = ui.screen
    val notConnected = said.link(LinkState.NotPaired).runs()
    if (screen == null) return ChatState(notConnected, null, null, emptyList(), null, null, null)
    val composer = screen.composer
    return ChatState(
        notConnected = notConnected,
        omitted = if (screen.omitted > 0uL) said.omitted(screen.omitted).runs() else null,
        empty = if (screen.empty) {
            EmptyState(
                readyIn = screen.workspace?.let { said.readyIn(it).runs() },
                lede = said.label(Label.READY_LEDE).runs(),
                suggestionsHeading = if (screen.suggestions) said.label(Label.SUGGESTIONS).runs() else null,
                suggestions = if (screen.suggestions) said.suggestedPrompts().map { it.runs() } else emptyList(),
            )
        } else {
            null
        },
        rows = ui.rows.map(row),
        working = if (screen.working) said.label(Label.WORKING).runs() else null,
        card = screen.card?.let { cardOf(it, said) },
        head = HeadState(
            title = screen.title?.runs(),
            project = screen.workspace?.let { said.project(it).runs() },
            actedLast = screen.actor?.let { said.actedLast(it).runs() },
            stopped = screen.stopped?.let { stopped ->
                StoppedState(
                    title = said.label(Label.STOPPED_TITLE).runs(),
                    past = said.label(Label.STOPPED_PAST).runs(),
                    went = stopped.went.map { said.went(it).runs() },
                    how = stopped.session?.let { said.stoppedHow(it).runs() },
                )
            },
        ),
        calls = CallsState(
            heading = said.label(Label.CALLS_MADE).runs(),
            calls = screen.calls.map { callOf(it, said) },
            none = if (screen.calls.isEmpty()) said.label(Label.NO_CALLS).runs() else null,
        ),
        close = if (screen.close) closeOf(composer.control, said) else null,
        fresh = screen.fresh,
        composer = ComposerState(
            control = composer.control,
            controlName = said.composerControl(composer.control)?.runs(),
            cancelHint = said.label(Label.CANCEL_HINT).runs(),
            editable = composer.editable,
            canSend = composer.canSend,
            label = said.label(Label.COMPOSER_LABEL).runs(),
            placeholder = said.label(Label.COMPOSER_PLACEHOLDER).runs(),
            note = composer.note?.let { said.composerNote(it).runs() },
        ),
    )
}

private fun callOf(call: ScreenCall, said: Said) = CallRowState(
    verb = call.verb.runs(),
    target = call.target.runs(),
    note = call.note?.runs(),
    why = call.why?.runs(),
    state = said.callState(call.state).runs(),
    running = call.state == CallState.RUNNING,
    failed = call.state == CallState.FAILED,
    fromOutside = if (call.untrusted) said.label(Label.FROM_OUTSIDE).runs() else null,
)

// Closing asks first where a turn runs, which is where the composer offers Cancel.
private fun closeOf(control: ComposerControl, said: Said) = CloseState(
    label = said.label(Label.CLOSE).runs(),
    running = if (control == ComposerControl.CANCEL) said.label(Label.CLOSE_RUNNING).runs() else null,
    keep = if (control == ComposerControl.CANCEL) said.label(Label.CLOSE_KEEP).runs() else null,
)

/** Holds what the presenter gives and the state to draw from it. */
class ChatModel(private val said: Said) : ChatListener {
    private var ui = ChatUi(null, emptyList())

    // The lines of each row already worked out, so a change to one row does not say them all again.
    private var made = emptyMap<ScreenRow, UiRow>()
    private val held = MutableStateFlow(chatState(ui, said))
    val state: StateFlow<ChatState> = held

    @Synchronized
    override fun onChat(screen: ChatScreen, changes: List<RowChange>) {
        ui = ChatUi(screen, applyChanges(ui.rows, changes))
        val before = made
        made = ui.rows.associateWith { before[it] ?: rowOf(it, said) }
        held.update { chatState(ui, said) { made.getValue(it) } }
    }
}
