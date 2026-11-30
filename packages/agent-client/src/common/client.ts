import { decodeDevices } from './devices.js'
import { describeThrown, isolate } from './isolate.js'
import { CapabilityError, ProtocolError, RpcError, UnknownSendError, UnsupportedError } from './errors.js'
import { RpcConnection, type Deadlines, type LineSink, type Outcome } from './connection.js'
import type { AgentClient, AgentSession, AnswerKind, AskAnswer, CancelResult, CloseOutcome, HeldSession, InstanceInfo, MessageStatus, SendResult, SessionSummary, TargetInfo, ViewListener } from './interface.js'
import { applySnapshot, applyUpdate, awaitSnapshot, endView, startView, viewFromSnapshot, type ViewState } from './view.js'
import {
  SESSION_VIEW_RESYNC,
  SESSION_VIEW_START,
  SESSION_VIEW_VERSION,
  SUPPORTED_APPROVALS,
  decodeSnapshot,
  decodeUpdate,
  readActionTargets,
  readSessionViewCapability,
  type BridgeEvent,
  type JsonValue,
  type SessionViewCapability,
} from './wire.js'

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

const MAX_EARLY_PER_SESSION = 256
const MAX_EARLY_SESSIONS = 64

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
}

/** The question kinds answered with a decision: every supported kind except the one that takes answers. */
const DECISION_KINDS: readonly string[] = SUPPORTED_APPROVALS.filter((kind) => kind !== 'ask')

function isAskAnswer(value: unknown): value is AskAnswer {
  if (value === null) return true
  if (!isRecord(value)) return false
  if (typeof value.typed === 'string') return true
  return Array.isArray(value.chosen) && value.chosen.every((index) => Number.isSafeInteger(index) && index >= 0)
}

class Session implements AgentSession {
  private current: ViewState | null = null
  private trust: JsonValue | null = null
  /** The paired devices watching the session, as the host last said, which a yes may name. */
  private watching: readonly string[] = []
  private readonly listeners = new Set<ViewListener>()
  private readonly replying = new Set<number>()
  /** Sends whose answer has not arrived, so the target of the turn they start is not yet known. */
  private sending = 0
  /** How many resyncs have been asked for, so an answer can tell whether it is the latest. */
  private resyncs = 0
  /** Why the view could not start, when a malformed event arrived before it existed. */
  refused: string | null = null
  /** Whether `session.attach` is unanswered, the only time a snapshot may start the view. */
  attaching = false
  /** The ids whose latest lookup answered `not_received`, each of which may be resent once. */
  private readonly resendable = new Set<string>()

  constructor(
    readonly id: string,
    private readonly connection: RpcConnection,
    private readonly forget: (id: string) => void,
    private readonly report: (message: string) => void,
    /** Whether the runtime names what a cancel is for. */
    private readonly namesTargets: boolean,
    /** How many rows a snapshot holds, when the runtime sends one on request. */
    private readonly retained: number | null,
  ) {}

  get view(): ViewState {
    if (this.current === null) throw new ProtocolError('the view has not started')
    return this.current
  }

  get hasView(): boolean {
    return this.current !== null
  }

  get startupTrust(): JsonValue | null {
    return this.trust
  }

  get devices(): readonly string[] {
    return this.watching
  }

  subscribe(listener: ViewListener): () => void {
    this.listeners.add(listener)
    return () => this.listeners.delete(listener)
  }

