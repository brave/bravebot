/**
 * The wire contract of `bravebot-rpc` that this client depends on.
 *
 * The shapes mirror `crates/view-wire/src/lib.rs`. `test-fixtures/wire-contract.json` is written
 * from the Rust types by a test in `crates/ui-bridge/src/view.rs`, and `tests/wire.test.ts`
 * compares these constants and the decoders against it, so a variant added in Rust fails a test
 * here rather than going unnoticed.
 */

import { ProtocolError } from './errors.js'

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
/** Kept for `mobile/src/__tests__/support/builders.ts`, which types an approval row's kind with it. */
export type SupportedApproval = (typeof SUPPORTED_APPROVALS)[number]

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

/** The initial view (sequence 0) or one patch: replace the listed rows and every status field. */
export interface ViewUpdate {
  sequence: number
  turn: number
  /** What a cancel names to stop the turn on screen. It is never reused, unlike a turn number. */
  target: number
  status: Status
  pending: Pending | null
  rows: Row[]
  /** How many rows, from the first, the runtime no longer keeps. Absent from an older runtime. */
  omitted?: number
  /**
   * The name the person gave the host's client that sent the last send, answer, trust answer or
   * cancel that took effect. Null before any client has acted and after a question was refused because the clients
   * that could answer it left. Absent from a runtime that is not a host.
   */
  actor?: string | null
}

