/**
 * Turning the event stream into something a transcript can draw.
 *
 * The agent reports what it is doing as a sequence of unrelated announcements. A reader
 * wants a single ordered column: what was asked, what was done on the way, and what came
 * back. This is where one becomes the other.
 *
 * The ordering rule is that everything is appended in arrival order and nothing is
 * reordered afterwards. A tool line is *mutated* when it finishes rather than appended
 * again, so a call occupies one row for its whole life.
 */

import type {
  Activity,
  AskAnswer,
  AskRequest,
  AskSettled,
  Change,
  ConfirmRequest,
  CutOff,
  ExposureRequest,
  HostRequest,
  McpCallRequest,
  McpMoveRequest,
  McpServerRequest,
  McpStarted,
  McpToolsRequest,
  FetchRequest,
  Landing,
  ManifestError,
  ManifestRequest,
  OutputRequest,
  PathRequest,
  PluginHookRequest,
  RunRequest,
  Said,
  ServerRequest,
  SettingsRules,
  Shown,
  TurnAddress,
  VoiceLine,
  VouchRequest,
  VetRequest,
} from '../shared/protocol'
import type { ExportTurn } from '../shared/export'
import type { DroppedFile } from '../shared/drops'
import type { AsideDone } from '../shared/aside'
import type { GoalTone } from '../shared/goal'
import type { LoopAnswer, LoopArmed, LoopEnded, LoopTick } from '../shared/loop'

/** A picture or PDF dropped onto a `/manifest` task, and the marker that stands for it there. */
export interface DroppedOnTask {
  marker: string
  file: DroppedFile
}

