/**
 * Every action the interface offers from a menu, declared once.
 *
 * Three surfaces want this list: the native menu bar builds items from it, the accelerators
 * in that menu *are* the app's keyboard shortcuts, and an in-window menu draws rows from it.
 * Three hardcoded copies would drift — a menu that promises a shortcut nothing listens for
 * is worse than no menu — so the declaration lives here, in `shared`, which is the one place
 * the main process and the renderer can both reach. `layout.ts` next door plays the same
 * role for the remembered columns.
 *
 * Nothing here imports `electron` or `react`. That is what makes it shareable, and it is
 * why the accelerator is a string rather than anything that knows how to fire.
 *
 * ## What is deliberately absent
 *
 * There is no command that answers a question. The nine the agent can ask (a write, a
 * command to run, whether the planner may read output, whether to vouch, whether to fetch,
 * whether to start a language server, whether to run a plan, whether to send a file holding a
 * credential, and a series of questions) are answered in the transcript, beside the evidence
 * they are about, and nowhere else. A keystroke that approved a write from across the window
 * would be a decision taken without looking at it, which is the one thing this whole app is
 * arranged to prevent. The absence is structural rather than a rule somebody has to remember:
 * no `CommandId` names an approval, so there is nothing for the menu layer to dispatch.
 *
 * Choosing a permission mode is a command, and it is not an exception. A mode answers questions
 * the turn has not asked yet, and never one that is waiting: a card already on screen keeps its
 * question whatever the key does, and the turn follows the key from its next one (MODE-8).
 */

export type CommandId =
  | 'session.new'
  | 'session.close'
  | 'session.export-tools'
  | 'session.export-text'
  | 'session.export-markdown'
  | 'session.export-pdf'
  | 'turn.send'
  | 'turn.plan'
  | 'turn.cancel'
  | 'mode.cycle'
  | 'session.plan'
  | 'turn.rewind'
  | 'session.note'
  | 'session.rename'
  | 'session.status'
  | 'session.cost'
  | 'session.context'
  | 'session.request'
  | 'spend.report'
  | 'session.compact'
  | 'session.handoff'
  | 'session.background'
  | 'view.fold-left'
  | 'view.fold-right'
  | 'view.reset-columns'
  | 'view.find'
  | 'view.focus-composer'
  | 'view.theme'
  | 'app.about'
  | 'app.caffeinate'
  | 'app.sections'
  | 'help.changelog'
  | 'help.doctor'
  | 'help.update'
  | 'help.bug-report'

/**
 * What has to be true of the window before a command means anything.
 *
 * Kept as a tag rather than a predicate closure so that it can cross the process boundary
 * with the rest of the declaration: the main process greys a menu item by it, and anything
 * drawing an in-window menu can grey a row by the same tag rather than by its own opinion.
 */
export type Requires = 'always' | 'session' | 'running' | 'sendable' | 'startable' | 'exportable' | 'forkable' | 'rewindable'

export interface Command {
  id: CommandId
  /** The resting label. Two commands override it with the state — see [`menuLabel`]. */
  label: string
  /** Electron's accelerator form, e.g. `CmdOrCtrl+N`. Absent where there is no shortcut. */
  accelerator?: string
  requires: Requires
  /**
   * A setting rather than an action: drawn with a tick when it is on.
   *
   * Declared here rather than left to each menu to decide, for the reason the whole file
   * exists — the native menu bar and the in-window menu draw the same row, and one of them
   * showing a tick the other does not would be two answers to "is this on".
   *
   * Which of them is on is [`isChecked`], reading the same [`WindowState`] the greying
   * reads. A checkbox command still dispatches on click; nothing here toggles anything, and
   * the renderer remains the only place the setting lives.
   */
  checkbox?: true
}

/**
 * As much of the window's state as a menu needs to know.
 *
 * Deliberately tiny. The renderer holds the session, the transcript and the columns; what
 * crosses to the main process is three booleans, because that is all that decides whether
 * an item is grey and what two of them are called. Sending more would make the main process
 * a second, stale copy of the renderer's state.
 */
