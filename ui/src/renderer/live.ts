import type { Enhancement } from './enhancing'
import type { Handoff } from './handoff'
import type { RetryDue } from './retry'
import type { FileAttachment } from '../shared/files'
import type { AsideRow } from '../shared/aside'
import type { GoalSnapshot } from '../shared/goal'
import type { LoopKind } from '../shared/loop'
import type { Staged, Staging } from './staging'
import type {
  BoardSnapshot,
  Checking,
  Hook,
  KeptTrust,
  PermissionMode,
  RewindPoint,
  SandboxMode,
  SessionSummary,
  SettingsRules,
  Shown,
  SessionNote,
  TodoRow,
  Waiting,
} from '../shared/protocol'
import { conversationKey } from '../shared/experience'
import { type Fork, forkOf } from '../shared/forks'
import type { DroppedOnTask, Entry } from './transcript'
import type { Turns } from './turn-details'
import type { AgentEntry, FolderQuestion, RefusedFolder, RulesQuestion, SessionSettled } from '../shared/protocol'
import { conversationPreferences, setConversation } from './experience'
import { reported } from './project-questions'

/** A message waiting for the turn to end, and the grants it was written with. */
export interface Queued {
  prompt: string
  attachments: FileAttachment[]
  staged: Staged[]
  /**
   * Put here because the running turn did not read it, which is not the person's choice to wait.
   * It goes as a turn of its own whether or not the queue is paused.
   */
  fromInterjection?: boolean
  /**
   * Set for a typed `/schedule` line that waits for the turn: its argument. It is asked of the
   * bridge when the turn ends and is never sent as a prompt (CMD-8).
   */
  schedule?: string
  /**
   * Set for a typed `/loop` line that waits for the turn: its argument. It is asked of the bridge
   * when the turn ends and is never sent as a prompt (LOOP-6, CMD-8).
   */
  loop?: string
  /** Which command the waiting `loop` line is: `/loop`, or `/after` (LOOP-18). */
  loopKind?: LoopKind
  /**
   * Set for a typed `/recap` line that waits for the turn, which the bridge refused while it ran
   * (CMD-16). It is asked of the bridge when the turn ends and is never sent as a prompt.
   */
  aside?: 'recap'
  /**
   * Set for a typed `/manifest` line that waits for the turn, which the bridge refused while it ran:
   * its task. It starts a plan run when the turn ends, with the pictures and PDFs `staged` holds
   * (DROP-4), and is never sent as a prompt (MANIFEST-9).
   */
  manifest?: string
  /**
   * Set for a typed `/plan` line that waits for the turn: its task, `''` for `/plan` alone. When the
   * turn ends it sets plan mode and then sends the task alone, never the typed line (MODE-12).
   */
  plan?: string
}

/** A line sent into the running turn, kept as written until the turn says it has read it. */
export interface Interjection {
  id: string
  prompt: string
  attachments: FileAttachment[]
  staged: Staged[]
}

