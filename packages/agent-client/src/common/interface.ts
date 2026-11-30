import type { ViewState } from './view.js'
import type { JsonValue, SessionViewCapability, Status } from './wire.js'

/** What the runtime says about itself. The state-directory path `agent.info` carries is dropped. */
export interface TargetInfo {
  build: string | null
  version: string | null
  configured: boolean
  defaultModel: string | null
  sessionView: SessionViewCapability
  /** Whether the runtime names what a cancel is for, so a late cancel cannot stop a later turn. */
  actionTargets: boolean
  /** Whether `listSessions` and `openSession` work on this target. */
  sessionList: boolean
}

/** One session a target can list. What it shows is the target's own account, not a reading of row content. */
export interface SessionSummary {
  id: string
  /** The id of a workspace from `workspaces()`. */
  workspace: string
  /** The text the person first sent, or null before they sent any. */
  firstPrompt: string | null
  status: Status
  /** Whether a question is waiting for an answer. */
  waiting: boolean
  /** Whether the session's view has ended. */
  ended: boolean
}

export interface SendResult {
  /** The turn number the bridge accepted the prompt as. Completion is reported by the view. */
  turn: number
  /** What a cancel names to stop this turn. Unlike `turn`, it is never reused, so it stays exact after a rewind. 0 from a runtime that reports no targets. */
  target: number
}

/** What the host recorded under a message id. It says whether a turn started, not how it ended. */
export type MessageStatus =
  | { state: 'accepted'; turn: number; target: number }
  | { state: 'refused'; error: { code: string; message: string } }
  | { state: 'not_received' }

export interface CancelResult {
  /**
   * Whether the bridge stopped the named turn. `false` means the turn had already ended or another
   * had begun, and nothing was stopped. `null` means the cancel named nothing and stopped whatever
   * was running, because the runtime cannot name a target, the view had ended, or a send was unanswered.
   */
  cancelled: boolean | null
}

/**
 * What a close request established. The view is detached, which says nothing about the worker
 * having stopped or the session record having been saved; both stay unknown.
 */
export interface CloseOutcome {
  viewDetached: boolean
  workerTerminated: 'unknown'
  saved: 'unknown'
}

/** One answer to an `ask` question, in the bridge's existing shape. `null` declines. */
export type AskAnswer = { typed: string } | { chosen: number[] } | null

/** A listener may be async; a thrown error or rejection is reported and goes no further. */
export type ViewListener = (view: ViewState) => void

/** One fresh session with a view. Every method addresses exactly this session. */
export interface AgentSession {
  readonly id: string
  /** The latest view. Replaced, never mutated, so a held value stays consistent. */
  readonly view: ViewState
  /** The startup trust question as the bridge sent it, or null if none was asked or it has been answered. Opaque. */
  readonly startupTrust: JsonValue | null
  /**
   * The paired devices watching the session, by the names the person gave them, as the host last
   * said; listeners are called when it changes. A yes to a question that `asksAboutDevices` may name
   * them. Empty for a device's session, which the host does not tell.
   */
  readonly devices: readonly string[]
  /** Called on every change, including when the view ends. Returns an unsubscribe function. */
  subscribe(listener: ViewListener): () => void
  /**
   * Answer the startup trust question. Never sent unless a caller asks; never remembered. A yes may
   * name devices from `devices`, which go on seeing the session the yes widens; the default names
   * none, so each is stopped. The names are sent as given; the host passes over one that is not
   * watching when it takes the answer, and a no keeps none (HOST-15).
   */
  answerTrust(trusted: boolean, devices?: readonly string[]): Promise<void>
  /** A failure that may have reached the bridge is an `UnknownSendError` naming the message id it was sent under. */
  send(text: string): Promise<SendResult>
  /**
   * What the host recorded for a send under `messageId`. A failure, `no_such_session` included,
   * leaves the send's outcome unknown, never not sent. A `refused` answer with the code `internal` is the
   * recorded `internal` failure, so the turn may have partly run.
   */
  messageStatus(messageId: string): Promise<MessageStatus>
  /**
   * Send `text` again under `messageId`. Refused locally with `StaleActionError` unless this session's
   * latest lookup of the id answered `not_received`, and each such answer allows one resend. The text
   * must be what was first sent; the host has no record of the id, so it does not check the text. A handle on a
   * restarted host can name another session, so compare the host's instance before attaching.
   */
  resend(messageId: string, text: string): Promise<SendResult>
  /**
   * Approve or reject the displayed `confirm`, `run` (once, never remembered) or `fetch` question.
   * A second reply to a request while the first is being sent is refused locally. An approval of a
   * question that `asksAboutDevices` may name devices from `devices`, which go on seeing the session
   * it widens; the default names none. The names are sent as given; the host passes over one that
   * is not watching when it takes the answer, and names given with a rejection, or for a question
   * that does not ask about devices, have no effect (HOST-15).
   */
  decide(request: number, decision: 'approve' | 'reject', devices?: readonly string[]): Promise<void>
  /** Answer the displayed `ask` question. */
  answer(request: number, answers: AskAnswer[]): Promise<void>
  /**
   * Ask the bridge to cancel a turn, which also refuses a pending question. `target` is the one a
   * `SendResult` or the view reported; without it the turn on screen is named. A runtime that cannot name
   * a target refuses one with `UnsupportedError` rather than stop something else. The view reports the outcome.
   */
  cancel(target?: number): Promise<CancelResult>
  close(): Promise<CloseOutcome>
}

export interface AgentClient {
  /** Describe the runtime. Rejects with `CapabilityError` if it lacks session view version 1. */
  describe(): Promise<TargetInfo>
  /** The workspaces this client may open, by id. Paths are never exposed. */
  workspaces(): readonly { id: string; name: string }[]
  /** Open a fresh session in a configured workspace. An unknown id is refused without sending. */
  createSession(options: { workspace: string }): Promise<AgentSession>
  /** The target's sessions, newest first. Rejects with `UnsupportedError` unless `describe()` reports `sessionList`. */
  listSessions(): Promise<readonly SessionSummary[]>
  /** The listed session with this id. Rejects with `UnsupportedError` unless `describe()` reports `sessionList`. */
  openSession(id: string): Promise<AgentSession>
  /** The host's run and the sessions it holds. A runtime that is not a host refuses it. */
  instance(): Promise<InstanceInfo>
  /**
   * Join a session the host holds, whether or not another client is attached to it, and start its
   * view from the snapshot the host sends. A session this client holds is refused without sending.
   */
  attach(session: string): Promise<AgentSession>
}

/** One session a host holds, as `instance.info` lists it. */
export interface HeldSession {
  session: string
  state: 'open' | 'closing' | 'closed'
  working: boolean
  /** Whether this connection is attached to it. */
  attached: boolean
}

export interface InstanceInfo {
  /** Names this run of the host. A different value means the host restarted and its sessions are gone. */
  instance: string
  sessions: readonly HeldSession[]
  /** The answers the person allowed this connection to give. They grant nothing. */
  answers: readonly AnswerKind[]
}

/** A kind of answer a connection may be allowed to give. */
export type AnswerKind = 'confirm' | 'run' | 'fetch' | 'ask' | 'trust'
