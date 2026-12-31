import type { BridgeEvent, SessionModeAnswer } from '../shared/protocol'
import * as t from './transcript'
import { receiveTurn } from './turn-details'
import type { Live } from './live'
import { leftOver, taken } from './interjecting'
import { keepEnd } from './thinking'
import { retryDue } from './retry'

/** The open-loops line a turn ended with as an entry, or none where the bridge sent no line. */
const saidOpen = (line: string | null | undefined, turn: number): t.Entry[] => typeof line === 'string' ? [t.openLoops(line, turn)] : []

/** Fold the bridge's answer to a mode the person chose into the session. Its notice is a line in the transcript (MODE-5). */
export function modeAnswered(old: Live, answer: SessionModeAnswer): Live {
  const notice = answer.notice ? t.modeNoticed(answer.notice) : null
  return {
    ...old,
    permissionMode: answer.permissionMode,
    bypassReachable: answer.bypassReachable ?? false,
    entries: notice ? [...old.entries, notice] : old.entries,
    bypassNotice: answer.permissionMode === 'bypass' ? notice : null,
  }
}

/** Fold one event into the live session. */
export function apply(
  message: BridgeEvent,
  setLive: React.Dispatch<React.SetStateAction<Live | null>>,
  setBuild: (build: string) => void,
  refresh: () => void,
): void {
  if (message.event === 'agent.ready') {
    setBuild((message.data as { build: string }).build)
    return
  }

  setLive((old) => {
    if (!old) return old
    old = { ...old, turns: receiveTurn(old.turns, message) }
    switch (message.event) {
      case 'watch.fired':
        return { ...old, entries: [...old.entries, t.watchFired(message.data.number, message.data.path)] }
      case 'schedule.ran':
        return { ...old, entries: [...old.entries, t.scheduleAnswered(message.data)] }
      // A loop's tick starts a turn of its own, whose events follow this row (LOOP-13).
      case 'loop.tick':
        return { ...old, entries: [...old.entries, t.loopTicked(message.data)] }
      case 'loop.ended': {
        const ended = t.loopEnded(message.data)
        return ended ? { ...old, entries: [...old.entries, ended] } : old
      }
      case 'loop.armed':
        return { ...old, entries: [...old.entries, t.loopArmed(message.data)] }
      // An answer to `/btw` or `/recap`: a row to read and an aside of the session, never a prompt
      // and never part of what a turn sends (CMD-8, CMD-16).
      case 'aside.done': {
        const done = message.data
        const asides = done.status === 'answered'
          ? [...(old.asides ?? []), { question: done.question, answer: done.answer ?? null, kept: done.kept === true }]
          : old.asides
        return { ...old, asides, entries: [...old.entries, t.asideAnswered(done)] }
      }
      case 'watch.ended':
        return { ...old, entries: [...old.entries, t.narrated(`Watch ${message.data.number} ended: ${message.data.reason}${message.data.message ? `. ${message.data.message}` : ''}`)] }
      case 'turn.started':
        return { ...old, running: true, phase: null, checking: null, hook: null, composing: null, thinking: '', tokens: 0,
          sandboxMode: message.data.sandbox ?? old.sandboxMode,
          // A rename answered before this turn began left no point of it listed (SESSION-19).
          renamedInTurn: false,
          // Each turn says the mode it begins in, so a window that missed a change is corrected here.
          permissionMode: message.data.mode ?? old.permissionMode,
          // Nothing reports the word again until the session is opened or rewound, so the one
          // read before this turn is no longer current and is not shown.
          context: null,
          // What the session left open when it was resumed (OPEN-6) changes with this turn, and
          // nothing reports it again, so it is no longer shown.
          openLoops: null,
          entries: t.beginTurn(old.entries, message.data.turn) }
      // A running turn changed the mode, as approving a plan does (MODE-14), or a setting took
      // bypass away (PERM-17). The mode control and the mode shortcut work from these values.
      case 'session.mode':
        return {
          ...old,
          permissionMode: message.data.permissionMode ?? old.permissionMode,
          bypassReachable: message.data.bypassReachable ?? old.bypassReachable,
        }
      // Which definition every turn of the session runs under, or that the one it named is gone
      // (ADDRESS-3). For the person to read, and no part of the conversation.
      case 'session.agent':
        return { ...old, entries: [...old.entries, t.agentNoted(message.data.notice, message.data.definition)] }
      case 'turn.interjected':
        return taken(old)
      case 'audit':
        return old
      // A phase opens a round, so a call written, and a thought had, in the last one are over.
      // The wait of a request that failed in transit is counted from now: the bridge sends spans
      // and the two ends share no clock (VIEW-43). Every phase sets it, so it never outlives its wait.
      case 'phase':
        return { ...old, phase: message.data.phase, retry: retryDue(message.data.retry, Date.now()), composing: null, thinking: '' }
      case 'composing':
        return { ...old, composing: message.data.call }
      case 'thinking':
        return { ...old, thinking: keepEnd(old.thinking + message.data.text), thinkingSeen: true }
      // The phase is left alone: it is what the word goes back to once the check is over.
      case 'check.started':
        return { ...old, checking: message.data }
      case 'check.finished':
        return { ...old, checking: null }
      // Likewise left to the phase: a hook runs in the middle of a round.
      case 'hook.started':
        return { ...old, hook: message.data }
      case 'hook.finished':
        return { ...old, hook: null }
      // The whole list, which replaces the window's: the bridge ends a delegate before it ends a turn.
      case 'agents':
        return { ...old, agents: message.data.agents, agentCounts: { started: message.data.started, working: message.data.working } }
      case 'tokens':
        return { ...old, tokens: message.data.written }
      case 'narration':
        return { ...old, composing: null, thinking: '', entries: [...old.entries, t.narrated(message.data.text, message.data.command)] }
      case 'tool.started':
        return { ...old, composing: null, thinking: '', entries: [...old.entries, t.started(message.data)] }
      case 'tool.finished':
        return { ...old, entries: t.finish(old.entries, message.data) }
      case 'landed':
        return { ...old, entries: t.land(old.entries, message.data.landing, message.data.call) }
      case 'quarantined':
        return {
          ...old,
          quarantine: [...old.quarantine, message.data],
          entries: [...old.entries, t.quarantined(message.data)],
        }
      case 'todos':
        return { ...old, todos: message.data.rows }
      case 'confirm.request':
        return { ...old, entries: [...old.entries, t.asked(message.data)] }
      case 'run.request':
        return { ...old, entries: [...old.entries, t.askedRun(message.data)] }
      case 'output.request':
        return { ...old, entries: [...old.entries, t.askedOutput(message.data)] }
      case 'vet.request':
        return { ...old, entries: [...old.entries, t.askedVet(message.data)] }
      case 'fetch.request':
        return { ...old, entries: [...old.entries, t.askedFetch(message.data)] }
      case 'server.request':
        return { ...old, entries: [...old.entries, t.askedServer(message.data)] }
      case 'manifest.request':
        return { ...old, entries: [...t.withoutNarratedPlan(old.entries, message.data.steps), t.askedManifest(message.data, t.narrowing(old.rules), old.planDropped)] }
      case 'exposure.request':
        return { ...old, entries: [...old.entries, t.askedExposure(message.data)] }
      case 'mcp-server.request':
        return { ...old, entries: [...old.entries, t.askedMcpServer(message.data)] }
      case 'mcp-tools.request':
        return { ...old, entries: [...old.entries, t.askedMcpTools(message.data)] }
      case 'mcp-call.request':
        return { ...old, entries: [...old.entries, t.askedMcpCall(message.data)] }
      case 'mcp-move.request':
        return { ...old, entries: [...old.entries, t.askedMcpMove(message.data)] }
      case 'host.request':
        return { ...old, entries: [...old.entries, t.askedHost(message.data)] }
      case 'path.request':
        return { ...old, entries: [...old.entries, t.askedPath(message.data)] }
      case 'plugin-hook.request':
        return { ...old, entries: [...old.entries, t.askedPluginHook(message.data)] }
      // A server has up to a minute to answer its handshake, and the turn says nothing else
      // while it waits, so the wait is named where the phase is.
      case 'mcp.starting':
        return { ...old, phase: 'starting-servers' }
      case 'mcp.started':
        return { ...old, phase: null, entries: [...old.entries, t.mcpStarted(message.data)] }
      // A run is not a turn, so it adds no turn marker and no reply to the conversation.
      case 'manifest.started':
        return { ...old, running: true, phase: null, checking: null, hook: null, thinking: '', tokens: 0,
          sandboxMode: message.data.sandbox ?? old.sandboxMode }
      case 'manifest.done':
        refresh()
        return { ...old, running: false, phase: null, checking: null, hook: null, thinking: '', outcome: 'complete', planDropped: undefined, renamedInTurn: false,
          entries: [...old.entries, t.planReplied(message.data.reply, message.data.record)] }
      case 'manifest.error':
        refresh()
        return { ...old, running: false, phase: null, checking: null, hook: null, thinking: '', queuePaused: true, planDropped: undefined, renamedInTurn: false,
          entries: [...t.interruptPending(old.entries), t.planEnded(message.data)] }
      // Bringing a checkout back is no turn either, and holds the session as a run does until its one
      // `done` or `error`. Its questions arrive as `confirm.request`.
      case 'checkouts.started':
        return { ...old, running: true, phase: null, checking: null, hook: null, thinking: '', tokens: 0 }
      case 'checkouts.done': {
        refresh()
        const { text, rewindable } = message.data
        return { ...old, running: false, phase: null, checking: null, hook: null, thinking: '', outcome: 'complete', renamedInTurn: false,
          // A write that can be rewound joins the newest point (CHECKOUT-17), so the event lists them again.
          // A rename answered while it asked gave them all up after they were listed (SESSION-19).
          rewind: old.renamedInTurn ? [] : message.data.rewind,
          entries: [...t.interruptPending(old.entries), ...(text ? [t.narrated(text)] : []),
            ...(rewindable && !old.renamedInTurn ? [] : [t.narrated('Undo does not cover these files, since there is no turn it can go back to.')])] }
      }
      case 'checkouts.error':
        refresh()
        return { ...old, running: false, phase: null, checking: null, hook: null, thinking: '', queuePaused: true, renamedInTurn: false,
          rewind: old.renamedInTurn ? [] : message.data.rewind,
          entries: [...t.interruptPending(old.entries), t.errored(message.data.message)] }
      case 'vouch.request':
        return { ...old, entries: [...old.entries, t.askedVouch(message.data)] }
      case 'ask.request':
        return { ...old, entries: [...old.entries, t.askedQuestions(message.data)] }
      case 'ask.settled':
        return { ...old, entries: [...old.entries, t.askSettled(message.data)] }
      case 'turn.done': {
        refresh()
        return leftOver({
          ...old,
          contextTokens: message.data.contextTokens,
          summary: { ...old.summary, id: message.data.id ?? old.summary.id },
          outcome: 'complete',
          running: message.data.consolidating === true,
          phase: null,
          // A consolidating turn stays running, so a check whose end was never heard would stay drawn.
          checking: null,
          hook: null,
          composing: null,
          thinking: '',
          entries: [...t.number(old.entries, old.awaitingOrdinal ?? '', message.data.prompt), t.replied(message.data.reply, message.data.turn, message.data.address), ...saidOpen(message.data.openLoops, message.data.turn)],
          awaitingOrdinal: null,
          archived: message.data.archived,
          // Listed before a rename this turn answered gave them all up (SESSION-19).
          rewind: old.renamedInTurn ? [] : message.data.rewind ?? [],
          renamedInTurn: false,
        }, true)
      }
      case 'turn.error': {
        refresh()
        const { kind, message: detail } = message.data
        // A turn the person stopped read nothing more, and what they sent into it goes on. One that
        // failed leaves it waiting in the queue it paused, for them to resume or remove.
        return leftOver({
          ...old,
          contextTokens: message.data.contextTokens,
          summary: { ...old.summary, id: message.data.id ?? old.summary.id },
          running: false,
          phase: null,
          checking: null,
          hook: null,
          composing: null,
          thinking: '',
          entries: [...t.interruptPending(t.number(old.entries, old.awaitingOrdinal ?? '', message.data.prompt)), { ...t.errored(`${kind}: ${detail}`), category: kind === 'cancelled' ? 'cancelled' : message.data.category, accountMessage: message.data.accountMessage, accountCommand: message.data.accountCommand, failureMessage: message.data.failureMessage, failureCodes: message.data.failureCodes, failureCause: message.data.failureCause, attempts: message.data.attempts, status: message.data.status, cutOff: message.data.cutOff, turn: message.data.turn }, ...saidOpen(message.data.openLoops, message.data.turn)],
          awaitingOrdinal: null,
          queuePaused: true,
          rewind: old.renamedInTurn ? [] : message.data.rewind ?? [],
          renamedInTurn: false,
        }, kind === 'cancelled')
      }
      default:
        return old
    }
  })
}
