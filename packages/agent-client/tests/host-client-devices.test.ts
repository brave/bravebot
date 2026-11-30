// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

import assert from 'node:assert/strict'
import { execFileSync, spawn } from 'node:child_process'
import { closeSync, constants, mkdtempSync, openSync, readFileSync, rmSync, writeSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { test } from 'node:test'
import { fileURLToPath } from 'node:url'
import { FIXTURES } from './support/scenario.js'
import { within } from './support/wait.js'

const here = dirname(fileURLToPath(import.meta.url))
const hostClient = join(here, '../scripts/host-client.js')
const contract = JSON.parse(readFileSync(join(FIXTURES, 'wire-contract.json'), 'utf8')) as { capability: Record<string, unknown> }

/**
 * HOST-14: the host test client says which paired devices watch the session it joined, says how to
 * let them go on seeing it when the startup question asks about devices, and sends the names typed
 * after the yes, as typed, for the host to decide which count. An answer the host refuses leaves the
 * question to be answered again. It is driven here by a host of the test's own over its standard
 * input and output.
 */
test('the host test client names the devices watching and sends the ones typed after a yes', async () => {
  const scratch = mkdtempSync(join(tmpdir(), 'host-client-devices-'))
  const fifo = join(scratch, 'input')
  execFileSync('mkfifo', [fifo])
  const child = spawn(process.execPath, [hostClient, '--name', 'desk', '--workspace', '/work', '--input', fifo])
  const typing = openSync(fifo, constants.O_RDWR)
  let said = ''
  const waiting: (() => void)[] = []
  const replies: { method: string; params: Record<string, unknown> }[] = []
  child.stderr.setEncoding('utf8')
  child.stderr.on('data', (chunk: string) => {
    said += chunk
    for (const wake of waiting.splice(0)) wake()
  })
  const heard = (wanted: RegExp): Promise<void> =>
    within(
      new Promise<void>((resolve) => {
        const look = (): void => (wanted.test(said) ? resolve() : void waiting.push(look))
        look()
      }),
      `the client to say ${wanted}`,
    )
  const send = (message: unknown): void => void child.stdin.write(JSON.stringify(message) + '\n')
  let pending = ''
  child.stdout.setEncoding('utf8')
  child.stdout.on('data', (chunk: string) => {
    pending += chunk
    let end
    while ((end = pending.indexOf('\n')) >= 0) {
      const request = JSON.parse(pending.slice(0, end)) as { id: number; method: string; params: Record<string, unknown> }
      pending = pending.slice(end + 1)
      replies.push({ method: request.method, params: request.params })
      const event = (name: string, data: unknown): void => send({ event: name, session: 's7', data })
      if (request.method === 'agent.info') send({ id: request.id, ok: { capabilities: { sessionView: contract.capability } } })
      else if (request.method === 'instance.info') {
        send({ id: request.id, ok: { instance: 'run-1', inspection: 'refused', sessions: [{ session: 's7', state: 'open', working: false, attached: false }], answers: ['confirm', 'run', 'fetch', 'ask', 'trust'] } })
      } else if (request.method === 'session.attach') {
        event('session.view.snapshot', { sequence: 1, turn: 1, target: 1, status: 'awaiting_trust', pending: null, rows: [], omitted: 0 })
        event('trust.request', { directory: '/work', asksAboutDevices: true })
        event('session.devices', { devices: ['kitchen-phone'] })
        send({ id: request.id, ok: { version: 1, sequence: 1, omitted: 0 } })
      } else if (request.method === 'trust.reply' && replies.filter((each) => each.method === 'trust.reply').length === 1) {
        send({ id: request.id, error: { code: 'bad_request', message: 'refused by the host' } })
      } else send({ id: request.id, ok: { trusted: true, kept: null } })
    }
  })
  try {
    writeSync(typing, 'attach s7\n')
    await heard(/watching: kitchen-phone; a yes stops them seeing this session unless you name them, as in `yes kitchen-phone`/)
    // The names go as typed, a mistyped one too, and an answer the host refuses leaves the question
    // to be answered by the next line.
    writeSync(typing, 'yes kitchen-phon\n')
    await heard(/failed: .*refused by the host/)
    writeSync(typing, 'yes kitchen-phone\n')
    await heard(/trust answered yes/)
    const sent = replies.filter((request) => request.method === 'trust.reply').map((request) => request.params)
    assert.deepEqual(sent, [
      { session: 's7', trusted: true, devices: ['kitchen-phon'] },
      { session: 's7', trusted: true, devices: ['kitchen-phone'] },
    ])
  } finally {
    writeSync(typing, 'quit\n')
    closeSync(typing)
    child.stdin.end()
    rmSync(scratch, { recursive: true, force: true })
  }
})
