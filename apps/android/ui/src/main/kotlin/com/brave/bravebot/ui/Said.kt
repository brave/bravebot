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
import uniffi.bravebot_session_bindings.Label
import uniffi.bravebot_session_bindings.LinkState
import uniffi.bravebot_session_bindings.Reach
import uniffi.bravebot_session_bindings.RowKind
import uniffi.bravebot_session_bindings.Segment
import uniffi.bravebot_session_bindings.Text
import uniffi.bravebot_session_bindings.approvalStateMessage
import uniffi.bravebot_session_bindings.askedKindMessage
import uniffi.bravebot_session_bindings.attachedMessage
import uniffi.bravebot_session_bindings.callStateMessage
import uniffi.bravebot_session_bindings.composerControlMessage
import uniffi.bravebot_session_bindings.composerNoteMessage
import uniffi.bravebot_session_bindings.failureMessage
import uniffi.bravebot_session_bindings.labelMessage
import uniffi.bravebot_session_bindings.linkMessage
import uniffi.bravebot_session_bindings.omittedMessage
import uniffi.bravebot_session_bindings.previewMessage
import uniffi.bravebot_session_bindings.reachMessage
import uniffi.bravebot_session_bindings.readyInMessage
import uniffi.bravebot_session_bindings.suggestedPromptMessages
import uniffi.bravebot_session_bindings.unreadableMessage
import uniffi.bravebot_session_bindings.vettedMessage
import uniffi.bravebot_session_bindings.watchMessage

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

    fun composerControl(control: ComposerControl): Text?

    fun composerNote(note: ComposerNote): Text

    fun askedKind(kind: AskedKind): Text

    fun approvalState(state: ApprovalState): Text

    fun callState(state: CallState): Text

    fun failure(cancelled: Boolean): Text

    fun reach(reach: Reach): Text

    fun preview(shown: ULong, lines: ULong): Text

    fun unreadable(kind: RowKind): Text

    fun attached(path: List<Segment>): Text

    fun watch(number: ULong, path: List<Segment>): Text

    fun vetted(reference: List<Segment>): Text
}

/** [Said] from the bindings, in the language [language] names each time it is asked. */
class BindingsSaid(private val language: Language) : Said {
    private val tag get() = language.tag()

    override fun label(label: Label) = labelMessage(tag, label)

    override fun omitted(count: ULong) = omittedMessage(tag, count)

    override fun readyIn(workspace: List<Segment>) = readyInMessage(tag, workspace)

    override fun suggestedPrompts() = suggestedPromptMessages(tag)

    override fun link(state: LinkState) = linkMessage(tag, state)

    override fun composerControl(control: ComposerControl) = composerControlMessage(tag, control)

    override fun composerNote(note: ComposerNote) = composerNoteMessage(tag, note)

    override fun askedKind(kind: AskedKind) = askedKindMessage(tag, kind)

    override fun approvalState(state: ApprovalState) = approvalStateMessage(tag, state)

    override fun callState(state: CallState) = callStateMessage(tag, state)

    override fun failure(cancelled: Boolean) = failureMessage(tag, cancelled)

    override fun reach(reach: Reach) = reachMessage(tag, reach)

    override fun preview(shown: ULong, lines: ULong) = previewMessage(tag, shown, lines)

    override fun unreadable(kind: RowKind) = unreadableMessage(tag, kind)

    override fun attached(path: List<Segment>) = attachedMessage(tag, path)

    override fun watch(number: ULong, path: List<Segment>) = watchMessage(tag, number, path)

    override fun vetted(reference: List<Segment>) = vettedMessage(tag, reference)
}
