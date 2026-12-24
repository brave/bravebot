// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.ui

import uniffi.bravebot_session_bindings.Label
import uniffi.bravebot_session_bindings.LinkState
import uniffi.bravebot_session_bindings.ListStatus
import uniffi.bravebot_session_bindings.PairingNote
import uniffi.bravebot_session_bindings.SessionState
import uniffi.bravebot_session_bindings.SessionsScreen
import uniffi.bravebot_session_bindings.ConnectionScreen

/** One session of the list, with every word said. */
data class SessionItem(
    val id: String,
    val title: List<Run>?,
    val project: List<Run>?,
    val state: List<Run>,
    /** The mark that says a question waits in the session, where one does. */
    val answer: List<Run>?,
    val selected: Boolean,
    /** Whether the host stopped this phone in the session, which the state already says, for how it is drawn. */
    val stopped: Boolean = false,
)

/** The sessions list: its heading, why it shows no sessions where it does not, and the sessions. */
data class SessionsState(
    val heading: List<Run>,
    val status: List<Run>?,
    val rows: List<SessionItem>,
    /** The New session action, where the connection may start one. */
    val newSession: List<Run>?,
    /** What went wrong with the last session picked, which stays until another pick. */
    val problem: List<Run>?,
)

/** What to draw for [screen], which the presenter gave, or the list as asked for where it has not given one. */
fun sessionsState(screen: SessionsScreen?, said: Said): SessionsState {
    val heading = said.label(Label.SESSIONS).runs()
    if (screen == null) return SessionsState(heading, said.listStatus(ListStatus.ASKING)?.runs(), emptyList(), null, null)
    return SessionsState(
        heading = heading,
        status = said.listStatus(screen.status)?.runs(),
        rows = screen.rows.map { row ->
            SessionItem(
                id = row.id,
                title = row.title?.runs(),
                project = row.workspace?.let { said.project(it).runs() },
                state = said.sessionState(row.state).runs(),
                answer = if (row.answer) said.label(Label.SESSION_ANSWER).runs() else null,
                selected = row.selected,
                stopped = row.state == SessionState.STOPPED,
            )
        },
        newSession = if (screen.newSession) said.label(Label.NEW_SESSION).runs() else null,
        problem = screen.problem?.let { said.problem(it).runs() },
    )
}

/**
 * The rules of the connection screen, which the presenter holds: what is offered for a link, given
 * the sends kept with no answer and whether the host ended the last attempt before the handshake.
 */
interface ConnectionRules {
    fun screen(link: LinkState, kept: Int, endedBeforeHandshake: Boolean): ConnectionScreen
}

/** [ConnectionRules] from the bindings, which are the presenter's. */
object BindingsConnectionRules : ConnectionRules {
    override fun screen(link: LinkState, kept: Int, endedBeforeHandshake: Boolean) =
        uniffi.bravebot_session_bindings.connectionScreen(link, kept.toULong(), endedBeforeHandshake)
}

/** The phone's link to the host, in words, with what the person may do about it. */
data class LinkLineState(
    val status: List<Run>,
    /** Why the connection fails, in the steps to take, where the platform said why. */
    val why: List<Run>?,
    val connected: Boolean,
    val retry: List<Run>?,
    /** Pair, where the phone holds no pairing or the host no longer accepts it. */
    val pair: List<Run>?,
    val discard: List<Run>?,
    val openSettings: List<Run>?,
)

/**
 * The connection line for [link]. [trouble] is why the last attempt failed where the platform said
 * why, already worded by the presenter's pairing notes, and [settings] whether those notes are
 * put right in the phone's settings. [kept] is the sends kept with no answer, and
 * [endedBeforeHandshake] whether the host ended the last attempt before the handshake, which the
 * presenter's rules answer with an offer to pair again and to discard what was kept.
 */
fun linkLine(
    link: LinkState,
    kept: Int,
    rules: ConnectionRules,
    said: Said,
    trouble: List<Run>? = null,
    settings: Boolean = false,
    endedBeforeHandshake: Boolean = false,
): LinkLineState {
    val screen = rules.screen(link, kept, endedBeforeHandshake)
    return LinkLineState(
        status = said.link(link).runs(),
        why = trouble,
        connected = link == LinkState.Connected,
        retry = if (screen.retry) said.label(Label.TRY_AGAIN).runs() else null,
        pair = if (screen.pair) said.pairing(PairingNote.PAIR).runs() else null,
        discard = if (screen.discard) said.label(Label.DISCARD).runs() else null,
        openSettings = if (settings) said.label(Label.OPEN_SETTINGS).runs() else null,
    )
}
