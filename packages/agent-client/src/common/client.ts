import type { WasmClient, WasmSession } from '../../session-core/bravebot_session_wasm.js'
import type { Deadlines, LineSink } from './connection.js'
import { CapabilityError, ConnectionLostError, JoinRefusedError, ProtocolError, RpcError, UnknownSendError, UnsupportedError } from './errors.js'
import { core } from './glue.js'
import { describeThrown, isolate } from './isolate.js'
import type { AgentClient, AgentSession, AskAnswer, CancelResult, CloseOutcome, InstanceInfo, MessageStatus, SendResult, SessionSummary, TargetInfo, ViewListener } from './interface.js'
import type { JsonValue } from './wire.js'
import type { ViewState } from './view.js'

/** A refusal made here, without sending, because the displayed question no longer matches. */
export class StaleActionError extends Error {
  constructor(message: string) {
    super(message)
    this.name = 'StaleActionError'
  }
}

/** A workspace a client may open: the id and name are shown, the directory stays inside the client. */
export interface Workspace {
  id: string
  name: string
  directory: string
}

/**
 * The text as UTF-8 bytes, which the Rust client reads. The common code runs with no Node or DOM
 * globals, so it has no `TextEncoder` to rely on. A lone surrogate, which has no encoding, becomes
 * U+FFFD, as it does in `TextEncoder`.
 */
export function utf8(text: string): Uint8Array {
  // At most three bytes for each UTF-16 unit: a pair of units is four bytes.
  const bytes = new Uint8Array(text.length * 3)
  let length = 0
  for (let at = 0; at < text.length; at++) {
    let point = text.charCodeAt(at)
    if (point >= 0xd800 && point <= 0xdbff && at + 1 < text.length) {
      const low = text.charCodeAt(at + 1)
      if (low >= 0xdc00 && low <= 0xdfff) {
        point = 0x10000 + ((point - 0xd800) << 10) + (low - 0xdc00)
        at++
      }
    }
    if (point >= 0xd800 && point <= 0xdfff) point = 0xfffd
    if (point < 0x80) {
      bytes[length++] = point
    } else if (point < 0x800) {
      bytes[length++] = 0xc0 | (point >> 6)
      bytes[length++] = 0x80 | (point & 0x3f)
    } else if (point < 0x10000) {
      bytes[length++] = 0xe0 | (point >> 12)
      bytes[length++] = 0x80 | ((point >> 6) & 0x3f)
      bytes[length++] = 0x80 | (point & 0x3f)
    } else {
      bytes[length++] = 0xf0 | (point >> 18)
      bytes[length++] = 0x80 | ((point >> 12) & 0x3f)
      bytes[length++] = 0x80 | ((point >> 6) & 0x3f)
      bytes[length++] = 0x80 | (point & 0x3f)
    }
  }
  return bytes.subarray(0, length)
}

/** What a failure of the Rust client carries: the properties the module sets on its `Error`. */
interface Failure extends Error {
  code?: string
  outcome?: 'rejected' | 'unknown'
  reason?: string
  messageId?: string
}

/** Whether the module trapped, as it does where the Rust client panicked: it cannot be called again. */
function trapped(error: unknown): boolean {
  return error instanceof Error && error.name === 'RuntimeError'
}

/** The failure the Rust client gave, as one of this package's own error classes. */
function convert(error: unknown): Error {
  if (!(error instanceof Error)) return new ProtocolError(describeThrown('the session client failed', error))
  const failure = error as Failure
  const code = failure.code ?? 'internal'
  const outcome = failure.outcome ?? 'unknown'
  switch (error.name) {
    case 'RpcError':
      return new RpcError(code, error.message, outcome, failure.reason)
    case 'JoinRefusedError':
      return new JoinRefusedError(error.message, failure.reason ?? 'past_ceiling')
    case 'ConnectionLostError':
      return new ConnectionLostError(error.message)
    case 'UnknownSendError':
      return new UnknownSendError(failure.messageId ?? '', new RpcError(code, error.message, 'unknown'))
    case 'CapabilityError':
      return new CapabilityError(error.message)
    case 'UnsupportedError':
      return new UnsupportedError(error.message)
    case 'StaleActionError':
      return new StaleActionError(error.message)
    default:
      return new ProtocolError(error.message)
  }
}

/** What a session needs of the client that made it. */
interface Guard {
  /** Whether the module trapped, after which it is not called again. */
  dead(): boolean
  /** The session has ended, so the client no longer needs to keep it. */
  done(session: Session): void
  /** Runs a call that gives a promise, and settles with what it gives, read, or with the failure as an error. */
  call<T>(run: () => Promise<unknown>, read: (value: unknown) => T): Promise<T>
  /** Runs a call that gives its result at once. */
  sync<T>(run: () => T): T
  report(message: string): void
}

