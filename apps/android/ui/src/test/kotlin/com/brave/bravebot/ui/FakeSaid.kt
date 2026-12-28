// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.ui

import uniffi.bravebot_session_bindings.ApprovalState
import uniffi.bravebot_session_bindings.AskedKind
import uniffi.bravebot_session_bindings.CallState
import uniffi.bravebot_session_bindings.ComposerControl
import uniffi.bravebot_session_bindings.ComposerNote
import uniffi.bravebot_session_bindings.Label
import uniffi.bravebot_session_bindings.ListStatus
import uniffi.bravebot_session_bindings.LinkState
import uniffi.bravebot_session_bindings.NotHereReason
import uniffi.bravebot_session_bindings.PairingNote
import uniffi.bravebot_session_bindings.Piece
import uniffi.bravebot_session_bindings.Problem
import uniffi.bravebot_session_bindings.Reach
import uniffi.bravebot_session_bindings.RowKind
import uniffi.bravebot_session_bindings.SessionState
import uniffi.bravebot_session_bindings.Segment
import uniffi.bravebot_session_bindings.Text
import uniffi.bravebot_session_bindings.WayOut
import uniffi.bravebot_session_bindings.Went

/** Words for tests: each state says the name of the function that said it and the state's own name. */
class FakeSaid : Said {
    private fun said(what: String, vararg content: List<Segment>): Text =
        Text(listOf(Piece.Words(what)) + content.map { Piece.Content(it) })

    override fun label(label: Label) = said("label:$label")

    override fun omitted(count: ULong) = said("omitted:$count")

    override fun readyIn(workspace: List<Segment>) = said("readyIn:", workspace)

    override fun suggestedPrompts() = listOf(said("prompt:1"), said("prompt:2"))

    override fun link(state: LinkState) = said("link:${state::class.simpleName}")

    override fun sessionState(state: SessionState) = said("session:$state")

    override fun listStatus(status: ListStatus) = if (status == ListStatus.LISTED) null else said("list:$status")

    override fun problem(problem: Problem) = said("problem:${problem::class.simpleName}")

    override fun project(workspace: List<Segment>) = said("project:", workspace)

    override fun actedLast(name: List<Segment>) = said("actedLast:", name)

    override fun composerControl(control: ComposerControl) =
        if (control == ComposerControl.NOT_OFFERED) null else said("control:$control")

    override fun composerNote(note: ComposerNote) = said("note:${note::class.simpleName}")

    override fun askedKind(kind: AskedKind) = said("asked:$kind")

    override fun notHere(reason: NotHereReason) = said("nothere:$reason")

    override fun wayOut(way: WayOut) = said("wayout:$way")

    override fun pairing(note: PairingNote) = said("pairing:$note")

    override fun approvalState(state: ApprovalState) = said("approval:$state")

    override fun callState(state: CallState) = said("call:$state")

    override fun failure(cancelled: Boolean) = said("failure:$cancelled")

    override fun reach(reach: Reach) = said("reach:$reach")

    override fun preview(shown: ULong, lines: ULong) = said("preview:$shown/$lines")

    override fun unreadable(kind: RowKind) = said("unreadable:$kind")

    override fun attached(path: List<Segment>) = said("attached:", path)

    override fun watch(number: ULong, path: List<Segment>) = said("watch:$number:", path)

    override fun vetted(reference: List<Segment>) = said("vetted:", reference)

    override fun intent(intent: uniffi.bravebot_session_bindings.Intent) = said("intent:$intent")

    override fun effect(existing: Boolean) = said("effect:$existing")

    override fun counts(added: ULong, removed: ULong, exact: Boolean) = said("counts:$added/$removed/$exact")

    override fun remark(lines: ULong) = said("remark:$lines")

    override fun hidden(count: ULong) = said("hidden:$count")

    override fun addedLine(text: List<Segment>) = said("added:", text)

    override fun removedLine(text: List<Segment>) = said("removed:", text)

    override fun keptLine(text: List<Segment>) = said("kept:", text)

    override fun elided(count: ULong) = said("elided:$count")

    override fun programs(count: ULong) = said("programs:$count")

    override fun questions(count: ULong) = said("questions:$count")

    override fun ownAnswer(header: List<Segment>) = said("own:", header)

    override fun ambientEntry(authority: List<Segment>, named: List<Segment>) = said("ambient:", authority, named)

    override fun went(went: Went) = said("went:$went")

    override fun stoppedHow(session: List<Segment>) = said("stoppedHow:", session)
}

/** Content that came from outside, unmarked. */
fun outside(text: String) = listOf(Segment(text, false))
