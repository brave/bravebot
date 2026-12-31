/**
 * The wire format, as TypeScript.
 *
 * Mirrors `docs/phase-0-rpc-protocol.md` §6 and the Rust in `crates/ui-bridge/src/wire.rs`.
 * Nothing here is generated, so the two can drift; the tags are the contract and they are
 * pinned by tests on the Rust side.
 *
 * Two rules carried over from the spec, because they matter as much here as there:
 *
 * 1. Match on the tag, never on prose. `Landing` and `Reach` have `describe()` methods
 *    upstream that return sentences meant for a screen. Those sentences are not sent, and
 *    a UI that matched on one would be matching on wording that will change.
 * 2. An unrecognised tag degrades toward *less* trust. Every helper below that maps a tag
 *    to a rendering decision defaults to the quarantined/untrusted reading.
 */

export type Intent = 'create' | 'overwrite' | 'edit' | 'remove'
export type Phase = 'planning' | 'thinking' | 'compacting' | 'reconnecting'
/**
 * A failed request waiting to be sent again, in the `phase` event: which attempt follows, and how
 * long from the event until it goes and until the request is given up on (VIEW-43). The two ends
 * share no clock, so these are spans and not times. `gives_up_in_ms` is `null` where a count and not
 * a window decides how long the request goes on.
 */
export type RetryEvent = { attempt: number; in_ms: number; gives_up_in_ms: number | null }
/** A wait the window shows: the agent's phase, or a first turn starting the session's MCP servers. */
export type Waiting = Phase | 'starting-servers'

/** What a running confined check was given: lines of text, or one picture or PDF, which has none. */
/** A hook holding the turn open: the moment's word and the program as the person's file spells it. */
export type Hook = { moment: string; program: string }
export type Checking = { lines: number } | { file: 'picture' | 'pdf' }
/**
 * One agent in the `agents` event. `id` is the driver's spelling of the delegate's number. `note` is
 * the driver's note on an agent that finished, with its command and write counts, drawn as given,
 * or null (VIEW-35, GROUND-3).
 */
export type AgentEntry = {
  id: string
  kind: string
  task: string
  state: 'working' | 'finished' | 'failed'
  note: string | null
}
export type Reach = 'not_the_planner' | 'no_model'
export type Landing = 'context' | 'quarantined' | 'reserved'
export type TodoStatus = 'pending' | 'active' | 'waiting' | 'done' | 'cancelled'

export type Change =
  | { kind: 'kept'; text: string }
  | { kind: 'added'; text: string }
  | { kind: 'removed'; text: string }
  | { kind: 'elided'; lines: number }

export interface Activity {
  /** The id dispatch gave the call, the same on its start and its finish. `null` for a line no dispatch made. */
  call: number | null
  verb: string
  target: string
  /** `target` spelled so a file's name that is blank or ends in whitespace is visible (PROMPT-1). Draw this and not `target`; match a call to its confirmation on `target`. */
  shownTarget: string
  /** `shownTarget` of the file a call names without the slot a reference was drawn under or a leading `./`, which is what the lists of files draw. */
  shownFile: string
  /** Why the planner made the call, in its own words. Empty where it gave no reason. */
  why: string
  /** `null` while the call is still running. Absent-vs-null matters: see the Rust doc. */
  note: string | null
  failed: boolean
  untrusted: boolean
  changes: Change[]
  /**
   * Whole seconds this call spent at a model of its own, `null` where it asked none. The window
   * cannot time this itself, so without it a slow model and a slow program look the same.
   */
  waitedSeconds: number | null
}

export interface Shown {
  origin: string
  reach: Reach
  /** As the trail writes it. Draw `labelAxes`, never this. */
  label: string
  labelAxes: LabelAxes
  /** Already trimmed by the kernel to 12 lines of at most 160 characters. */
  preview: string[]
  /** The true total, so a preview can say what it left out. */
  lines: number
}

/**
 * One thing said, from a conversation nobody watched happen.
 *
 * The last three were composed rather than typed, two by the agent and one by this app, and they
 * carry no text on purpose. A window writes its own sentence from the fields, because the text of
 * one of them is a file's own bytes and drawing that as anything but a plain message would let
 * whoever wrote the file pick which row it appears as. Rule 1 above, applied to the messages whose
 * prose is nobody's to read back. A `user` is therefore what somebody typed, whatever it says.
 */
export type Said =
  | {
      kind: 'user'
      text: string
      /**
       * Which of the user's messages this is, counted by the agent.
       *
       * The coordinate `session.fork` cuts on. It is here rather than counted in the window
       * because it is the agent's own numbering, and a window holding a second copy of the rule
       * agrees with it only for as long as nobody adds a kind of user message: a turn nudged for
       * spending its tool budget adds one, no event tells a window about it, and a fork of
       * anything after it is refused.
       */
      prompt?: number
      /**
       * The definition the driver recorded this prompt's turn as addressed to, where it was
       * addressed (`wire::addressed_to`). `standing` is true for a definition the conversation
       * keeps, such as a bot's own, and false for one that answered this turn alone.
       */
      address?: TurnAddress | null
    }
  | { kind: 'assistant'; text: string }
  | { kind: 'tool'; text: string; why: string }
  | { kind: 'attached'; path: string }
  | { kind: 'watch'; number: number; path: string }
  /**
   * A turn this app sent to bring a bot's memory up to date, rather than a person typing it.
   *
   * No text and no ordinal, for the same reason the two above carry neither: what a transcript
   * draws for this is a row about the turn, and the words are a prompt the main process composed.
   * The tag is written by the `composed` field of the `turn.send` that sent it, which is the only
   * tag a request may claim.
   */
  | { kind: 'consolidation' }
  /**
   * A picture or a PDF `vet_content` let through and attached for the model. Both fields are the
   * agent's own: a reference name and a media type from its table of extensions.
   */
  | { kind: 'vetted'; reference: string; media: string }
  /**
   * A message between two background sessions, from this one's record (MSG-11). `direction` is
   * `from` for one that reached this session's planner and `to` for one its planner sent. `text` is
   * null where the planner was given a reference and not the words. `heading` and `kept` are the
   * sentences the terminal draws for the same record, worded once in Rust; `kept` is null where
   * `text` is not.
   */
  | { kind: 'session_message'; direction: 'from' | 'to'; heading: string; kept: string | null; session: string; name: string; label: string; text: string | null }

export interface TodoRow {
  content: string
  status: TodoStatus
}

/** A note the person kept on a session, on the turn it was added after (SESSION-36). Never sent to the model. */
export interface SessionNote {
  turn: number
  text: string
}

/**
 * A line of a voice call kept on a session's record (SESSION-44), as the bridge words it: a start or
 * a stop is already a sentence, and a spoken line is the provider's words. Never sent to the model.
 */
export interface VoiceLine {
  kind: 'start' | 'stop' | 'user' | 'assistant'
  text: string
}

/**
 * `session.background`'s answer (BG-2, CMD-34): the id of the record a background session now
 * runs, and the word for the permission mode it runs in. The bridge has closed the chat by then.
 */
export interface BackgroundedSession {
  handedOver: string
  mode: string
}

/**
 * `session.background.stop`'s answer (BG-11): `stopped` when the process was ended, `not-running`
 * when it had already ended. The session record is kept either way.
 */
export interface StoppedBackground {
  stopped: 'stopped' | 'not-running'
}

/** `session.note`'s answer: what became of the text, and the session's notes as they now stand. */
export interface NotedSession {
  noted: 'kept' | 'unwritable' | 'empty'
  notes: SessionNote[]
}

/**
 * `session.rename`'s answer: `now` when the record has the new name, `afterTurn` when a turn is
 * running and the name is written when that turn saves. `title` is the name as the record keeps it,
 * trimmed and cut to a title's length.
 */
export interface RenamedSession {
  renamed: 'now' | 'afterTurn'
  title: string
}

/** An `allow` rule a project's settings file wrote, which answers no question here. */
export interface ProposedRule {
  rule: string
  /** `rule` spelled as text, so a character that draws as nothing is visible (PROMPT-1). Draw this and not `rule`. */
  shownRule: string
  file: string
  /** `file` spelled as `ConfirmRequest.shownPath` is (PROMPT-1). Draw this and not `file`. */
  shownFile: string
}

/**
 * The permission rules a session opened under, read from the settings files when it opened.
 *
 * `deny`, `ask` and `allow` are the rules in force, as the files spelled them. The rest is what
 * a file wrote that is not in force: an entry that is not a rule, an `allow` rule a project's
 * file wrote, and a directory a file asked to have opened. Rule text is what a person wrote in a
 * settings file.
 */