function parse<T>(value: unknown): T {
  return JSON.parse(value as string) as T
}

/** One session, whose view and calls are the Rust client's. The view is read when it is asked for. */
class Session implements AgentSession {
  readonly id: string
  readonly #core: WasmSession
  readonly #guard: Guard
  readonly #listeners = new Set<ViewListener>()
  /** What the module last gave, or undefined where it has changed since. */
  #view: ViewState | null | undefined
  /** The last view read, kept when the module changes it so the view can end where it was if the module is lost. */
  #last: ViewState | null = null
  readonly #subscription: number
  #released = false
  /** The startup question and the devices as last read, kept so they can still be read once the module is lost. */
  #trust: JsonValue | null = null
  #watching: readonly string[] = []

  constructor(session: WasmSession, guard: Guard) {
    this.#core = session
    this.#guard = guard
    this.id = guard.sync(() => session.id())
    // One subscription for this session, whatever the number of listeners: the listeners are told
    // from here, so one that is let go of is not told again.
    this.#subscription = guard.sync(() => session.subscribe(() => this.#changed()))
    this.#read()
    this.#remember()
  }

  #ended(): boolean {
    try {
      return this.#guard.sync(() => this.#core.ended()) as boolean
    } catch {
      return false
    }
  }

  /**
   * Lets go of what the module keeps for this session: its subscription and the function behind it.
   * The view, the startup question and the devices stay readable as they were. Done once, a turn
   * after the change that ended the session, since the module is calling this session's listener
   * when it ends.
   */
  #release(): void {
    if (this.#released) return
    this.#released = true
    void Promise.resolve().then(() => {
      if (!this.#guard.dead()) {
        try {
          this.#guard.sync(() => this.#core.unsubscribe(this.#subscription))
        } catch {
          // A client that was lost in the meantime has nothing left to let go of.
        }
      }
      this.#guard.done(this)
    })
  }

  get view(): ViewState {
    const view = this.#read()
    if (view === null) throw new ProtocolError('the view has not started')
    return view
  }

  get startupTrust(): JsonValue | null {
    if (this.#guard.dead()) return this.#trust
    this.#remember()
    return this.#trust
  }

  get devices(): readonly string[] {
    if (this.#guard.dead()) return this.#watching
    this.#remember()
    return this.#watching
  }

  /** Reads the startup question and the devices from the module and keeps them. */
  #remember(): void {
    const text = this.#guard.sync(() => this.#core.startupTrust()) as string | null | undefined
    this.#trust = text === null || text === undefined ? null : parse<JsonValue>(text)
    this.#watching = parse<string[]>(this.#guard.sync(() => this.#core.devices()))
  }

  subscribe(listener: ViewListener): () => void {
    this.#listeners.add(listener)
    return () => {
      this.#listeners.delete(listener)
    }
  }

  answerTrust(trusted: boolean, devices: readonly string[] = []): Promise<void> {
    return this.#guard.call(() => this.#core.answerTrust(trusted, JSON.stringify(devices)), () => undefined)
  }

  send(text: string): Promise<SendResult> {
    return this.#guard.call(() => this.#core.send(text), parse<SendResult>)
  }

  messageStatus(messageId: string): Promise<MessageStatus> {
    return this.#guard.call(() => this.#core.messageStatus(messageId), parse<MessageStatus>)
  }

  resend(messageId: string, text: string): Promise<SendResult> {
    return this.#guard.call(() => this.#core.resend(messageId, text), parse<SendResult>)
  }

  decide(request: number, decision: 'approve' | 'reject', devices: readonly string[] = []): Promise<void> {
    return this.#guard.call(() => this.#core.decide(request, decision, JSON.stringify(devices)), () => undefined)
  }

  answer(request: number, answers: AskAnswer[]): Promise<void> {
    return this.#guard.call(() => this.#core.answer(request, JSON.stringify(answers)), () => undefined)
  }

  cancel(target?: number): Promise<CancelResult> {
    return this.#guard.call(() => this.#core.cancel(target), parse<CancelResult>)
  }

  close(): Promise<CloseOutcome> {
    const closing = this.#guard.call(() => this.#core.close(), parse<CloseOutcome>)
    // A session that closed is not driven again. One whose close failed stays open, and is let go
    // of when its view ends.
    closing.then(() => this.#release(), () => undefined)
    return closing
  }

  /** The module changed the view: forget what was read, and tell the listeners. */
  #changed(): void {
    this.#view = undefined
    if (!this.#released && this.#ended()) this.#release()
    try {
      this.#remember()
    } catch (error) {
      this.#guard.report(describeThrown('the startup question or the devices could not be read', error))
    }
    if (this.#listeners.size === 0) return
    let view: ViewState | null
    try {
      view = this.#read()
    } catch (error) {
      this.#guard.report(describeThrown('the view could not be read', error))
      return
    }
    // A change before the view starts, such as the devices watching, has no view to tell.
    if (view === null) return
    for (const listener of [...this.#listeners]) {
      // A listener's failure is the listener's own; it must not stop other listeners or shutdown.
      isolate(() => listener(view), (error) => this.#guard.report(describeThrown('a view listener threw', error)))
    }
  }

  #read(): ViewState | null {
    if (this.#view === undefined) {
      const text = this.#guard.sync(() => this.#core.view()) as string | null | undefined
      this.#view = text === null || text === undefined ? null : parse<ViewState>(text)
      this.#last = this.#view
    }
    return this.#view
  }

  /** The module can no longer be called: the view ends where it was, as it does for a lost connection. */
  lost(detail: string): void {
    const last = this.#last
    if (last === null || last.ended !== null) return
    const view: ViewState = { ...last, ended: { reason: 'connection_lost', detail } }
    this.#view = view
    this.#last = view
    for (const listener of [...this.#listeners]) {
      isolate(() => listener(view), (error) => this.#guard.report(describeThrown('a view listener threw', error)))
    }
  }

  get subscription(): number {
    return this.#subscription
  }
}

type RawAccess = (client: RpcAgentClient, method: string, params: Record<string, unknown>) => Promise<unknown>
let rawAccess: RawAccess | undefined

/**
 * Send any bridge method. This is for tests and diagnostics: it is not confined to configured
 * workspaces and replies to nothing on a caller's behalf. The package entry points do not export
 * it, and the client keeps the Rust client in a private field, so only code inside the package
 * that imports this module can reach it.
 */
export function rawRequest(client: RpcAgentClient, method: string, params: Record<string, unknown> = {}): Promise<unknown> {
  return rawAccess!(client, method, params)
}

/**
 * The client of one connection to a `bravebot-rpc` process or a host. It gives the interface of
 * `AgentClient` over the Rust client of `crates/session-client`, built for WebAssembly: framing,
 * matching answers to requests, applying the view and the identity of each send are the Rust
 * client's, and this class adds only what JavaScript has to: the connection and the clock, the
 * errors of this package, and the callbacks that must not break the client.
 *
 * Load the module with `useSessionCore` first; `@brave/agent-client/node` does it for Node.
 */
export class RpcAgentClient implements AgentClient {
  static {
    rawAccess = (client, method, params) => client.#raw(method, params)
  }

  readonly #core: WasmClient
  readonly #configured: readonly { id: string; name: string }[]
  readonly #onDiagnostic: ((message: string) => void) | undefined
  readonly #onClosed: ((detail: string) => void) | undefined
  /** The timers the client has asked for, by the number it gave each. */
  readonly #timers = new Map<number, () => void>()
  /** The calls that have not settled, each with what rejects it, so a module that stops answering cannot leave one pending. */
  readonly #waiting = new Set<(error: Error) => void>()
  readonly #sessions = new Set<Session>()
  #told = false
  /** Why the module can no longer be called, once it has trapped. */
  #dead: string | null = null

  constructor(
    sink: LineSink,
    options: { onDiagnostic?: (message: string) => void; onClosed?: (detail: string) => void; deadlines?: Deadlines; workspaces?: readonly Workspace[] } = {},
  ) {
    this.#onDiagnostic = options.onDiagnostic
    this.#onClosed = options.onClosed
    const workspaces = (options.workspaces ?? []).map(({ id, name, directory }) => ({ id, name, directory }))
    this.#configured = workspaces.map(({ id, name }) => ({ id, name }))
    const deadlines = options.deadlines
    const host = {
      write: (line: string): void => sink.write(line),
      // The platform ends its own connection: the bridge's process stops when `onClosed` says so.
      close: (): void => undefined,
      schedule: (milliseconds: number, number: number): void => {
        if (deadlines === undefined) return
        const cancel = deadlines.schedule(milliseconds, () => {
          this.#timers.delete(number)
          this.#fire(number)
        })
        this.#timers.set(number, cancel)
      },
      cancel: (number: number): void => {
        const cancel = this.#timers.get(number)
        this.#timers.delete(number)
        cancel?.()
      },
      onClosed: (detail: string): void => this.#ended(detail),
      onDiagnostic: (detail: string): void => this.#report(detail),
    }
    this.#core = new (core().WasmClient)(host, JSON.stringify(workspaces), deadlines?.ms)
  }

  /** Feed text read from the transport. */
  receive(chunk: string): void {
    if (this.#dead !== null) return
    try {
      this.#core.receive(utf8(chunk))
    } catch (error) {
      this.#failed(error)
    }
  }

  /** The transport ended. */
  transportClosed(detail: string): void {
    if (this.#dead !== null) return
    try {
      this.#core.transportClosed(detail)
    } catch (error) {
      this.#failed(error)
    }
  }

  describe(): Promise<TargetInfo> {
    return this.#call(() => this.#core.describe(), (text) => ({ ...parse<Omit<TargetInfo, 'sessionList'>>(text), sessionList: false }))
  }

  workspaces(): readonly { id: string; name: string }[] {
    return this.#configured.map(({ id, name }) => ({ id, name }))
  }

  createSession(options: { workspace: string }): Promise<AgentSession> {
    return this.#call(() => this.#core.createSession(options.workspace), (session) => this.#opened(session as WasmSession))
  }

  listSessions(): Promise<readonly SessionSummary[]> {
    return Promise.reject(new UnsupportedError('listing sessions is unavailable on the local stdio client'))
  }

  openSession(_id: string): Promise<AgentSession> {
    return Promise.reject(new UnsupportedError('opening a listed session is unavailable on the local stdio client'))
  }

  instance(): Promise<InstanceInfo> {
    return this.#call(() => this.#core.instance(), parse<InstanceInfo>)
  }

  attach(session: string): Promise<AgentSession> {
    return this.#call(() => this.#core.attach(session), (joined) => this.#opened(joined as WasmSession))
  }

  #raw(method: string, params: Record<string, unknown>): Promise<unknown> {
    return this.#call(() => this.#core.raw(method, JSON.stringify(params)), parse<unknown>)
  }

  #opened(session: WasmSession): Session {
    const made = new Session(session, this.#guard)
    this.#sessions.add(made)
    return made
  }

  readonly #guard: Guard = {
    dead: () => this.#dead !== null,
    done: (session) => {
      this.#sessions.delete(session)
    },
    call: (run, read) => this.#call(run, read),
    sync: (run) => {
      if (this.#dead !== null) throw new ConnectionLostError(this.#dead)
      try {
        return run()
      } catch (error) {
        throw this.#failed(error)
      }
    },
    report: (message) => this.#report(message),
  }

  /** Runs a call on the module and settles with its result, or with its failure as this package's error. */
  #call<T>(run: () => Promise<unknown>, read: (value: unknown) => T): Promise<T> {
    if (this.#dead !== null) return Promise.reject(new ConnectionLostError(this.#dead))
    let promise: Promise<unknown>
    try {
      promise = run()
    } catch (error) {
      return Promise.reject(this.#failed(error))
    }
    return new Promise<T>((resolve, reject) => {
      const abandon = (error: Error): void => {
        this.#waiting.delete(abandon)
        reject(error)
      }
      this.#waiting.add(abandon)
      promise.then(
        (value) => {
          if (!this.#waiting.delete(abandon)) return
          try {
            resolve(read(value))
          } catch (error) {
            reject(this.#failed(error))
          }
        },
        (error: unknown) => {
          if (!this.#waiting.delete(abandon)) return
          reject(this.#failed(error))
        },
      )
    })
  }

  /** The error to throw for what the module threw. A trap ends the client: nothing can be called again. */
  #failed(error: unknown): Error {
    if (trapped(error)) {
      this.#die(describeThrown('the session client stopped', error))
      return new ConnectionLostError(this.#dead ?? 'the session client stopped')
    }
    return convert(error)
  }

  /**
   * The module trapped, after which every call on it traps again and a promise it made never
   * settles. The client is marked dead, once: the calls still waiting fail, the views end as for a
   * lost connection, the close callback is told, and the module is not called again.
   */
  #die(detail: string): void {
    if (this.#dead !== null) return
    this.#dead = detail
    for (const abandon of [...this.#waiting]) abandon(new ConnectionLostError(detail))
    for (const session of this.#sessions) session.lost(detail)
    this.#sessions.clear()
    this.#cancelTimers()
    this.#report(detail)
    this.#tell(detail)
  }

  /** The connection ended: the close callback is told, and what the module kept is let go of once it is out of the module. */
  #ended(detail: string): void {
    this.#tell(detail)
    // Not from inside a call of the module: a function it is still running would be let go of.
    void Promise.resolve().then(() => {
      this.#cancelTimers()
      if (this.#dead !== null) return
      try {
        this.#core.release()
      } catch (error) {
        this.#failed(error)
      }
    })
  }

  #tell(detail: string): void {
    if (this.#told) return
    this.#told = true
    isolate(() => this.#onClosed?.(detail), (error) => this.#report(describeThrown('the close callback threw', error)))
  }

  #cancelTimers(): void {
    for (const cancel of [...this.#timers.values()]) isolate(cancel, () => undefined)
    this.#timers.clear()
  }

  #fire(number: number): void {
    if (this.#dead !== null) return
    try {
      core().fire(number)
    } catch (error) {
      this.#failed(error)
    }
  }

  #report(message: string): void {
    isolate(() => this.#onDiagnostic?.(message), () => undefined)
  }
}
