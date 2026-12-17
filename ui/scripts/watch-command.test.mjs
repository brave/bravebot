// `/watch` typed into the composer (CMD-1, FSWATCH-13), as the desktop window handles it.
//
// The bridge reads the argument with the terminal's own parser and lists, stops or adds the watch
// (crates/ui-bridge/src/watch_command.rs). What the window owns is which lines go there at all, that
// a line the bridge refuses while a turn runs waits in the queue (CMD-8), that a line typed behind a
// waiting `/watch` line waits too, and the row that draws the answer. The faults these reject are a
// longer word taken for the command, a line sent to the model as a prompt, a stop that jumps a
// waiting add, and an answer drawn without its refusal mark.
import test from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { buildSync } from 'esbuild'
import { createRequire } from 'node:module'

const require = createRequire(import.meta.url)
const load = (contents) => {
  const source = buildSync({ stdin: { contents, resolveDir: process.cwd(), loader: 'ts' }, bundle: true, write: false, platform: 'node', format: 'cjs', external: ['electron'] }).outputFiles[0].text
  const module = { exports: {} }
  new Function('require', 'module', 'exports', source)(require, module, module.exports)
  return module.exports
}

const shared = load("export * from './src/shared/watch'")
const staging = load("export { exitOf } from './src/renderer/staging'")
const transcript = load("export * from './src/renderer/transcript'")
const composer = load("export { queuedRow, queueNote } from './src/renderer/components/Composer'")

test('only the command word, alone or with an argument, is the command (CMD-2)', () => {
  assert.equal(shared.watchArgument('/watch'), '')
  assert.equal(shared.watchArgument('  /watch README.md  '), 'README.md')
  assert.equal(shared.watchArgument('/watch stop 1'), 'stop 1')
  for (const prompt of ['/watches', '/watching x', 'please /watch x', 'watch x', '']) {
    assert.equal(shared.watchArgument(prompt), null, prompt)
  }
})

test('the composer routes /watch lines to the watch exit, and the other commands keep their own', () => {
  assert.deepEqual(staging.exitOf(undefined, '/watch notes.md'), { to: 'watch', argument: 'notes.md', line: '/watch notes.md', staged: [] })
  assert.deepEqual(staging.exitOf(undefined, '/watch'), { to: 'watch', argument: '', line: '/watch', staged: [] })
  assert.equal(staging.exitOf(undefined, '/watches').to, 'prompt')
  assert.equal(staging.exitOf(undefined, 'please /watch notes.md').to, 'prompt')
  assert.equal(staging.exitOf(undefined, '/loop 10s say hi').to, 'loop')
  assert.equal(staging.exitOf(undefined, '/goal tests pass').to, 'goal')
  assert.equal(staging.exitOf(undefined, '/schedule list').to, 'schedule')
  assert.equal(staging.exitOf(undefined, '/after 5m x').kind, 'after')
})

test('the answer is drawn as one narration row holding each line, and a refusal is marked', () => {
  const before = [{ kind: 'user', id: 'u0', text: 'opening prompt' }]
  const armed = transcript.watchAnswered(before, { lines: ['Watch 1 is on README.md.'], refused: false, number: 1 })
  assert.equal(armed.length, 2)
  assert.equal(armed[0], before[0])
  assert.equal(armed.at(-1).kind, 'narration')
  assert.equal(armed.at(-1).text, 'Watch 1 is on README.md.')
  assert.equal(armed.at(-1).refused, undefined)
  const listed = transcript.watchAnswered(before, { lines: ['Watch 1: a.md, added by you, 23h 59m left', 'Watch 2: b.md, armed by turn 3, 1h left'], refused: false, number: null })
  assert.equal(listed.at(-1).text, 'Watch 1: a.md, added by you, 23h 59m left\nWatch 2: b.md, armed by turn 3, 1h left')
  const refused = transcript.watchAnswered(before, { lines: ['No watch is numbered 9.'], refused: true, number: null })
  assert.equal(refused.at(-1).refused, true)
  // Markup in a line is kept as its characters: a narration is drawn as text.
  const markup = '<img src=x onerror=alert(1)>'
  assert.equal(transcript.watchAnswered(before, { lines: [markup], refused: false, number: null }).at(-1).text, markup)
})