  /** Apply one event addressed to this session. Anything that is not view state is ignored. */
  handle(event: BridgeEvent): void {
    // A startup that broke the protocol stays broken; a later valid-looking event cannot repair it.
    if (this.refused !== null) return
    try {
      if (event.event === 'trust.request') {
        this.trust = event.data as JsonValue
      } else if (event.event === 'session.devices') {
        const data = isRecord(event.data) ? event.data : {}
        this.watching = decodeDevices(data.devices ?? null, 'session.devices')
        // Told to the listeners as a change, with the view as it stands.
        if (this.current !== null) this.notify(this.current)
      } else if (event.event === 'session.view.initial') {
        if (this.current !== null) throw new ProtocolError('a second initial view arrived')
        this.set(startView(decodeUpdate(event.data)))
      } else if (event.event === 'session.view.update') {
        if (this.current === null) throw new ProtocolError('a view update arrived before the initial view')
        const update = decodeUpdate(event.data)
        const view = this.current
        if (this.retained !== null && view.ended === null && !view.resyncing && update.sequence !== view.sequence + 1) this.resync()
        else this.set(applyUpdate(view, update, this.retained ?? Infinity))
      } else if (event.event === 'session.view.snapshot') {
        if (this.current !== null) this.set(applySnapshot(this.current, decodeSnapshot(event.data)))
        else if (this.attaching) this.set(viewFromSnapshot(decodeSnapshot(event.data)))
        else throw new ProtocolError('a view snapshot arrived before the initial view')
      }
    } catch (error) {
      if (!(error instanceof ProtocolError)) throw error
      if (this.current === null) this.refused = error.message
      else this.end('protocol_error', error.message)
    }
  }

  /**
   * An update was missed: hold the view, ask for a snapshot, and continue from it. The bridge
   * writes the snapshot before its answer, so a view still waiting when the answer arrives ends.
   */
  private resync(): void {
    this.set(awaitSnapshot(this.view))
    // A later gap asks again once this snapshot has arrived, and only its answer can end the view.
    const asked = ++this.resyncs
    const gap = (detail: string): void => {
      if (asked === this.resyncs && this.current !== null && this.current.resyncing) this.set(endView(this.current, 'sequence_gap', detail))
    }
    this.connection.request(SESSION_VIEW_RESYNC, this.params(), undefined, { control: true }).then(
      () => gap('the snapshot did not arrive before the resync answer'),
      (error: unknown) => gap(describeThrown('the resync was refused', error)),
    )
  }

  end(reason: 'protocol_error' | 'connection_lost', detail: string): void {
    if (this.current !== null) this.set(endView(this.current, reason, detail))
  }

  private notify(view: ViewState): void {
    for (const listener of [...this.listeners]) {
      isolate(() => listener(view), (error) => this.report(describeThrown('a view listener threw', error)))
    }
  }

  private set(next: ViewState): void {
    if (next === this.current) return
    // A view that arrives detached means the session closed, whichever attached client closed it,
    // so it is no longer held and nothing more is routed to it.
    if (next.ended?.reason === 'detached' && this.current?.ended === null) this.forget(this.id)
    this.current = next
    for (const listener of [...this.listeners]) {
      // A listener's failure is the listener's own; it must not stop other listeners or shutdown.
      isolate(() => listener(next), (error) => this.report(describeThrown('a view listener threw', error)))
    }
  }

  private params(extra: Record<string, unknown> = {}): Record<string, unknown> {
    return { session: this.id, ...extra }
  }

  private live(what: string): ViewState {
    const view = this.view
    if (view.ended !== null) throw new UnsupportedError(`cannot ${what}: the view ended (${view.ended.reason})`)
    if (view.resyncing) throw new StaleActionError(`cannot ${what}: the view is waiting for a snapshot`)
    return view
  }

  async answerTrust(trusted: boolean, devices: readonly string[] = []): Promise<void> {
    this.live('answer trust')
    if (devices.length > 0 && !trusted) throw new UnsupportedError('a no to trust widens nothing a device sees, so it names no device')
    const asked = this.trust
    await this.connection.request('trust.reply', this.params({ trusted, ...naming(devices, this.watching) }))
    // Answered questions are not offered again; a newer question that arrived meanwhile stays.
    if (this.trust === asked) this.trust = null
  }

  send(text: string): Promise<SendResult> {
    return this.submit(text, newMessageId())
  }

  async resend(messageId: string, text: string): Promise<SendResult> {
    this.live('resend')
    if (!this.resendable.delete(messageId)) throw new StaleActionError(`message ${messageId} has not been looked up as not received`)
    return this.submit(text, messageId)
  }

