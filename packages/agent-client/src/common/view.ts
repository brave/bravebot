import type { Pending, Row, Status } from './wire.js'

export type ViewEndReason = 'detached' | 'sequence_gap' | 'protocol_error' | 'connection_lost'

export interface ViewEnd {
  reason: ViewEndReason
  detail: string
}

/**
 * What the client holds of one session's view: the rows it was sent and the last status fields.
 *
 * It is a copy of what the Rust client holds. Busy state, approval state and row content are never
 * derived here; a view that has `ended` is the last state received and is not recovered. A view
 * that is `resyncing` is the last state received before a missed update, until a snapshot replaces
 * it.
 */
export interface ViewState {
  readonly sequence: number
  readonly turn: number
  /** What a cancel names to stop the turn on screen. */
  readonly target: number
  readonly status: Status
  readonly pending: Pending | null
  /** In the order each row first appeared. */
  readonly rows: readonly Row[]
  /** How many rows before the first in `rows` are not held. */
  readonly omitted: number
  /** The host client that acted last, by the name the person gave it; null where none has. */
  readonly actor: string | null
  /** Whether an update was missed and a snapshot has been asked for. */
  readonly resyncing: boolean
  readonly ended: ViewEnd | null
  /**
   * What went past this connection's ceiling, in the host's words, where the host stopped the
   * connection for this session, and none otherwise. A host never stops a client it did not limit,
   * so the desktop and the host test client do not see it set. The host's approval ends it.
   */
  readonly stopped?: readonly string[] | null
}