export type Entry = (
  | { kind: 'turn-start'; id: string; number: number }
  /**
   * Something the person typed.
   *
   * `prompt` is the agent's own ordinal for it, which is what `session.fork` cuts on. Absent
   * for a prompt this window has added and not yet heard back about: such a prompt is in the
   * conversation but the window does not know where, and a fork is refused rather than guessed.
   *
   * `summoned` is the slug of the bot a person picked for this message, which answered it
   * (MEMORY-14). Set from the pick when it is sent, and from the main process's record of summons
   * when a conversation is reopened. Never read off the text.
   *
   * `interjected` is set on a line the planner read in the middle of a running turn. It belongs to
   * that turn and starts none, so it does not change which bot the turn's reply is drawn as.
   *
   * `addressed` is the name of a definition that answered this message alone and is no bot
   * (ADDRESS-3). Set from the pick when it is sent, and from the driver's record of the turn's
   * address when a conversation is reopened. A summon recorded for the prompt wins over it.
   */
  | { kind: 'user'; id: string; text: string; prompt?: number; summoned?: string; interjected?: true; addressed?: string }
  /**
   * `standing` is the definition the conversation stands under, where the turn that gave this reply
   * was addressed to it (ADDRESS-12). Set from the driver's record of the turn's address, on
   * `turn.done` and when a conversation is reopened, and never from the reply.
   */
  | { kind: 'assistant'; id: string; text: string; standing?: string }
  /** The bridge's line naming what a turn left open (OPEN-3), drawn as sent under that turn. */
  | { kind: 'open-loops'; id: string; text: string; turn: number }
  /** `command` is the words of `text` that are a command to run, where a notice names one. */
  /**
   * `agent` is set on the note about the agent the chat runs under: `gone` where the one it named
   * does not exist. `codes` are several such commands, in the order `text` holds them, and take the
   * place of `command`. `watch` is set on what a typed `/watch` came back with, which is drawn with
   * the File watches icon where it did not refuse.
   */
  | { kind: 'narration'; id: string; text: string; command?: string | null; codes?: readonly string[]; refused?: true; agent?: 'standing' | 'gone'; modeNotice?: true; watch?: true }
  /**
   * The questions an `ask_user` call put and what became of each, worded by the kernel and drawn
   * under the call once the series is settled (ASK-13). The words are the kernel's; nothing here
   * reads a question or an answer to decide how it is drawn.
   */
  | { kind: 'ask-settled'; id: string; rows: { question: string; outcome: string }[] }
  /**
   * A file that was put in front of the planner because somebody named it.
   *
   * The path and not the contents: a person reading a transcript wants to know the file was there,
   * and the file itself is on their disk. Drawing the whole of it would bury the exchange the
   * transcript is for — which is what happens without this.
   */
  | { kind: 'attached'; id: string; path: string }
  /**
   * A turn this app sent on the bot's behalf, drawn as the house-keeping it is.
   *
   * It carries no text, because there is no version of showing the words that is an improvement:
   * the prompt is boilerplate the main process composed, the reply that follows says what came of
   * it, and a bubble full of the app talking to itself would push the conversation off the screen.
   *
   * Which turns those are comes from the `consolidation` tag on the record, written by the send
   * that sent them. Nothing here reads a prompt's words to decide.
   */
  | { kind: 'consolidation'; id: string }
  /** A tool call. `landing` arrives after the call finishes, so it fills in late. */
  | { kind: 'tool'; id: string; activity: Activity; landing: Landing | null }
  | { kind: 'quarantined'; id: string; shown: Shown }
  /** A write awaiting a decision, or the record of one already made. */
  | {
      kind: 'confirm'
      id: string
      request: ConfirmRequest
      decision: 'approve' | 'reject' | null
      /** The words the person sent with a plain yes or no (PROMPT-12), if they wrote any. */
      note?: string
    }
  /**
   * A pipeline awaiting a decision, or the record of one already made.
   *
   * `remember` is kept next to the decision because the two together are the answer: it
   * says an approval also vouched for the programs, which is why a run already decided
   * still reads differently from one merely allowed once.
   */
  | {
      kind: 'run'
      id: string
      request: RunRequest
      decision: 'approve' | 'reject' | null
      remember: boolean
      /** The words the person sent with a plain yes or no (PROMPT-12), if they wrote any. */
      note?: string
    }
  /** A command's output awaiting a decision about whether the planner may read it. */
  | {
      kind: 'output'
      id: string
      request: OutputRequest
      decision: 'approve' | 'reject' | null
    }
  /** A quarantined path awaiting a decision about vouching for it. */
  | {
      kind: 'vouch'
      id: string
      request: VouchRequest
      decision: 'approve' | 'reject' | null
    }
  /**
   * A series of questions awaiting answers, or the record of ones already given.
   *
   * `answers` rather than a decision, because this is the one question that is not a yes or
   * a no. `null` means it still stands; an empty array is a real reply that declined
   * everything.
   */
  | { kind: 'vet'; id: string; request: VetRequest; decision: 'approve' | 'reject' | null }
  /**
   * A URL awaiting a decision about whether to fetch it, or the record of one already made.
   *
   * No `remember`, because there is nothing to remember: an approval covers the one URL it was
   * given for and the next fetch asks again.
   */
  | { kind: 'fetch'; id: string; request: FetchRequest; decision: 'approve' | 'reject' | null; remember: boolean }
  /**
   * A language server awaiting a decision about whether to start it, or the record of one
   * already made.
   *
   * No `remember`. An approval lasts for the conversation, and the agent keeps track of it: the
   * same language is not asked about again until the conversation closes.
   */
  | { kind: 'server'; id: string; request: ServerRequest; decision: 'approve' | 'reject' | null }
  /**
   * A frozen plan awaiting a decision about whether to run it, or the record of one already made.
   *
   * No `remember`. An approval covers this plan only, and does not approve the plan's writes.
   */
  | {
      kind: 'manifest'
      id: string
      request: ManifestRequest
      decision: 'approve' | 'reject' | null
      /**
       * The session's `deny` and `ask` rules, where it has any, other than the ones about a
       * server's tool. A manifest run applies those and no others, so the card names the rules the
       * plan is not held to.
       */
      unheld?: string[]
      /** The pictures and PDFs dropped onto the task, shown beside it as the composer showed them. */
      dropped?: DroppedOnTask[]
    }
  /**
   * A file holding a credential, awaiting a decision about whether the model may read it, or
   * the record of one already made.
   *
   * No `remember`. An approval covers the file for the conversation, and the agent keeps track
   * of it.
   */
  | { kind: 'exposure'; id: string; request: ExposureRequest; decision: 'approve' | 'reject' | null }
  /**
   * An MCP server a project requests, awaiting a decision about whether to use it, or the record
   * of one already made. `remember` is the third answer: yes, and every server this project
   * requests from now on.
   */
  | { kind: 'mcp-server'; id: string; request: McpServerRequest; decision: 'approve' | 'reject' | null; remember: boolean }
  /** An MCP server's list of tools, awaiting a decision about offering them to the model. */
  | { kind: 'mcp-tools'; id: string; request: McpToolsRequest; decision: 'approve' | 'reject' | null }
  /**
   * A call to an MCP server's tool, awaiting a decision. `remember` is the third answer: yes,
   * and stop asking about this tool in this project.
   */
  | { kind: 'mcp-call'; id: string; request: McpCallRequest; decision: 'approve' | 'reject' | null; remember: boolean; note?: string }
  /** A remote MCP server whose reply pointed somewhere else, awaiting a decision about moving it. */
  | { kind: 'mcp-move'; id: string; request: McpMoveRequest; decision: 'approve' | 'reject' | null }
  /** Hosts a confined program asked for that the allowed-hosts list does not cover, awaiting a decision. */
  | { kind: 'host'; id: string; request: HostRequest; decision: 'approve' | 'reject' | null }
  /** A path outside the workspace the model asked that programs may reach, awaiting a decision. */
  | { kind: 'path'; id: string; request: PathRequest; decision: 'approve' | 'reject' | null }
  /** A hook a plugin carries, awaiting a decision about running it. */
  | { kind: 'plugin-hook'; id: string; request: PluginHookRequest; decision: 'approve' | 'reject' | null }
  /** What starting the session's MCP servers came to. */
  | { kind: 'mcp-started'; id: string; started: McpStarted }
  /**
   * The task a manifest run was asked to plan.
   *
   * Not a `user` entry. A run is not part of the conversation, so its task has no ordinal, cannot
   * be forked from, and is left out of an export.
   */
  | { kind: 'plan-task'; id: string; text: string }
  /**
   * What a manifest run's last step released for a screen, and the run's record where one was
   * written. The text can come from a file nobody vouched for.
   */
  | { kind: 'plan-reply'; id: string; text: string; record: string | null }
  /** A manifest run that stopped: declined, stopped by the person, or failed. */
  | { kind: 'plan-ended'; id: string; ended: ManifestError }
  | { kind: 'ask'; id: string; request: AskRequest; answers: AskAnswer[] | null }
  | { kind: 'error'; id: string; text: string; category?: string | null; accountMessage?: string | null; accountCommand?: string | null; failureMessage?: string | null; failureCodes?: readonly string[] | null; failureCause?: string | null; attempts?: number | null; status?: number | null; cutOff?: CutOff | null }
  | { kind: 'watch'; id: string; text: string }
  /**
   * The driver's sentence that carries the work on under a goal (GOAL-7): a turn's prompt that the
   * person did not type. Drawn from the bridge's `goal.carried` event, never from a prompt's words.
   */
  | { kind: 'goal-turn'; id: string; text: string }
  /**
   * What `/goal` answered, or what a check of the goal came to (GOAL-13): the bridge's sentence,
   * marked by `tone`, which comes from the answer's fields and never from the sentence.
   */
  | { kind: 'goal-notice'; id: string; text: string; tone: GoalTone }
  /** A loop's line sent again as a turn of its own (LOOP-13). `number` is the one `/loop stop` takes. */
  /**
   * `head` is "Loop 2, tick 5", or "Loop 2 · sent once" for a line `/after` sent; `line` is what
   * it sends; `quiet` is how many ticks in a row found nothing, where any did. `text` is the
   * whole row as one line, for copying and export.
   */
  | { kind: 'loop-tick'; id: string; text: string; number: number; head: string; line: string; quiet?: string }
  /** A message between two background sessions, drawn apart from the prompts (MSG-11). */
  | { kind: 'session-message'; id: string; direction: 'from' | 'to'; heading: string; kept: string | null; session: string; name: string; label: string; text: string | null }
  /** A replayed tool line from a stored session: no outcome, because none was kept. */
  | { kind: 'replayed-tool'; id: string; text: string; why: string }
  /**
   * A line of a voice call kept on the record (SESSION-44): the call's start or stop, or what the
   * person or the voice model said. Drawn apart from the typed prompts and replies and never part
   * of the conversation, so it has no ordinal and cannot be forked from. A start or a stop is the
   * bridge's own sentence; a spoken line is the provider's words, drawn as plain text.
   */
  | { kind: 'voice-line'; id: string; role: 'start' | 'stop' | 'user' | 'assistant'; text: string }
) & { interrupted?: boolean; turn?: number }

let counter = 0
const nextId = (): string => `e${++counter}`

/** The definition an address names, where it is the one the conversation stands under. */
function standingIn(address: TurnAddress | null | undefined): string | undefined {
  return address?.standing === true && typeof address.definition === 'string' ? address.definition : undefined
}

/**
 * The lines of the voice calls a session's record kept, as entries (SESSION-44).
 *
 * Placed before the typed turns, as the terminal places them, since the record keeps them apart
 * from the conversation and does not say where among its turns a call fell. A role this window
 * does not know is drawn as a plain spoken line and never as one of the interface's own rows.
 */
export function fromVoice(lines: VoiceLine[] | undefined): Entry[] {
  return (lines ?? []).map((line) => ({
    kind: 'voice-line',
    id: nextId(),
    role: line.kind === 'start' || line.kind === 'stop' || line.kind === 'assistant' ? line.kind : 'user',
    text: line.text,
  }))
}

/**
 * What a stored session looked like, as entries.
 *
 * A message somebody composed rather than typed arrives tagged, this app's own among them, so no
 * row here is chosen by reading a message's prose.
 */
