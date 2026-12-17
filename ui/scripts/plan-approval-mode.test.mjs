// MODE-14: approving a plan ends plan mode for the mode the person picked. The bridge tells the
// window with a `session.mode` event, and each `turn.started` carries the mode the turn begins in.
// The window's reducer applies both to `permissionMode`, which the mode control draws. MODE-11: the
// mode shortcut asks the bridge for the next mode, and the bridge owns the order.

import test from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { buildSync } from 'esbuild'
import { createRequire } from 'node:module'

const require = createRequire(import.meta.url)

function load(path) {
  const source = buildSync({ entryPoints: [path], bundle: true, write: false, platform: 'node', format: 'cjs', external: ['electron'] }).outputFiles[0].text
  const module = { exports: {} }
  new Function('require', 'module', 'exports', source)((id) => require(id), module, module.exports)
  return module.exports
}

const { apply, modeAnswered } = load('src/renderer/apply.ts')
const { nothingSaid, narrated, drawnEntries } = load('src/renderer/transcript.ts')

function session(permissionMode, bypassReachable = false) {
  const state = {
    live: { handle: 's-1', summary: { title: '', project: '', branch: null, directory: '/', id: 'a' }, entries: [], turns: {}, todos: [], quarantine: [], phase: null, checking: null, hook: null, composing: null, thinking: '', tokens: 0, running: false, archived: 0, awaitingOrdinal: null, bot: null, agents: [], agentCounts: { started: 0, working: 0 }, permissionMode, bypassReachable, sandboxMode: 'off' },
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

const app = readFileSync('src/renderer/App.tsx', 'utf8')

test('the mode shortcut asks the bridge for the next mode, by askNextMode', () => {
  assert.match(app, /cycleMode: \(\) => \{ void askMode\(askNextMode\) \},/)
})

test('a session that holds only mode notices has nothing said in it, and the window asks that in each place', () => {
  const { live } = session('auto', true)
  const entered = modeAnswered(live, { permissionMode: 'bypass', bypassReachable: true, notice: 'A refused read is not asked about.' })
  assert.equal(nothingSaid(live.entries), true)
  assert.equal(nothingSaid(entered.entries), true)
  assert.equal(nothingSaid([...entered.entries, narrated('said')]), false)
  assert.match(app, /if \(!current \|\| !t\.nothingSaid\(current\.entries\) \|\| current\.running\) return/, 'moving the chat to another folder')
  assert.match(app, /const fresh = !!live && t\.nothingSaid\(live\.entries\) && !live\.running/, 'offering the folders')
  assert.match(readFileSync('src/renderer/components/Transcript.tsx', 'utf8'), /const fresh = !!live && t\.nothingSaid\(live\.entries\) &&/, 'drawing the greeting')
})

test('Find searches only what is drawn: a fresh session shows only the notice standing over its composer', () => {
  const { live } = session('bypass', true)
  const entered = modeAnswered(live, { permissionMode: 'bypass', bypassReachable: true, notice: 'A refused read is not asked about.' })
  const notice = entered.entries.at(-1)
  assert.deepEqual(drawnEntries(entered.entries, true, notice), [notice], 'the notice over the composer while bypass holds')
  assert.deepEqual(drawnEntries(entered.entries, true, undefined), [], 'a notice left behind after leaving bypass, which nothing draws')
  const said = [...entered.entries, narrated('said')]
  assert.deepEqual(drawnEntries(said, false, undefined), said, 'every line once something is said')
  const transcript = readFileSync('src/renderer/components/Transcript.tsx', 'utf8')
  assert.match(transcript, /t\.drawnEntries\(live\?\.entries \?\? \[\], fresh, freshNotice\)/, 'Find reads the drawn entries')
  assert.match(transcript, /modeNotice=\{freshNotice\}/, 'the notice drawn is the one Find reads')
  assert.match(transcript, /data-test="mode-notice" data-entry-id=\{id\}/, 'the notice over the composer is a target Find can jump to')
})

test('a session.mode event that only takes bypass out of reach keeps the mode', () => {
  const s = session('auto', true)
  s.send('session.mode', { permissionMode: 'auto', bypassReachable: false })
  assert.equal(s.live.permissionMode, 'auto')
  assert.equal(s.live.bypassReachable, false)
})

test('a session.mode event that takes bypass away puts the session in ask and bypass out of reach', () => {
  const s = session('bypass', true)
  s.send('session.mode', { permissionMode: 'ask', bypassReachable: false })
  assert.equal(s.live.permissionMode, 'ask')
  assert.equal(s.live.bypassReachable, false)
})

test('a session.mode event without bypassReachable keeps what the window had', () => {
  for (const reachable of [true, false]) {
    const s = session('plan', reachable)
    s.send('session.mode', { permissionMode: 'auto' })
    assert.equal(s.live.bypassReachable, reachable)
  }
})

test('a session.mode answer sets the mode and bypassReachable, and its notice is a narrated line', () => {
  const { live } = session('auto', false)
  const entered = modeAnswered(live, { permissionMode: 'bypass', bypassReachable: true, notice: 'A refused read is not asked about.' })
  assert.equal(entered.permissionMode, 'bypass')
  assert.equal(entered.bypassReachable, true)
  assert.deepEqual(entered.entries.map(({ kind, text, modeNotice }) => ({ kind, text, modeNotice })), [{ kind: 'narration', text: 'A refused read is not asked about.', modeNotice: true }], 'marked, so it does not end a fresh session')
  const left = modeAnswered(entered, { permissionMode: 'ask', bypassReachable: true })
  assert.deepEqual(left.entries, entered.entries, 'an answer without a notice adds no line')
})

test('a session.mode answer without bypassReachable, as from an older bridge, puts bypass out of reach', () => {
  const { live } = session('auto', true)
  assert.equal(modeAnswered(live, { permissionMode: 'ask' }).bypassReachable, false)
})

// One bundle, so the shortcut's `instanceof RequestFailed` sees the class the tests throw.
const { askNextMode, RequestFailed } = (() => {
  const contents = "export * from './src/renderer/mode-shortcut.ts'\nexport { RequestFailed } from './src/renderer/rewind.ts'"
  const source = buildSync({ stdin: { contents, resolveDir: process.cwd(), loader: 'ts' }, bundle: true, write: false, platform: 'node', format: 'cjs' }).outputFiles[0].text
  const module = { exports: {} }
  new Function('require', 'module', 'exports', source)(require, module, module.exports)
  return module.exports
})()

// The shortcut against a current bridge asks for `next` once and draws what it answered.
test('the mode shortcut asks the bridge for next', async () => {
  const asked = []
  const answer = await askNextMode(async (mode) => { asked.push(mode); return { permissionMode: 'bypass', bypassReachable: true } }, 'auto')
  assert.deepEqual(asked, ['next'])
  assert.equal(answer.permissionMode, 'bypass')
})

// An older bridge refuses `next` as a bad request; the shortcut then walks the four modes it accepts.
test('against a bridge that refuses next, the mode shortcut asks for the mode after the current one', async () => {
  for (const [current, expected] of [['ask', 'acceptEdits'], ['acceptEdits', 'plan'], ['plan', 'auto'], ['auto', 'ask']]) {
    const asked = []
    const answer = await askNextMode(async (mode) => {
      asked.push(mode)
      if (mode === 'next') throw new RequestFailed('bad_request', 'unknown mode')
      return { permissionMode: mode }
    }, current)
    assert.deepEqual(asked, ['next', expected])
    assert.equal(answer.permissionMode, expected)
  }
})

// Any other failure is not read as an older bridge, so it is said and nothing else is asked.
test('a failure other than a bad request is not retried by the mode shortcut', async () => {
  const asked = []
  await assert.rejects(askNextMode(async (mode) => { asked.push(mode); throw new RequestFailed('no_such_session', 'gone') }, 'ask'), /no_such_session/)
  assert.deepEqual(asked, ['next'])
})
