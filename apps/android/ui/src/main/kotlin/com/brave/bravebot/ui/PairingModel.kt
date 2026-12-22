// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

package com.brave.bravebot.ui

import com.brave.bravebot.core.DeviceSecurity
import com.brave.bravebot.core.InvitationSummary
import com.brave.bravebot.core.LocalNetworkAccess
import com.brave.bravebot.core.PairingResult
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import uniffi.bravebot_session_bindings.LinkState
import uniffi.bravebot_session_bindings.PairingNote

/** Where a pairing is. */
sealed interface Progress {
    /** Nothing is under way. */
    data object Idle : Progress

    /** A pairing is under way, with the code to type on the host once the phone has it. */
    data class Pairing(val code: String?) : Progress

    /** The last pairing ended like this. */
    data class Ended(val result: PairingResult) : Progress
}

/** Everything the pairing screen depends on, before any word is chosen. */
data class PairingInput(
    val text: String,
    val progress: Progress,
    val hasSecureLock: Boolean,
    val link: LinkState,
    /** The address of the host the phone is paired with, if it is. */
    val pairedAddress: String?,
)

/** What the invitation names, shown before the phone connects. */
data class HostShown(val addressLabel: List<Run>, val addresses: String, val keyLabel: List<Run>, val keyStart: String)

/** The six digits to type on the host. */
data class CodeShown(val label: List<Run>, val digits: String)

enum class NoteTone { Plain, Good, Bad }

data class NoteShown(val words: List<Run>, val tone: NoteTone)

/** The phone's link to the host it is paired with. */
data class ConnectedShown(val status: List<Run>, val addressLabel: List<Run>, val address: String)

/** Everything the pairing screen draws, with every word already said. */
data class PairingState(
    val text: String,
    val invitationLabel: List<Run>,
    val hint: List<Run>,
    val host: HostShown?,
    val note: NoteShown?,
    val pairLabel: List<Run>,
    val canPair: Boolean,
    val waiting: List<Run>?,
    val code: CodeShown?,
    val connected: ConnectedShown?,
)

/** The words of each way a pairing ends. */
fun noteOf(result: PairingResult): PairingNote = when (result) {
    is PairingResult.Paired -> PairingNote.PAIRED
    PairingResult.Refused -> PairingNote.REFUSED
    PairingResult.KeyDiffers -> PairingNote.KEY_DIFFERS
    PairingResult.NoSecureLock -> PairingNote.NO_SECURE_LOCK
    PairingResult.InvitationUnreadable -> PairingNote.INVITATION_UNREADABLE
    PairingResult.NoRoute -> PairingNote.NO_ROUTE
    PairingResult.LocalNetworkDenied -> PairingNote.LOCAL_NETWORK_DENIED
    PairingResult.KeyUnavailable -> PairingNote.KEY_UNAVAILABLE
    PairingResult.Failed -> PairingNote.FAILED
}

/**
 * What to draw for [input], with the words [said] gives and the invitation [read]. A phone with no
 * secure lock screen is told so and cannot pair, whether or not it holds a pairing, and a pairing
 * in progress cannot be started again.
 */
fun pairingState(input: PairingInput, said: Said, read: (String) -> InvitationSummary?): PairingState {
    fun words(note: PairingNote) = said.pairing(note).runs()
    val summary = if (input.text.isBlank()) null else read(input.text)
    val pairing = input.progress is Progress.Pairing
    val note = when {
        !input.hasSecureLock -> NoteShown(words(PairingNote.NO_SECURE_LOCK), NoteTone.Bad)
        input.progress is Progress.Ended ->
            NoteShown(words(noteOf(input.progress.result)), if (input.progress.result is PairingResult.Paired) NoteTone.Good else NoteTone.Bad)
        input.text.isNotBlank() && summary == null && !pairing -> NoteShown(words(PairingNote.INVITATION_UNREADABLE), NoteTone.Bad)
        else -> null
    }
    val code = (input.progress as? Progress.Pairing)?.code?.let { CodeShown(words(PairingNote.CODE_INSTRUCTION), it) }
    return PairingState(
        text = input.text,
        invitationLabel = words(PairingNote.INVITATION_LABEL),
        hint = words(PairingNote.INVITATION_HINT),
        host = summary?.let {
            HostShown(words(PairingNote.HOST_ADDRESS), it.addressTexts.joinToString(", "), words(PairingNote.HOST_KEY), it.hostKeyStart)
        },
        note = note,
        pairLabel = words(PairingNote.PAIR),
        canPair = summary != null && !pairing && input.hasSecureLock,
        waiting = if (pairing) words(PairingNote.WAITING) else null,
        code = code,
        connected = input.pairedAddress?.takeIf { input.hasSecureLock }?.let {
            ConnectedShown(said.link(input.link).runs(), words(PairingNote.HOST_ADDRESS), it)
        },
    )
}