test('each of the three places the box sends a line from hands a /watch exit to watchCommand, never to send', () => {
  const turn = readFileSync('src/renderer/use-turn.ts', 'utf8')
  assert.doesNotMatch(turn, /watchArgument\(/)
  const sites = [...turn.matchAll(/if \(exit\.to === 'watch'[^{]*\{(.*?)return\s*\}/gs)]
  assert.equal(sites.length, 3, 'submit, the interject key and the queue key')
  for (const [, site] of sites) {
    assert.match(site, /setDraft\(''\)/)
    assert.match(site, /setLive\(\(old\) => old \? \{ \.\.\.old, attachments: \[\], staging: sent\(old\.staging\) \} : old\)/)
    assert.match(site, /void watchCommand\(.*, exit\.argument, exit\.line, exit\.staged\)$/m)
  }
})

test('watchCommand calls watch.command, queues on the bridge refusal, and waits behind a waiting /watch line (CMD-8)', () => {
  const turn = readFileSync('src/renderer/use-turn.ts', 'utf8')
  const body = turn.slice(turn.indexOf('const watchCommand = '), turn.indexOf('const loopCommand = '))
  assert.match(body, /call<WatchAnswer>\('watch\.command', \{ session: handle, argument, \.\.\.markersOf\(staged\) \}\)/)
  assert.match(body, /entries: t\.watchAnswered\(old\.entries, answer\)/)
  // The window queues on the bridge's refusal, never on a reading of the line.
  assert.match(body, /error instanceof RequestFailed && error\.code === 'turn_in_flight' && !queuedAlready\) \{\s*updateSession\(handle, \(old\) => old \? \{ \.\.\.old, queued: \[\.\.\.\(old\.queued \?\? \[\]\), \{ prompt: line, attachments: \[\], staged, watch: argument \}\] \} : old\)\s*return/)
  assert.doesNotMatch(body, /startsWith\(/)
  // The queue is read before the bridge is asked, so a stop waits behind an add typed first.
  const read = body.indexOf('item.watch !== undefined')
  const called = body.indexOf("call<WatchAnswer>('watch.command'")
  assert.ok(read > 0 && called > read)
  assert.match(body.slice(0, called), /if \(waiting\) \{.*?watch: argument \}\].*?return\s*\}/s)
  // Leaving the queue, the line goes back to `watch.command`, not to `send`.
  assert.match(turn, /message\.watch !== undefined\s*\?\s*watchCommand\(handle, message\.watch, message\.prompt, message\.staged, true\)/)
})

test('the window lets watch.command through with the argument, markers and names only', () => {
  const index = readFileSync('src/main/index.ts', 'utf8')
  assert.match(index, /'watch\.command',/)
  const sanitiser = readFileSync('src/main/sanitise.ts', 'utf8')
  assert.match(sanitiser, /\|\| method === 'watch\.command' \|\|/)
})

test('a waiting /watch line is a command in the queue, so the queue does not call it a turn', () => {
  assert.equal(composer.queuedRow({ prompt: '/watch a.md', attachments: [], staged: [], watch: 'a.md' }).command, true)
  assert.equal(composer.queuedRow({ prompt: 'hello', attachments: [], staged: [] }).command, false)
})

test('a /watch line typed during a turn waits as the line typed, captioned as a command and not a turn', () => {
  // The bare form waits too when it is behind a waiting add, so an empty argument still counts.
  const rows = [
    composer.queuedRow({ prompt: '/watch other.md', attachments: [], staged: [], watch: 'other.md' }),
    composer.queuedRow({ prompt: '/watch', attachments: [], staged: [], watch: '' }),
  ]
  assert.deepEqual(rows, [
    { text: '/watch other.md', plan: false, command: true },
    { text: '/watch', plan: false, command: true },
  ])
  assert.equal(composer.queueNote(rows, false), 'Each starts after this one')
})

test('a waiting /watch line leaves the queue for watch.command ahead of the fallback to send', () => {
  const turn = readFileSync('src/renderer/use-turn.ts', 'utf8')
  const effect = turn.slice(turn.indexOf('const [message, ...remaining] = item.queued'), turn.indexOf('void settled.finally'))
  const asked = effect.indexOf('watchCommand(handle, message.watch, message.prompt, message.staged, true)')
  const sent = effect.indexOf('send(message.prompt, handle, message.attachments, message.staged)')
  assert.ok(asked > 0 && sent > asked, 'the watch branch is taken before the line could be sent to the model')
})