export interface SettingsRules {
  deny: string[]
  /** `deny` spelled as text, so a character that draws as nothing is visible (PROMPT-1). Draw this and not `deny`. */
  shownDeny?: string[]
  ask: string[]
  /** `ask` spelled as `shownDeny` is. */
  shownAsk?: string[]
  allow: string[]
  /** `allow` spelled as `shownDeny` is. */
  shownAllow?: string[]
  /** An entry nothing could read as a rule, and the agent's sentence about why. `shownRule` is `rule` spelled as text. */
  unreadable: { rule: string; shownRule?: string; said: string }[]
  /** The `allow` rules a project's settings file wrote and nobody granted. They answer no question here. */
  proposed: ProposedRule[]
  /** A directory a settings file named that is not open: not answered yet, said no to, or refused (§9.1). */
  directories: string[]
  /** `directories` spelled as a name is (PROMPT-1). Draw this and not `directories`. */
  shownDirectories?: string[]
  /**
   * Every entry of the four `sandbox.filesystem` lists a confined program is held to, with the
   * file that wrote it (null for the command line) and, where it is not in force, the agent's
   * sentence about why. Absent from an older bridge. `shownPath` is `path` spelled as a name is and
   * `shownFile` is `file` spelled as `ConfirmRequest.shownPath` is (PROMPT-1); draw those.
   */
  filesystem?: { key: FilesystemKey; path: string; shownPath?: string; file: string | null; shownFile?: string | null; pinned: boolean; refused: string | null }[]
  /** `allowRead` and `allowWrite` a project's file wrote, which are not in force. Absent from an older bridge. `shownFile` is `file` spelled. */
  filesystemIgnored?: { key: FilesystemKey; file: string; shownFile?: string }[]
  /** The checkout rules granted (§9.1), which are in force and also in `allow`. Absent from an older bridge. */
  granted?: GrantedRule[]
  /** The checkout's grant record, where it proposed rules and one is kept. Draw `shownGrantedRecord`. */
  grantedRecord?: string | null
  shownGrantedRecord?: string | null
  /** The agent's sentence for the file `--settings` named where it is read as a checkout's file, or null. Absent from an older bridge. */
  namedWithheld?: string | null
  /**
   * Keys of the settings and managed values that were not read as written (an unread key, a key a file
   * wrote twice, a managed `retrieval` value that pins nothing), each as the agent's sentence with
   * the key and file spelled as a name is (PROMPT-1). Absent from an older bridge.
   */
  droppedKeys?: string[]
}

export type FilesystemKey = 'allowRead' | 'denyRead' | 'allowWrite' | 'denyWrite'

/** A family `permissions.check` reads a call in, with the words the call takes. */
export type RuleCheckFamily = 'Read' | 'Edit' | 'Bash' | 'WebFetch' | 'WebSearch' | 'Mcp'

/**
 * The answer to `permissions.check`: which rule the session's held rules decide a call by (CLI-30).
 *
 * `decision` is the first rule that matches in deny, ask, allow order, `none` where no rule
 * matches, or `shortName` where the call reads an 8.3 short name and is refused (PERM-5). `rule`,
 * `file`, `reason` and the `granted` flag are null or false unless a rule decides. `file` is null
 * where no file is known for the rule. `granted` is true for a checkout rule a person granted, whose
 * `file` is the checkout's settings file. `notInForce` is a checkout `allow` rule that would have
 * allowed the call and is not granted; it is null where the call is denied or asked about. Draw
 * the `shown` fields, which spell the text so a character that draws as nothing is visible (PROMPT-1).
 */
export interface RuleCheck {
  decision: 'deny' | 'ask' | 'allow' | 'none' | 'shortName'
  rule: string | null
  shownRule: string | null
  file: string | null
  shownFile: string | null
  granted: boolean
  /** The person's own reason for the rule, already spelled as text. */
  reason: string | null
  notInForce: { rule: string; shownRule: string; file: string; shownFile: string } | null
}

/** A checkout rule a yes to the rules question granted (PERM-15). */
export interface GrantedRule extends ProposedRule {
  /** Granted in an earlier session, from the grant record, rather than in this one. */
  before: boolean
}

/**
 * The question about the `allow` rules a checkout's settings propose, put once the trust question
 * is answered (PERM-15, §9.1). A yes grants every rule in `rules`, and is answered with the
 * request id alone: the window never names a rule back.
 */
export interface RulesQuestion {
  request: number
  rules: ProposedRule[]
  /** The rules from the same files the grant record already holds, which stay granted. */
  grantedBefore: ProposedRule[]
  /** The grant record a yes is written to, or null where a yes lasts for this chat only (incognito). */
  keeping: string | null
  /** `keeping` spelled as a path is (PROMPT-1). Draw this. */
  shownKeeping: string | null
}

/** The question about one directory a checkout's settings name in `additionalDirectories` (TRUST-9, §9.1). */
export interface FolderQuestion {
  request: number
  /** Where the names resolve to, canonical: what a yes opens. */
  directory: string
  shownDirectory: string
  /** Each name in the files that resolves there, as written. */
  named: string[]
  shownNamed: string[]
  /** How many folder questions come after this one. */
  remaining: number
}

/** The question about reading one of another agent's skill directories in the person's home (INSTR-18, §9.1). */
export interface SharedSkillsQuestion {
  request: number
  /** One of two fixed names, `~/.agents/skills` or `~/.claude/skills`, so it is drawn as it is. */
  directory: string
  /** The record either answer is written to, or null where it holds for this chat only. */
  keeping: string | null
  /** `keeping` spelled as a path is (PROMPT-1). Draw this. */
  shownKeeping: string | null
  /** How many of these questions come after this one. */
  remaining: number
}

/** A name in `additionalDirectories` that cannot be opened at all, with the agent's sentence about why. */
export interface RefusedFolder {
  directory: string
  shownDirectory: string
  problem: string
  shownProblem: string
}

/** What a response that may make a question after trust due carries about it (§9.1). Absent from an older bridge. */
export interface ProjectQuestionsReport {
  rulesQuestion?: RulesQuestion | null
  folderQuestion?: FolderQuestion | null
  sharedSkillsQuestion?: SharedSkillsQuestion | null
  foldersRefused?: RefusedFolder[]
  /** The folders open beside the project now, as `session.folders.list` lists them. */
  folders?: string[]
  settingsRules?: SettingsRules | null
}

/** `rules.reply`'s answer. `kept` is null where nothing was to be kept, and false where writing a yes failed. */
export interface RulesReplied {
  granted: boolean
  kept: boolean | null
  settingsRules: SettingsRules
  folderQuestion: FolderQuestion | null
  sharedSkillsQuestion: SharedSkillsQuestion | null
}

/** `folder.reply`'s answer. `problem` is the agent's sentence where a yes could not open the directory. */
export interface FolderReplied {
  opened: boolean
  folder: string
  shownFolder: string
  problem: string | null
  folders: string[]
  folderQuestion: FolderQuestion | null
  sharedSkillsQuestion: SharedSkillsQuestion | null
}

/** `shared-skills.reply`'s answer. `kept` is null where nothing was to be written, and false where writing failed. */
export interface SharedSkillsReplied {
  read: boolean
  kept: boolean | null
  sharedSkillsQuestion: SharedSkillsQuestion | null
}

export interface SessionSummary {
  id: string
  directory: string
  project: string
  branch: string | null
  /**
   * The pull request URL the record holds for the chat, as written. The row reads the number out
   * of it and draws `PR #<number>` as a link; absent from an older bridge, null for a chat with none.
   */
  pullRequest?: string | null
  title: string
  updated: number
  bytes: number
  /**
   * Whether the record is a manifest run. A run has no conversation, so it is read with
   * `manifest.read` and cannot be opened or continued. Absent from an older bridge.
   */
  manifest?: boolean
  /**
   * The id of the record this chat was handed off from (SESSION-34), or null for one that was not.
   * Absent from an older bridge.
   */
  handedOffFrom?: string | null
  /**
   * The state of the background process that holds this chat (BG-6), in the roster's words, or
   * null for a chat no background process has held. Absent from an older bridge.
   */
  background?: BackgroundState | null
}

/** A background session's state, spelled as `State::word()` in `crates/session/src/jobs.rs` (BG-6). */
export type BackgroundState = 'working' | 'needs-input' | 'idle' | 'stopped' | 'interrupted'

export interface SessionRecord {
  id: string
  directory: string
  branch: string | null
  title: string
  started: number
  updated: number
  turns: number
  tokens: number
  build: string | null
  /** Which front end wrote the record: `terminal`, `desktop`, or null for one written before this was kept. */
  front: string | null
}

/**
 * A yes kept about a directory: when it was given, in seconds since the epoch, the file it is kept
 * in, and the directory it is about, which is the session's own or the root of the git worktree around it.
 */
export interface KeptTrust {
  at: number
  path: string
  /** `path` spelled as `ConfirmRequest.shownPath` is (PROMPT-1). Draw this and not `path`. */
  shownPath: string
  root?: string
  /** `root` spelled the same way, present exactly when `root` is. Draw this and not `root`. */
  shownRoot?: string
}

