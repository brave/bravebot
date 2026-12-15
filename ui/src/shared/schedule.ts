/** What the bridge answers for `schedule.command`, and sends as `schedule.ran` when a run-now ends. */
export interface ScheduleAnswer {
  /** Each line already has its control characters pictured by the bridge. */
  lines: string[]
  /** True when the command ended in a refusal or a failure, as the shared command reported its outcome; it is not worked out from the text of a line. The renderer draws such an answer as an error note. */
  refused: boolean
  /** True for run-now: the answer is the one-line notice that the run started, and the result follows as `schedule.ran`. */
  running: boolean
}

/** How one firing of a schedule entry ended, classified by the Rust schedule crate. */
export type ScheduleOutcome = 'reported' | 'quiet' | 'failed' | 'refused' | 'skipped'

/** Permission mode stored on a schedule entry. */
export type ScheduleMode = 'read' | 'accept-edits' | 'bypass'

/** One recorded firing in an entry's recent history. */
export interface ScheduleRun {
  when: number
  whenText: string
  outcome: ScheduleOutcome
  status: number | null
  durationMs: number
  durationText: string
  session: string | null
}

/** One stored schedule entry returned by `schedule.list`. */
export interface ScheduleEntry {
  id: string
  cron: string
  scheduler: string
  directory: string
  mode: ScheduleMode
  destination: string | null
  quiet: boolean
  prompt: string
  paused: boolean
  failing: boolean
  consecutiveFailures: number
  pending: string[] | null
  recent: ScheduleRun[]
}

/** The answer to `schedule.list`, `schedule.pause`, `schedule.resume` and `schedule.clear`. */
export interface ScheduleList {
  state: string
  writable: boolean
  schedules: ScheduleEntry[]
}

/** The payload of the global `schedule.finished` event emitted when `schedule.run` completes. */
export interface ScheduleFinished {
  id: string
  lines: string[]
  refused: boolean
}

const OUTCOMES: ReadonlySet<string> = new Set(['reported', 'quiet', 'failed', 'refused', 'skipped'])
const MODES: ReadonlySet<string> = new Set(['read', 'accept-edits', 'bypass'])

const isRecord = (value: unknown): value is Record<string, unknown> =>
  typeof value === 'object' && value !== null && !Array.isArray(value)

const isString = (value: unknown): value is string => typeof value === 'string'
const isNullableString = (value: unknown): value is string | null => value === null || typeof value === 'string'
const isNonNegInt = (value: unknown): value is number => typeof value === 'number' && Number.isInteger(value) && value >= 0

const isNullableInt = (value: unknown): value is number | null =>
  value === null || (typeof value === 'number' && Number.isInteger(value))

function parseRun(raw: unknown): ScheduleRun | null {
  if (!isRecord(raw)) return null
  if (
    !isNonNegInt(raw.when)
    || !isString(raw.whenText)
    || !isString(raw.outcome) || !OUTCOMES.has(raw.outcome)
    || !isNullableInt(raw.status)
    || !isNonNegInt(raw.durationMs)
    || !isString(raw.durationText)
    || !isNullableString(raw.session)
  ) return null
  return {
    when: raw.when,
    whenText: raw.whenText,
    outcome: raw.outcome as ScheduleOutcome,
    status: raw.status,
    durationMs: raw.durationMs,
    durationText: raw.durationText,
    session: raw.session,
  }
}

function parseEntry(raw: unknown): ScheduleEntry | null {
  if (!isRecord(raw)) return null
  if (
    !isString(raw.id) || raw.id === ''
    || !isString(raw.cron)
    || !isString(raw.scheduler)
    || !isString(raw.directory)
    || !isString(raw.mode) || !MODES.has(raw.mode)
    || !isNullableString(raw.destination)
    || typeof raw.quiet !== 'boolean'
    || !isString(raw.prompt)
    || typeof raw.paused !== 'boolean'
    || typeof raw.failing !== 'boolean'
    || !isNonNegInt(raw.consecutiveFailures)
    || !Array.isArray(raw.recent)
  ) return null
  let pending: string[] | null = null
  if (raw.pending !== null) {
    if (!Array.isArray(raw.pending) || !raw.pending.every(isString)) return null
    pending = raw.pending
  }
  const recent: ScheduleRun[] = []
  for (const item of raw.recent) {
    const parsed = parseRun(item)
    if (!parsed) return null
    recent.push(parsed)
  }
  return {
    id: raw.id,
    cron: raw.cron,
    scheduler: raw.scheduler,
    directory: raw.directory,
    mode: raw.mode as ScheduleMode,
    destination: raw.destination,
    quiet: raw.quiet,
    prompt: raw.prompt,
    paused: raw.paused,
    failing: raw.failing,
    consecutiveFailures: raw.consecutiveFailures,
    pending,
    recent,
  }
}

/** Validate a `schedule.list` payload; returns null if any field is malformed. */
export function parseScheduleList(raw: unknown): ScheduleList | null {
  if (!isRecord(raw)) return null
  if (!isString(raw.state) || typeof raw.writable !== 'boolean' || !Array.isArray(raw.schedules)) return null
  const schedules: ScheduleEntry[] = []
  for (const item of raw.schedules) {
    const parsed = parseEntry(item)
    if (!parsed) return null
    schedules.push(parsed)
  }
  return { state: raw.state, writable: raw.writable, schedules }
}

/** Validate a `schedule.finished` bridge event payload. */
export function parseScheduleFinished(raw: unknown): ScheduleFinished | null {
  if (!isRecord(raw)) return null
  if (
    !isString(raw.id) || raw.id === ''
    || !Array.isArray(raw.lines) || !raw.lines.every(isString)
    || typeof raw.refused !== 'boolean'
  ) return null
  return { id: raw.id, lines: raw.lines, refused: raw.refused }
}

/**
 * The argument of a line that is `/schedule` or `/schedule <argument>`, or null for any other line.
 *
 * Applied only to the text a person typed into the composer (CMD-1). A prompt from the queue of
 * another kind, a template, a file or the model's output never goes through it. A longer word such
 * as `/scheduled` is a prompt, as it is in the terminal.
 */
export function scheduleArgument(line: string): string | null {
  const rest = line.trim()
  if (rest === '/schedule') return ''
  if (!rest.startsWith('/schedule ')) return null
  return rest.slice('/schedule '.length).trim()
}