export function fromSaid(said: Said[]): Entry[] {
  // The standing definition of the turn being read, until its first reply takes it.
  let standing: string | undefined
  return said.map((entry) => {
    switch (entry.kind) {
      // Untagged, so somebody typed it, whatever it says. A prompt whose first line reads like
      // one of the rows below is still drawn with its words and its ordinal: the ordinal is what
      // a fork cuts on, and a prompt drawn as one of the interface's own rows loses both.
      // The definition a turn was addressed to for itself alone comes from the driver's record of
      // the turn, never from the reply (ADDRESS-12). A standing one is the conversation's own and
      // is kept on the turn's first reply instead.
      case 'user': {
        standing = standingIn(entry.address)
        const addressed = entry.address && entry.address.standing === false && typeof entry.address.definition === 'string'
          ? entry.address.definition : undefined
        return { kind: 'user', id: nextId(), text: entry.text, prompt: entry.prompt, ...(addressed ? { addressed } : {}) } as const
      }
      case 'assistant': {
        const row = { kind: 'assistant', id: nextId(), text: entry.text, ...(standing ? { standing } : {}) } as const
        standing = undefined
        return row
      }
      case 'tool':
        // The record does not store what came of a call, so this must not be drawn as
        // though it had an outcome. See docs/phase-0-rpc-protocol.md §7.1.
        return { kind: 'replayed-tool', id: nextId(), text: entry.text, why: entry.why } as const
      // The two the agent composed, and the one this app composes. Drawn from the fields rather
      // than from any text, which is the whole point of the tags: the words of an attached
      // message are the file's own, so a window that read them back to decide what row to draw
      // would let whoever wrote the file pick.
      case 'attached':
        return { kind: 'attached', id: nextId(), path: entry.path } as const
      // A watch and a consolidation each start a turn of their own.
      case 'watch':
        standing = undefined
        return watchFired(entry.number, entry.path)
      case 'consolidation':
        standing = undefined
        return { kind: 'consolidation', id: nextId() } as const
      // The agent's own message carrying a file vet_content let through. A narration built from
      // the two fields, which are a reference name and a media type the agent chose.
      case 'vetted':
        return narrated(
          `The ${entry.media === 'application/pdf' ? 'PDF' : 'picture'} ${entry.reference} held was let through and attached for the model`,
        )
      case 'session_message':
        return {
          kind: 'session-message',
          id: nextId(),
          direction: entry.direction,
          heading: entry.heading,
          kept: entry.kept,
          session: entry.session,
          name: entry.name,
          label: entry.label,
          text: entry.text,
        } as const
      default: {
        // A tag from a newer agent than this window. Drawn as a plain message and never as one of
        // the interface's own rows: those rows assert something about the conversation that this
        // build cannot check, and quoting asserts least. Drawn at all, because a message a
        // transcript leaves out silently is the failure the tags exist to prevent.
        const unknown = entry as { text?: string }
        return { kind: 'user', id: nextId(), text: unknown.text ?? '' } as const
      }
    }
  })
}

export const userSaid = (text: string, summoned?: string, interjected?: true, addressed?: string): Entry => ({
  kind: 'user',
  id: nextId(),
  text,
  ...(summoned ? { summoned } : {}),
  ...(interjected ? { interjected } : {}),
  ...(addressed ? { addressed } : {}),
})

/**
 * Which replies are labelled with a definition, by entry id, with the definition's name: the first
 * reply after a prompt addressed to one for itself alone and, unless the chat is a bot's, each reply
 * from the definition the chat stands under. A bot's own replies are drawn as the bot (MEMORY-10).
 * A prompt a summon claims is the summoned bot's, and is left to `summonedReplies`. Read off the
 * names recorded on the entries, never off any text.
 */
export function addressedReplies(entries: Entry[], botChat: boolean): Map<string, string> {
  const found = new Map<string, string>()
  if (!botChat) {
    const summoned = summonedReplies(entries)
    for (const entry of entries) {
      if (entry.kind === 'assistant' && entry.standing !== undefined && !summoned.has(entry.id)) found.set(entry.id, entry.standing)
    }
  }
  let waiting: string | null = null
  for (const entry of entries) {
    if (entry.kind === 'user') { if (!entry.interjected) waiting = entry.summoned === undefined ? entry.addressed ?? null : null }
    else if (entry.kind === 'watch' || entry.kind === 'consolidation') waiting = null
    // A reply from the standing definition, such as a loop's tick, answers no one-turn prompt.
    else if (found.has(entry.id)) waiting = null
    else if (entry.kind === 'assistant' && waiting !== null) {
      found.set(entry.id, waiting)
      waiting = null
    }
  }
  return found
}

/**
 * Which reply answers a summoned prompt: the first after it, by entry id, with the summoned bot's
 * slug. Read off the pick recorded on the prompt, never off any text.
 */
export function summonedReplies(entries: Entry[]): Map<string, string> {
  const found = new Map<string, string>()
  let waiting: string | null = null
  for (const entry of entries) {
    // A line read into a running turn belongs to it, and a watch or a consolidation starts a turn
    // of its own, which no pick was made for.
    if (entry.kind === 'user') { if (!entry.interjected) waiting = entry.summoned ?? null }
    else if (entry.kind === 'watch' || entry.kind === 'goal-turn' || entry.kind === 'loop-tick' || entry.kind === 'consolidation') waiting = null
    else if (entry.kind === 'assistant' && waiting !== null) {
      found.set(entry.id, waiting)
      waiting = null
    }
  }
  return found
}

/**
 * The bot a person summoned for the turn that runs now, or undefined where it is not a summoned
 * one: the slug on the prompt that started it, past any lines read into it since.
 */
export function summonedFor(entries: Entry[]): string | undefined {
  for (let index = entries.length - 1; index >= 0; index--) {
    const entry = entries[index]!
    if (entry.kind === 'user' && !entry.interjected) return entry.summoned
    if (entry.kind === 'watch' || entry.kind === 'goal-turn' || entry.kind === 'loop-tick' || entry.kind === 'consolidation') return undefined
  }
  return undefined
}

/**
 * The definition a person picked for the turn that runs now, or undefined where it is not an
 * addressed one: the name on the prompt that started it, past any lines read into it since.
 */
export function addressedFor(entries: Entry[]): string | undefined {
  for (let index = entries.length - 1; index >= 0; index--) {
    const entry = entries[index]!
    if (entry.kind === 'user' && !entry.interjected) return entry.addressed
    if (entry.kind === 'watch' || entry.kind === 'consolidation') return undefined
  }
  return undefined
}