/** What the app is doing, which decides most of what the interface offers. */
export interface Live {
  model: string | null
  /**
   * Whether `model` is one the person picked, which is the only kind kept for a reopened
   * conversation. A default the backend reported is not (BACKEND-33).
   */
  modelPicked?: boolean
  handle: string
  /**
   * The record's own id, or `null` for a session made in this window and not yet listed.
   *
   * Kept rather than looked up by title: two sessions can share a title, and a context menu
   * that closed whichever one matched first would close the wrong one.
   */
  summary: {
    id: string | null
    title: string
    project: string
    branch: string | null
    directory: string
  }
  entries: Entry[]
  /**
   * The pictures and PDFs dropped onto the `/manifest` task this session last started, for its plan
   * card to show beside the task. Window state only: the bridge is sent the grants, not these.
   */
  planDropped?: DroppedOnTask[]
  turns: Turns
  todos: TodoRow[]
  /** The notes kept on this session's record, oldest first. Shown beside it, never sent. */
  notes?: SessionNote[]
  /** The `/btw` and `/recap` answers of this session, oldest first. Shown beside it, never sent. */
  asides?: AsideRow[]
  /** The goal the chat works towards, as the bridge last sent it, or null where none is set (GOAL-1). */
  goal?: GoalSnapshot | null
  /**
   * The goal has a step to ask for: a turn ended under it, or a check sent the work back. Asked
   * with `session.goal.continue` once the chat is idle and its queue is empty, so a goal never
   * goes before a prompt the person queued.
   */
  goalNext?: boolean
  /** The goal is out to the judge. Drawn as a turn, so Stop and Escape stop the check (GOAL-10). */
  goalChecking?: boolean
  quarantine: Shown[]
  phase: Waiting | null
  /**
   * When a failed request waiting to be sent again will be, while the phase is `reconnecting`
   * (VIEW-43). Set by the `phase` event that announces the wait and by every later one, so it never
   * outlives the wait it names.
   */
  retry?: RetryDue | null
  /** What a running confined check was given. Beside the phase, which a check does not change. */
  checking: Checking | null
  hook: Hook | null
  /**
   * Every agent this conversation has started, oldest first, with where each stands (VIEW-36),
   * as the last `agents` event listed them. Never a line a delegate printed.
   */
  agents: AgentEntry[]
  /** Last complete task board for this conversation, independent of the turn's agent list. */
  board?: BoardSnapshot
  /** First planner use in this turn can reveal the inspector, even before the first snapshot. */
  boardUsed?: boolean
  boardSupported?: boolean
  /** Block a competing Send while a release or retry is waiting for the bridge. */
  boardStarting?: boolean
  boardSequence?: number
  boardPositiveTarget?: number
  boardReceivedAt?: number
  boardStale?: boolean
  /** How many of those the bridge counted as started and as working, as that event sent them. */
  agentCounts: { started: number; working: number }
  /** The word of the tool call the model is writing, while it is; the call itself is not yet drawn. */
  composing: string | null
  /**
   * The end of what the model has thought in the round now being written (VIEW-34), held whether
   * or not it is shown so that turning it on mid-round shows what has come so far. Never part of
   * `entries`: it is no part of the conversation and goes when the round does.
   */
  thinking: string
  /** Whether that is drawn. Off when a session opens, and this session's alone. */
  showThinking?: boolean
  /**
   * Whether this session has been sent any thinking, which is what offers the button that shows it.
   * Kept past the round, since the button would otherwise be gone before it could be pressed.
   */
  thinkingSeen?: boolean
  tokens: number
  contextTokens?: number
  running: boolean
  /** Set when a fresh session needs the trust question answered before it can run: the directory it asks about, spelled for a person (PROMPT-1). */
  askingTrust: string | null
  /** Where a yes would be kept, while the question is asked and the answer may be kept (TRUST-23). */
  keepingTrust: string | null
  /** `keepingTrust` spelled for a person: what the question draws. Null exactly when `keepingTrust` is. */
  shownKeepingTrust: string | null
  /** What a yes also grants, said on the question and answered with `confinedLines` (RUN-5). */
  confinedLinesNotice: string | null
  /** The yes kept about this directory, as last heard: said above the transcript while it lasts. */
  trustRemembered: KeptTrust | null
  /**
   * Where this session was cut from, for a session that was forked out of another.
   *
   * The title is carried because it is what the banner says, and the window may not have the
   * parent in its list — a session with no record yet is in no list at all.
   */
  forkedFrom: { directory: string; id: string; title: string; prompt: number } | null
  /**
   * What a resumed session left open, as the bridge's `openLoops` line says it (OPEN-6). Null for a
   * fresh chat and for a resume with nothing open.
   */
  openLoops: string | null
  /**
   * A prompt to scroll to and mark, counted over the prompts the transcript drew.
   *
   * An ordinal rather than an entry id, because ids are minted fresh every time a session is
   * opened and this arrives from a session that was open a moment ago. The ordinal is the same
   * coordinate the fork itself was cut on, so it is the one thing about a place in a transcript
   * that two sessions can both mean.
   */
  focus: number | null
  /**
   * The bot whose session this is, and whether it still knows it is one.
   *
   * `null` for an ordinary session. For a bot's, `grounded` says whether the conversation
   * currently carries its briefing: false when the session has just been opened, and false again
   * once compaction has taken the briefing out of it. The next prompt sent while it is false
   * carries the briefing with it, which is the whole of what makes a bot persist.
   */
  bot: { slug: string; grounded: boolean } | null
  /**
   * How many messages compaction has taken out of this conversation, as of the last thing heard
   * about it.
   *
   * Watched rather than the `compacting` phase, which is emitted before compaction is attempted
   * and so also fires when there was nothing worth compacting — and then on every round of a
   * conversation that is over budget and cannot get under it. This only rises, and it rises
   * exactly once per compaction that actually happened.
   */
  archived: number
  /**
   * The conversation's integrity word from `session.open` or `session.rewind`. Cleared when a
   * turn starts, since no event reports it again until one of those does.
   */
  context?: string | null
  /** Whether the session opened with auto-vetting on, as the agent settled it then. */
  autoVetting: boolean
  /** What the session's next turn asks before it acts, as the bridge last reported it. */
  permissionMode: PermissionMode
  /** Whether the session can reach bypass, as the bridge last reported it (MODE-11). */
  bypassReachable: boolean
  /**
   * The notice of the step into bypass that holds now, or null where none does or that step said
   * nothing. Kept apart from the entries, so a rewind that redraws them from what was said can put
   * it back over the composer however many turns came off before (MODE-5).
   */
  bypassNotice?: Entry | null
  /** What the session's next turn holds a program to, as the bridge last reported it. */
  sandboxMode: SandboxMode
  /** The permission rules this session opened under. Null where the bridge reported none. */
  rules?: SettingsRules | null
  /**
   * The question about the `allow` rules this checkout's settings propose, while it is out
   * (PERM-15). Asked once trust is answered; stops the composer until it is answered.
   */
  rulesQuestion?: RulesQuestion | null
  /** The question about one directory those settings name, while it is out (TRUST-9). Asked after the rules question. */
  folderQuestion?: FolderQuestion | null
  /** The directories a yes or the bypass mode could not open, each with the agent's sentence why. */
  foldersRefused?: RefusedFolder[]
  /**
   * The entry id of a prompt this window has sent and not yet been told the ordinal of.
   *
   * A prompt is drawn the moment it is sent, and where it landed among the things the user said
   * is not knowable here: the turn adds a user message for every file named in the prompt, and
   * another if it spends its tool budget. So the agent reports it when the turn ends, and this
   * says which row to put it on. `null` for a turn nobody in this window asked for, a watch
   * firing or a bot bringing its memory up to date, which draw no prompt and must not take the
   * ordinal of the one above them.
   */
  awaitingOrdinal?: string | null
  /** The points the session can be put back to, newest first, as the agent last listed them. */
  rewind?: RewindPoint[]
  /**
   * The person gave the chat its name, so the first prompt does not name it, whatever the name
   * says ("New Chat" included).
   */
  named?: boolean
  /**
   * A rename was answered while the chat was drawn as running. The bridge gives up every rewind
   * point when it writes the name (SESSION-19), which can be after a turn listed its points, so
   * that turn's end offers none. Cleared by whatever ends or begins next, so a plan run or a
   * compaction leaves nothing for a later turn.
   */
  renamedInTurn?: boolean
  /**
   * The folders open beside the project, as the agent's last `session.folders.list`, `.add` or
   * `.close` answer listed them (TRUST-9). Absent until the first answer.
   */
  folders?: string[]
  /** What the agent said when it last refused to add or close a folder from the Folders section. */
  folderProblem?: string | null
  outcome?: 'complete' | 'failed'
  draftId?: string
  queuePaused?: boolean
  queued?: Queued[]
  /**
   * Lines sent into the turn that is running and not yet read by it, oldest first (INPUT-10).
   *
   * Drawn as sent the moment the person presses Enter, and moved into the transcript when the
   * agent says the planner has them. One still here when the turn ends was not read, and goes on
   * as a turn of its own.
   */
  interjected?: Interjection[]
  /** The turn that is running is the bot's memory update, which takes no line from the person. */
  consolidating?: boolean
  /**
   * What is running is a Compact Conversation… request and not a turn (CMD-34). It is drawn as a
   * turn, and a message typed meanwhile waits for it rather than going into it.
   */
  compacting?: boolean
  /** A Hand Off to New Chat… request that is out, or a brief in the box that Send starts a new chat from (SESSION-34). */
  handoff?: Handoff | null
  /**
   * The chat this one was handed off from (SESSION-34). The title is carried for the reason
   * `forkedFrom`'s is, and falls back to the id.
   */
  handedOffFrom?: { id: string; title: string } | null
  attachments?: FileAttachment[]
  /** Why the last message did not go: a name written with `@` that is not a text file in the project. */
  sendRefused?: string | null
  /** What drops and pastes staged in this session's composer, and the counter its markers are numbered by. */
  staging?: Staging
  /** The rewrite of the box that is out, the one standing in it, and what the person was last told of it (INPUT-50). */
  enhancement?: Enhancement
}