/** Why file backups may not account for everything a turn did (§7.1 `session.rewind`). */
export type RewindGap = 'command' | 'hook' | 'scratch' | 'language-server' | 'desktop' | 'backup-unavailable' | 'unknown'

/** One point `session.rewind` can put the session back to, as `turn.done` lists them (§8.2). */
export interface RewindPoint {
  /** The `steps` that reaches this point. */
  steps: number
  /** The turn it undoes. */
  turn: number
  /** That turn's prompt in the `Said.prompt` coordinate, or `null` where the conversation no longer holds it. */
  prompt: number | null
  text: string
  /** What the turn wrote over. */
  paths: string[]
  /** A string rather than `RewindGap`: a newer agent may name a gap this build has no words for. */
  gaps: string[]
}

/**
 * What a bridge answer says about a session just opened, made or forked, beyond its transcript.
 *
 * The same fields in all three answers, so a window reads them one way (`settledBy`).
 */
export interface SessionSettled extends ProjectQuestionsReport {
  /** The yes that was kept about this directory, where it and not `trust` settled the question (TRUST-23). */
  remembered?: KeptTrust | null
  /** Where a yes would be kept, where the question is asked and the answer may be kept. */
  keeping?: string | null
  shownKeeping?: string | null
  /** What a yes also grants beyond the files, to show on the question (RUN-5); null where the question is not asked. */
  confinedLines?: string | null
  /**
   * Whether a check that finds nothing reads quarantined content to the model with nobody asked.
   *
   * Settled by the agent when the session opened and not changed while it is open, so a window
   * says it once at the top of the transcript and goes on showing it (CHECK-11).
   */
  autoVetting: boolean
  /** Always `ask`: a mode is not read from the record (MODE-10), and a fork opens as any session does (MODE-11). */
  permissionMode: PermissionMode
  /** Whether the session can reach bypass (MODE-11). Absent from an older bridge, which means it cannot. */
  bypassReachable?: boolean
  /** What the settings give a session before its window has chosen: never `off` (SANDBOX-22). */
  sandboxMode: SandboxMode
  /** Absent from an older bridge, which read no rules. */
  settingsRules?: SettingsRules | null
}

/** `session.btw`: a question asked over the exchange, at rest or beside the running turn (CMD-8). Answered with `AsideStarted`. */
export interface BtwParams {
  session: string
  question: string
  model: string | null
  /** Ids of pictures pasted on the line, which the main process resolves to `images` (CMD-5). */
  pastes?: string[]
  /** Ids of pictures and PDFs dropped on the line, which the main process resolves to `attachments`. */
  drops?: string[]
  /** Text files dropped on the line, each put back into the question as its name (DROP-4). */
  files?: { marker: string; name: string }[]
}
/** `session.recap`: a recap of the exchange at rest (CMD-16). Refused with `turn_in_flight` while a turn runs. */
export interface RecapParams { session: string; model: string | null }
/** `session.aside.cancel`: stops the question that is out, if any. Answered with `{}`. */
export interface AsideCancelParams { session: string }
/**
 * `session.goal`: a typed `/goal` line's argument (CMD-1, GOAL-1). Answered with `GoalAnswer`.
 * `files` are text files dropped on the line, each put back into the argument as its name (DROP-4),
 * and `pictures` the markers of pictures dropped or pasted on it.
 */
export interface GoalParams {
  session: string
  argument: string
  files?: { marker: string; name: string }[]
  pictures?: string[]
}
/**
 * `session.goal.continue`: the goal's next step, asked once a turn has ended and the queued prompts
 * have gone, or once a check sent the work back. Answered with `GoalContinued`.
 */
export interface GoalContinueParams { session: string }

export interface OpenedSession extends SessionSettled {
  /** Absent from an older bridge, which kept no rewind points. Newest first. */
  rewind?: RewindPoint[]
  contextTokens?: number
  session: string
  model: string | null
  /**
   * Why the model `/model` recorded was set aside for the configured one, as the terminal says it,
   * or `null` where nothing was (BACKEND-11). Absent from an older bridge.
   */
  modelSetAside?: string | null
  record: SessionRecord
  said: Said[]
  context: string
  todos: Record<string, TodoRow[]>
  /** Absent from an older bridge, which sent none. */
  notes?: SessionNote[]
  /** The `/btw` and `/recap` asides the record kept, oldest first. Absent from an older bridge. */
  asides?: import('./aside').AsideRow[]
  /** The lines of the voice calls the record kept, oldest first (SESSION-44). Absent from an older bridge. */
  voice?: VoiceLine[]
  trust: { known: boolean; rules: { path: string; integrity: string }[] | null }
  /** `record.directory` and `keeping` spelled as `ConfirmRequest.shownPath` is (PROMPT-1). The question draws these. */
  shownDirectory: string
  branchNote: string | null
  buildNote: string | null
  /** Said when the other front end wrote the transcript above: it drew it, and this one will not draw it the same way. */
  frontNote: string | null
  /**
   * What the session left open, worked out again from the record and the disk (OPEN-6), as one
   * translated line: `open: …`. Null when nothing is open. Absent from an older bridge.
   */
  openLoops?: string | null
  /**
   * How many messages compaction has taken out of this conversation, in total.
   *
   * Only ever rises, and rises exactly when the session stopped carrying what was said before the
   * summary. Anything a front-end put at the top of a session — a bot's briefing, say — has to be
   * said again when this has gone up since it last looked.
   */
  archived: number
}

/**
 * How much a session's next turn asks before it acts, as `session.mode` names it.
 *
 * Five of the agent's six. Accepting runs needs the sandbox mode `off`, so the bridge refuses it
 * from a window. The bridge also refuses `bypass` where the session cannot reach it (MODE-11).
 */
export type PermissionMode = 'ask' | 'acceptEdits' | 'plan' | 'auto' | 'bypass'

/** The order the approvals menu lists them. The shortcut's order is the bridge's: it asks `session.mode` for `next`. */
export const PERMISSION_MODES: readonly PermissionMode[] = ['ask', 'acceptEdits', 'plan', 'auto', 'bypass']

/** What `session.mode` answers. */
export interface SessionModeAnswer {
  permissionMode: PermissionMode
  /** Whether the session can reach bypass. Absent from an older bridge, which means it cannot. */
  bypassReachable?: boolean
  /** A sentence for the transcript, sent when the session enters bypass with auto-vetting on (MODE-5). */
  notice?: string
}

/**
 * What a program the agent runs is held to, as `session.sandbox` names it.
 *
 * Three of the agent's four. `off` starts a program with no profile, which a window has no way to
 * show, so the bridge refuses it from a window (SANDBOX-22).
 */
export type SandboxMode = 'workspace-write' | 'read-only' | 'strict'

/** The order the sandbox menu lists them. */
export const SANDBOX_MODES: readonly SandboxMode[] = ['workspace-write', 'read-only', 'strict']

/** What a session spend limit counts (TURN-8). */
export type SpendUnit = 'tokens' | 'credits'

/** A session spend limit: a positive count of one unit. */
export interface SpendLimitFigure {
  unit: SpendUnit
  count: number
}

/**
 * `session.limit`'s params. Without `limit` the call only reads. A string is read the way the
 * `limit` setting is (`50000`, `500k`, `20 credits`), and `null` takes the limit away.
 */
export interface SessionLimitParams {
  session: string
  limit?: string | null
}

/** `session.limit`'s answer: the limit in force, and what the session has spent in its unit (tokens when there is none). */
export interface SessionLimit {
  limit: SpendLimitFigure | null
  spent: number
}

/**
 * `session.variant`'s params (BACKEND-66). `model` is the composer's pick, which can differ from
 * the session's model until the next `turn.send`; `null` is a composer with no pick, as it is for
 * `session.btw`. Without `variant` the call only reads. `null` or `"off"` drops the pick, and a
 * name picks one the model offers.
 */
export interface SessionVariantParams {
  session: string
  model?: string | null
  variant?: string | null
}

/** `session.variant`'s answer: the model in force, the variant names it offers, and the pick or `null`. */
export interface SessionVariant {
  model: string
  offered: string[]
  variant: string | null
}

/** Where the definition a chat stands under came from. */
export type AgentSource = 'bot' | 'chosen' | 'recorded' | 'setting'

/**
 * `session.agent`'s params (ADDRESS-3). Without `name` the call only reads. `null` drops the pick,
 * and a name picks the definition every turn of the chat is addressed to.
 */
export interface SessionAgentParams {
  session: string
  name?: string | null
}

/**
 * `session.agent`'s answer: the name the chat stands under, or before its first turn the name that
 * turn would be settled from; where the name came from; the names that can be picked; and whether a
 * turn has settled the definition.
 */
export interface SessionAgent {
  definition: string | null
  source: AgentSource | null
  offered: string[]
  fixed: boolean
}

/**
 * The session methods whose parameters the renderer builds, each with the parameters it takes and
 * the answer it gets. `callSession` in `renderer/rpc.ts` checks a request against this.
 * `session.aside.cancel` is listed so its parameters are written down; the renderer has no call for it.
 */