/** The entries with each prompt `found` names marked with the bot that answered it. */
export function summonedAt(entries: Entry[], found: Map<number, string>): Entry[] {
  if (found.size === 0) return entries
  return entries.map((entry) => {
    if (entry.kind !== 'user' || entry.prompt === undefined) return entry
    const slug = found.get(entry.prompt)
    return slug && entry.summoned !== slug ? { ...entry, summoned: slug } : entry
  })
}
export const consolidating = (): Entry => ({ kind: 'consolidation', id: nextId() })
export const narrated = (text: string, command?: string | null): Entry => ({ kind: 'narration', id: nextId(), text, command })
/** What a `session.agent` event says: its notice, marked as a warning where it names no definition. */
export const agentNoted = (notice: string, definition: string | null): Entry =>
  ({ kind: 'narration', id: nextId(), text: notice, agent: definition === null ? 'gone' : 'standing' })
/** What the mode a person chose does (MODE-5). A session that holds nothing else is still fresh. */
export const modeNoticed = (text: string): Entry => ({ kind: 'narration', id: nextId(), text, modeNotice: true })
export const isModeNotice = (entry: Entry): boolean => entry.kind === 'narration' && entry.modeNotice === true
/** Whether nothing has been said in a session yet. A mode's notice is not something said. */
export const nothingSaid = (entries: Entry[]): boolean => entries.every(isModeNotice)
/**
 * The entries a transcript draws, and so the ones Find searches: of a fresh session only `notice`, the mode
 * notice that stands over its composer while bypass holds, where there is one, and every entry otherwise.
 */
export const drawnEntries = (entries: Entry[], fresh: boolean, notice: Entry | undefined): Entry[] =>
  fresh ? (notice ? [notice] : []) : entries
export const askSettled = (settled: AskSettled): Entry => ({ kind: 'ask-settled', id: nextId(), rows: settled.rows })
/** What `/schedule` answered, drawn as a narration: for the person to read and never part of the conversation. */
export const scheduleAnswered = (answer: { lines: string[]; refused: boolean }): Entry => ({
  kind: 'narration',
  id: nextId(),
  text: answer.lines.join('\n'),
  ...(answer.refused ? { refused: true as const } : {}),
})
/**
 * What a typed `/watch` line came back with (FSWATCH-13): the bridge's lines as one narration,
 * marked where it refused, appended to `entries`. The commands the bridge sent beside the lines are
 * drawn as code. Never part of the conversation.
 */
export const watchAnswered = (entries: Entry[], answer: { lines: string[]; codes?: readonly string[]; refused: boolean }): Entry[] =>
  [...entries, {
    kind: 'narration',
    id: nextId(),
    text: answer.lines.join('\n'),
    codes: answer.codes ?? [],
    watch: true,
    ...(answer.refused ? { refused: true as const } : {}),
  }]
/** That a `/btw` asked beside the running turn is out (CMD-8). A narration, never part of the conversation. */
export const asideOut = (question: string): Entry => narrated(`/btw ${question}: asked beside the turn. The answer goes in the Asides panel when it is in, and the turn goes on.`, '/btw')
/**
 * What a `/btw` or `/recap` came back with, drawn as a narration: for the person to read and never
 * part of the conversation (CMD-8, CMD-16). An answer the record does not keep says so (WATCH-20).
 */
export const asideAnswered = (done: AsideDone): Entry => {
  const command = done.recap ? '/recap' : '/btw'
  const asked = done.recap ? '/recap' : `/btw ${done.question}`
  if (done.status === 'answered') {
    const unkept = done.kept === false ? '\n(Not written down: the exchange met something untrusted, so the record does not keep this answer.)' : ''
    return { kind: 'narration', id: nextId(), text: `${asked}\n${done.answer ?? ''}${unkept}`, command }
  }
  if (done.status === 'stopped') return { kind: 'narration', id: nextId(), text: `${asked}: stopped.`, command }
  return { kind: 'narration', id: nextId(), text: `${asked}: ${done.message ?? 'the question failed'}`, command, refused: true }
}
export const goalCarried = (prompt: string): Entry => ({ kind: 'goal-turn', id: nextId(), text: prompt })
export const goalNoticed = (text: string, tone: GoalTone): Entry => ({ kind: 'goal-notice', id: nextId(), text, tone })
/**
 * What `/loop` answered, drawn as a narration: for the person to read and never part of the
 * conversation. A held interval (LOOP-7) is one of the bridge's lines, said before the start.
 */
export const loopAnswer = (answer: LoopAnswer): Entry => ({
  kind: 'narration',
  id: nextId(),
  text: answer.lines.join('\n'),
  ...(answer.refused ? { refused: true as const } : {}),
})
/**
 * The entries with `/loop`'s answer added. The bridge announces a new loop's first tick before it
 * answers the line (LOOP-4), so where that tick's row is already drawn the answer goes just before
 * it, and the row that says a loop started is not drawn under its first reply. Any other answer is
 * appended.
 */
export function loopAnswered(entries: Entry[], answer: LoopAnswer, queued = false): Entry[] {
  const row = loopAnswer(answer)
  let at = answer.number === null ? -1 : entries.findIndex((entry) => entry.kind === 'loop-tick' && entry.number === answer.number)
  // A line that waited in the queue was typed before the tick the line ahead of it started. Its
  // answer goes above that tick's row while the tick has not answered, so the row stays directly
  // above its reply.
  if (at === -1 && queued) {
    let tick = entries.length - 1
    while (tick >= 0 && entries[tick]!.kind !== 'loop-tick') tick--
    if (tick !== -1 &&!entries.slice(tick).some((entry) => entry.kind === 'assistant' || entry.kind === 'user' || entry.kind === 'error')) at = tick
  }
  return at === -1 ? [...entries, row] : [...entries.slice(0, at), row, ...entries.slice(at)]
}
/**
 * A loop's tick, with its loop's number, its own among that loop's ticks, the line it sends, and
 * the quiet ticks in a row where there are any (LOOP-13). The one tick of a line `/after` holds is
 * said to be sent once (LOOP-18), and the ending that follows it draws no row of its own.
 */
export const loopTicked = (tick: LoopTick): Entry => {
  const head = tick.once ? `Loop ${tick.number} · sent once` : `Loop ${tick.number}, tick ${tick.tick}`
  const quiet = tick.quiet > 0 ? `${tick.quiet} quiet` : undefined
  return {
    kind: 'loop-tick',
    id: nextId(),
    number: tick.number,
    head,
    line: tick.prompt,
    ...(quiet ? { quiet } : {}),
    text: [head, tick.prompt, quiet].filter(Boolean).join(' · '),
  }
}
const ENDED: Record<LoopEnded['reason'], string> = {
  finished: 'the turn said it was finished',
  silent: 'two ticks in a row did not say when to run again',
  sent: 'its line was sent',
  stopped: 'stopped',
  aged: 'it was seven days old',
  failed: 'its tick could not be sent',
  goal: 'a goal was set',
}
/**
 * That a loop ended, with its number, or how many a stop ended (LOOP-11), or null for a line
 * `/after` sent, whose tick row already says it was sent once (LOOP-18).
 */