export interface WindowState {
  hasSession: boolean
  running: boolean
  /**
   * There is a session, nothing is running, and the composer has something in it.
   *
   * Sent rather than derived from the first two, because whether the draft is empty is
   * known only to the renderer and it is the difference between a Send item that works and
   * one that is offered and then does nothing.
   */
  canSend: boolean
  /**
   * There is a session, nothing is running, it is not waiting on a question asked before its first
   * turn, and the backend is not known to be unready. This is `canSend` without the draft.
   *
   * Plan and Run… writes the start of a line into the composer, so it is offered while the
   * composer is empty, which `canSend` is not.
   */
  canStart: boolean
  /**
   * There is a session and somebody has said something in it.
   *
   * Sent rather than derived from `hasSession`, for the same reason `canSend` is: a session
   * that has been opened but not spoken in has nothing to write to a file, and an Export
   * item offered there would open a save sheet for a document the boundary is going to
   * refuse. Only the renderer can tell the difference — it holds the entries.
   */
  canExport: boolean
  /**
   * Whether an export should carry the tool calls as well as the conversation.
   *
   * A preference and not a capability, which makes it the one field here that does not
   * decide whether something is grey — it decides whether a row is ticked. It is sent for
   * the same reason the rest is: the renderer owns the setting, and a menu bar drawing its
   * own guess at it would be a second copy that could disagree.
   */
  includeTools: boolean
  /**
   * There is a session, nothing is running, and it holds a point to rewind to.
   *
   * Sent for the reason `canExport` is: the points arrive with each turn's end, and only the
   * renderer holds them.
   */
  canRewind: boolean
  /**
   * Whether the computer is kept awake while a turn runs (CMD-12). A setting the renderer holds,
   * like `includeTools`, and off at every launch.
   */
  caffeinated: boolean
  folded: { left: boolean; right: boolean }
}

export const NOTHING_OPEN: WindowState = {
  hasSession: false,
  running: false,
  canSend: false,
  canStart: false,
  canExport: false,
  includeTools: false,
  canRewind: false,
  caffeinated: false,
  folded: { left: false, right: false },
}

