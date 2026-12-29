// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.ui

import com.brave.bravebot.core.Language
import uniffi.bravebot_session_bindings.ApprovalState
import uniffi.bravebot_session_bindings.AskedKind
import uniffi.bravebot_session_bindings.CallState
import uniffi.bravebot_session_bindings.ComposerControl
import uniffi.bravebot_session_bindings.ComposerNote
import uniffi.bravebot_session_bindings.Intent
import uniffi.bravebot_session_bindings.Label
import uniffi.bravebot_session_bindings.ListStatus
import uniffi.bravebot_session_bindings.LinkState
import uniffi.bravebot_session_bindings.NotHereReason
import uniffi.bravebot_session_bindings.PairingNote
import uniffi.bravebot_session_bindings.Problem
import uniffi.bravebot_session_bindings.Reach
import uniffi.bravebot_session_bindings.RowKind
import uniffi.bravebot_session_bindings.SessionState
import uniffi.bravebot_session_bindings.Segment
import uniffi.bravebot_session_bindings.Text
import uniffi.bravebot_session_bindings.WayOut
import uniffi.bravebot_session_bindings.Went
import uniffi.bravebot_session_bindings.actedLastMessage
import uniffi.bravebot_session_bindings.addedLineMessage
import uniffi.bravebot_session_bindings.ambientEntryMessage
import uniffi.bravebot_session_bindings.approvalStateMessage
import uniffi.bravebot_session_bindings.askedKindMessage
import uniffi.bravebot_session_bindings.attachedMessage
import uniffi.bravebot_session_bindings.callStateMessage
import uniffi.bravebot_session_bindings.composerControlMessage
import uniffi.bravebot_session_bindings.composerNoteMessage
import uniffi.bravebot_session_bindings.countsMessage
import uniffi.bravebot_session_bindings.effectMessage
import uniffi.bravebot_session_bindings.elidedMessage
import uniffi.bravebot_session_bindings.failureMessage
import uniffi.bravebot_session_bindings.hiddenMessage
import uniffi.bravebot_session_bindings.intentMessage
import uniffi.bravebot_session_bindings.keptLineMessage
import uniffi.bravebot_session_bindings.listStatusMessage
import uniffi.bravebot_session_bindings.labelMessage
import uniffi.bravebot_session_bindings.linkMessage
import uniffi.bravebot_session_bindings.notHereMessage
import uniffi.bravebot_session_bindings.omittedMessage
import uniffi.bravebot_session_bindings.pairingMessage
import uniffi.bravebot_session_bindings.ownAnswerMessage
import uniffi.bravebot_session_bindings.problemMessage
import uniffi.bravebot_session_bindings.projectMessage
import uniffi.bravebot_session_bindings.previewMessage
import uniffi.bravebot_session_bindings.programsMessage
import uniffi.bravebot_session_bindings.questionsMessage
import uniffi.bravebot_session_bindings.reachMessage
import uniffi.bravebot_session_bindings.readyInMessage
import uniffi.bravebot_session_bindings.remarkMessage
import uniffi.bravebot_session_bindings.removedLineMessage
import uniffi.bravebot_session_bindings.sessionStateMessage
import uniffi.bravebot_session_bindings.stoppedHowMessage
import uniffi.bravebot_session_bindings.suggestedPromptMessages
import uniffi.bravebot_session_bindings.unreadableMessage
import uniffi.bravebot_session_bindings.vettedMessage
import uniffi.bravebot_session_bindings.watchMessage
import uniffi.bravebot_session_bindings.wayOutMessage
import uniffi.bravebot_session_bindings.wentMessage

/**
 * The words of each state the chat screen draws, said by the bindings in the person's language. The
 * screen's model asks for the words it needs and draws what it is given, so no screen holds a word
 * or forms a plural. Tests give the model words of their own.
 */
interface Said {
    fun label(label: Label): Text

    fun omitted(count: ULong): Text

    fun readyIn(workspace: List<Segment>): Text

    fun suggestedPrompts(): List<Text>

    fun link(state: LinkState): Text

    fun sessionState(state: SessionState): Text

    /** The line that says why the list is not shown as sessions, or none where it is. */
    fun listStatus(status: ListStatus): Text?

    fun problem(problem: Problem): Text

    fun project(workspace: List<Segment>): Text

    fun actedLast(name: List<Segment>): Text

    fun composerControl(control: ComposerControl): Text?

    fun composerNote(note: ComposerNote): Text

    fun askedKind(kind: AskedKind): Text

    fun notHere(reason: NotHereReason): Text

    fun wayOut(way: WayOut): Text

    fun pairing(note: PairingNote): Text