export const loopEnded = (ended: LoopEnded): Entry | null => {
  if (ended.reason === 'sent') return null
  const which = ended.number !== undefined
    ? `Loop ${ended.number}`
    : ended.count === 1 ? 'The loop' : `${ended.count ?? 'Every'} loops`
  if (ended.reason === 'stopped') return narrated(`${which} stopped.`)
  const message = ended.message ? `. ${ended.message}` : '.'
  return narrated(`${which} ended: ${ENDED[ended.reason] ?? ended.reason}${message}`)
}
/** That a turn asked to look again and its line became a loop (LOOP-14). */
export const loopArmed = (armed: LoopArmed): Entry =>
  narrated(`Loop ${armed.number} repeats: the turn asked to look again in ${armed.after}. /loop stop ${armed.number} ends it, and so does Stop or closing the chat.`, `/loop stop ${armed.number}`)
export const watchFired =(number: number, path: string): Entry => ({ kind: 'watch', id: nextId(), text: `File watch ${number}: ${path}` })
export const errored = (text: string, category?: string): Entry => ({ kind: 'error', id: nextId(), text, ...(category ? { category } : {}) })
export const quarantined = (shown: Shown): Entry => ({ kind: 'quarantined', id: nextId(), shown })
export const started = (activity: Activity): Entry => ({
  kind: 'tool',
  id: nextId(),
  activity,
  landing: null,
})
export const asked = (request: ConfirmRequest): Entry => ({
  kind: 'confirm',
  id: nextId(),
  request,
  decision: null,
})
export const askedRun = (request: RunRequest): Entry => ({
  kind: 'run',
  id: nextId(),
  request,
  decision: null,
  remember: false,
})
export const askedOutput = (request: OutputRequest): Entry => ({
  kind: 'output',
  id: nextId(),
  request,
  decision: null,
})
export const askedVet = (request: VetRequest): Entry => ({ kind: 'vet', id: nextId(), request, decision: null })
export const askedFetch = (request: FetchRequest): Entry => ({ kind: 'fetch', id: nextId(), request, decision: null, remember: false })
export const askedServer = (request: ServerRequest): Entry => ({ kind: 'server', id: nextId(), request, decision: null })
export const askedManifest = (request: ManifestRequest, unheld: string[] = [], dropped: DroppedOnTask[] = []): Entry =>
  ({ kind: 'manifest', id: nextId(), request, decision: null, unheld, ...(dropped.length > 0 ? { dropped } : {}) })

/**
 * The entries without the agent's narration of a plan's steps, once the plan's card lists them.
 *
 * The agent says the plan, a heading line and then one line per step, before it asks about it.
 * The card shows the same steps, so a narration whose step lines are the card's, in order, is
 * dropped and the card is the one place the plan is read. Only the run's own narration is looked
 * at: the search stops at the run's task row or an earlier plan's card.
 */
export function withoutNarratedPlan(entries: Entry[], steps: string[]): Entry[] {
  if (!steps.length) return entries
  for (let at = entries.length - 1; at >= 0; at--) {
    const entry = entries[at]!
    if (entry.kind === 'plan-task' || entry.kind === 'manifest') break
    if (entry.kind !== 'narration') continue
    const lines = entry.text.split('\n').map((line) => line.trim()).filter(Boolean).slice(1)
    if (lines.length === steps.length && lines.every((line, index) => line === steps[index]!.trim())) {
      return [...entries.slice(0, at), ...entries.slice(at + 1)]
    }
  }
  return entries
}

/**
 * Whether a rule is about a server's tool, which is the one family a plan run applies (MANIFEST-15).
 * The family is the text before the first `(`, as the agent reads it.
 */
const aboutAServer = (rule: string): boolean => rule.trim().split('(')[0]!.trimEnd() === 'Mcp'

/** The rules of one list that a plan run does not apply, each spelled as `shown` has it (PROMPT-1). */
const unapplied = (held: string[], shown: string[] | undefined): string[] =>
  held.flatMap((rule, index) => (aboutAServer(rule) ? [] : [shown?.[index] ?? rule]))

/** The rules that narrow what a session does, which a manifest run is not held to, spelled for a person (PROMPT-1). */
export const narrowing = (rules: SettingsRules | null | undefined): string[] => [
  ...unapplied(rules?.deny ?? [], rules?.shownDeny),
  ...unapplied(rules?.ask ?? [], rules?.shownAsk),
]

/**
 * Whether a settings file wrote something that is not in force, which the person is told: a rule
 * not granted, a directory not open, one that could not be opened (`refused`, from the bridge's
 * `foldersRefused`), or a key that was not read as written (`droppedKeys`).
 */
export const notInForce = (rules: SettingsRules | null | undefined, refused: readonly unknown[] = []): boolean =>
  !!rules && (rules.unreadable.length > 0 || rules.proposed.length > 0 || rules.directories.length > 0 || refused.length > 0 || refusedPaths(rules).length > 0 || (rules.filesystemIgnored?.length ?? 0) > 0 || !!rules.namedWithheld || (rules.droppedKeys?.length ?? 0) > 0)

/** Whether a yes to the rules question granted checkout rules this conversation holds, which the person is also told. */
export const grantedRules = (rules: SettingsRules | null | undefined): boolean => (rules?.granted?.length ?? 0) > 0

/** The entries of the four filesystem lists that are not in force, each with the agent's sentence about why. */
export const refusedPaths = (rules: SettingsRules) => (rules.filesystem ?? []).filter((entry) => entry.refused !== null)
export const askedExposure = (request: ExposureRequest): Entry => ({ kind: 'exposure', id: nextId(), request, decision: null })
export const askedMcpServer = (request: McpServerRequest): Entry => ({ kind: 'mcp-server', id: nextId(), request, decision: null, remember: false })
export const askedMcpTools = (request: McpToolsRequest): Entry => ({ kind: 'mcp-tools', id: nextId(), request, decision: null })
export const askedMcpCall = (request: McpCallRequest): Entry => ({ kind: 'mcp-call', id: nextId(), request, decision: null, remember: false })
export const askedMcpMove = (request: McpMoveRequest): Entry => ({ kind: 'mcp-move', id: nextId(), request, decision: null })
export const askedHost = (request: HostRequest): Entry => ({ kind: 'host', id: nextId(), request, decision: null })
export const askedPath = (request: PathRequest): Entry => ({ kind: 'path', id: nextId(), request, decision: null })
export const askedPluginHook = (request: PluginHookRequest): Entry => ({ kind: 'plugin-hook', id: nextId(), request, decision: null })
export const mcpStarted = (started: McpStarted): Entry => ({ kind: 'mcp-started', id: nextId(), started })
export const planAsked = (text: string): Entry => ({ kind: 'plan-task', id: nextId(), text })
export const planReplied = (text: string, record: string | null): Entry => ({ kind: 'plan-reply', id: nextId(), text, record })
export const planEnded = (ended: ManifestError): Entry => ({ kind: 'plan-ended', id: nextId(), ended })
export const askedVouch = (request: VouchRequest): Entry => ({
  kind: 'vouch',
  id: nextId(),
  request,
  decision: null,
})
export const askedQuestions = (request: AskRequest): Entry => ({
  kind: 'ask',
  id: nextId(),
  request,
  answers: null,
})
/** A turn's reply, with the address the driver matched for that turn. */
export function replied(text: string, turn?: number, address?: TurnAddress | null): Entry {
  const standing = standingIn(address)
  return { kind: 'assistant', id: nextId(), text, turn, ...(standing ? { standing } : {}) }
}
export const openLoops = (text: string, turn: number): Entry => ({ kind: 'open-loops', id: nextId(), text, turn })
/** The last entry that is not an open-loops line, so a turn that failed reads as failed with its line after the error. */
export function lastTurnEntry(entries: Entry[]): Entry | undefined {
  for (let at = entries.length - 1; at >= 0; at--) if (entries[at]!.kind !== 'open-loops') return entries[at]
  return undefined
}
export const turnStarted = (number: number): Entry => ({ kind: 'turn-start', id: nextId(), number })