export interface SessionRequests {
  'session.btw': { params: BtwParams; answer: import('./aside').AsideStarted }
  'session.recap': { params: RecapParams; answer: import('./aside').AsideStarted }
  'session.aside.cancel': { params: AsideCancelParams; answer: Record<string, never> }
  'session.goal': { params: GoalParams; answer: import('./goal').GoalAnswer }
  'session.goal.continue': { params: GoalContinueParams; answer: import('./goal').GoalContinued }
  'session.limit': { params: SessionLimitParams; answer: SessionLimit }
  'session.variant': { params: SessionVariantParams; answer: SessionVariant }
  'session.agent': { params: SessionAgentParams; answer: SessionAgent }
}

/**
 * The session put back `steps` turns, on disk and in the conversation (§7.1 `session.rewind`).
 *
 * `said` and the fields after it are `session.open`'s, read off the session as it now stands.
 */
export interface RewoundSession {
  session: string
  /** The turn the session now stands before. */
  turn: number
  /** The prompt that began that turn. */
  text: string
  /** Each path that did not go back. */
  refused: string[]
  gaps: string[]
  said: Said[]
  context: string
  contextTokens?: number
  archived: number
  todos: Record<string, TodoRow[]>
  trust: { rules: { path: string; integrity: string }[] | null }
  rewind: RewindPoint[]
}

export interface ModelOption {
  id: string
  name: string
  provider: string
  /**
   * The service the row came from, named by where the bridge took it and never by what a listing
   * said: `brave`, `bedrock`, `chatgpt`, `xai`, `gateway:<id>`, or `default` for the configured model
   * no service listed. The same key `accountProviderKey` gives an account row.
   */
  providerKey: string
  /** Whether the model takes an effort level. False only where its service said it does not. */
  readsEffort: boolean
  premium: boolean
  contextWindow: number | null
  /** Provider-reported capabilities; absent when the backend does not report them. */
  capabilities?: string[]
}

export interface ModelCatalogue {
  /** The configured model, which a turn asks for where no pick is in force. */
  defaultModel: string
  /** The model `/model` or `model.set` recorded in `~/.bravebot`, or `null` for none. Absent from an older bridge. */
  recorded?: string | null
  /**
   * The model a new chat, or a turn that names none, asks for here: the recorded pick where nothing
   * outranks it or sets it aside, otherwise `null` for the configured model (BACKEND-11).
   */
  inForce?: string | null
  /** Whether a `--settings` file naming a model outranks a recorded pick (BACKEND-11). */
  outranked?: boolean
  models: ModelOption[]
  warnings: string[]
  /**
   * The command each warning names, drawn as code, in the order of `warnings` and `null` for a
   * warning that names none. Absent from a bridge that sends none.
   */
  warningCommands?: (string | null)[]
}

/**
 * `models.startOn`: whether to ask which of the stored accounts' models a conversation uses
 * (BACKEND-39). `model` is the model the window picked for the conversation, sent only where one
 * was picked. Answered with `StartOnAnswer`.
 */
export interface StartOnParams { session: string; model?: string }

/**
 * The answer to `models.startOn`. `asks` is false where the conversation's model is served, a model
 * was named, no sign-in is stored, or no account offered a model; `warnings` then says why an
 * account that was asked offered none. Where `asks` is true, `rows` are the models the accounts'
 * listings offered, the ChatGPT account's first, and `heading` names the accounts.
 */
export type StartOnAnswer =
  | { asks: false; warnings?: string[]; warningCommands?: (string | null)[] }
  | { asks: true; heading: string; rows: ModelOption[]; warnings: string[]; warningCommands?: (string | null)[] }

/**
 * `model.set`: the model recorded in `~/.bravebot` as `/model` records it, the model a new chat
 * here now opens on (`null` for the configured one), and whether settings outrank the record.
 */
export interface ModelRecorded {
  recorded: string | null
  inForce: string | null
  outranked: boolean
}

/** An effort level `/effort` and the model picker record, cheapest first. */
export const EFFORT_LEVELS = ['low', 'medium', 'high', 'xhigh', 'max'] as const
export type EffortLevel = typeof EFFORT_LEVELS[number]

/**
 * `effort.get`: the level recorded for the machine, the level a turn here asks for, whether a
 * checkout's settings outrank a pick, and whether the folder's own level decides over the record.
 */
export interface EffortReport {
  /** The machine's record, the one `effort.set` writes, whatever the folder has of its own. */
  recorded: EffortLevel | null
  inForce: EffortLevel | null
  outranked: boolean
  /** The folder has a level of its own (possibly none) that decides `inForce` over `recorded`. */
  overriddenByProject: boolean
  /**
   * The level the open session began with, which a model of the ChatGPT account is sent for the
   * whole session (CHATGPT-10); absent where the window named no open session.
   */
  sessionBegan?: EffortLevel | null
}

/** `language.get`: the catalog the window is read in, and the choice `/language` keeps. */
export interface LanguageReport {
  inUse: string
  /** The tag saved in `~/.bravebot/language`, or `null` for Automatic. */
  saved: string | null
  available: { tag: string; name: string }[]
  /** `BRAVEBOT_LOCALE` is set, so it outranks the saved choice. */
  overridden: boolean
}

/** `language.set`: whether the choice was kept, and the tag saved (`auto` for none). */
export interface LanguageSaved {
  saved: boolean
  tag: string
}

/** What keeps the usage ping off where its switch cannot: `variable` is set for `environment`. */
export interface UsagePingReason {
  code: 'setting' | 'environment' | 'admin' | 'incognito'
  variable?: string
}

/** `usage_ping.get`: whether the ping is on, and `reason` when the switch cannot change that. */
export interface UsagePingReport {
  enabled: boolean
  changeable: boolean
  reason: UsagePingReason | null
}

/** What keeps crash reports off where their switch cannot: `variable` is set for `environment`. */
export interface CrashReportsReason {
  code: 'environment' | 'admin' | 'incognito'
  variable?: string
}

/** `crash_reports.get`: whether reports are on, and `reason` when the switch cannot change that. */
export interface CrashReportsReport {
  enabled: boolean
  changeable: boolean
  reason: CrashReportsReason | null
}

/** One curated Tip of the Day entry returned by `tip_of_the_day.get`. */
export interface TipOfTheDayEntry {
  id: string
  title: string
  body: string
  docUrl: string | null
}

/** `tip_of_the_day.get`: whether tips are enabled, today's tip, its index, and the full catalog. */
export interface TipOfTheDayReport {
  enabled: boolean
  changeable: boolean
  reason: null
  index: number
  count: number
  tip: TipOfTheDayEntry
  tips: TipOfTheDayEntry[]
}

/** A diagnostic log level, as `bravebot-rpc --log-level` and `diagnostic_log.set` take it. */
export type LogLevel = 'error' | 'info' | 'debug'

export const LOG_LEVELS: readonly LogLevel[] = ['error', 'info', 'debug']

export function isLogLevel(value: unknown): value is LogLevel {
  return typeof value === 'string' && (LOG_LEVELS as readonly string[]).includes(value)
}

/**
 * `diagnostic_log.set`: the level now in force, and whether the log is written at all. `writing` is
 * false in an incognito run or one with no state directory (DIAG-4).
 */
export interface DiagnosticLogSet {
  level: LogLevel
  writing: boolean
}

/**
 * A session begun from part of another one.
 *
 * `said` is the child's own transcript rather than a slice of the parent's, so a window draws a
 * fork from what the conversation says instead of from what it happened to have on screen.
 * `prefill` is the prompt it was cut in front of — handed back rather than kept, because the
 * point of forking is to ask it differently.
 */
export interface ForkedSession extends SessionSettled {
  contextTokens?: number
  session: string
  /** The child's durable id. Real from here, though its record waits for the first turn. */
  id: string
  directory: string
  branch: string | null
  said: Said[]
  /** The parent's voice lines, which the child's record keeps (SESSION-44). Absent from an older bridge. */
  voice?: VoiceLine[]
  prefill: string
  context: string
  turns: number
  todos: Record<string, TodoRow[]>
  trust: { known: boolean; rules: { path: string; integrity: string }[] | null }
  /** `directory` and `keeping` spelled as `ConfirmRequest.shownPath` is (PROMPT-1). The question draws these. */
  shownDirectory: string
  parent: {
    id: string
    directory: string
    /** What the parent is called, for a banner that has not read the session list yet. */
    title: string | null
    /** Which of its prompts the cut was made in front of. */
    prompt: number
  }
}

/**
 * A label with both axes named, read from the agent's own label by the bridge (SHARE-001). The
 * renderer draws chips from this alone and reads a missing or unknown word as untrusted or private.
 */
export interface LabelAxes { integrity: 'trusted' | 'untrusted'; confidentiality: 'public' | 'private' }

