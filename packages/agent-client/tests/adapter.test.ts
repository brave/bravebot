// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { test } from 'node:test'
import {
  ConnectionLostError,
  JoinRefusedError,
  RpcAgentClient,
  RpcError,
  UnsupportedError,
  type AgentSession,
} from '../src/common/index.js'
import { utf8 } from '../src/common/client.js'
import { WasmClient, WasmSession } from '../session-core/bravebot_session_wasm.js'
import { FIXTURES } from './support/scenario.js'

const contract = JSON.parse(readFileSync(join(FIXTURES, 'wire-contract.json'), 'utf8')) as { capability: unknown }

// The test project has no `WebAssembly` global in its types; the module's traps are this class.
declare const WebAssembly: { RuntimeError: new (message: string) => Error }

interface Request { id: number; method: string; params: Record<string, unknown> }

const settle = (): Promise<void> => new Promise((resolve) => setImmediate(resolve))

/** A bridge of the test's own: it answers what a session needs and what `answer` says for the rest. */
function aBridge(answer: (request: Request) => Record<string, unknown> | null = () => null, options: ConstructorParameters<typeof RpcAgentClient>[1] = {}) {
  const sent: Request[] = []
  const client: RpcAgentClient = new RpcAgentClient({
    write(line) {
      const request = JSON.parse(line) as Request
      sent.push(request)
      const reply = (body: Record<string, unknown>): void => client.receive(JSON.stringify({ id: request.id, ...body }) + '\n')
      const event = (name: string, data: unknown): void => client.receive(JSON.stringify({ event: name, session: 's1', data }) + '\n')
      const given = answer(request)
      if (given !== null) return reply(given)
      if (request.method === 'agent.info') return reply({ ok: { capabilities: { sessionView: contract.capability } } })
      if (request.method === 'session.new') return reply({ ok: { session: 's1' } })
      if (request.method === 'session.attach') {
        event('session.view.snapshot', { sequence: 4, turn: 2, target: 8, status: 'completed', pending: null, rows: [], omitted: 0 })
        return reply({ ok: { version: 1, sequence: 4, omitted: 0 } })
      }
      if (request.method === 'session.view.start') {
        event('session.view.initial', { sequence: 0, turn: 0, target: 0, status: 'idle', pending: null, rows: [] })
        return reply({ ok: {} })
      }
    },
  }, { workspaces: [{ id: 'work', name: 'Work', directory: '/work' }], ...options })
  return { client, sent }
}

async function aSession(options: ConstructorParameters<typeof RpcAgentClient>[1] = {}): Promise<{ client: RpcAgentClient; session: AgentSession }> {
  const { client } = aBridge(() => null, options)
  return { client, session: await client.createSession({ workspace: 'work' }) }
}

test('a join the host refuses for its reason is a refusal that is also an RpcError, and any other refusal is a plain one', async () => {
  const { client } = aBridge((request) => request.method === 'session.attach'
    ? { error: { code: 'not_allowed', message: 'stopped', reason: 'past_ceiling' } }
    : null)
  const joined = await client.attach('s7').then(() => assert.fail('the join succeeded'), (error: unknown) => error)
  assert.ok(joined instanceof JoinRefusedError)
  assert.ok(joined instanceof RpcError)
  assert.equal(joined.code, 'not_allowed')
  assert.equal(joined.outcome, 'rejected')
  assert.equal(joined.reason, 'past_ceiling')

  const other = aBridge((request) => request.method === 'session.attach'
    ? { error: { code: 'busy', message: 'later' } }
    : null)
  const refused = await other.client.attach('s7').then(() => assert.fail('the join succeeded'), (error: unknown) => error)
  assert.ok(refused instanceof RpcError && !(refused instanceof JoinRefusedError))
  assert.equal(refused.code, 'busy')
})

test('the stdio client lists no sessions, refuses to list or open one, and sends nothing for the refusal', async () => {
  const { client, sent } = aBridge()
  assert.equal((await client.describe()).sessionList, false)
  await assert.rejects(client.listSessions(), UnsupportedError)
  await assert.rejects(client.openSession('s1'), UnsupportedError)
  assert.deepEqual(sent.map((request) => request.method), ['agent.info'])
})

test('a view listener is told of a change, and one that let go is not told again', async () => {
  const { client, session } = await aSession()
  const update = (sequence: number): void => client.receive(JSON.stringify({ event: 'session.view.update', session: 's1', data: { sequence, turn: 0, target: 0, status: 'idle', pending: null, rows: [] } }) + '\n')
  const kept: number[] = []
  const let_go: number[] = []
  session.subscribe((view) => kept.push(view.sequence))
  const stop = session.subscribe((view) => let_go.push(view.sequence))
  update(1)
  assert.deepEqual([kept, let_go], [[1], [1]])
  stop()
  assert.doesNotThrow(() => stop())
  update(2)
  assert.deepEqual([kept, let_go], [[1, 2], [1]])
})

test('a lost connection ends the view of its session', async () => {
  const { client, session } = await aSession()
  assert.equal(session.view.status, 'idle')
  client.transportClosed('gone')
  assert.equal(session.view.ended?.reason, 'connection_lost')
})