/**
 * The pairing screen's state and what the person can do on it. It reads the invitation as it is
 * typed, shows the host's address and the start of its key hash before anything is opened, asks for
 * the local network permission where the platform wants it, and pairs only on the person's tap.
 * [pairWith] does the pairing, calling its second argument with the code once the phone has it.
 */
class PairingModel(
    private val said: Said,
    private val read: (String) -> InvitationSummary?,
    private val pairWith: suspend (String, (String) -> Unit) -> PairingResult,
    private val security: DeviceSecurity,
    private val localNetwork: LocalNetworkAccess,
    private val pairedAddress: () -> String?,
    private val onPaired: () -> Unit,
    private val scope: CoroutineScope,
    link: StateFlow<LinkState>,
) {
    private val input = MutableStateFlow(
        PairingInput("", Progress.Idle, security.hasSecureLock(), link.value, pairedAddress()),
    )
    private val shown = MutableStateFlow(render())

    /** What to draw now. */
    val state: StateFlow<PairingState> = shown

    init {
        scope.launch {
            link.collect { state ->
                synchronized(this@PairingModel) {
                    input.update { it.copy(link = state, pairedAddress = pairedAddress()) }
                    shown.value = render()
                }
            }
        }
    }

    fun typed(text: String) {
        synchronized(this) {
            if (input.value.progress is Progress.Pairing) return
            input.update { it.copy(text = text, progress = Progress.Idle) }
            shown.value = render()
        }
    }

    /** Looks at the lock screen again, as when the person comes back from the settings that set one. */
    fun refresh() {
        val locked = security.hasSecureLock()
        synchronized(this) {
            input.update {
                // An answer that the phone had no secure lock is stale once it has one.
                val stale = locked && (it.progress as? Progress.Ended)?.result == PairingResult.NoSecureLock
                it.copy(hasSecureLock = locked, pairedAddress = pairedAddress(), progress = if (stale) Progress.Idle else it.progress)
            }
            shown.value = render()
        }
    }

    fun pair() {
        val text = synchronized(this) {
            val now = input.value
            if (now.progress is Progress.Pairing) return
            if (!security.hasSecureLock()) {
                end(PairingResult.NoSecureLock)
                return
            }
            if (read(now.text) == null) {
                end(PairingResult.InvitationUnreadable)
                return
            }
            // Marked at the tap, before the coroutine runs, so a second tap starts nothing.
            progress(Progress.Pairing(null))
            now.text
        }
        scope.launch {
            val result = try {
                if (localNetwork.granted() || localNetwork.request()) {
                    pairWith(text) { code -> progress(Progress.Pairing(code)) }
                } else {
                    PairingResult.LocalNetworkDenied
                }
            } catch (cancelled: kotlin.coroutines.cancellation.CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                PairingResult.Failed
            }
            end(result)
            if (result is PairingResult.Paired) {
                try {
                    onPaired()
                } catch (_: Exception) {
                    // The link was let go of as the app closed, and has nothing to connect.
                }
            }
        }
    }

    private fun progress(progress: Progress) = synchronized(this) {
        input.update { it.copy(progress = progress) }
        shown.value = render()
    }

    private fun end(result: PairingResult) = synchronized(this) {
        input.update { it.copy(progress = Progress.Ended(result), hasSecureLock = security.hasSecureLock(), pairedAddress = pairedAddress()) }
        shown.value = render()
    }

    private fun render() = pairingState(input.value, said, read)
}
