// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

// The WebAssembly session client, loaded as the desktop loads it and played against a scripted host.
//
// Usage: node smoke.mjs DIR [--id]
//
// DIR holds what session-wasm-bindgen wrote: bravebot_session_wasm.js and bravebot_session_wasm_bg.wasm.
// With `--id` the script prints the message id of one send and nothing else, so a second process
// can be compared with this one.
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { copyFileSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { pathToFileURL, fileURLToPath } from 'node:url'
import { join } from 'node:path'

const [source, flag] = process.argv.slice(2)
assert.ok(source, 'usage: node smoke.mjs DIR [--id]')
// The module is loaded from a copy beside a package.json that says it is an ES module, as the
// package that ships it does, so Node does not have to guess.
let directory = source
if (flag !== '--id') {
  directory = mkdtempSync(join(tmpdir(), 'session-wasm-'))
  for (const name of ['bravebot_session_wasm.js', 'bravebot_session_wasm_bg.wasm']) copyFileSync(join(source, name), join(directory, name))
  writeFileSync(join(directory, 'package.json'), '{"type":"module"}\n')
  process.on('exit', () => rmSync(directory, { recursive: true, force: true }))
}
// The second process the random-part check starts has its clock stopped, so the only thing that can
// make its id differ from the first's is the client's random source.
if (flag === '--id') Date.now = () => 0
const core = await import(pathToFileURL(join(directory, 'bravebot_session_wasm.js')).href)
core.initSync({ module: new WebAssembly.Module(readFileSync(join(directory, 'bravebot_session_wasm_bg.wasm'))) })

const encoder = new TextEncoder()
const line = (value) => JSON.stringify(value) + '\n'
const capability = { approvals: ['confirm', 'run', 'fetch', 'ask'], resync: 'session.view.resync', retainedRows: 256, scope: 'fresh_session', start: 'session.view.start', version: 1 }
const view = (sequence, rows) => ({ sequence, turn: 1, target: 1, status: 'idle', pending: null, rows, omitted: 0 })
const narration = (id) => ({ id, turn: 1, kind: 'narration', event: null, data: { text: `row ${id}` }, resolved: false })

// Starts a client over a host that answers each request from a microtask after the write. `script`
// may refuse or stay silent on a method.
function open({ script = {}, hooks = {}, deadline = 30000, timerThrows = false } = {}) {
  const timers = new Map()
  const sent = []
  const events = { closed: [], diagnostics: [] }
  let client
  const deliver = (value) => client.receive(encoder.encode(line(value)))
  const host = {
    write(text) {
      const request = JSON.parse(text)
      sent.push(request)
      const reply = (ok) => queueMicrotask(() => deliver({ id: request.id, ok }))
      const refuse = (error) => queueMicrotask(() => deliver({ id: request.id, error }))
      const scripted = script[request.method]
      if (scripted === 'silent') return
      if (scripted) return scripted({ reply, refuse, deliver, request })
      switch (request.method) {
        case 'agent.info':
          return reply({ build: 'b', version: '0', configured: true, defaultModel: null, home: '/h', capabilities: { sessionView: capability, actionTargets: true } })
        case 'session.new':
          return reply({ session: 's1' })
        case 'session.view.start':
          return queueMicrotask(() => {
            deliver({ event: 'session.view.initial', session: 's1', data: view(0, [narration(1)]) })
            deliver({ id: request.id, ok: { version: 1 } })
          })
        case 'turn.send':
          return reply({ turn: 1, target: 1 })
        default:
          return reply({})
      }
    },
    close() {},
    schedule(milliseconds, number) {
      if (timerThrows) throw new Error('no timer')
      timers.set(number, setTimeout(() => { timers.delete(number); core.fire(number) }, milliseconds))
    },
    cancel(number) {
      clearTimeout(timers.get(number))
      timers.delete(number)
    },
    onClosed(detail) { events.closed.push(detail); hooks.onClosed?.(detail) },
    onDiagnostic(detail) { events.diagnostics.push(detail); hooks.onDiagnostic?.(detail) },
  }
  client = new core.WasmClient(host, JSON.stringify([{ id: 'w', name: 'w', directory: '/w' }]), deadline)
  return { client, sent, timers, events, deliver }
}

const caught = (promise) => promise.then(() => null, (error) => error)

// A client that is given a workspace list that is not a list of id, name and directory is not made.
{
  const host = { write() {}, close() {}, schedule() {}, cancel() {} }
  for (const workspaces of ['{}', 'not json', '[{"id":"w"}]']) {
    assert.throws(() => new core.WasmClient(host, workspaces), (error) => error.name === 'UnsupportedError', `workspaces ${workspaces}`)
  }
}

if (flag === '--id') {
  const { client, sent } = open()
  const session = await client.createSession('w')
  await session.send('hello')
  console.log(sent.find((request) => request.method === 'turn.send').params.messageId)
  process.exit(0)
}

// Describing, starting a session and sending go through the client's own rules.
{
  const { client, sent } = open()
  assert.equal(JSON.parse(await client.describe()).sessionView.version, 1)
  assert.deepEqual(JSON.parse(client.workspaces()), [{ id: 'w', name: 'w' }])
  const session = await client.createSession('w')
  assert.equal(session.id(), 's1')
  const seen = []
  const number = session.subscribe(function () { seen.push(arguments.length) })
  assert.equal(JSON.parse(session.view()).rows.length, 1)
  const result = JSON.parse(await session.send('hello'))
  assert.equal(result.turn, 1)
  const messageId = sent.find((request) => request.method === 'turn.send').params.messageId
  assert.match(messageId, /^[0-9a-f]+-[0-9a-f]+-[0-9a-f]{16}$/)
  assert.ok(messageId.length <= 64)
  // An update reaches the listener with no argument, and the view is read when it asks.
  client.receive(encoder.encode(line({ event: 'session.view.update', session: 's1', data: view(1, [narration(2)]) })))
  assert.deepEqual(seen, [0])
  assert.deepEqual(JSON.parse(session.view()).rows.map((row) => row.id), [1, 2])
  session.unsubscribe(number)
  client.receive(encoder.encode(line({ event: 'session.view.update', session: 's1', data: view(2, [narration(3)]) })))
  assert.deepEqual(seen, [0], 'a listener was told after it was let go of')
  assert.deepEqual(JSON.parse(await client.raw('models.list', '{}')), {})
}

// A failure is an Error named for its kind, with the bridge's own message and the rest as properties.
{
  const busy = open({ script: { 'turn.send': ({ refuse }) => refuse({ code: 'turn_in_flight', message: 'a turn is running' }) } })
  const session = await busy.client.createSession('w')
  const error = await caught(session.send('again'))
  assert.ok(error instanceof Error)
  assert.equal(error.name, 'RpcError')
  assert.equal(error.message, 'a turn is running')
  assert.equal(error.code, 'turn_in_flight')
  assert.equal(error.outcome, 'rejected')

  const refused = open({ script: { 'session.attach': ({ refuse }) => refuse({ code: 'not_allowed', message: 'kept out', reason: 'one_turn_grant' }) } })
  const join = await caught(refused.client.attach('s9'))
  assert.equal(join.name, 'JoinRefusedError')
  assert.equal(join.message, 'kept out')
  assert.equal(join.code, 'not_allowed')
  assert.equal(join.outcome, 'rejected')
  assert.equal(join.reason, 'one_turn_grant')

  const unknown = open({ script: { 'turn.send': ({ refuse }) => refuse({ code: 'internal', message: 'the bridge failed' }) } })
  const session3 = await unknown.client.createSession('w')
  const cut = await caught(session3.send('maybe'))
  assert.equal(cut.name, 'UnknownSendError')
  assert.equal(cut.outcome, 'unknown')
  assert.equal(cut.code, 'internal')
  assert.match(cut.messageId, /^[0-9a-f]+-[0-9a-f]+-[0-9a-f]{16}$/)

  // An argument that is not what it is described as is refused before anything is sent, and a
  // number that would be rounded to reach a request is refused rather than answering another question.
  const before = unknown.sent.length
  for (const request of [-1, 4.5, 2 ** 53 + 2, Number.NaN, Number.POSITIVE_INFINITY]) {
    const bad = await caught(session3.decide(request, 'approve', '[]'))
    assert.equal(bad.name, 'UnsupportedError', `decide(${request})`)
    assert.equal(bad.message, 'a request number is a whole number', `decide(${request}) was refused by the binding`)
    const answered = await caught(session3.answer(request, '[]'))
    assert.equal(answered.name, 'UnsupportedError', `answer(${request})`)
    assert.equal(answered.message, 'a request number is a whole number', `answer(${request}) was refused by the binding`)
    const cancelled = await caught(session3.cancel(request))
    assert.equal(cancelled.name, 'UnsupportedError', `cancel(${request})`)
    // The client refuses a target that is not on screen in words of its own, so the words say who refused.
    assert.equal(cancelled.message, 'a request number is a whole number', `cancel(${request}) was refused by the binding`)
  }
  const names = await caught(session3.answerTrust(true, 'not json'))
  assert.equal(names.name, 'UnsupportedError')
  for (const answers of ['not json', '{}', '3']) {
    const notAList = await caught(session3.answer(1, answers))
    assert.equal(notAList.name, 'UnsupportedError', `answer(1, ${answers})`)
  }
  await new Promise((resolve) => setImmediate(resolve))
  assert.equal(unknown.sent.length, before, 'a refused argument sent nothing')
}

// Every deadline is run or taken back: none waits in Rust or in JavaScript once its request ends.
{
  const answered = open()
  const session = await answered.client.createSession('w')
  await session.send('a')
  await session.send('b')
  assert.equal(core.waitingDeadlines(), 0)
  assert.equal(answered.timers.size, 0)

  const silent = open({ script: { 'turn.send': 'silent' }, deadline: 200 })
  const session2 = await silent.client.createSession('w')
  const waiting = caught(session2.send('never answered'))
  // The request is written when the client's promise first runs, a turn of the event loop later.
  await new Promise((resolve) => setImmediate(resolve))
  assert.equal(core.waitingDeadlines(), 1)
  const error = await waiting
  // A send cut off by the deadline may have reached the host, so it names the id it went out under.
  assert.equal(error.name, 'UnknownSendError')
  assert.equal(error.outcome, 'unknown')
  assert.match(error.messageId, /^[0-9a-f]+-[0-9a-f]+-[0-9a-f]{16}$/)
  assert.equal(silent.events.closed.length, 1)
  assert.equal(silent.client.closed(), true)
  assert.equal(silent.client.endedItself(), true)
  assert.equal(core.waitingDeadlines(), 0)
  assert.equal(silent.timers.size, 0)
  silent.client.release()
}

// A host whose timer cannot be started does not leave a request waiting with nothing to end it:
// the request fails as one past its deadline does.
{
  const broken = open({ timerThrows: true })
  const session = await broken.client.createSession('w').then((made) => made, (error) => error)
  const error = session instanceof Error ? session : await caught(session.send('hello'))
  assert.ok(error instanceof Error, 'a request with no timer failed instead of waiting')
  assert.equal(core.waitingDeadlines(), 0)
  broken.client.release()
}

// A function that throws leaves the client usable, and a function let go of is not called.
{
  const { client, events } = open({ hooks: { onDiagnostic() { throw new Error('the hook threw') } } })
  const session = await client.createSession('w')
  session.subscribe(() => { throw new Error('the listener threw') })
  client.receive(encoder.encode('not json at all\n'))
  assert.ok(events.diagnostics.length >= 1)
  // A line the host garbled may hold prompt or transcript content, so it is reported by its length.
  assert.ok(events.diagnostics.every((report) => !report.includes('not json at all')), 'a diagnostic echoed the line')
  client.receive(encoder.encode(line({ event: 'session.view.update', session: 's1', data: view(1, [narration(2)]) })))
  assert.equal(JSON.parse(await session.send('still works')).turn, 1)
  client.release()
}

// The random part of a message id differs from one process to the next, though the time and the
// count are the same: both processes run with their clocks stopped.
{
  const ids = [0, 1].map(() => {
    const run = spawnSync(process.execPath, [fileURLToPath(import.meta.url), directory, '--id'], { encoding: 'utf8' })
    assert.equal(run.status, 0, run.stderr)
    return run.stdout.trim()
  })
  assert.notEqual(ids[0].split('-')[2], ids[1].split('-')[2], `two processes made the same random part: ${ids}`)
}

console.log('session-wasm smoke test: ok')