/**
 * The same entries, with `id`'s prompt numbered as the agent numbered it.
 *
 * The window draws a prompt the moment it is sent and learns where it landed when the turn ends,
 * because the turn adds user messages of its own on the way. Nothing is numbered where the agent
 * sent no ordinal: a fork of such a prompt is refused rather than cut in a guessed place.
 */
export function number(entries: Entry[], id: string, prompt: number | null | undefined): Entry[] {
  if (typeof prompt !== 'number') return entries
  return entries.map((entry) =>
    entry.id === id && entry.kind === 'user' ? { ...entry, prompt } : entry,
  )
}

/** Keep notices below the prompt even if a worker reports activity before turn.started. */
export function beginTurn(entries: Entry[], number: number): Entry[] {
  if (entries.some((entry) => entry.kind === 'turn-start' && entry.number === number)) return entries
  let at = entries.length
  for (let index = entries.length - 1; index >= 0; index--) {
    const entry = entries[index]!
    if (entry.kind === 'assistant' || entry.kind === 'turn-start') break
    if (entry.kind === 'user' || entry.kind === 'consolidation' || entry.kind === 'watch' || entry.kind === 'goal-turn' || entry.kind === 'loop-tick') { at = index + 1; break }
  }
  return [...entries.slice(0, at), turnStarted(number), ...entries.slice(at)]
}

/**
 * Attach a finished call to the row it started in.
 *
 * Matched on the call id the start and the finish both carry, never on what the call names: a
 * call's target can be content from outside, and a delegate's calls arrive between the turn's,
 * so the latest running row is not always the one a finish ends. A finish for no running row is
 * appended as its own row rather than dropped, since an unexplained line is better than a missing one.
 */
export function finish(entries: Entry[], activity: Activity): Entry[] {
  if (activity.call !== null) {
    for (let index = entries.length - 1; index >= 0; index--) {
      const entry = entries[index]
      if (entry?.kind === 'tool' && entry.activity.note === null && entry.activity.call === activity.call) {
        const updated = [...entries]
        updated[index] = { ...entry, activity }
        return updated
      }
    }
  }
  return [...entries, { kind: 'tool', id: nextId(), activity, landing: null }]
}

/**
 * Where a finished call's result went, on the row of the call with that id. A delegate's call can
 * start between the turn's call and its landing, so the latest row without one is not always the
 * row the landing is about. A landing with no id, or for a call with no row, is dropped.
 */
export function land(entries: Entry[], landing: Landing, call: number | null): Entry[] {
  if (call === null) return entries
  for (let index = entries.length - 1; index >= 0; index--) {
    const entry = entries[index]
    if (entry?.kind === 'tool' && entry.landing === null && entry.activity.call === call) {
      const updated = [...entries]
      updated[index] = { ...entry, landing }
      return updated
    }
  }
  return entries
}

/** Record what the user decided about a write. */
/**
 * Every question answered with a yes or a no, and the method that carries the answer.
 *
 * Written down once. The kinds a card may answer, the entries that count as waiting, and the
 * method an answer is sent through all read this table, so a question added to it cannot be one
 * the transcript draws and the composer does not wait for, or one answered through a method
 * meant for another.
 *
 * A method per kind rather than one taking a kind, so an answer cannot be delivered to the wrong
 * question by getting a field wrong: the agent derives the kind from the method it was called on
 * and checks it against what is actually waiting.
 *
 * A series of questions is not here. Its reply is an answer per question and not a decision, so
 * it has a method and a callback of its own.
 */
export const REPLY = {
  confirm: 'confirm.reply',
  run: 'run.reply',
  output: 'output.reply',
  vouch: 'vouch.reply',
  vet: 'vet.reply',
  fetch: 'fetch.reply',
  server: 'server.reply',
  manifest: 'manifest.reply',
  exposure: 'exposure.reply',
  'mcp-server': 'mcp-server.reply',
  'mcp-tools': 'mcp-tools.reply',
  'mcp-call': 'mcp-call.reply',
  'mcp-move': 'mcp-move.reply',
  host: 'host.reply',
  path: 'path.reply',
  'plugin-hook': 'plugin-hook.reply',
} as const

/** Which kinds of question a person can answer with a yes or a no. */
export type Asked = keyof typeof REPLY

/** Every entry kind that puts something to the person. */
export type Asking = Extract<Entry, { kind: Asked | 'ask' }>

/** Whether an entry awaits a decision or an answer. */
const isAsking = (entry: Entry): entry is Asking =>
  entry.kind === 'ask' || Object.hasOwn(REPLY, entry.kind)

/**
 * Whether it is still waiting.
 *
 * Approval requests carry a decision and a user question carries answers, so "unanswered" is not
 * one field. Note the asymmetry that matters: `answers: []` is *answered* — somebody
 * declined every question — where `null` means nobody has replied at all.
 */
const unanswered = (entry: Asking): boolean =>
  !entry.interrupted && (entry.kind === 'ask' ? entry.answers === null : entry.decision === null)

/** A decision-carrying question, which is every kind but `ask`. */
type Decided = Exclude<Asking, { kind: 'ask' }>

/**
 * Record what was answered.
 *
 * Matched on kind as well as id. The agent numbers its questions in one sequence per turn,
 * so ids do not collide — but a mismatch here would draw the answer on the wrong card, and
 * a card that says a person approved something they did not is the worst kind of wrong this
 * interface can be.
 */
export function decide(
  entries: Entry[],
  kind: Decided['kind'],
  request: number,
  decision: 'approve' | 'reject',
  remember = false,
  note?: string,
): Entry[] {
  const standing = decision === 'approve' && remember
  // A note goes only with a plain yes or no (PROMPT-6, PROMPT-12), and only a write, a run and
  // a call take one, so it is kept on nothing else.
  const sent = standing ? undefined : sentNote(note)
  const noted = sent === undefined ? {} : { note: sent }
  return entries.map((entry) =>
    isAsking(entry) && unanswered(entry) && entry.kind === kind && entry.request.request === request
      ? entry.kind === 'run' || entry.kind === 'mcp-call'
        ? { ...entry, decision, remember: standing, ...noted }
        : entry.kind === 'mcp-server' || entry.kind === 'fetch'
          ? { ...entry, decision, remember: standing }
          : entry.kind === 'confirm'
            ? { ...entry, decision, ...noted }
            : { ...entry, decision }
      : entry,
  )
}