/**
 * Where a session was cut from, ready for a banner, or `null` for one that was not.
 *
 * The title comes from the session list, which is the fresher of the two places it could come
 * from — a fork's record on disk says only what the parent was called; the list says what it is
 * called. A parent the list does not hold (one whose record has not been written yet, or one in
 * a project since deleted) falls back to its id, which is at least a true name.
 */
export function cameFrom(
  forks: Fork[],
  directory: string,
  id: string,
  sessions: SessionSummary[],
): Live['forkedFrom'] {
  const fork = forkOf(forks, directory, id)
  if (!fork) return null
  const parent = sessions.find(
    (session) => session.id === fork.parent.id && session.directory === fork.parent.directory,
  )
  return {
    directory: fork.parent.directory,
    id: fork.parent.id,
    title: parent?.title ?? fork.parent.id,
    prompt: fork.prompt,
  }
}

/** What a chat is called until its first prompt names it. */
/**
 * Whether a running turn is the model writing rather than a tool at work: a thinking or planning
 * round with no tool call being written, no tool running and no check or hook under way. A tool
 * runs from its entry until its landing arrives. For a bot's face (`Doing` in `avatar/clock.ts`).
 */
export function thinking(live: Live): boolean {
  if (live.phase !== 'thinking' && live.phase !== 'planning') return false
  if (live.composing !== null || live.checking !== null || live.hook !== null) return false
  // An approved run keeps its decision card after the tool entry, so the last entry is not enough:
  // look through this turn, and no further, for a tool still running.
  for (let i = live.entries.length - 1; i >= 0; i--) {
    const entry = live.entries[i]!
    if (entry.kind === 'turn-start') break
    if (entry.kind === 'tool' && entry.landing === null) return false
  }
  return true
}