    fun approvalState(state: ApprovalState): Text

    fun callState(state: CallState): Text

    fun failure(cancelled: Boolean): Text

    fun reach(reach: Reach): Text

    fun preview(shown: ULong, lines: ULong): Text

    fun unreadable(kind: RowKind): Text

    fun attached(path: List<Segment>): Text

    fun watch(number: ULong, path: List<Segment>): Text

    fun vetted(reference: List<Segment>): Text

    fun intent(intent: Intent): Text

    fun effect(existing: Boolean): Text

    fun counts(added: ULong, removed: ULong, exact: Boolean): Text

    fun remark(lines: ULong): Text

    fun hidden(count: ULong): Text

    fun addedLine(text: List<Segment>): Text

    fun removedLine(text: List<Segment>): Text

    fun keptLine(text: List<Segment>): Text

    fun elided(count: ULong): Text

    fun programs(count: ULong): Text

    fun questions(count: ULong): Text

    fun ownAnswer(header: List<Segment>): Text

    fun ambientEntry(authority: List<Segment>, named: List<Segment>): Text

    /** One thing that went past what the person approved for this phone, where the host stopped it. */
    fun went(went: Went): Text

    /** What the person types on the computer to let this phone go on in [session]. */
    fun stoppedHow(session: List<Segment>): Text
}

/** [Said] from the bindings, in the language [language] names each time it is asked. */
class BindingsSaid(private val language: Language) : Said {
    private val tag get() = language.tag()

    override fun label(label: Label) = labelMessage(tag, label)

    override fun omitted(count: ULong) = omittedMessage(tag, count)

    override fun readyIn(workspace: List<Segment>) = readyInMessage(tag, workspace)

    override fun suggestedPrompts() = suggestedPromptMessages(tag)

    override fun link(state: LinkState) = linkMessage(tag, state)

    override fun sessionState(state: SessionState) = sessionStateMessage(tag, state)

    override fun listStatus(status: ListStatus) = listStatusMessage(tag, status)

    override fun problem(problem: Problem) = problemMessage(tag, problem)

    override fun project(workspace: List<Segment>) = projectMessage(tag, workspace)

    override fun actedLast(name: List<Segment>) = actedLastMessage(tag, name)

    override fun composerControl(control: ComposerControl) = composerControlMessage(tag, control)

    override fun composerNote(note: ComposerNote) = composerNoteMessage(tag, note)

    override fun askedKind(kind: AskedKind) = askedKindMessage(tag, kind)

    override fun notHere(reason: NotHereReason) = notHereMessage(tag, reason)

    override fun wayOut(way: WayOut) = wayOutMessage(tag, way)

    override fun pairing(note: PairingNote) = pairingMessage(tag, note)

    override fun approvalState(state: ApprovalState) = approvalStateMessage(tag, state)

    override fun callState(state: CallState) = callStateMessage(tag, state)

    override fun failure(cancelled: Boolean) = failureMessage(tag, cancelled)

    override fun reach(reach: Reach) = reachMessage(tag, reach)

    override fun preview(shown: ULong, lines: ULong) = previewMessage(tag, shown, lines)

    override fun unreadable(kind: RowKind) = unreadableMessage(tag, kind)

    override fun attached(path: List<Segment>) = attachedMessage(tag, path)

    override fun watch(number: ULong, path: List<Segment>) = watchMessage(tag, number, path)

    override fun vetted(reference: List<Segment>) = vettedMessage(tag, reference)

    override fun intent(intent: Intent) = intentMessage(tag, intent)

    override fun effect(existing: Boolean) = effectMessage(tag, existing)

    override fun counts(added: ULong, removed: ULong, exact: Boolean) = countsMessage(tag, added, removed, exact)

    override fun remark(lines: ULong) = remarkMessage(tag, lines)

    override fun hidden(count: ULong) = hiddenMessage(tag, count)

    override fun addedLine(text: List<Segment>) = addedLineMessage(tag, text)

    override fun removedLine(text: List<Segment>) = removedLineMessage(tag, text)

    override fun keptLine(text: List<Segment>) = keptLineMessage(tag, text)

    override fun elided(count: ULong) = elidedMessage(tag, count)

    override fun programs(count: ULong) = programsMessage(tag, count)

    override fun questions(count: ULong) = questionsMessage(tag, count)

    override fun ownAnswer(header: List<Segment>) = ownAnswerMessage(tag, header)

    override fun ambientEntry(authority: List<Segment>, named: List<Segment>) = ambientEntryMessage(tag, authority, named)

    override fun went(went: Went) = wentMessage(tag, went)

    override fun stoppedHow(session: List<Segment>) = stoppedHowMessage(tag, session)
}
