// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

// The probe that the packaged-app checks use: what it says of an app that asks the host, one that
// stops before it does, and one that never asks. The apps here are scripts that stand in for one.
import assert from 'node:assert/strict'
import { chmodSync, mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import test from 'node:test'
import { probeHostClient } from './host-client-probe.mjs'

const app = (body) => {
  const path = join(mkdtempSync(join(tmpdir(), 'fake-app-')), 'app')
  writeFileSync(path, `#!${process.execPath}\n${body}\n`)
  chmodSync(path, 0o755)
  return path
}

// A shebang is how these stand in for an executable, and Windows has none.
const options = { skip: process.platform === 'win32' && 'a script is not an executable on Windows' }

const asks = `
let id = 0
const ask = () => process.stdout.write(JSON.stringify({ id: ++id, method: 'instance.info', params: {} }) + '\\n')
process.stdin.setEncoding('utf8')
process.stdin.on('data', (chunk) => { if (chunk.includes('probe-1')) ask() })
ask()
setInterval(() => {}, 1000)
`

test('an app that asks the host and asks again after reading the answer passes', options, async () => {
  const result = await probeHostClient(app(asks), { seconds: 20 })
  assert.equal(result.ok, true, result.detail)
})

test('an app that stops before it asks fails and says so', options, async () => {
  const result = await probeHostClient(app('process.stderr.write("could not load\\n"); process.exit(3)'), { seconds: 20 })
  assert.equal(result.ok, false)
  assert.match(result.detail, /exited 3 after asking 0 of 2/)
  assert.match(result.detail, /could not load/)
})

test('an app that asks once and never reads the answer fails when time runs out', options, async () => {
  const once = `process.stdout.write(JSON.stringify({ id: 1, method: 'instance.info', params: {} }) + '\\n'); setInterval(() => {}, 1000)`
  const result = await probeHostClient(app(once), { seconds: 10 })
  assert.equal(result.ok, false)
  assert.match(result.detail, /asked 1 of 2 times within 10 seconds/)
})

test('an app that writes what is not a request fails', options, async () => {
  const result = await probeHostClient(app('process.stdout.write("hello\\n"); setInterval(() => {}, 1000)'), { seconds: 20 })
  assert.equal(result.ok, false)
  assert.match(result.detail, /not JSON/)
})

test('blank lines and a carriage return after a request are not faults', options, async () => {
  const crlf = `
let id = 0
const ask = () => process.stdout.write('\\r\\n' + JSON.stringify({ id: ++id, method: 'instance.info', params: {} }) + '\\r\\n\\n')
process.stdin.setEncoding('utf8')
process.stdin.on('data', (chunk) => { if (chunk.includes('probe-1')) ask() })
ask()
setInterval(() => {}, 1000)
`
  const result = await probeHostClient(app(crlf), { seconds: 20 })
  assert.equal(result.ok, true, result.detail)
})

test('an app that asks again under the same id fails', options, async () => {
  const repeats = `
process.stdout.write(JSON.stringify({ id: 1, method: 'instance.info', params: {} }) + '\\n')
process.stdin.setEncoding('utf8')
process.stdin.on('data', () => process.stdout.write(JSON.stringify({ id: 1, method: 'instance.info', params: {} }) + '\\n'))
setInterval(() => {}, 1000)
`
  const result = await probeHostClient(app(repeats), { seconds: 20 })
  assert.equal(result.ok, false)
  assert.match(result.detail, /the second request has the id 1, which is not after 1/)
})

test('an app that says the host did not answer fails although it asked twice', options, async () => {
  const complains = asks + `process.stderr.write('bravebot: the host did not answer: timed out\\n')\n`
  const result = await probeHostClient(app(complains), { seconds: 20 })
  assert.equal(result.ok, false)
  assert.match(result.detail, /reported that the host did not answer/)
})

// The two pipes are read in no fixed order. An app that writes the line only when it is stopped makes
// it arrive after the second request every time.
test('a report that is read after the second request still fails the app', options, async () => {
  const late = asks + `
process.on('SIGTERM', () => {
  require('node:fs').writeSync(2, 'bravebot: the host did not answer: timed out\\n')
  process.exit(0)
})
`
  const result = await probeHostClient(app(late), { seconds: 20 })
  assert.equal(result.ok, false)
  assert.match(result.detail, /reported that the host did not answer/)
})