export const NEW_CHAT = 'New Chat'

/**
 * The summary once `task` is sent: a chat with no record that nobody has named yet is called by
 * its first prompt. One the person named keeps the name, "New Chat" included, and so does one with
 * a record, whose title is the record's.
 */
export function titledBy(live: Live, task: string): Live['summary'] {
  return live.summary.title === NEW_CHAT && live.summary.id === null && !live.named ? { ...live.summary, title: task.slice(0, 70) } : live.summary
}

/** The fields every new `Live` starts with, whichever answer it is built from. */
type Starting = 'turns' | 'quarantine' | 'phase' | 'checking' | 'hook' | 'agents' | 'agentCounts' | 'composing' | 'thinking' | 'tokens' | 'running'

/**
 * A session as the window first holds it: what the bridge's answer says, and nothing yet said,
 * heard, checked or running.
 */
export function newLive(fields: Omit<Live, Starting | 'openLoops'> & { openLoops?: string | null }): Live {
  return {
    openLoops: null,
    ...fields,
    turns: {},
    quarantine: [],
    phase: null,
    checking: null,
    hook: null,
    agents: [],
    agentCounts: { started: 0, working: 0 },
    composing: null,
    thinking: '',
    tokens: 0,
    running: false,
  }
}

/** What a bridge's answer settles about a session, in the names `Live` holds it under. */
export function settledBy(answer: SessionSettled) {
  const asked = reported(answer)
  return {
    rulesQuestion: asked.rulesQuestion,
    folderQuestion: asked.folderQuestion,
    foldersRefused: asked.foldersRefused,
    ...(asked.folders ? { folders: asked.folders } : {}),
    keepingTrust: answer.keeping ?? null,
    shownKeepingTrust: answer.shownKeeping ?? null,
    confinedLinesNotice: answer.confinedLines ?? null,
    trustRemembered: answer.remembered ?? null,
    autoVetting: answer.autoVetting,
    permissionMode: answer.permissionMode,
    bypassReachable: answer.bypassReachable ?? false,
    sandboxMode: answer.sandboxMode,
    rules: answer.settingsRules ?? null,
  }
}

/** The key a session's preferences are stored under once it has a record id. */
export function liveKey(live: Live): string {
  return conversationKey(live.summary.directory, live.summary.id ?? live.draftId ?? live.handle)
}

/** The key they were stored under before it had one, which is where an unsent draft still is. */
export function preIdKey(live: Live): string {
  return conversationKey(live.summary.directory, live.draftId ?? live.handle)
}

/**
 * Carries a session's preferences and draft over to its record id, once it has one.
 *
 * A session made in this window is keyed by its draft until the agent writes its record; the
 * draft is cleared under the old key so a later session under that id does not inherit it.
 */
export function promoteDraft(old: Live, next: Live): void {
  if (!old.summary.id && next.summary.id) {
    setConversation(liveKey(next), conversationPreferences(preIdKey(old)))
    setConversation(preIdKey(old), { draft: '' })
  }
}