export interface Vetting { verdict: string; reason?: string | null; label?: string | null; labelAxes?: LabelAxes | null; detail?: string | null }
/**
 * A picture or a PDF put to the person as a copy to open, since a transcript row cannot show what
 * the model would be shown. The copy is deleted once the question is answered.
 */
export interface VetPicture { path: string; media: string; bytes: number }

export interface VetRequest {
  request: number
  origin: string
  summary?: string
  expects: string
  /** The content with each character that draws as nothing written out as `‹U+XXXX›`, as the agent spelled it. */
  content: string
  label?: string | null
  labelAxes?: LabelAxes | null
  lines: number
  /** How many characters of `content` drew as nothing before the agent wrote them out. Counted by the agent. */
  hidden?: number
  /** The sentence saying so, in the agent's words, or null where none did. Draw this and not a copy. */
  hiddenNote?: string | null
  picture?: VetPicture | null
  vetting: Vetting
}

export interface ConfirmRequest {
  remark?: { preview: string[]; lines: number; label: string; labelAxes: LabelAxes } | null
  /**
   * What approving also sends to an external service: where it goes and the text sent. Drawn above
   * the diff, since the answer is about the request that leaves the machine as much as the file.
   * `heading` and `attribution` are the sentences around the text in the catalog's words, and
   * `text` is a display copy with the characters that draw as nothing written out, so the window
   * composes none of them and the request itself is unchanged.
   */
  outgoing?: { to: string; heading: string; text: string; attribution: string } | null
  /**
   * What the credential scan inferred about this body, where it inferred anything: the reason a
   * write the path's own rule would have let through unasked is being asked about. Each entry is
   * already a kind, a location and a masked preview, so drawing one repeats no part of the value.
   */
  credentials?: string[]
  /**
   * Whether the agent's own record holds a write to this path in the working directory after the
   * checkout the body comes from was made. Names only: it says nothing of whether the bytes differ.
   */
  writtenSinceCheckout?: boolean
  /**
   * What the write does to the file's line terminators, in the agent's words, or null where both
   * sides end in LF. The changes below are compared without terminators, so this is the only place
   * a swap of CRLF for LF, or a kept CRLF, is stated.
   */
  lineEndings?: string | null
  /** How many characters in the lines added or removed drew as nothing before the agent wrote them
   *  out in `changes`. Absent from a request an older agent sent, which drew none. */
  hidden?: number
  /** The sentence saying what the written-out tokens in `changes` are, in the agent's words, or
   *  null where no character drew as nothing. */
  hiddenNote?: string | null
  request: number
  path: string
  /** The path with whitespace at either end, zero-width and bidi characters made visible and
   *  the name quoted, as the agent spelled it. Draw this and not `path`. */
  shownPath: string
  intent: Intent
  untrusted: boolean
  existing: boolean
  added: number
  removed: number
  exact: boolean
  changes: Change[]
}

/** The definition the driver matched for a turn, and whether the conversation stands under it (ADDRESS-12). */
export interface TurnAddress { definition: string; standing: boolean; at?: number }

export interface TurnDone {
  /** The definition this turn was addressed to, and `null` where it was addressed to none. */
  address?: TurnAddress | null
  /**
   * Where this turn's prompt landed among the things the user said, or `null` where the
   * conversation does not hold it.
   *
   * The same coordinate `Said.prompt` carries, for the one prompt a window has just added
   * itself and so has no `Said` for. A turn adds a user message for every file named in the
   * prompt, and another if it spends its tool budget, so this is the only honest source.
   */
  prompt?: number | null
  contextTokens?: number
  /** Added by the desktop main process while memory maintenance reserves this session. */
  consolidating?: boolean
  turn: number
  reply: string
  model: string
  /** The service configuration routes the session's model to, by its display name; `null` where the turn ran on another model. */
  service?: string | null
  /** Whether the turn's last round was asked of the session's own model. */
  sessionModel?: boolean
  steps: number
  clean: boolean
  tokens: number
  outputTokens: number
  notices: string[]
  trust: { rules: { path: string; integrity: string }[] }
  /**
   * The session's durable id, real from this event onwards.
   *
   * `null` only where a record could not be written. It is *this* turn that created one — a
   * session writes nothing until it has something to say — so a front-end keeping a note of its
   * own about a session learns its name here rather than by guessing which row in the list is
   * the one it just made.
   */
  id: string | null
  /** As on `OpenedSession`. */
  archived: number
  /** As on `OpenedSession`. */
  rewind?: RewindPoint[]
  /**
   * The bridge's one line naming what the session leaves open (OPEN-3), such as
   * `open: changes not built (planner)` or `open: nothing`, and `null` where the set is the one
   * already shown. Drawn as sent, as text.
   */
  openLoops?: string | null
}

/**
 * What a reply the output ceiling stopped was doing. `tool` is the request's own name for a tool
 * it offered, and `null` for a call to one it did not.
 */
export interface CutOff {
  ceiling: number
  call: { tool: string | null } | null
  thought: boolean
}

export interface TurnError {
  /** As on `TurnDone`. */
  prompt?: number | null
  /** As on `TurnDone`. */
  rewind?: RewindPoint[]
  category?: string | null
  /**
   * Which failure of a ChatGPT or an xAI account it was, by a fixed name from a closed set, and `null` for a
   * failure that did not come from the account. Look it up and never draw it.
   */
  account?: string | null
  /**
   * The bridge's sentence for that failure, and `null` where `account` is: one sentence in sentence
   * case that says what happened and what to do, chosen from the closed name and holding nothing a
   * reply said. Drawn as sent, as text.
   */
  accountMessage?: string | null
  /**
   * The words of `accountMessage` that are a command to run, drawn as code, and `null` where it
   * names none. Beside the sentence so nothing reads the sentence to find them.
   */
  accountCommand?: string | null
  /**
   * The agent's own line for a failure it has one for beyond the account's, and `null` otherwise: the
   * line the terminal shows, in sentence case with a full stop and no backticks, made from closed
   * names and the person's own settings and holding nothing a reply said. Drawn as sent, as text,
   * under the category's title.
   */
  failureMessage?: string | null
  /**
   * The words of `failureMessage` that are a setting's name, in the order the sentence holds them,
   * drawn as code, and `null` where `failureMessage` is. Beside the sentence so nothing reads it.
   */
  failureCodes?: string[] | null
  /**
   * Which part of the request a transport failure ended, beside `failureMessage`: `connection`,
   * `begin` or `idle-gap`, and `null` where no cause is known or the failure is of another kind. A
   * closed name, so the card's title is chosen from it and never from the sentence.
   */
  failureCause?: string | null
  attempts?: number | null
  status?: number | null
  /**
   * How long the service asked the next request to wait, in milliseconds, where it asked for one the
   * client would not sit through. A number the engine parsed, and `null` otherwise.
   */
  retryAfterMs?: number | null
  /** Where the output ceiling ended the turn, and `null` otherwise. */
  cutOff?: CutOff | null
  contextTokens?: number
  /** A failed turn may still have saved a recoverable conversation. */
  id?: string | null
  /** What the turn said as it ran. A turn that failed has no reply to carry them on. */
  notices?: string[]
  /** As on `TurnDone`. A turn that failed after a write still leaves that write open. */
  openLoops?: string | null
  turn: number
  kind: 'cancelled' | 'precommit' | 'workspace' | 'chat'
  message: string
}

/** One stage of a pipeline awaiting a decision. */
export interface Stage {
  /** The name as the planner wrote it. */
  program: string
  /**
   * What that name resolved to on this machine, or `null` if it did not resolve.
   *
   * Shown *alongside* the name, never instead of it: `$PATH` decides what `grep` means, so
   * the binary and the word for it are two different claims and a reviewer needs both.
   */
  resolved: string | null
  /** The path the program is started by, which is `resolved` unless the name reached it through a link. */
  startedAs?: string
  /** The file the step runs, which is what the terminal shows under the step. */
  binary?: string
  /** `startedAs` and `resolved` spelled as `ConfirmRequest.shownPath` is. Draw this and not `binary`, `resolved` or `startedAs`. */
  shownBinary: string
  args: string[]
  /** The agent's own rendering of the argv, so both front-ends show the same characters. */
  display: string
}

/**
 * Access a request reaches that nothing in the agent holds: the kind, and the word that named it.
 *
 * `authority` is what to match on. The sentence a person reads is the front end's, because the
 * words belong to the surface drawing them.
 */
export interface Ambient {
  authority: string
  named: string
}

/**
 * A URL the planner wants fetched.
 *
 * `host` is the agent's own reading of the URL and is drawn as sent, never worked out here from
 * `url`: `https://example.com@evil.test/` reads as one site and reaches the other, and the host
 * is what a yes agrees to talk to. Nothing of a reply is here, since nothing has been fetched,
 * and what comes back is confined whatever is answered.
 *
 * `ambient` is empty for every host but a machine's metadata service, which hands out the
 * credentials of the role the machine runs as to whatever reaches it.
 */