/**
 * The note to send with an answer, or `undefined` when there is none.
 *
 * A blank note is no note. The words go as typed; the bridge tidies them (PROMPT-12).
 */
export const sentNote = (note: string | undefined): string | undefined =>
  note !== undefined && note.trim() !== '' ? note : undefined

/** The params of a yes-or-no reply. `note` is in them only when there is one to send. */
export const replyParams = (
  session: string,
  request: number,
  decision: 'approve' | 'reject',
  remember: boolean,
  note?: string,
): { session: string; request: number; decision: 'approve' | 'reject'; remember: boolean; note?: string } => {
  const sent = sentNote(note)
  return { session, request, decision, remember, ...(sent === undefined ? {} : { note: sent }) }
}

/**
 * The question still waiting on somebody, if there is one.
 *
 * At most one is ever outstanding: the turn blocks on the answer, so it cannot get as far
 * as asking a second thing. Searched from the end anyway, because that is where it is.
 */
export function outstanding(entries: Entry[]): Asking | null {
  for (let index = entries.length - 1; index >= 0; index--) {
    const entry = entries[index]
    if (entry && isAsking(entry) && unanswered(entry)) return entry
  }
  return null
}

/** Record the answers somebody gave to a series of questions. */
export function answered(
  entries: Entry[],
  request: number,
  answers: AskAnswer[],
): Entry[] {
  return entries.map((entry) =>
    entry.kind === 'ask' && unanswered(entry) && entry.request.request === request ? { ...entry, answers } : entry,
  )
}

/** A diff, condensed, as lines a reader can scan. */
export function diffLines(changes: Change[]): { sign: string; text: string; kind: string }[] {
  return changes.map((change) => {
    switch (change.kind) {
      case 'added':
        return { sign: '+', text: change.text, kind: 'added' }
      case 'removed':
        return { sign: '-', text: change.text, kind: 'removed' }
      case 'kept':
        return { sign: ' ', text: change.text, kind: 'kept' }
      case 'elided':
        return {
          sign: ' ',
          text: `${change.lines} unchanged line${change.lines === 1 ? '' : 's'}`,
          kind: 'elided',
        }
    }
  })
}

/**
 * An entry as plain text, for the clipboard.
 *
 * Only the kinds that are text return any. A confirm card, a run, an output and a vouch all
 * come back `null` deliberately: what is on screen for those is a diff, an argv, some bytes
 * and a path — evidence, laid out to be read in place — and a "Copy" that flattened one of
 * them into a paragraph would produce something that reads like a record of the exchange
 * without being one. A quarantined blob does copy, because it is exactly text and copying it
 * to your own clipboard decides nothing.
 */
export function plainText(entry: Entry): string | null {
  switch (entry.kind) {
    case 'user':
    case 'assistant':
    case 'narration':
    case 'watch':
    case 'goal-turn':
    case 'goal-notice':
    case 'loop-tick':
    case 'error':
    case 'replayed-tool':
    case 'voice-line':
    case 'plan-task':
    case 'plan-reply':
    case 'open-loops':
      return entry.text
    case 'quarantined':
      // The preview, which is all the interface ever had: the kernel trimmed it before it
      // arrived and the full text was never sent here to copy.
      return entry.shown.preview.join('\n')
    default:
      return null
  }
}

/**
 * The conversation, for an export: what was asked and what came back.
 *
 * Filtered on `kind` first and only then passed through [`plainText`], which matters more
 * than it looks. `plainText` answers a question about the *clipboard* — it returns text for
 * narration, errors and replayed tool lines too — so "every entry it will speak for" is a
 * different set from "the conversation", and defining one in terms of the other would make
 * this quietly follow that function the next time it changes. Naming the two kinds here means
 * a twelfth `Entry` is left out of exports until somebody decides otherwise, which is the
 * safe direction for a file somebody keeps.
 *
 * What is left out is the same argument `plainText` makes about the five decision cards, one
 * level up: a diff, an argv, a confined blob and an approval are evidence laid out to be read
 * in place. Narration and errors go too — those are the machinery talking, not the exchange.
 *
 * `tools` adds the calls back, for somebody who asked for them in the Export menu. Only the
 * tool rows, and only the line the row already draws: a verb, a target and an outcome the app
 * wrote itself. The decision cards stay out at either setting, because widening "what was
 * done" to "what was approved" is the step that would turn a file into a claim about what
 * somebody looked at. A replayed call has no outcome to give — the record does not keep one —
 * so it crosses with a null note and the export says so rather than inventing one.
 */
export function conversation(entries: Entry[], tools = false): ExportTurn[] {
  const turns: ExportTurn[] = []
  for (const entry of entries) {
    if (entry.kind === 'user' || entry.kind === 'assistant') {
      const text = plainText(entry)?.trim()
      if (text) turns.push({ role: entry.kind, text })
      continue
    }
    if (!tools) continue
    if (entry.kind === 'tool') {
      const { verb, shownTarget, note, failed } = entry.activity
      turns.push({ role: 'tool', verb, target: shownTarget, note, failed })
    } else if (entry.kind === 'replayed-tool') {
      turns.push({ role: 'tool', verb: entry.text, target: '', note: null, failed: false })
    }
  }
  return turns
}


