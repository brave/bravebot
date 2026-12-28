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
import uniffi.bravebot_session_bindings.Label
import uniffi.bravebot_session_bindings.LinkState
import uniffi.bravebot_session_bindings.PairingEnding
import uniffi.bravebot_session_bindings.PairingInput
import uniffi.bravebot_session_bindings.PairingNote
import uniffi.bravebot_session_bindings.PairingProgress
import uniffi.bravebot_session_bindings.PairingScreen
import uniffi.bravebot_session_bindings.PairingStep
import uniffi.bravebot_session_bindings.PairingTone
import uniffi.bravebot_session_bindings.pairingConfirm
import uniffi.bravebot_session_bindings.pairingScreen
import uniffi.bravebot_session_bindings.pairingTap

/** The pairing screen's rules, which the presenter holds: what to draw, and what a tap and a yes do. */
interface PairingRules {
    fun screen(input: PairingInput): PairingScreen

    fun tap(input: PairingInput): PairingStep

    fun confirm(input: PairingInput): PairingStep
}

/** [PairingRules] from the bindings, which are the presenter's. */
object BindingsPairingRules : PairingRules {
    override fun screen(input: PairingInput) = pairingScreen(input)

    override fun tap(input: PairingInput) = pairingTap(input)

    override fun confirm(input: PairingInput) = pairingConfirm(input)
}

/** What the platform knows of the screen, besides what the rules take. */
data class PairingFacts(
    val text: String,
    val progress: PairingProgress,
    val hasSecureLock: Boolean,
    val link: LinkState,
    /** The address of the host the phone is paired with, if it is. */
    val pairedAddress: String?,
    /** The folder on the host that sessions started from this phone open in, as typed. */
    val workspace: String = "",
)

/** What the invitation names, shown before the phone connects. */
data class HostShown(val addressLabel: List<Run>, val addresses: String, val keyLabel: List<Run>, val keyStart: String)

/** The six digits to type on the host. */
data class CodeShown(val label: List<Run>, val digits: String)

data class NoteShown(val words: List<Run>, val tone: PairingTone)

/** The question asked before a pairing the phone holds is replaced, and its two answers. */
data class QuestionShown(val ask: List<Run>, val confirm: List<Run>, val cancel: List<Run>)

/** The phone's link to the host it is paired with. */
data class ConnectedShown(val status: List<Run>, val addressLabel: List<Run>, val address: String)

/** Everything the pairing screen draws, with every word already said. */
data class PairingState(
    val text: String,
    val workspace: String,
    val workspaceLabel: List<Run>,
    val workspaceHint: List<Run>,
    /** The phone's settings, offered where they put right the line the screen says. */
    val settings: List<Run>?,
    val invitationLabel: List<Run>,
    val hint: List<Run>,
    val host: HostShown?,
    val note: NoteShown?,
    val pairLabel: List<Run>,
    val canPair: Boolean,
    val waiting: List<Run>?,
    val code: CodeShown?,
    val question: QuestionShown?,
    val connected: ConnectedShown?,
)

/** How a pairing ended, as the presenter names it. */
fun endingOf(result: PairingResult): PairingEnding = when (result) {
    is PairingResult.Paired -> PairingEnding.PAIRED
    PairingResult.Refused -> PairingEnding.REFUSED
    PairingResult.KeyDiffers -> PairingEnding.KEY_DIFFERS
    PairingResult.NoSecureLock -> PairingEnding.NO_SECURE_LOCK
    PairingResult.InvitationUnreadable -> PairingEnding.INVITATION_UNREADABLE
    PairingResult.NoRoute -> PairingEnding.NO_ROUTE
    PairingResult.NotAccepted -> PairingEnding.NOT_ACCEPTED
    PairingResult.LocalNetworkDenied -> PairingEnding.LOCAL_NETWORK_DENIED
    PairingResult.KeyUnavailable -> PairingEnding.KEY_UNAVAILABLE
    PairingResult.Failed -> PairingEnding.FAILED
}

/** What the rules take for [facts] and the invitation [summary] it reads as, if it does. */
fun inputOf(facts: PairingFacts, summary: InvitationSummary?) = PairingInput(
    typed = facts.text.isNotBlank(),
    readable = summary != null,
    progress = facts.progress,
    secureLock = facts.hasSecureLock,
    paired = facts.pairedAddress != null,
)

/**
 * What to draw for [facts]: the screen the [rules] give, with each message said by [said] and the
 * host's address and key hash start from [summary], as the core said them. This chooses nothing.
 */
fun pairingState(facts: PairingFacts, summary: InvitationSummary?, said: Said, rules: PairingRules): PairingState {
    fun words(note: PairingNote) = said.pairing(note).runs()
    val screen = rules.screen(inputOf(facts, summary))
    return PairingState(
        text = facts.text,
        workspace = facts.workspace,
        workspaceLabel = words(PairingNote.WORKSPACE_LABEL),
        workspaceHint = words(PairingNote.WORKSPACE_HINT),
        settings = if (screen.settings) said.label(Label.OPEN_SETTINGS).runs() else null,
        invitationLabel = words(PairingNote.INVITATION_LABEL),
        hint = words(PairingNote.INVITATION_HINT),
        host = if (screen.host && summary != null) {
            HostShown(words(PairingNote.HOST_ADDRESS), summary.addressTexts.joinToString(", "), words(PairingNote.HOST_KEY), summary.hostKeyStart)
        } else {
            null
        },
        note = screen.line?.let { NoteShown(words(it.note), it.tone) },
        pairLabel = words(PairingNote.PAIR),
        canPair = screen.canPair,
        waiting = if (screen.waiting) words(PairingNote.WAITING) else null,
        code = screen.code?.let { CodeShown(words(PairingNote.CODE_INSTRUCTION), it) },
        question = screen.question?.let { QuestionShown(words(it.ask), words(it.confirm), words(it.cancel)) },
        connected = if (screen.connected) {
            facts.pairedAddress?.let { ConnectedShown(said.link(facts.link).runs(), words(PairingNote.HOST_ADDRESS), it) }
        } else {
            null
        },
    )
}

