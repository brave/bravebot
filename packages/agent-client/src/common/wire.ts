/**
 * The shapes of the wire contract of `bravebot-rpc` that a caller of this client sees: a row, the
 * question on screen, the status and the capability. The Rust client of `crates/session-client`
 * reads and applies them, and `test-fixtures/wire-contract.json`, which a test in
 * `crates/ui-bridge/src/view.rs` writes from the Rust types, is what `tests/wire.test.ts`
 * compares these enumerations with, so a variant added in Rust fails a test here rather than going
 * unnoticed.
 */

export type JsonValue = null | boolean | number | string | JsonValue[] | { [key: string]: JsonValue }

export const SESSION_VIEW_VERSION = 1
export const SESSION_VIEW_START = 'session.view.start'
/** The method that asks for a new snapshot of a session's view. */
export const SESSION_VIEW_RESYNC = 'session.view.resync'

export const STATUSES = [
  'awaiting_trust',
  'idle',
  'running',
  'waiting',
  'completed',
  'failed',
  'cancelled',
  'detached',
] as const
export type Status = (typeof STATUSES)[number]

export const ROW_KINDS = ['prompt', 'narration', 'quarantined', 'approval', 'reply', 'error', 'activity'] as const
export type RowKind = (typeof ROW_KINDS)[number]

/** Approval kinds the runtime marks supported. Mirrors `Pending::supported` in Rust. */
export const SUPPORTED_APPROVALS = ['confirm', 'run', 'fetch', 'ask'] as const

/** One transcript row. `data` is the bridge's payload for the event, labels included, untouched. */
export interface Row {
  id: number
  turn: number
  kind: RowKind
  event: string | null
  data: JsonValue
  resolved: boolean
}

/** The question on screen. `kind` may be one this client cannot answer; `supported` says so. */
export interface Pending {
  row: number
  request: number
  kind: string
  supported: boolean
  data: JsonValue
  /**
   * Whether a yes to this question would stop the paired devices watching the session, which the
   * answer may then name from the session's `devices` to let them go on seeing it. The host says so
   * only to a client that is no device; absent is no.
   */
  asksAboutDevices?: boolean
}

export interface SessionViewCapability {
  version: 1
  start: typeof SESSION_VIEW_START
  scope: 'fresh_session'
  approvals: string[]
  /** Present when the runtime sends a new snapshot on request. An older runtime has none. */
  resync?: typeof SESSION_VIEW_RESYNC
  /** How many of the most recent rows a snapshot holds, present with `resync`. */
  retainedRows?: number
}