test('a listener, a close callback and a diagnostic hook that throw do not stop the client', async () => {
  const reports: string[] = []
  let closed = 0
  const { client, session } = await aSession({
    onDiagnostic: (message) => { reports.push(message); throw new Error('diagnostic failure') },
    onClosed: () => { closed++; throw new Error('close failure') },
  })
  session.subscribe(() => { throw new Error('listener failure') })
  assert.doesNotThrow(() => client.transportClosed('gone'))
  await settle()
  assert.equal(closed, 1)
  assert.ok(reports.some((message) => message.includes('listener failure')))
  client.transportClosed('again')
  assert.equal(closed, 1)
})

/** Make a call of the module trap, as a panic in the Rust client does, for the length of `run`. */
async function trapping<T>(prototype: object, name: string, run: () => Promise<T>): Promise<T> {
  const original = (prototype as Record<string, unknown>)[name]
  ;(prototype as Record<string, unknown>)[name] = () => { throw new WebAssembly.RuntimeError('unreachable') }
  try {
    return await run()
  } finally {
    ;(prototype as Record<string, unknown>)[name] = original
  }
}

test('after the module traps the client is dead: calls fail, views end, the close callback is told once, and the module is not called again', async () => {
  const closed: string[] = []
  const { client, session } = await aSession({ onClosed: (detail) => closed.push(detail), onDiagnostic: () => undefined })
  const ended: string[] = []
  session.subscribe((view) => { if (view.ended) ended.push(view.ended.reason) })
  client.receive(JSON.stringify({ event: 'trust.request', session: 's1', data: { directory: '/work' } }) + '\n')
  client.receive(JSON.stringify({ event: 'session.devices', session: 's1', data: { devices: ['kitchen'] } }) + '\n')
  assert.deepEqual(session.startupTrust, { directory: '/work' })
  assert.deepEqual(session.devices, ['kitchen'])
  const error = await trapping(WasmSession.prototype, 'send', () => session.send('hello').then(() => assert.fail('the send succeeded'), (failure: unknown) => failure))
  assert.ok(error instanceof ConnectionLostError, String(error))
  assert.equal(closed.length, 1)
  assert.deepEqual(ended, ['connection_lost'])
  assert.equal(session.view.ended?.reason, 'connection_lost')
  // What the window reads of a session whose module is lost is what it last read: it does not throw.
  assert.deepEqual(session.startupTrust, { directory: '/work' })
  assert.deepEqual(session.devices, ['kitchen'])
  // The patch is gone, so a call that reached the module would work: it must not be made.
  await assert.rejects(client.describe(), ConnectionLostError)
  await assert.rejects(session.send('again'), ConnectionLostError)
  assert.doesNotThrow(() => client.receive('{}\n'))
  assert.doesNotThrow(() => client.transportClosed('late'))
  assert.equal(closed.length, 1)
})

test('a trap during a call fails every call still waiting', async () => {
  const { client } = aBridge()
  const waiting = client.describe()
  await trapping(WasmClient.prototype, 'receive', async () => {
    assert.doesNotThrow(() => client.receive('{}\n'))
  })
  await assert.rejects(waiting, ConnectionLostError)
})

test('text is written as the UTF-8 the Rust client reads, including a lone surrogate', () => {
  const encoder = new TextEncoder()
  for (const text of ['', 'plain', 'héllo ✓ 🙂 wörld', 'lone \ud800 high', 'lone \udc00 low', '\ud83d', '🙂🙂']) {
    assert.deepEqual([...utf8(text)], [...encoder.encode(text)], JSON.stringify(text))
  }
})

/** Counts the calls that let go of a session's subscription, for the length of `run`. */
async function countingUnsubscribes(run: (count: () => number) => Promise<void>): Promise<void> {
  const original = WasmSession.prototype.unsubscribe
  let calls = 0
  WasmSession.prototype.unsubscribe = function (this: WasmSession, number: number) {
    calls++
    return original.call(this, number)
  }
  try {
    await run(() => calls)
  } finally {
    WasmSession.prototype.unsubscribe = original
  }
}

test('a session that closed lets go of its subscription, and one whose close failed keeps it', async () => {
  await countingUnsubscribes(async (count) => {
    const closed = aBridge((request) => request.method === 'session.close' ? { ok: { saved: 'yes' } } : null)
    const session = await closed.client.createSession({ workspace: 'work' })
    await session.close()
    await settle()
    assert.equal(count(), 1)

    const refused = aBridge((request) => request.method === 'session.close' ? { error: { code: 'busy', message: 'later' } } : null)
    const open = await refused.client.createSession({ workspace: 'work' })
    await assert.rejects(open.close(), RpcError)
    await settle()
    assert.equal(count(), 1, 'a session whose close failed is still listened to')
  })
})

test('a session the host ended is let go of even when nobody listens to it', async () => {
  await countingUnsubscribes(async (count) => {
    const { client, session } = await aSession()
    client.receive(JSON.stringify({ event: 'session.view.update', session: 's1', data: { sequence: 1, turn: 0, target: 0, status: 'detached', pending: null, rows: [] } }) + '\n')
    await settle()
    assert.equal(session.view.ended?.reason, 'detached')
    assert.equal(count(), 1)
    // Told again of nothing: a later event for the session changes nothing and lets go of nothing more.
    client.receive(JSON.stringify({ event: 'session.view.update', session: 's1', data: { sequence: 2, turn: 0, target: 0, status: 'idle', pending: null, rows: [] } }) + '\n')
    await settle()
    assert.equal(count(), 1)
  })
})