/**
 * The pairing screen's state and what the person can do on it. The rules are the presenter's: this
 * holds only what is the platform's, which is the field's text, the permission request, and the
 * pairing itself, which [pairWith] does with the invitation and the host's folder the person typed,
 * calling its last argument with the code once the phone has it. A pairing starts only on the step the rules give, so a held pairing is replaced only after
 * the person says yes.
 */
class PairingModel(
    private val said: Said,
    private val rules: PairingRules,
    private val read: (String) -> InvitationSummary?,
    private val pairWith: suspend (String, String, (String) -> Unit) -> PairingResult,
    private val security: DeviceSecurity,
    private val localNetwork: LocalNetworkAccess,
    private val pairedAddress: () -> String?,
    keptWorkspace: () -> String,
    private val openSettings: () -> Unit,
    private val onPaired: () -> Unit,
    private val scope: CoroutineScope,
    link: StateFlow<LinkState>,
) {
    private val facts = MutableStateFlow(
        PairingFacts("", PairingProgress.Idle, security.hasSecureLock(), link.value, pairedAddress(), keptWorkspace()),
    )
    private val shown = MutableStateFlow(render())

    /** What to draw now. */
    val state: StateFlow<PairingState> = shown

    init {
        scope.launch {
            link.collect { state ->
                synchronized(this@PairingModel) {
                    facts.update { it.copy(link = state, pairedAddress = pairedAddress()) }
                    shown.value = render()
                }
            }
        }
    }

    fun typed(text: String) {
        synchronized(this) {
            if (facts.value.progress is PairingProgress.Pairing) return
            // Typing after a question was asked is not an answer to it: the question goes.
            facts.update { it.copy(text = text, progress = PairingProgress.Idle) }
            shown.value = render()
        }
    }

    fun typedWorkspace(text: String) {
        synchronized(this) {
            if (facts.value.progress is PairingProgress.Pairing) return
            facts.update { it.copy(workspace = text) }
            shown.value = render()
        }
    }

    /** The person chose to open the phone's settings, where the line the screen says is put right. */
    fun settings() = openSettings()

    /** Looks at the lock screen again, as when the person comes back from the settings that set one. */
    fun refresh() {
        val locked = security.hasSecureLock()
        synchronized(this) {
            facts.update {
                // An answer that the phone had no secure lock is stale once it has one.
                val ended = it.progress as? PairingProgress.Ended
                val stale = locked && ended?.ending == PairingEnding.NO_SECURE_LOCK
                it.copy(hasSecureLock = locked, pairedAddress = pairedAddress(), progress = if (stale) PairingProgress.Idle else it.progress)
            }
            shown.value = render()
        }
    }

    /** The person tapped Pair. */
    fun pair() = step { rules.tap(inputNow()) }

    /** The person said yes to replacing the pairing the phone holds. */
    fun replace() = step { rules.confirm(inputNow()) }

    /** The person said no: the pairing the phone holds stays as it was. */
    fun keep() {
        synchronized(this) {
            if (facts.value.progress is PairingProgress.Confirming) {
                facts.update { it.copy(progress = PairingProgress.Idle) }
                shown.value = render()
            }
        }
    }

    private fun step(choose: () -> PairingStep) {
        val typed = synchronized(this) {
            when (val step = choose()) {
                PairingStep.Nothing -> return
                PairingStep.Ask -> {
                    progress(PairingProgress.Confirming)
                    return
                }
                is PairingStep.End -> {
                    progress(PairingProgress.Ended(step.ending))
                    return
                }
                PairingStep.Start -> {
                    // Marked at the tap, before the coroutine runs, so a second tap starts nothing.
                    progress(PairingProgress.Pairing(null))
                    facts.value.text to facts.value.workspace
                }
            }
        }
        scope.launch {
            val result = try {
                if (localNetwork.granted() || localNetwork.request()) {
                    pairWith(typed.first, typed.second.trim()) { code -> progress(PairingProgress.Pairing(code)) }
                } else {
                    PairingResult.LocalNetworkDenied
                }
            } catch (cancelled: kotlin.coroutines.cancellation.CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                PairingResult.Failed
            }
            progress(PairingProgress.Ended(endingOf(result)))
            if (result is PairingResult.Paired) {
                try {
                    onPaired()
                } catch (_: Exception) {
                    // The link was let go of as the app closed, and has nothing to connect.
                }
            }
        }
    }

    private fun inputNow() = inputOf(facts.value.copy(hasSecureLock = security.hasSecureLock()), read(facts.value.text))

    private fun progress(progress: PairingProgress) = synchronized(this) {
        facts.update { it.copy(progress = progress, hasSecureLock = security.hasSecureLock(), pairedAddress = pairedAddress()) }
        shown.value = render()
    }

    private fun render() = pairingState(facts.value, facts.value.text.takeIf { it.isNotBlank() }?.let(read), said, rules)
}
