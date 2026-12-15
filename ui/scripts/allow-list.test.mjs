// What the window may ask the agent for.
//
// `src/main/index.ts` lists the methods in one `const ALLOWED = new Set([...])` literal. These tests
// hold the names in it to the rules `drive-menu.mjs` also asserts, on every pull request and with no
// Electron. The rule on `approve` and `decide` is a naming check: it stops a method whose name says
// it approves or decides from being added without a person noticing. The `*.reply` methods are on the
// list because they carry the person's answers to the agent's questions through the window, and
// `session-directory.test.mjs` classifies each of them. How many names there are is not asserted:
// `session-directory.test.mjs` fails for a name added to the literal and not classified there, and
// for one removed, so a person who changes the list is told by that test.
import test from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { buildSync } from 'esbuild'
import { allowedMethods } from './allow-list.mjs'

function allowed() {
  const names = allowedMethods(readFileSync('src/main/index.ts', 'utf8'))
  assert.ok(names, 'the allow-list is a literal set the tests can read')
  return names
}

test('no method the window may send approves or decides, whatever its capitalisation', () => {
  assert.deepEqual(allowed().filter((name) => /approve|decide/i.test(name)), [])
})

test('model discovery is on the allow-list', () => {
  assert.ok(allowed().includes('models.list'), 'the model picker asks for models.list')
})

// BACKEND-39 in the window: whether to ask which of the stored accounts' models a conversation uses
// is asked of the session's bridge, and only the session and the picked model reach it.
test('the question about the accounts\' models is allowed and carries only a session and a model', () => {
  assert.ok(allowed().includes('models.startOn'), 'the window asks models.startOn')
  const source = buildSync({ entryPoints: ['src/main/sanitise.ts'], bundle: true, write: false, platform: 'node', format: 'cjs', external: ['electron'] }).outputFiles[0].text
  const module = { exports: {} }
  const require = createRequire(import.meta.url)
  const electron = { app: { getPath: () => '/nonexistent', getAppPath: () => process.cwd(), isPackaged: false } }
  new Function('require', 'module', 'exports', source)(id => id === 'electron' ? electron : require(id), module, module.exports)
  const { sanitised } = module.exports
  assert.deepEqual(
    sanitised('models.startOn', { session: 's1', model: 'chatgpt/gpt-5.5', directory: '/etc', settings: '/tmp/x.json' }),
    { session: 's1', model: 'chatgpt/gpt-5.5' },
  )
  assert.deepEqual(JSON.parse(JSON.stringify(sanitised('models.startOn', { session: 's1' }))), { session: 's1' }, 'no model picked is none sent')
})

// LOOP-4, LOOP-6: a loop's tick is sent by the main process's clock, so the window can start, stop
// and list loops but cannot send a tick, early or at all.
test('the window may start and list loops, and only the main process sends a tick', () => {
  const names = allowed()
  assert.ok(names.includes('loop.command'), 'a typed /loop line goes to the bridge')
  assert.ok(names.includes('after.command'), 'a typed /after line goes to the bridge')
  assert.ok(names.includes('loops.list'), 'the row under the composer lists the loops')
  assert.ok(!names.includes('loops.poll'), 'a tick is not the window\'s to send')
  assert.ok(!names.includes('watches.poll'), 'nor is a watch\'s poll')
  const index = readFileSync('src/main/index.ts', 'utf8')
  const clock = index.slice(index.indexOf('watchClock = setInterval('))
  assert.match(clock.slice(0, clock.indexOf('}, 1000)')), /request\('loops\.poll', \{ held: queuedSessions \}\)/, 'the clock polls the loops, holding back the sessions with a queue')
})

test('no method is listed twice', () => {
  const names = allowed()
  assert.deepEqual(names.filter((name, at) => names.indexOf(name) !== at), [], 'a set keeps one of two equal names, so a repeat is a line that does nothing')
})

test('a comment inside the literal does not change which names are read', () => {
  const source = [
    'const ALLOWED = new Set([',
    "  'a.one', // not 'decide.me', a, b, c",
    "  // the window's reach, 'b.two' and 'c.three' included",
    "  'd.four',",
    '])',
  ].join('\n')
  assert.deepEqual(allowedMethods(source), ['a.one', 'd.four'])
})