  async messageStatus(messageId: string): Promise<MessageStatus> {
    this.resendable.delete(messageId)
    const status = readMessageStatus(await this.connection.request('turn.lookup', this.params({ messageId })))
    if (status.state === 'not_received') this.resendable.add(messageId)
    return status
  }

  private async submit(text: string, messageId: string): Promise<SendResult> {
    this.live('send')
    this.sending++
    let result: unknown
    try {
      result = await this.connection.request('turn.send', this.params({ prompt: text, messageId }))
    } catch (error) {
      if (error instanceof RpcError && error.outcome === 'unknown') throw new UnknownSendError(messageId, error)
      throw error
    } finally {
      this.sending--
    }
    if (!isRecord(result) || typeof result.turn !== 'number') throw new ProtocolError('turn.send did not report a turn')
    // A runtime that does not advertise action targets reports none; 0 is the idle target.
    const target = result.target === undefined ? 0 : result.target
    if (typeof target !== 'number' || !Number.isSafeInteger(target) || target < 0) throw new ProtocolError('turn.send reported a target that is not a count')
    return { turn: result.turn, target }
  }

  /** The question on screen, if it is the one being answered and this client can answer it. */
  private target(request: number): NonNullable<ViewState['pending']> {
    const pending = this.live('reply').pending
    if (pending === null || pending.request !== request) {
      throw new StaleActionError(`request ${request} is not the question on screen`)
    }
    if (!pending.supported) throw new UnsupportedError(`a ${pending.kind} question cannot be answered here`)
    return pending
  }

  async decide(request: number, decision: 'approve' | 'reject', devices: readonly string[] = []): Promise<void> {
    const pending = this.target(request)
    if (!DECISION_KINDS.includes(pending.kind)) {
      throw new UnsupportedError(`a ${pending.kind} question is not an approval to approve or reject`)
    }
    if (decision !== 'approve' && decision !== 'reject') {
      throw new UnsupportedError("a decision is 'approve' or 'reject'")
    }
    if (devices.length > 0 && decision !== 'approve') {
      throw new UnsupportedError('a rejection widens nothing a device sees, so it names no device')
    }
    if (devices.length > 0 && pending.asksAboutDevices !== true) {
      throw new UnsupportedError(`a ${pending.kind} question widens nothing a device sees, so it names no device`)
    }
    await this.reply(request, `${pending.kind}.reply`, { decision, ...naming(devices, this.watching) })
  }

  async answer(request: number, answers: AskAnswer[]): Promise<void> {
    const pending = this.target(request)
    if (pending.kind !== 'ask') throw new UnsupportedError(`a ${pending.kind} question takes a decision, not answers`)
    if (!Array.isArray(answers) || !answers.every(isAskAnswer)) {
      throw new UnsupportedError('answers are a list of { typed }, { chosen } or null')
    }
    await this.reply(request, 'ask.reply', { answers })
  }

  /** One reply per request at a time; the bridge would refuse the second, but the caller learns it here. */
  private async reply(request: number, method: string, body: Record<string, unknown>): Promise<void> {
    if (this.replying.has(request)) throw new StaleActionError(`a reply to request ${request} is already being sent`)
    this.replying.add(request)
    try {
      await this.connection.request(method, this.params({ request, ...body }))
    } finally {
      this.replying.delete(request)
    }
  }

  async cancel(target?: number): Promise<CancelResult> {
    // An explicit target asks to stop that turn only. A runtime that cannot name one would stop
    // whatever is running instead, so the request is refused.
    if (target !== undefined && !this.namesTargets) throw new UnsupportedError('this runtime cannot cancel a named turn')
    // Name what to stop when the runtime can use it, so a cancel that arrives late cannot reach a
    // turn that began after the one meant. A caller names it. Otherwise it is the turn on screen,
    // unless a send is unanswered (the target of the turn it starts is not known) or the view has
    // ended or is waiting for a snapshot (what it shows is stale). Then the cancel names nothing and stops whatever is running,
    // as Stop always has.
    const shown = this.current !== null && this.current.ended === null && !this.current.resyncing && this.sending === 0 ? this.current.target : undefined
    const named = this.namesTargets ? (target ?? shown) : undefined
    const result = await this.connection.request('turn.cancel', this.params(named === undefined ? {} : { target: named }), undefined, {
      control: true,
    })
    return { cancelled: named !== undefined && isRecord(result) && typeof result.cancelled === 'boolean' ? result.cancelled : null }
  }

