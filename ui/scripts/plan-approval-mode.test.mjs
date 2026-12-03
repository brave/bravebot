// MODE-14: approving a plan ends plan mode for the mode the person picked. The bridge tells the
// window with a `session.mode` event, and each `turn.started` carries the mode the turn begins in.
// The window's reducer applies both to `permissionMode`, which the mode control draws and the mode
// shortcut moves on from.

import test from 'node:test'
import assert from 'node:assert/strict'
import { buildSync } from 'esbuild'
import { createRequire } from 'node:module'

const require = createRequire(import.meta.url)

function load(path) {
  const source = buildSync({ entryPoints: [path], bundle: true, write: false, platform: 'node', format: 'cjs', external: ['electron'] }).outputFiles[0].text
  const module = { exports: {} }
  new Function('require', 'module', 'exports', source)((id) => require(id), module, module.exports)
  return module.exports
}

const { apply } = load('src/renderer/apply.ts')
const { nextPermissionMode } = load('src/shared/protocol.ts')

function session(permissionMode) {
  const state = {
    live: { handle: 's-1', summary: { title: '', project: '', branch: null, directory: '/', id: 'a' }, entries: [], turns: {}, todos: [], quarantine: [], phase: null, checking: null, hook: null, composing: null, thinking: '', tokens: 0, running: false, archived: 0, awaitingOrdinal: null, bot: null, agents: [], agentCounts: { started: 0, working: 0 }, permissionMode, sandboxMode: 'off' },
  }
  state.send = (event, data) => apply({ event, data }, (update) => { state.live = update(state.live) }, () => {}, () => {})
  return state
}

test('a session.mode event sent after a plan is approved replaces plan mode', () => {
  const s = session('plan')
  s.send('turn.started', { turn: 1, mode: 'plan' })
  assert.equal(s.live.permissionMode, 'plan')
  s.send('session.mode', { permissionMode: 'acceptEdits' })
  assert.equal(s.live.permissionMode, 'acceptEdits')
})

test('the mode shortcut moves on from the mode the approval chose, not from plan', () => {
  const s = session('plan')
  s.send('session.mode', { permissionMode: 'acceptEdits' })
  assert.equal(nextPermissionMode(s.live.permissionMode), nextPermissionMode('acceptEdits'))
  assert.notEqual(nextPermissionMode(s.live.permissionMode), nextPermissionMode('plan'))
})

test("turn.started's mode sets the session's mode", () => {
  const s = session('plan')
  s.send('turn.started', { turn: 2, mode: 'ask' })
  assert.equal(s.live.permissionMode, 'ask')
})

test('a turn.started without a mode keeps the mode the window had', () => {
  const s = session('acceptEdits')
  s.send('turn.started', { turn: 1 })
  assert.equal(s.live.permissionMode, 'acceptEdits')
})