export interface FetchRequest {
  request: number
  url: string
  host: string
  /** The host the fetch was approved for, set where `host` is one a redirect led it to. */
  redirectedFrom?: string | null
  /**
   * Whether the card may offer to fetch anything else from `host` for the rest of this chat
   * (FETCH-3). False for a redirect, whose question keeps a yes and a no. Absent from an older
   * bridge, which offers no such answer.
   */
  maySession?: boolean
  /**
   * Whether the URL contains a value the person registered as private (CRED-27). The card says so,
   * and `maySession` is false for it. Absent from an older bridge.
   */
  privateValue?: boolean
  ambient?: Ambient[]
  summary: string
}

/**
 * A language server the planner wants started.
 *
 * `program` is the absolute path the server's name resolved to, drawn as sent. The agent picks
 * the name from its own table, so nothing a turn read chooses what runs.
 *
 * When `runsBuildTooling` is true, starting the server runs code from the dependency tree with
 * the person's own access, as a build does. The card must say so. When `declared` is true the
 * person declared the server themselves, so what starting it runs is not known and the card
 * says that in place of either sentence (LSP-11). `args` are the arguments it is started with.
 */
export interface ServerRequest {
  request: number
  language: string
  program: string
  args: string[]
  /** The arguments as one line, quoted where one holds a space, so it reads back into the list. */
  argumentsLine: string
  workspace: string
  runsBuildTooling: boolean
  declared: boolean
  summary: string
}

/**
 * A frozen plan a manifest run is about to walk.
 *
 * `task` is what the person typed. `steps` has one line per step, in order, as the agent
 * rendered it. Every line is drawn, because the answer covers the whole plan.
 */
export interface ManifestRequest {
  request: number
  task: string
  /** The task with each dropped file's marker replaced by its name, as the run's record is titled. */
  title?: string
  steps: string[]
}

/**
 * What a manifest run produced, whether or not it finished.
 *
 * All of it came from a planner that was shown the task and nothing else, or from the agent's
 * own account of what it did. `proposed` is the planner's manifest verbatim, which is all there
 * is to read when it could not be made into a plan.
 */
export interface PlanAttempt {
  goal: string | null
  proposed: string | null
  plan: string | null
  steps: string[]
}

/**
 * A saved manifest run, read back with `manifest.read`.
 *
 * `failure` is the agent's sentence about why the run stopped, and is null for a run that
 * finished. What the run released for a screen is not saved, so it is not here.
 */
export interface RunRecord {
  record: SessionRecord
  model: string | null
  manifest: PlanAttempt & { failure: string | null }
}

/** A manifest run that finished. `record` names the run's own record, where one was written. */
export interface ManifestDone {
  run: number
  /**
   * What the plan's last step released for a screen. This can be the text of a file nobody
   * vouched for, so it is drawn as plain text in a marked container and never formatted.
   */
  reply: string
  model: string
  steps: number
  clean: boolean
  tokens: number
  outputTokens: number
  notices?: string[]
  attempt: PlanAttempt | null
  record: string | null
  trust: { rules: { path: string; integrity: string }[] }
}

/** A manifest run that stopped: declined, stopped by the person, or failed. */
export interface ManifestError {
  run: number
  kind: string
  message: string
  category: string | null
  /** As on `TurnError`. */
  account?: string | null
  /** As on `TurnError`. */
  accountMessage?: string | null
  /** As on `TurnError`. */
  accountCommand?: string | null
  /** As on `TurnError`. */
  failureMessage?: string | null
  /** As on `TurnError`. */
  failureCodes?: string[] | null
  /** As on `TurnError`. */
  failureCause?: string | null
  attempts?: number | null
  status?: number | null
  /** Whether the person stopped it. A stopped run is not recorded. */
  stopped: boolean
  /** Whether the plan was put to the person and declined. Read this, not the wording of `problem`. */
  declined: boolean
  /** The agent's own sentence about why, where it wrote one. Absent for a service failure. */
  problem: string | null
  attempt: PlanAttempt | null
  record: string | null
  notices?: string[]
  trust: { rules: { path: string; integrity: string }[] }
}

/** One checkout a delegate of this session left behind, as `checkouts.list` names it. */
export interface CheckoutRow {
  /** `c1`, `c2`: what `checkouts.diff` and `checkouts.apply` take. */
  id: string
  path: string
  /** The commit the checkout was made from, as full hex. */
  commit: string
  /** Whether a delegate has worked in it. */
  workedIn: boolean
  /** At most 20 of the file names the delegate's planner typed for its writes. */
  written: string[]
  /** How many more such names there are. */
  writtenMore: number
  /** Writes whose file name is not recorded. */
  referenced: number
  /** Null where the size could not be measured. */
  sizeBytes: number | null
  /** False where only part of the checkout was measured, so `sizeBytes` is a lower bound. */
  sizeWhole: boolean
  /** Whether its changes were already brought back. */
  applied: boolean
}

export interface CheckoutList { checkouts: CheckoutRow[] }

/**
 * What `checkouts.apply` would ask about, as `checkouts.diff` reads it. Nothing is written.
 * Each file has the shape of a write's `confirm.request`, and there is nothing to reply to.
 * `left` holds the driver's sentences about files that would not be offered, and why.
 */
export interface CheckoutDiff { id: string; files: ConfirmRequest[]; left: string[] }

/** An apply that finished. `text` is the driver's sentences, one line per file. */
export interface CheckoutsDone {
  id: string
  applied: boolean
  text: string
  /** Whether a rewind can take the writes back. */
  rewindable: boolean
  trust: { rules: { path: string; integrity: string }[] }
  /** As on `OpenedSession`, with the files this apply wrote. */
  rewind: RewindPoint[]
}

/**
 * A vouched file the planner asked to read, which the scan found a credential in.
 *
 * `credentials` has one line per finding, as the agent wrote it: the kind, where it is, and a
 * mask of the value. No line holds any part of a value, and the file's text is not sent.
 */
export interface ExposureRequest {
  request: number
  path: string
  /** `path` spelled as `ConfirmRequest.shownPath` is. Draw this and not `path`. */
  shownPath: string
  credentials: string[]
  summary: string
}

/** One variable an MCP server receives: its name, and whether the declaration stores its value. */
export interface McpVariable { name: string; stored: boolean }

/**
 * Whether to use an MCP server a project requests, asked before it is started (SERVERS-4).
 *
 * Everything the declaration says, as fields. A local server has `command`, the words it is
 * started with, and `program` where that resolved somewhere other than its first word; a remote
 * one has `url`. A stored value is named and never sent. `fetching` is the agent's own lines
 * about a runner that fetches what it runs when it starts (SERVERS-6), empty for any other
 * program. `digest` is what an approval binds to, so editing the declaration asks again.
 *
 * Three answers: no, yes, and yes for every server a checkout in this project requests from now
 * on, which is `remember` on the reply.
 */
export interface McpServerRequest {
  request: number
  alias: string
  transport: 'stdio' | 'http'
  command: string[] | null
  url: string | null
  program: string | null
  variables: McpVariable[]
  reads: string[]
  directory: string | null
  digest: string
  requestedBy: string
  changed: boolean
  fetching: string[]
  /** The question as the agent words it, one string per line. */
  lines?: string[]
}

/**
 * One argument of a listed tool. `text` is the client's own words (name, type, whether it is
 * required). `choices` are the values the server says it takes, each the server's own string.
 */
export interface McpToolArgument {
  text: string
  choices: string[]
}

/** One tool on an MCP server's list, as the client drew it. `description` is the server's text. */
export interface McpTool {
  name: string
  arguments: McpToolArgument[]
  description: string | null
  /** The server marks the tool read-only, as its own `readOnlyHint` says (SERVERS-8). */
  read_only?: boolean
}

/**
 * The tools an MCP server lists, put to the person before any is offered to the model
 * (SERVERS-8). `refused` counts tools the client would not draw. A yes holds for the session
 * and is not remembered.
 */
export interface McpToolsRequest {
  request: number
  alias: string
  tools: McpTool[]
  refused: number
  vetting: Vetting
}

/**
 * One call to an MCP server's tool (SERVERS-7). `name` is `alias:tool`. Each argument's value is
 * JSON, as the model wrote it. Three answers: no, yes, and yes without asking again about this
 * tool in this project, which is `remember` on the reply and offered only where `mayStand`.
 * `askedForPrivateArguments` says the call is asked because its arguments are private, which is
 * why `mayStand` is false for it: no stored answer covers such a call. `askedByAClass` says a
 * capability class asks about the tool, which is the other such case (SERVERS-34). `also` is the
 * arguments of each later call of the same round to the same tool that the answer covers, empty
 * where the call is asked on its own.
 */
export interface McpCallRequest {
  request: number
  alias: string
  tool: string
  name: string
  arguments: { name: string; value: string }[]
  description: string | null
  mayStand: boolean
  askedForPrivateArguments: boolean
  askedByAClass: boolean
  also: { name: string; value: string }[][]
}