export const COMMANDS: readonly Command[] = [
  { id: 'session.new', label: 'New Chat', accelerator: 'CmdOrCtrl+N', requires: 'always' },
  {
    id: 'session.close',
    label: 'Close Chat',
    accelerator: 'CmdOrCtrl+Shift+W',
    requires: 'session',
  },
  // Three items rather than one "Export…" that asks afterwards: the format *is* the choice,
  // and a menu that opened a picker somewhere else on screen would be putting the question
  // nowhere near the pointer that asked it. No accelerators — three formats cannot share one
  // and none of them is worth a key by itself.
  //
  // What goes *in* the file is a fourth row above those three rather than three more beside
  // them. It is not a format, and pairing it with each one would make six items where the
  // difference between two of them is a phrase at the end of a label. It sits with the
  // formats rather than in a preferences window because it is decided at the moment of
  // exporting, by somebody who knows who the file is for — and the native save sheet, which
  // is where the question really belongs, cannot be given a checkbox of our own.
  {
    id: 'session.export-tools',
    label: 'Include Tool Calls',
    requires: 'always',
    checkbox: true,
  },
  { id: 'session.export-text', label: 'Plain Text…', requires: 'exportable' },
  { id: 'session.export-markdown', label: 'Markdown…', requires: 'exportable' },
  { id: 'session.export-pdf', label: 'PDF…', requires: 'exportable' },
  { id: 'turn.send', label: 'Send', accelerator: 'CmdOrCtrl+Enter', requires: 'sendable' },
  // Writes `/manifest ` into the composer and puts the caret there. The run starts only when the
  // person sends that line (CMD-1, MANIFEST-9), so the item answers nothing and sends nothing.
  { id: 'turn.plan', label: 'Plan and Run…', requires: 'startable' },
  { id: 'turn.cancel', label: 'Cancel Turn', accelerator: 'CmdOrCtrl+.', requires: 'running' },
  // Not Shift+Tab, which the terminal uses: in a text field that key moves focus backwards.
  // Offered while a turn runs, since the mode chosen applies to the rest of it.
  {
    id: 'mode.cycle',
    label: 'Cycle Permission Mode',
    accelerator: 'CmdOrCtrl+Shift+M',
    requires: 'session',
  },
  // `/plan [task]` from a dialog (MODE-12): plan mode is set and, with a task, a turn is sent the
  // task alone. Offered while a turn runs, when the plan waits in the queue for that turn to end.
  // It never chooses bypass: the session menu and `mode.cycle` do (MODE-11).
  // No accelerator, because it asks for the task first.
  { id: 'session.plan', label: 'Plan a Task…', requires: 'session' },
  // No accelerator: Cmd+Z belongs to the text being edited, and this one asks first anyway.
  { id: 'turn.rewind', label: 'Undo Last Turn…', requires: 'rewindable' },
  // Kept on the record and never sent to the model (SESSION-36). Not while a turn runs: the
  // turn holds the record until it ends.
  { id: 'session.note', label: 'Add Note…', requires: 'forkable' },
  // The desktop's /rename for the open chat, as are a row's menu and a right-click. Offered while a
  // turn runs (CMD-34): a name typed then is written when the turn saves.
  { id: 'session.rename', label: 'Rename Chat…', requires: 'session' },
  // The desktop's /status, /cost, /context and /request (CMD-8, CMD-15, CMD-19, TRACE-9). Offered
  // while a turn runs: the bridge answers them from a store the turn writes into, not from the
  // state the turn holds (CMD-8). A status asked mid-turn says the rules are held by the turn.
  { id: 'session.status', label: 'Session Status…', requires: 'session' },
  { id: 'session.cost', label: 'Token Spend…', requires: 'session' },
  { id: 'session.context', label: 'Context Breakdown…', requires: 'session' },
  { id: 'session.request', label: 'Last Request…', requires: 'session' },
  // `bravebot stats` (CLI-37): what every recorded session spent, in tokens. It reads the records
  // and belongs to no open chat, so it is offered with nothing open.
  { id: 'spend.report', label: 'Token Spend Across Chats…', requires: 'always' },
  // `/compact [focus]` (CMD-34). Not while a turn runs, since the turn holds the conversation. No
  // accelerator, because it asks for a focus first.
  { id: 'session.compact', label: 'Compact Conversation…', requires: 'forkable' },
  // `/handoff <next goal>` (SESSION-34, CMD-34). Not while a turn runs, since the brief is written
  // from the conversation as it stands. No accelerator, because it asks for the goal first.
  { id: 'session.handoff', label: 'Hand Off to New Chat…', requires: 'forkable' },
  // `/bg` (BG-2, CMD-34). Not while a turn runs, since the background session resumes the record
  // the turn holds. No accelerator, because it asks to confirm first.
  { id: 'session.background', label: 'Continue in Background…', requires: 'forkable' },
  {
    id: 'view.fold-left',
    label: 'Hide Chat List',
    accelerator: 'CmdOrCtrl+Alt+Left',
    requires: 'always',
  },
  {
    id: 'view.fold-right',
    label: 'Hide Context Panel',
    accelerator: 'CmdOrCtrl+Alt+Right',
    requires: 'always',
  },
  { id: 'view.reset-columns', label: 'Reset Columns', requires: 'always' },
  { id: 'view.find', label: 'Find in Conversation', accelerator: 'CmdOrCtrl+F', requires: 'session' },
  { id: 'view.focus-composer', label: 'Focus Composer', accelerator: 'CmdOrCtrl+L', requires: 'session' },
  // Always available, including with nothing open: the window is painted whether or not there is
  // a session in it, and a person who has just launched the app is exactly who wants to change
  // how it looks. No accelerator — it is not a thing anybody does twice in a sitting, and the
  // shortcuts left are worth more to the folds.
  { id: 'view.theme', label: 'Appearance…', requires: 'always' },
  { id: 'app.about', label: 'About Brave Bot', requires: 'always' },
  // App-wide, and the first time it is turned on a dialog says what it does and does not do.
  { id: 'app.caffeinate', label: 'Keep Computer Awake During Turns', requires: 'always', checkbox: true },
  // The desktop's /sidebar (PANEL-20): unfolds the context column and opens its Choose sections
  // checklist. Needs a session, because the column draws no panels without one.
  { id: 'app.sections', label: 'Choose Sections…', requires: 'session' },
  // The release notes compiled into the agent, shown as plain text. Nothing is fetched.
  { id: 'help.changelog', label: 'Release Notes…', requires: 'always' },
  { id: 'help.doctor', label: 'Run Diagnostics…', requires: 'always' },
  // Opens About, which says what the last check found. It asks nothing of the network: the check
  // is at most hourly and never in front of anything (UPDATE-1, UPDATE-6).
  { id: 'help.update', label: 'Update Status…', requires: 'always' },
  { id: 'help.bug-report', label: 'Report a Bug…', requires: 'always' },
]

