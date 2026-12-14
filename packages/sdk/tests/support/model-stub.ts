import { createServer, type IncomingMessage, type Server, type ServerResponse } from 'node:http'
import type { AddressInfo } from 'node:net'
import { within } from './wait.js'

/** What the planner does at one step: call a tool or answer, optionally after a test-controlled gate. */
export interface PlannerStep {
  tool?: { name: string; arguments: Record<string, unknown> }
  say?: string
  /** The reply is withheld until `release(hold)` is called. */
  hold?: string
}

/**
 * A model service of the test's own, as in packages/agent-client/tests/support/model-stub.ts.
 *
 * Which plan a conversation follows is read from the plan key its latest keyed user message carries,
 * and its step from how many tool results follow that message, so the service keeps no per-session
 * state. The binary may put a user message of its own after the prompt (the session's scratch
 * directory), so the latest user message is not necessarily the prompt. Every request body is kept
 * so a test can look for what the planner was sent.
 */
export class ModelStub {
  readonly requests: string[] = []
  /** Requests that carried no plan key. */
  readonly unmatched: string[] = []
  /** Requests being served, so `stop` can wait for them and no failure is left without a handler. */
  private readonly tasks = new Set<Promise<void>>()
  /** What went wrong in serving a request other than the client going away. `stop` reports them. */
  private readonly failures: Error[] = []
  private readonly gates = new Map<string, { released: Promise<void>; release: () => void; reached: Promise<void>; arrive: () => void }>()
  private constructor(
    private readonly server: Server,
    readonly endpoint: string,
    private readonly plans: Record<string, PlannerStep[]>,
  ) {}

  static async start(plans: Record<string, PlannerStep[]>): Promise<ModelStub> {
    const holder: { stub?: ModelStub } = {}
    const server = createServer((request, response) => holder.stub!.track(request, response))
    // A listen error is emitted by the server and never reaches the success callback, so it is
    // what rejects the wait, and a server that did not start is closed rather than left behind.
    const listening = new Promise<void>((resolve, reject) => {
      server.once('error', reject)
      server.listen(0, '127.0.0.1', () => {
        server.off('error', reject)
        resolve()
      })
    })
    try {
      await within(listening, 'the model stub to listen')
    } catch (error) {
      server.close()
      throw error
    }
    const endpoint = `http://127.0.0.1:${(server.address() as AddressInfo).port}`
    holder.stub = new ModelStub(server, endpoint, plans)
    return holder.stub
  }

  private gate(name: string) {
    let gate = this.gates.get(name)
    if (!gate) {
      let release!: () => void
      let arrive!: () => void
      const released = new Promise<void>((resolve) => (release = resolve))
      const reached = new Promise<void>((resolve) => (arrive = resolve))
      gate = { released, release, reached, arrive }
      this.gates.set(name, gate)
    }
    return gate
  }

  /** Resolves once a request is waiting at the named gate. */
  reached(name: string): Promise<void> {
    return within(this.gate(name).reached, `the model request at gate ${name}`)
  }

  release(name: string): void {
    this.gate(name).release()
  }

  async stop(): Promise<void> {
    for (const gate of this.gates.values()) gate.release()
    this.server.closeAllConnections()
    await within(new Promise<void>((resolve) => this.server.close(() => resolve())), 'the model stub to close')
    await within(Promise.allSettled([...this.tasks]), 'the requests being served to end')
    if (this.failures.length > 0) throw new AggregateError(this.failures, `the model stub failed to serve ${this.failures.length} request(s)`)
  }

  /**
   * Serves one request on a task that is kept until it ends. A client that went away while its body
   * was read (a process that was killed, or a connection closed by `stop`) is an ordinary end of the
   * request. Anything else is the fixture's own failure, which `stop` reports.
   */
  private track(request: IncomingMessage, response: ServerResponse): void {
    const task: Promise<void> = this.serve(request, response)
      .catch((error: unknown) => {
        if (!interrupted(error)) this.failures.push(error instanceof Error ? error : new Error('the model stub failed', { cause: error }))
        if (!response.headersSent) response.writeHead(500).end()
        else response.destroy()
      })
      .finally(() => this.tasks.delete(task))
    this.tasks.add(task)
  }

  private async serve(request: IncomingMessage, response: ServerResponse): Promise<void> {
    const chunks: Buffer[] = []
    for await (const chunk of request) chunks.push(chunk as Buffer)
    const body = Buffer.concat(chunks).toString('utf8')
    if (request.method === 'GET') {
      const models = [
        {
          key: 'stub-model',
          display_name: 'Stub',
          capabilities: ['tools'],
          options: { access: 'basic_and_premium', long_conversation_warning_character_limit: 400_000 },
        },
      ]
      response.writeHead(200, { 'Content-Type': 'application/json' }).end(JSON.stringify(models))
      return
    }
    this.requests.push(body)
    const conversation = JSON.parse(body) as { messages: { role: string; content: unknown }[] }
    // The latest user message that carries a plan key picks the plan, and the tool results since it pick the step.
    const planKeys = Object.keys(this.plans)
    const carriesKey = (message: { role: string; content: unknown }): boolean =>
      message.role === 'user' && planKeys.some((candidate) => JSON.stringify(message.content).includes(candidate))
    const lastPrompt = conversation.messages.map(carriesKey).lastIndexOf(true)
    const prompt = JSON.stringify(conversation.messages[lastPrompt]?.content ?? '')
    const key = planKeys.find((candidate) => prompt.includes(candidate))
    if (key === undefined) this.unmatched.push(body)
    const results = conversation.messages.slice(lastPrompt + 1).filter((message) => message.role === 'tool').length
    const step = (key === undefined ? undefined : this.plans[key]?.[results]) ?? { say: 'done' }
    if (step.hold) {
      const gate = this.gate(step.hold)
      gate.arrive()
      await gate.released
    }
    const delta = step.tool
      ? {
          role: 'assistant',
          tool_calls: [
            {
              index: 0,
              id: `call_${results}`,
              type: 'function',
              function: { name: step.tool.name, arguments: JSON.stringify(step.tool.arguments) },
            },
          ],
        }
      : { role: 'assistant', content: step.say ?? 'done' }
    const chunk = {
      id: 'c1',
      object: 'chat.completion.chunk',
      model: 'stub-model',
      choices: [{ index: 0, delta, finish_reason: step.tool ? 'tool_calls' : 'stop' }],
      usage: { prompt_tokens: 10, completion_tokens: 1 },
    }
    response
      .writeHead(200, { 'Content-Type': 'text/event-stream' })
      .end(`data: ${JSON.stringify(chunk)}\n\ndata: [DONE]\n\n`)
  }
}

/** Whether `error` is a client ending a request before its body was read in full. */
function interrupted(error: unknown): boolean {
  const code = (error as { code?: unknown } | null)?.code
  return code === 'ECONNRESET' || code === 'ERR_STREAM_PREMATURE_CLOSE' || code === 'ECONNABORTED'
}