/**
 * A remote MCP server whose reply pointed somewhere it is not declared (SERVERS-11). Nothing was
 * sent there. `authority` is the host and port the destination reaches, taken from it by the
 * agent, and is what a yes agrees to. `mayRecord` says whether a yes outlasts this session.
 */
export interface McpMoveRequest {
  request: number
  alias: string
  declared: string
  destination: string
  authority: string
  mayRecord: boolean
}

/**
 * Hosts a confined program asked the session proxy for that `sandbox.network.allowedHosts` does
 * not list (SANDBOX-24). Each is a host name or IP address as the program chose it, so it is drawn
 * as text. A yes allows them for the rest of the session and writes nothing to disk.
 */
export interface HostRequest {
  request: number
  hosts: string[]
}

/**
 * A path outside the workspace the model asked that programs this conversation starts may reach
 * (SANDBOX-28). `shownPath` is the agent's spelling of the path, with each byte that is not text
 * written as `\xNN` and edge spaces marked, so it is drawn as sent; the raw path never comes here.
 * `write` asks for read and write access rather than read alone. `why` is the model's reason, drawn
 * as text. A yes lasts until the conversation ends and writes nothing to disk.
 */
export interface PathRequest {
  request: number
  shownPath: string
  write: boolean
  why: string
}

/**
 * A hook a plugin carries, about to run for the first time in this session (HOOK-11). `plugin` and
 * each word of `argv` are the plugin's text, to be drawn as text in a marked container. They are
 * display copies with each character that draws as nothing written out; `hidden` counts those and
 * `hiddenNote` says so. `moment` is the app's own word. `records` says whether a yes is saved or
 * lasts until the session ends.
 */
export interface PluginHookRequest {
  request: number
  plugin: string
  moment: string
  /** One entry for each word, never joined. */
  argv: string[]
  records: boolean
  hidden: number
  hiddenNote: string | null
}

/** What starting a session's MCP servers came to: the ones started, and why each other was not. */
export interface McpStarted { servers: string[]; confined: boolean; notes: string[] }

/** A pipeline the planner wants to run. */
export interface RunRequest {
  request: number
  /**
   * The line as the planner spelled it, shown above the plan as context.
   *
   * Not what an approval binds to: two spellings that compile to the same plan are one
   * endorsement. It is drawn all the same, because a reader given only the plan has nothing
   * to compare it against. Empty for a call spelled as argv stages rather than as a line.
   */
  line?: string
  /** Resolved execution plan, including conditional joins and redirections. */
  plan?: string
  writes?: string[]
  /** `writes` with each path spelled as `ConfirmRequest.shownPath` is. Draw this and not `writes`. */
  shownWrites: string[]
  /** Whether a file the line writes is a protected path. Nothing answers such a request but the person. */
  protected?: boolean
  stdin?: string | null
  stages: Stage[]
  directory: string
  /** `directory` spelled as `shownWrites` is. Draw this and not `directory`. */
  shownDirectory: string
  /**
   * Whether approving would hand the user's own data to a program.
   *
   * A second and independent reason to be careful, on confidentiality rather than
   * integrity: bytes going into a program are released somewhere the policy stops
   * governing.
   */
  releasesPrivate: boolean
  /**
   * Whether the line contains a value the person registered as private (CRED-27). The card says
   * so. The bridge offers no answer that outlasts the line, so `canBeRemembered` is false for it.
   * Absent from an older bridge.
   */
  privateValue?: boolean
  /**
   * What the stages are confined to, or `null` where the turn does not confine them.
   * `shownDirectories` is `directories` spelled as `shownWrites` is. Draw it and not `directories`.
   */
  confinement?: { heading: string; directories: string[]; shownDirectories: string[]; sentences: string[] } | null
  /** The sentence for `confinement: null`, worded by the bridge in the person's language. */
  notSandboxed?: string | null
  /**
   * Whether the planner asked to run this one line with no sandbox. Such a line has no standing
   * answer, so `canBeRemembered` is false for it. Absent from a bridge built before the field.
   */
  unconfined?: boolean
  /**
   * The sentence saying the line runs with no sandbox, worded by the bridge in the person's
   * language, or `null` unless `unconfined` is true. Draw it as sent.
   */
  unconfinedNote?: string | null
  /**
   * The sentence saying neither the line nor the request is remembered, worded by the bridge, or
   * `null` unless `unconfined` is true.
   */
  notRememberedNote?: string | null
  /**
   * Credential scopes and toolchain lists the planner asked this line to be lent, by name.
   *
   * Empty for nearly every command.
   */
  requestedScopes?: string[]
  /**
   * Whether a standing answer exists for this line.
   *
   * False for a line that is asked about every time whatever is remembered: private input, an
   * assignment, a file to write, a reference as input, or a requested scope. A front end offers
   * "Trust" only when this is true and does not work the reasons out for itself.
   */
  canBeRemembered: boolean
  /**
   * Access the command reaches that nothing in the agent holds.
   *
   * A container daemon, a tool that is already logged in, the ssh agent, the metadata service
   * of this machine: nothing is handed over when one is used, nobody is asked at that moment,
   * and the agent cannot take the access back afterwards. So the one thing available is that
   * whoever approves the command is told what they are approving.
   *
   * `authority` is the kind, which is what to match on, and `named` is the word that named it:
   * a program, an address, a socket or a variable. The sentence is the front end's, because the
   * words a person reads belong to the surface drawing them. Empty for nearly every command.
   */
  ambient?: Ambient[]
  /** What approving *and remembering* would cover — the thing the second answer is about. */
  vouches: { program: string; args: string[]; display: string }[]
  summary: string
}

/**
 * A command's output the planner has asked to read.
 *
 * `output` is the full bytes, and that is the point of the question rather than a leak:
 * somebody deciding whether the model may read something has to be reading it themselves.
 * A front-end that truncates this is asking for an approval of what nobody saw. It is
 * released for a screen and stops there — approving is how it reaches the planner, and
 * that path runs through the agent, never through here.
 */
export interface OutputRequest {
  vetting?: Vetting
  request: number
  command: string
  reference: string
  lines: number
  /** How many characters of `output` drew as nothing before the agent wrote them out. Counted by the agent. */
  hidden?: number
  /** The sentence saying so, in the agent's words, or null where none did. Draw this and not a copy. */
  hiddenNote?: string | null
  /** The output with each character that draws as nothing written out as `‹U+XXXX›`, as the agent spelled it. */
  output: string
  /** The label the output was released under, as the trail writes it. */
  label: string
  /** The same label with both axes named. Draw this. */
  labelAxes: LabelAxes
  summary: string
}

/** A quarantined file the planner would like to read. */
export interface VouchRequest {
  vetting?: Vetting
  request: number
  path: string
  /** The path with whitespace at either end, zero-width and bidi characters made visible and
   *  the name quoted, as the agent spelled it. Draw this and not `path`. */
  shownPath: string
  /** The rule a yes writes, as the map holds it. */
  rule: string
  /** The rule spelled the way `shownPath` is. Draw this and not `rule`. */
  shownRule: string
  /** The head of the file with each character that draws as nothing written out as `‹U+XXXX›`,
   *  as the agent spelled it. */
  preview: string
  /** How many characters of the preview drew as nothing before the agent wrote them out. Counted by the agent. */
  hidden?: number
  /** The sentence saying so, in the agent's words, or null where none did. Draw this and not a copy. */
  hiddenNote?: string | null
  /** The label the preview was released under, as the trail writes it. */
  label: string
  /** The same label with both axes named. Draw this. */
  labelAxes: LabelAxes
  /** Whether the preview is only part of the file. Load-bearing: a preview that stops
   *  without saying so reads as the whole thing. */
  truncated: boolean
}

/** One option the person may pick. `index` is what a selection reports back. */
export interface AskRow {
  index: number
  label: string
  detail: string | null
}

/**
 * One question, already shaped for a screen by the agent.
 *
 * Every choice became exactly one row, in order — nothing filtered, reordered or
 * truncated. A front-end draws what it was handed: building rows itself would put the
 * decision about which options exist back where the model's words could reach it.
 *
 * A question with no rows is not an error. It is one that can only be answered in the
 * person's own words.
 */
export interface AskPrompt {
  /** A few words naming what this asks about, for telling several questions apart. */
  header: string
  question: string
  rows: AskRow[]
  /** Whether more than one row may be picked. */
  multiple: boolean
  /** A stable string standing for the whole question. */
  key: string
  /**
   * Where this question stands in the series, in the words the terminal picker uses, or `null`
   * for a series of one. The bridge says it so the window words it as the terminal does.
   */
  place: string | null
  /** Whether settling this question, answered or skipped, ends the series. The bridge decides. */
  last: boolean
}

/** A series of questions the planner is putting to the person. */
export interface AskRequest {
  request: number
  prompts: AskPrompt[]
  /**
   * True for the planner's own `ask_user` and for no other question. Set by the driver. An editor
   * session reads it to draw only those as forms; the window ignores it.
   */
  closesWhenIdle?: boolean
}