/** A `session.view.snapshot`: the whole view at one sequence, with its most recent rows. */
export interface ViewSnapshot extends ViewUpdate {
  /** How many rows before the first in `rows` the snapshot leaves out. */
  omitted: number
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

export interface BridgeEvent {
  event: string
  session: string | null
  data: unknown
}

export type Incoming =
  | { type: 'event'; event: BridgeEvent }
  | { type: 'response'; id: number; result: { ok: unknown } | { error: { code: string; message: string } } }

function isObject(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
}

function isCount(value: unknown): value is number {
  return typeof value === 'number' && Number.isSafeInteger(value) && value >= 0
}

function oneOf<T extends string>(allowed: readonly T[], value: unknown, what: string): T {
  if (typeof value !== 'string' || !(allowed as readonly string[]).includes(value)) {
    throw new ProtocolError(`${what} is not a known value`)
  }
  return value as T
}

/** Read one line already parsed as JSON into an event or a response. */
export function decodeIncoming(value: unknown): Incoming {
  if (!isObject(value)) throw new ProtocolError('a message must be an object')
  if (typeof value.event === 'string') {
    const session = value.session
    if (session !== undefined && typeof session !== 'string') throw new ProtocolError('an event session must be a string')
    return { type: 'event', event: { event: value.event, session: session ?? null, data: value.data } }
  }
  const id = value.id
  if (!isCount(id)) throw new ProtocolError('a response needs a numeric id')
  if ('error' in value) {
    const failure = value.error
    if (!isObject(failure) || typeof failure.code !== 'string' || typeof failure.message !== 'string') {
      throw new ProtocolError('an error response needs a code and message')
    }
    return { type: 'response', id, result: { error: { code: failure.code, message: failure.message } } }
  }
  if (!('ok' in value)) throw new ProtocolError('a response carries ok or error')
  return { type: 'response', id, result: { ok: value.ok } }
}

function decodeRow(value: unknown): Row {
  if (!isObject(value)) throw new ProtocolError('a row must be an object')
  if (!isCount(value.id) || !isCount(value.turn)) throw new ProtocolError('a row needs numeric id and turn')
  if (value.event !== null && typeof value.event !== 'string') throw new ProtocolError('a row event is a string or null')
  if (typeof value.resolved !== 'boolean') throw new ProtocolError('a row needs a resolved flag')
  if (!('data' in value)) throw new ProtocolError('a row needs data')
  return {
    id: value.id,
    turn: value.turn,
    kind: oneOf(ROW_KINDS, value.kind, 'a row kind'),
    event: value.event,
    data: value.data as JsonValue,
    resolved: value.resolved,
  }
}

function decodeFlag(value: unknown): boolean {
  if (typeof value !== 'boolean') throw new ProtocolError('pending.asksAboutDevices must be a boolean')
  return value
}

function decodePending(value: unknown): Pending | null {
  if (value === null) return null
  if (!isObject(value)) throw new ProtocolError('pending must be an object or null')
  if (!isCount(value.row) || !isCount(value.request)) throw new ProtocolError('pending needs numeric row and request')
  if (typeof value.kind !== 'string' || typeof value.supported !== 'boolean' || !('data' in value)) {
    throw new ProtocolError('pending needs kind, supported and data')
  }
  return {
    row: value.row,
    request: value.request,
    kind: value.kind,
    supported: value.supported,
    data: value.data as JsonValue,
    // Only where the host said so, so a view from a runtime that does not decodes as before.
    ...(value.asksAboutDevices === undefined ? {} : { asksAboutDevices: decodeFlag(value.asksAboutDevices) }),
  }
}

/** Read `session.view.initial` or `session.view.update` data. */
export function decodeUpdate(value: unknown): ViewUpdate {
  if (!isObject(value)) throw new ProtocolError('a view update must be an object')
  // A runtime that does not advertise action targets sends none; 0 is the idle target.
  const target = value.target === undefined ? 0 : value.target
  if (!isCount(value.sequence) || !isCount(value.turn) || !isCount(target)) {
    throw new ProtocolError('a view update needs numeric sequence and turn, and a numeric target if it has one')
  }
  if (value.omitted !== undefined && !isCount(value.omitted)) throw new ProtocolError('a view update needs a numeric omitted count if it has one')
  if (value.actor !== undefined && value.actor !== null && typeof value.actor !== 'string') {
    throw new ProtocolError('a view update needs a string or null actor if it has one')
  }
  if (!Array.isArray(value.rows)) throw new ProtocolError('a view update needs rows')
  return {
    sequence: value.sequence,
    turn: value.turn,
    target,
    status: oneOf(STATUSES, value.status, 'a status'),
    pending: decodePending(value.pending),
    rows: value.rows.map(decodeRow),
    ...(value.omitted === undefined ? {} : { omitted: value.omitted }),
    ...(value.actor === undefined ? {} : { actor: value.actor }),
  }
}

/** Read `session.view.snapshot` data. */
export function decodeSnapshot(value: unknown): ViewSnapshot {
  const update = decodeUpdate(value)
  const omitted = (value as Record<string, unknown>).omitted
  if (!isCount(omitted)) throw new ProtocolError('a view snapshot needs a numeric omitted count')
  return { ...update, omitted }
}

/**
 * Whether the runtime promises exact action targets: question numbers that last the session, a
 * cancel that names its target, and a trust answer taken once (RPCVIEW-6). Absent, an older runtime
 * numbers questions per turn and cancels whatever is running, and the client claims no more.
 */
export function readActionTargets(info: unknown): boolean {
  if (!isObject(info) || !isObject(info.capabilities)) return false
  const targets = info.capabilities.actionTargets
  return (
    isObject(targets) &&
    targets.version === 1 &&
    targets.questionIds === 'session' &&
    targets.cancel === 'expected_target' &&
    targets.trust === 'once'
  )
}

/** The capability the runtime advertises, or null when it is absent or is not version 1 of this contract. */
export function readSessionViewCapability(info: unknown): SessionViewCapability | null {
  if (!isObject(info) || !isObject(info.capabilities)) return null
  const view = info.capabilities.sessionView
  if (!isObject(view)) return null
  if (view.version !== SESSION_VIEW_VERSION || view.start !== SESSION_VIEW_START || view.scope !== 'fresh_session') return null
  if (!Array.isArray(view.approvals)) return null
  const read: SessionViewCapability = {
    version: 1,
    start: SESSION_VIEW_START,
    scope: 'fresh_session',
    approvals: view.approvals.filter((kind): kind is string => typeof kind === 'string'),
  }
  if (view.resync === SESSION_VIEW_RESYNC && isCount(view.retainedRows)) return { ...read, resync: SESSION_VIEW_RESYNC, retainedRows: view.retainedRows }
  // A runtime from before snapshots says it cannot reconnect a view.
  return view.reconnect === false ? read : null
}