  async close(): Promise<CloseOutcome> {
    try {
      await this.connection.request('session.close', this.params(), undefined, { control: true })
    } catch (error) {
      // The bridge says the session is already gone, so there is nothing left to keep registered.
      if (error instanceof RpcError && error.code === 'no_such_session') this.forget(this.id)
      throw error
    }
    this.forget(this.id)
    // The bridge detaches the view when it closes the session. Its update normally arrives first;
    // if it arrives after this response it is no longer routed here, so the view ends now.
    if (this.current !== null && this.current.ended === null) this.set(endView(this.current, 'detached', 'the bridge closed the session'))
    return { viewDetached: this.current?.ended?.reason === 'detached', workerTerminated: 'unknown', saved: 'unknown' }
  }
}

/**
 * A new id for one send. The bridge refuses a send without one, and a later step reads a repeated
 * id as the same send again. It needs only to differ from the session's other sends, so the time
 * and 64 random bits are enough, and neither React Native nor this package's common code has
 * `crypto.randomUUID` to rely on.
 */
function newMessageId(): string {
  const random = (): string => Math.floor(Math.random() * 2 ** 32).toString(36)
  return `${Date.now().toString(36)}-${random()}-${random()}`
}

const HELD_STATES: readonly string[] = ['open', 'closing', 'closed']
const ANSWER_KINDS: readonly string[] = ['confirm', 'run', 'fetch', 'ask', 'trust']

/**
 * The `devices` field of an answer naming `devices`, each of which must be one of `watching`, the
 * devices the host last said watch the session. Nothing where none are named, so an answer that
 * names none is sent as it always was.
 */
function naming(devices: readonly string[], watching: readonly string[]): { devices?: string[] } {
  if (!Array.isArray(devices) || !devices.every((name) => typeof name === 'string')) {
    throw new UnsupportedError('devices are a list of names')
  }
  if (devices.length === 0) return {}
  const unknown = devices.find((name) => !watching.includes(name))
  if (unknown !== undefined) throw new UnsupportedError(`no device ${JSON.stringify(unknown)} is watching the session`)
  return { devices: [...devices] }
}

function readMessageStatus(value: unknown): MessageStatus {
  if (isRecord(value)) {
    if (value.state === 'not_received') return { state: 'not_received' }
    if (value.state === 'accepted' && isCount(value.turn) && isCount(value.target)) return { state: 'accepted', turn: value.turn, target: value.target }
    const error = value.error
    if (value.state === 'refused' && isRecord(error) && typeof error.code === 'string' && typeof error.message === 'string') {
      return { state: 'refused', error: { code: error.code, message: error.message } }
    }
  }
  throw new ProtocolError('turn.lookup answered in a shape it does not have')
}

function isCount(value: unknown): value is number {
  return typeof value === 'number' && Number.isSafeInteger(value) && value >= 0
}

function readInstance(value: unknown): InstanceInfo {
  if (!isRecord(value) || typeof value.instance !== 'string' || !Array.isArray(value.sessions)) {
    throw new ProtocolError('instance.info did not name an instance and its sessions')
  }
  const sessions: HeldSession[] = value.sessions.map((held: unknown) => {
    if (!isRecord(held) || typeof held.session !== 'string' || typeof held.state !== 'string' || !HELD_STATES.includes(held.state) || typeof held.working !== 'boolean' || typeof held.attached !== 'boolean') {
      throw new ProtocolError('instance.info listed a session in a shape it does not have')
    }
    return { session: held.session, state: held.state as HeldSession['state'], working: held.working, attached: held.attached }
  })
  const answers = value.answers
  if (!Array.isArray(answers) || !answers.every((kind: unknown) => typeof kind === 'string' && ANSWER_KINDS.includes(kind))) {
    throw new ProtocolError('instance.info did not list the answers this connection may give')
  }
  return { instance: value.instance, sessions, answers: answers as AnswerKind[] }
}

