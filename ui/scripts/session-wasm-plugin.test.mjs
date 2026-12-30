// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

// The build step that ships the WebAssembly session client with the main process: a build with no
// module stops, and one with it copies the module beside the main process's code.
import assert from 'node:assert/strict'
import { existsSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import test from 'node:test'
import { buildSync } from 'esbuild'

const require = createRequire(import.meta.url)
const MODULE = 'bravebot_session_wasm_bg.wasm'

/** `sessionWasm` from the config, which reads its directory from the environment when it is called. */
function plugin(directory) {
  const source = buildSync({
    entryPoints: ['electron.vite.config.ts'],
    bundle: true,
    write: false,
    platform: 'node',
    format: 'cjs',
    packages: 'external',
  }).outputFiles[0].text
  const module = { exports: {} }
  new Function('require', 'module', 'exports', '__dirname', source)(require, module, module.exports, resolve('.'))
  const saved = process.env.BRAVEBOT_SESSION_WASM_DIR
  process.env.BRAVEBOT_SESSION_WASM_DIR = directory
  try {
    return module.exports.sessionWasm()
  } finally {
    if (saved === undefined) delete process.env.BRAVEBOT_SESSION_WASM_DIR
    else process.env.BRAVEBOT_SESSION_WASM_DIR = saved
  }
}

test('a build with no session client module stops and says where it looked', () => {
  const empty = mkdtempSync(join(tmpdir(), 'session-wasm-empty-'))
  assert.throws(
    () => plugin(empty).buildStart.call({ error: (message) => { throw new Error(message) } }),
    (error) => error.message.includes('is not in') && error.message.includes(empty),
  )
})

test('a build with the module goes on and copies it beside the main process', () => {
  const holds = mkdtempSync(join(tmpdir(), 'session-wasm-has-'))
  writeFileSync(join(holds, MODULE), 'module bytes')
  const out = mkdtempSync(join(tmpdir(), 'session-wasm-out-'))
  mkdirSync(out, { recursive: true })
  const built = plugin(holds)
  built.buildStart.call({ error: (message) => assert.fail(message) })
  built.writeBundle({ dir: out })
  assert.ok(existsSync(join(out, MODULE)))
  assert.equal(readFileSync(join(out, MODULE), 'utf8'), 'module bytes')
})