const BY_ID = new Map<CommandId, Command>(COMMANDS.map((command) => [command.id, command]))

/** The declaration for one id. Throws, because an unknown id is a typo, not a condition. */
export function command(id: CommandId): Command {
  const found = BY_ID.get(id)
  if (!found) throw new Error(`no such command: ${id}`)
  return found
}

/** Whether a command can be chosen, given what the window is currently doing. */
export function isEnabled(requires: Requires, state: WindowState): boolean {
  switch (requires) {
    case 'always':
      return true
    case 'session':
      return state.hasSession
    case 'running':
      return state.hasSession && state.running
    case 'sendable':
      return state.canSend
    case 'startable':
      return state.canStart
    case 'exportable':
      return state.canExport
    case 'forkable':
      // A fork cuts the conversation the session is holding, and a turn in flight is holding
      // it. The agent refuses one anyway; this is so the menu does not offer what it will
      // refuse.
      return state.hasSession && !state.running
    case 'rewindable':
      return state.canRewind
  }
}

/**
 * Whether a checkbox command is currently on.
 *
 * One command, so this is a `switch` with one case and a `false` for everything else rather
 * than a field on the declaration: a `checked` that a non-checkbox command could carry would
 * be a state with two homes.
 */
export function isChecked(id: CommandId, state: WindowState): boolean {
  if (id === 'session.export-tools') return state.includeTools
  if (id === 'app.caffeinate') return state.caffeinated
  return false
}

/**
 * A window state, or nothing.
 *
 * The renderer is ours, but this value decides whether a menu item can be clicked, and the
 * main process has no other source for it. Nothing is coerced, for the reason `parseLayout`
 * gives next door: a half-understood message is not a state, and guessing at one is how a
 * menu ends up grey during a turn it should be able to cancel.
 *
 * `null` means "leave the menu as it was", which is the safe reading — a bad message can
 * never be the thing that *enables* an item.
 */
export function parseWindowState(value: unknown): WindowState | null {
  if (typeof value !== 'object' || value === null) return null
  const { hasSession, running, canSend, canStart, canExport, includeTools, canRewind, caffeinated, folded } = value as Record<
    string,
    unknown
  >
  if (typeof hasSession !== 'boolean') return null
  if (typeof running !== 'boolean') return null
  if (typeof canSend !== 'boolean') return null
  if (typeof canStart !== 'boolean') return null
  if (typeof canExport !== 'boolean') return null
  if (typeof includeTools !== 'boolean') return null
  if (typeof canRewind !== 'boolean') return null
  if (typeof caffeinated !== 'boolean') return null
  if (typeof folded !== 'object' || folded === null) return null
  const { left, right } = folded as Record<string, unknown>
  if (typeof left !== 'boolean' || typeof right !== 'boolean') return null
  return { hasSession, running, canSend, canStart, canExport, includeTools, canRewind, caffeinated, folded: { left, right } }
}

/**
 * What a command is called right now.
 *
 * The two fold commands are the only ones that rename themselves, and they follow the
 * convention the fold buttons in the transcript header already use: the label says what
 * pressing it will do, not what the column currently is. A label that read "Session list"
 * and left the reader to infer the direction would be a state announced twice.
 */
export function menuLabel(item: Command, state: WindowState): string {
  if (item.id === 'view.fold-left') {
    return state.folded.left ? 'Show Chat List' : 'Hide Chat List'
  }
  if (item.id === 'view.fold-right') {
    return state.folded.right ? 'Show Context Panel' : 'Hide Context Panel'
  }
  return item.label
}

// ------------------------------------------------------------------ context menus

/**
 * The kinds of thing that have a menu of their own when right-clicked.
 *
 * A closed union rather than a free string, because this is what the renderer is allowed to
 * say when it asks for a popup, and the main process builds the menu from it.
 */