/** Search user-visible content, excluding protocol identifiers and internal metadata. */
export function searchableText(entry: Entry): string {
  if (entry.kind === 'session-message') return [entry.name, entry.text ?? ''].join(' ')
  if ('text' in entry) return entry.text
  switch (entry.kind) {
    case 'turn-start': return ''
    case 'attached': return entry.path
    case 'ask-settled': return entry.rows.map((row) => `${row.question} ${row.outcome}`).join(' ')
    case 'consolidation': return 'Updating persistent memory'
    case 'tool': return [entry.activity.verb, entry.activity.shownTarget, entry.activity.why, entry.activity.note, ...entry.activity.changes.map((change) => 'text' in change ? change.text : '')].join(' ')
    case 'quarantined': return [entry.shown.origin, entry.shown.label, ...entry.shown.preview].join(' ')
    case 'confirm': return [entry.request.path, entry.request.intent, ...entry.request.changes.map((change) => 'text' in change ? change.text : '')].join(' ')
    case 'run': return [entry.request.summary, entry.request.directory, entry.request.line ?? '', entry.request.unconfinedNote ?? '', ...entry.request.stages.map((stage) => stage.display)].join(' ')
    case 'output': return [entry.request.command, entry.request.summary, entry.request.output].join(' ')
    case 'vet': return [entry.request.origin, entry.request.expects, entry.request.content].join(' ')
    case 'fetch': return [entry.request.url, entry.request.host].join(' ')
    case 'server': return [entry.request.language, entry.request.program, entry.request.workspace].join(' ')
    case 'manifest': return [entry.request.task, ...entry.request.steps].join(' ')
    case 'exposure': return [entry.request.path, ...entry.request.credentials].join(' ')
    case 'mcp-server': return [entry.request.alias, ...(entry.request.command ?? []), entry.request.url ?? '', entry.request.requestedBy].join(' ')
    case 'mcp-tools': return [entry.request.alias, ...entry.request.tools.map((tool) => `${tool.name} ${tool.description ?? ''}`)].join(' ')
    case 'mcp-call': return [entry.request.name, ...entry.request.arguments.map((argument) => `${argument.name} ${argument.value}`)].join(' ')
    case 'mcp-move': return [entry.request.alias, entry.request.declared, entry.request.destination].join(' ')
    case 'host': return entry.request.hosts.join(' ')
    case 'path': return [entry.request.shownPath, entry.request.why].join(' ')
    case 'plugin-hook': return [entry.request.plugin, entry.request.moment, ...entry.request.argv].join(' ')
    case 'mcp-started': return [...entry.started.servers, ...entry.started.notes].join(' ')
    case 'plan-ended': return [entry.ended.problem ?? '', entry.ended.attempt?.plan ?? '', ...(entry.ended.attempt?.steps ?? [])].join(' ')
    case 'vouch': return [entry.request.path, entry.request.preview].join(' ')
    case 'ask': return entry.request.prompts.map((prompt) => [prompt.header, prompt.question, ...prompt.rows.map((row) => `${row.label} ${row.detail ?? ''}`)].join(' ')).join(' ')
  }
}

/** A stretch of one diff line, and whether it is part of what that line changed. */
export type DiffSpan = { text: string; changed: boolean }

const WORD = /\s+|[\p{L}\p{N}_]+|[^\s\p{L}\p{N}_]/gu
/** Past this many words a side the table costs more than the emphasis is worth. */
const MAX_WORDS = 400

/**
 * What changed inside a line that was rewritten, word by word.
 *
 * The longest common run of words is kept plain and the rest is marked on each side. Null when
 * the two have no word in common, because emphasising every word of a line says no more than
 * the line's own tint already does.
 */
export function intraline(before: string, after: string): { removed: DiffSpan[]; added: DiffSpan[] } | null {
  const a = before.match(WORD) ?? []
  const b = after.match(WORD) ?? []
  if (!a.length || !b.length || a.length > MAX_WORDS || b.length > MAX_WORDS) return null
  const common = Array.from({ length: a.length + 1 }, () => new Uint16Array(b.length + 1))
  for (let i = a.length - 1; i >= 0; i--) {
    for (let j = b.length - 1; j >= 0; j--) {
      common[i]![j] = a[i] === b[j] ? common[i + 1]![j + 1]! + 1 : Math.max(common[i + 1]![j]!, common[i]![j + 1]!)
    }
  }
  const removed: DiffSpan[] = []
  const added: DiffSpan[] = []
  const push = (side: DiffSpan[], text: string, changed: boolean): void => {
    const last = side[side.length - 1]
    if (last && last.changed === changed) last.text += text
    else side.push({ text, changed })
  }
  let i = 0, j = 0, shared = false
  while (i < a.length && j < b.length) {
    if (a[i] === b[j]) {
      if (/\S/.test(a[i]!)) shared = true
      push(removed, a[i++]!, false)
      push(added, b[j++]!, false)
    } else if (common[i + 1]![j]! >= common[i]![j + 1]!) push(removed, a[i++]!, true)
    else push(added, b[j++]!, true)
  }
  while (i < a.length) push(removed, a[i++]!, true)
  while (j < b.length) push(added, b[j++]!, true)
  return shared ? { removed, added } : null
}

/** Lines added and removed, for a card's header; the elided context counts as neither. */
export function diffStats(changes: Change[]): { added: number; removed: number } {
  let added = 0, removed = 0
  for (const change of changes) {
    if (change.kind === 'added') added++
    else if (change.kind === 'removed') removed++
  }
  return { added, removed }
}

/**
 * Elided spans retain their lengths, so both source and proposed line numbers remain exact.
 *
 * A run of removed lines followed at once by a run of added ones is read as a rewrite, and the
 * lines are paired in order and given `spans` marking the words that changed. Lines left over on
 * either side are plain removals or additions and carry none.
 */
export function numberedDiffLines(changes: Change[]): (ReturnType<typeof diffLines>[number] & { before: number | null; after: number | null; spans?: DiffSpan[] })[] {
  let before = 1, after = 1
  const lines: (ReturnType<typeof diffLines>[number] & { before: number | null; after: number | null; spans?: DiffSpan[] })[] = diffLines(changes).map((line, index) => {
    const change = changes[index]!
    if (change.kind === 'elided') {
      before += change.lines; after += change.lines
      return { ...line, before: null, after: null }
    }
    return { ...line, before: change.kind === 'added' ? null : before++, after: change.kind === 'removed' ? null : after++ }
  })
  for (let start = 0; start < lines.length;) {
    let middle = start
    while (lines[middle]?.kind === 'removed') middle++
    let end = middle
    while (lines[end]?.kind === 'added') end++
    for (let pair = 0; pair < Math.min(middle - start, end - middle); pair++) {
      const old = lines[start + pair]!
      const next = lines[middle + pair]!
      const words = intraline(old.text, next.text)
      if (words) { old.spans = words.removed; next.spans = words.added }
    }
    start = Math.max(end, start + 1)
  }
  return lines
}


/** Ending a turn invalidates its pending approval channels; keep evidence without live controls. */
export function interruptPending(entries: Entry[]): Entry[] {
  return entries.map((entry) => isAsking(entry) && unanswered(entry) ? { ...entry, interrupted: true } : entry)
}

/**
 * What one ambient authority a command reaches costs, in the words a person reads.
 *
 * A sentence per kind rather than one with the name substituted into it, because what each of
 * them hands over is different: a container daemon is root on this machine, a logged-in tool is
 * an account somewhere else, the agent is a signature, a metadata service is the role this
 * machine runs as. The agent sends the kind and the word that named it and no sentence at all,
 * so this is where the desktop window says what it means.
 *
 * A kind this build does not know still says something. The list is the agent's and this window
 * may be older than it, and a row drawn with no sentence would be a grant with nothing said
 * about it, which is the one outcome the question exists to avoid.
 */
export function ambientSentence(authority: string): string {
  switch (authority) {
    case 'container-daemon':
      return 'the container daemon, which runs anything as root on this machine'
    case 'logged-in-tool':
      return 'already logged in, so it acts as you without asking you'
    case 'agent-socket':
      return 'your ssh agent, which signs with keys it never hands over'
    case 'metadata-service':
      return "this machine's metadata service, which hands out the credentials of the role it runs as"
    default:
      return 'access this window has no account of, which nobody is asked for and nothing here takes back'
  }
}