type RawAccess = (client: RpcAgentClient, method: string, params: Record<string, unknown>) => Promise<unknown>
let rawAccess: RawAccess | undefined

/**
 * Send any bridge method. This is for tests and diagnostics: it is not confined to configured
 * workspaces and replies to nothing on a caller's behalf. The package entry points do not export
 * it, and the client keeps its connection in a private field, so only code inside the package
 * that imports this module can reach it.
 */
export function rawRequest(client: RpcAgentClient, method: string, params: Record<string, unknown> = {}): Promise<unknown> {
  return rawAccess!(client, method, params)
}

/** The typed client over one connection to a `bravebot-rpc` process. */
export class RpcAgentClient implements AgentClient {
  static {
    rawAccess = (client, method, params) => client.#connection.request(method, params)
  }

  readonly #connection: RpcConnection
  private readonly sessions = new Map<string, Session>()
  private readonly early = new Map<string, BridgeEvent[]>()
  private capability: Promise<TargetInfo> | null = null
  /** How many `session.new` requests are in flight. Startup trust is held only while one is. */
  private creating = 0
  private readonly configured: readonly Workspace[]
  private readonly onDiagnostic: ((message: string) => void) | undefined

  constructor(
    sink: LineSink,
    options: { onDiagnostic?: (message: string) => void; onClosed?: (detail: string) => void; deadlines?: Deadlines; workspaces?: readonly Workspace[] } = {},
  ) {
    this.onDiagnostic = options.onDiagnostic
    this.configured = (options.workspaces ?? []).map((workspace) => ({ ...workspace }))
    this.#connection = new RpcConnection(sink, {
      onEvent: (event) => this.route(event),
      onClosed: (detail) => {
        this.lost(detail)
        isolate(() => options.onClosed?.(detail), (error) => this.report(describeThrown('the close callback threw', error)))
      },
      onDiagnostic: options.onDiagnostic,
    }, options.deadlines)
  }

  /** Feed text read from the transport. */
  receive(chunk: string): void {
    this.#connection.receive(chunk)
  }

  /** The transport ended. */
  transportClosed(detail: string): void {
    this.#connection.transportClosed(detail)
  }

  private route(event: BridgeEvent): void {
    if (event.session === null) return
    const session = this.sessions.get(event.session)
    if (session) {
      session.handle(event)
      return
    }
    // Only startup trust can precede the response that registers a session, so nothing is held
    // unless a creation is waiting for one. Other events may come from workers whose sessions
    // have already closed.
    if (event.event !== 'trust.request' || this.creating === 0) return
    const held = this.early.get(event.session)
    if (held) {
      if (held.length < MAX_EARLY_PER_SESSION) held.push(event)
    } else if (this.early.size < MAX_EARLY_SESSIONS) {
      // Entries nobody claims (raw sessions, closed sessions) live only until the last creation
      // in flight finishes. When a flood fills the map, the earliest entries are kept: they
      // belong to the creation most likely still waiting.
      this.early.set(event.session, [event])
    }
  }

  private report(message: string): void {
    isolate(() => this.onDiagnostic?.(message), () => undefined)
  }

  private lost(detail: string): void {
    this.early.clear()
    for (const session of this.sessions.values()) session.end('connection_lost', detail)
    // No event can arrive on a closed connection, so nothing is left to route to.
    this.sessions.clear()
  }

  describe(): Promise<TargetInfo> {
    if (this.capability === null) {
      const pending = this.#connection.request('agent.info').then((info) => this.target(info))
      this.capability = pending
      // A refusal of the capability or a lost connection is final; any other failure may be retried.
      pending.catch((error: unknown) => {
        if (this.capability === pending && !(error instanceof CapabilityError) && !this.#connection.closed) {
          this.capability = null
        }
      })
    }
    return this.capability
  }

  private target(info: unknown): TargetInfo {
    const view: SessionViewCapability | null = readSessionViewCapability(info)
    if (view === null) {
      throw new CapabilityError(
        `the runtime does not advertise session view version ${SESSION_VIEW_VERSION}; update bravebot-rpc`,
      )
    }
    const record = isRecord(info) ? info : {}
    return {
      build: typeof record.build === 'string' ? record.build : null,
      version: typeof record.version === 'string' ? record.version : null,
      configured: record.configured === true,
      defaultModel: typeof record.defaultModel === 'string' ? record.defaultModel : null,
      sessionView: view,
      actionTargets: readActionTargets(info),
      sessionList: false,
    }
  }

  workspaces(): readonly { id: string; name: string }[] {
    return this.configured.map(({ id, name }) => ({ id, name }))
  }

  listSessions(): Promise<readonly SessionSummary[]> {
    return Promise.reject(new UnsupportedError('listing sessions is unavailable on the local stdio client'))
  }

  openSession(_id: string): Promise<AgentSession> {
    return Promise.reject(new UnsupportedError('opening a listed session is unavailable on the local stdio client'))
  }

  async instance(): Promise<InstanceInfo> {
    return readInstance(await this.#connection.request('instance.info'))
  }

  async attach(id: string): Promise<AgentSession> {
    const held = (): void => {
      if (this.sessions.has(id)) throw new RpcError('bad_request', 'this client already holds that session', 'rejected')
    }
    held()
    const described = await this.describe()
    held()
    const session = new Session(id, this.#connection, (gone) => this.sessions.delete(gone), (message) => this.report(message), described.actionTargets, described.sessionView.retainedRows ?? null)
    // Registered before the request, because the host sends the snapshot before its answer.
    session.attaching = true
    this.sessions.set(id, session)
    try {
      await this.#connection.request('session.attach', { session: id })
      if (session.refused !== null || !session.hasView) {
        throw new ProtocolError(session.refused ?? 'the snapshot did not arrive before the attach answer')
      }
    } catch (error) {
      if (this.sessions.get(id) === session) this.sessions.delete(id)
      throw error
    }
    session.attaching = false
    return session
  }

  async createSession(options: { workspace: string }): Promise<AgentSession> {
    const workspace = this.configured.find((candidate) => candidate.id === options.workspace)
    if (!workspace) throw new RpcError('unknown_workspace', 'that workspace is not configured', 'rejected')
    const described = await this.describe()
    let created: Session | null = null
    const opened = (outcome: Outcome): void => {
      if (!('ok' in outcome) || !isRecord(outcome.ok) || typeof outcome.ok.session !== 'string') return
      const session = new Session(outcome.ok.session, this.#connection, (id) => this.sessions.delete(id), (message) => this.report(message), described.actionTargets, described.sessionView.retainedRows ?? null)
      created = session
      this.sessions.set(session.id, session)
      const held = this.early.get(session.id) ?? []
      this.early.delete(session.id)
      for (const event of held) session.handle(event)
    }
    this.creating++
    try {
      await this.#connection.request('session.new', { directory: workspace.directory }, opened)
    } finally {
      if (--this.creating === 0) this.early.clear()
    }
    if (created === null) throw new ProtocolError('session.new did not return a session handle')
    const session: Session = created
    try {
      await this.#connection.request(SESSION_VIEW_START, { session: session.id, version: SESSION_VIEW_VERSION })
      if (session.refused !== null || !session.hasView) {
        throw new ProtocolError(session.refused ?? 'the initial view did not arrive before the start response')
      }
    } catch (error) {
      this.sessions.delete(session.id)
      // Best effort and unawaited: the caller gets the startup failure now. The request has no deadline,
      // so a silent bridge leaves it pending until the connection ends rather than ending the connection.
      this.#connection.request('session.close', { session: session.id }, undefined, { untimed: true, control: true }).catch(() => undefined)
      throw error
    }
    return session
  }
}