export type ContextTarget = 'session' | 'session-background' | 'entry' | 'entry-user' | 'entry-user-rewindable' | 'directory'

export type ContextCommandId =
  /** Start a session in a project the main process named, from File > Open Recent. */
  | 'session.new-here'
  | 'context.session.open'
  | 'context.session.close'
  | 'context.session.copy-path'
  | 'context.session.rename'
  | 'context.session.stop-background'
  | 'context.entry.copy'
  | 'context.entry.fork'
  | 'context.entry.rewind'

/**
 * What appears on a right-click, decided here and built in the main process.
 *
 * The labels are compiled in. The renderer says *which kind of thing* was clicked and
 * *which one*, and nothing else — no path, no transcript text, no diff line. That matters
 * more here than anywhere else in the app: a transcript can hold content the agent read off
 * disk, and a native menu whose label came from that content, pointing at a path that came
 * from it too, is exactly the injection this whole program is arranged to prevent. So the
 * renderer cannot put a word on screen through this channel even if something has convinced
 * it to try.
 *
 * Note what an entry offers: copying, and nothing else. A confirm card, a command about to
 * be run and a quarantined blob all get the same one item as a plain message. Approving is
 * not on a context menu for the same reason it is not on an accelerator.
 *
 * A prompt the user typed offers one thing more, because it is the one row in a transcript that
 * came from the person reading it: forking. That is not an exception to the rule above. Forking
 * decides nothing — it opens a session holding what was said before that point and puts the
 * prompt in a composer to be edited — and every question the new session raises is still asked
 * in its transcript, beside the evidence. The renderer says a prompt was clicked; it still
 * cannot say what the menu reads.
 *
 * A prompt whose turn the session can still be put back to before is a kind of its own, so the
 * menu holds a rewind only where one exists. Rewinding decides nothing either: it asks first, in
 * a dialog naming every file it puts back.
 *
 * A chat a background process holds is a kind of its own too (BG-11). It offers no Open, because
 * the bridge refuses to open it while the process runs, and no Close Chat, because nothing of it
 * is open here. It offers Stop Background Session, which ends the process as `bravebot sessions
 * stop` does and keeps the record, so the chat opens again afterwards.
 */
export const CONTEXT: Record<
  ContextTarget,
  readonly { id: ContextCommandId; label: string; requires?: Requires }[]
> = {
  // Not right-clickable: a directory reference only ever arrives from File > Open Recent,
  // which builds its own items. It is here so the union is total.
  directory: [],
  session: [
    { id: 'context.session.open', label: 'Open' },
    { id: 'context.session.close', label: 'Close Chat' },
    { id: 'context.session.copy-path', label: 'Copy Project Path' },
    { id: 'context.session.rename', label: 'Rename…' },
  ],
  // No Rename: the background process holds the record, so the bridge refuses it (BG-11).
  'session-background': [
    { id: 'context.session.copy-path', label: 'Copy Project Path' },
    { id: 'context.session.stop-background', label: 'Stop Background Session' },
  ],
  entry: [{ id: 'context.entry.copy', label: 'Copy' }],
  'entry-user': [
    { id: 'context.entry.copy', label: 'Copy' },
    { id: 'context.entry.fork', label: 'Fork From Here…', requires: 'forkable' },
  ],
  'entry-user-rewindable': [
    { id: 'context.entry.copy', label: 'Copy' },
    { id: 'context.entry.fork', label: 'Fork From Here…', requires: 'forkable' },
    { id: 'context.entry.rewind', label: 'Rewind to Before This…', requires: 'rewindable' },
  ],
}

/** Which thing was clicked. An identifier and a kind; never anything renderable. */
export interface ContextRef {
  target: ContextTarget
  id: string
}

export function parseContextRef(value: unknown): ContextRef | null {
  if (typeof value !== 'object' || value === null) return null
  const { target, id } = value as Record<string, unknown>
  // Checked against the table rather than against a list written out again here, so a target
  // added above cannot be one the boundary quietly refuses.
  if (typeof target !== 'string' || !isContextTarget(target)) return null
  if (typeof id !== 'string' || id.length === 0) return null
  return { target, id }
}

function isContextTarget(value: string): value is ContextTarget {
  return Object.hasOwn(CONTEXT, value)
}