/**
 * What became of each question put, worded by the kernel, sent once the series is settled
 * (ASK-13). For the screen only: nothing here is sent back to the planner.
 */
export interface AskSettled {
  rows: { question: string; outcome: string }[]
}

/**
 * One answer.
 *
 * Declining is a first-class answer rather than an error: a question nobody wants to answer
 * is still answered, and the turn continues. Sending neither `chosen` nor `typed` is how
 * that is said.
 */
export type AskAnswer = { chosen?: number[]; typed?: string }

/** Every event the bridge emits, keyed by name. */
export interface EventMap {
  'agent.ready': { build: string; version: string; home: string | null }
  /** `shownDirectory` and `shownKeeping` are `directory` and `keeping` spelled as `ConfirmRequest.shownPath` is. Draw those. */
  'trust.request': { directory: string; shownDirectory: string; keeping?: string | null; shownKeeping?: string | null; confinedLines?: string | null }
  /** `mode` is the permission mode the turn begins in. Older fixtures leave it out. */
  'turn.started': { turn: number; mode?: PermissionMode; sandbox?: SandboxMode }
  /**
   * A running turn changed the session's permission mode, for example when a plan was approved
   * (MODE-14), or a setting took bypass away (PERM-17). `bypassReachable` is sent only in the
   * second case, and is false.
   */
  'session.mode': { permissionMode: PermissionMode; bypassReachable?: boolean }
  /** A turn settled the definition the session stands under (ADDRESS-3). `definition` and `source` are `null` where the one it named is gone. `notice` says which, in the bridge's words. */
  'session.agent': { definition: string | null; source: AgentSource | null; notice: string }
  /** The planner has read the oldest line sent with `turn.interject`. `prompt` is the words it was given. */
  'turn.interjected': { prompt: string }
  /**
   * What a `session.enhance` request came back with (INPUT-50). `ready` carries `text`, the rewrite
   * to put in the box, and `removed`, how many characters that draw as nothing were taken out of it.
   * `untrusted` offers nothing, because the conversation has met something the planner would not be
   * shown. `unusable` is an empty rewrite or one past `limit` characters. `failed` carries `message`.
   */
  'enhance.done': { status: 'ready' | 'untrusted' | 'unusable' | 'stopped' | 'failed'; text?: string; removed?: number; limit?: number; message?: string }
  /**
   * What a `session.compact` request came back with (CMD-34). `compacted` carries `summarised`, the
   * messages no longer sent word for word, and `kept`, those still sent. `nothing` means there was
   * nothing worth shortening. `failed` carries `message`.
   */
  'compact.done': { status: 'compacted' | 'nothing' | 'stopped' | 'failed'; summarised?: number; kept?: number; message?: string }
  /**
   * What a `session.handoff` request came back with (SESSION-34). `ready` carries `text`: the brief,
   * the sentence saying what did not come with it, and the goal. `untrusted` means the exchange met
   * something the planner is not shown, so no brief is offered. `failed` carries `message`.
   */
  'handoff.done': { status: 'ready' | 'untrusted' | 'stopped' | 'failed'; text?: string; message?: string }
  'watch.fired': { number: number; path: string }
  'watch.ended': { number: number; reason: string; message?: string }
  /** The result of a `/schedule run-now` the window started (SCHEDULE-8). Shown, never sent to the model. */
  'schedule.ran': import('./schedule').ScheduleAnswer
  /** The completion of a `schedule.run` started from the Schedules settings page (SCHEDULE-12). */
  'schedule.finished': import('./schedule').ScheduleFinished
  /** A loop's line is being sent again as a turn (LOOP-13). The turn's own events follow. */
  'loop.tick': import('./loop').LoopTick
  /** A loop ended, or a stop ended several (LOOP-11). Shown, never sent to the model. */
  'loop.ended': import('./loop').LoopEnded
  /** A turn asked to look again and its typed line became a loop (LOOP-14). */
  'loop.armed': import('./loop').LoopArmed
  /** What a `session.btw` or `session.recap` came back with (CMD-8, CMD-16). Shown, never sent to the model. */
  'aside.done': import('./aside').AsideDone
  /** The goal as it now stands after a change, or `null` once none is set. */
  'goal.changed': { goal: import('./goal').GoalSnapshot | null }
  /** The goal has been put to the judge, and the chat takes no turn until `goal.judged` (GOAL-3). */
  'goal.checking': Record<string, never>
  /** What the check came to (GOAL-6). Not sent for a check that was stopped or whose goal changed. */
  'goal.judged': import('./goal').GoalJudged
  /** The driver's sentence that starts the next turn under the goal (GOAL-7), sent before that turn's `turn.started`. Drawn as the driver's, never as the person's. */
  'goal.carried': { prompt: string }
  /**
   * A question a `plugins.add` or `plugins.update` job puts: the host of a git source, the install
   * listing or the update difference (PLUGIN-3, PLUGIN-4, PLUGIN-9). Sent with no `session`. Read
   * through `parsePluginQuestion`, which refuses a payload it cannot draw whole.
   */
  'plugins.question': import('./plugins').PluginQuestion
  /** The end of a plugin job and what is installed after it. Read through `parsePluginsEnded`. */
  'plugins.ended': import('./plugins').PluginsEnded
  /** `retry` is set only on `reconnecting`, while the request waits, and `null` once its attempt is out. */
  phase: { phase: Phase; retry?: RetryEvent | null }
  composing: { call: string | null }
  /** What the model has thought since the last one, never empty. A delegate's is not sent (VIEW-34). */
  thinking: { text: string }
  /** `command` is the words of `text` that are a command to run, drawn as code, where the notice names one. */
  narration: { text: string; command?: string | null }
  'tool.started': Activity
  'tool.finished': Activity
  'check.started': Checking
  'check.finished': Record<string, never>
  'hook.started': Hook
  'hook.finished': Record<string, never>
  /**
   * Every agent the session has started, in the order started, sent whenever a delegate starts or
   * ends and when a turn or run ends with one still working. `id` is the driver's spelling of the
   * delegate's number and may repeat. `started` and `working` are the counts. Each entry carries the
   * driver's note once its agent has finished. Nothing the delegate printed and none of its report
   * is sent (VIEW-35).
   */
  agents: { agents: AgentEntry[]; started: number; working: number }
  /** `call` is the id of the call whose result this places, the same as on its `tool.started`; `null` where no dispatch made the line. */
  landed: { call: number | null; landing: Landing }
  quarantined: Shown
  todos: { rows: TodoRow[] }
  tokens: { written: number }
  /**
   * Numbered by `turn`, or by `run` for a manifest run, which is not one of the turns. `pictured`
   * holds each string field of `event` with its control characters replaced by their pictures.
   */
  audit: { turn?: number; run?: number; event: Record<string, unknown>; pictured: Record<string, string> }
  'confirm.request': ConfirmRequest
  'run.request': RunRequest
  'output.request': OutputRequest
  'vouch.request': VouchRequest
  'vet.request': VetRequest
  'fetch.request': FetchRequest
  'server.request': ServerRequest
  'manifest.request': ManifestRequest
  'exposure.request': ExposureRequest
  'mcp-server.request': McpServerRequest
  'mcp-tools.request': McpToolsRequest
  'mcp-call.request': McpCallRequest
  'mcp-move.request': McpMoveRequest
  'host.request': HostRequest
  'path.request': PathRequest
  'plugin-hook.request': PluginHookRequest
  /** Sent as a session's first turn starts the MCP servers its project requests. */
  'mcp.starting': { servers: string[] }
  'mcp.started': McpStarted
  'manifest.started': { run: number; sandbox?: SandboxMode }
  'manifest.done': ManifestDone
  'manifest.error': ManifestError
  /** `checkouts.apply` has begun. Its questions arrive as `confirm.request`. */
  'checkouts.started': { id: string }
  'checkouts.done': CheckoutsDone
  'checkouts.error': { id: string; message: string; rewind: RewindPoint[] }
  'ask.request': AskRequest
  'ask.settled': AskSettled
  'turn.done': TurnDone
  'turn.error': TurnError
}

export type EventName = keyof EventMap

/**
 * One event, as a discriminated union over its name.
 *
 * Written as a mapped type rather than `{ event: EventName; data: EventMap[EventName] }`,
 * which looks equivalent and is not: that form pairs every name with every payload, so
 * narrowing on `event` tells the compiler nothing and every handler has to cast. This
 * form gives one member per name, so `switch (message.event)` narrows `data` with it.
 */
export type BridgeEvent = {
  [N in EventName]: { event: N; session?: string; data: EventMap[N] }
}[EventName]

export interface BridgeFailure {
  code: string
  message: string
}

// ---------------------------------------------------------------- reading tags

/** Whether a tag names something the planner was kept away from. */
export function isConfined(landing: Landing | string): boolean {
  return landing !== 'context'
}
