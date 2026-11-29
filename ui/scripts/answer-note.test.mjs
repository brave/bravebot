// A note sent with a plain yes or no to a write, a run or a call (docs/specs/prompting.md,
// PROMPT-12), as the renderer's answer path carries it.
//
// `replyParams` is what `use-turn.ts::answer` sends, and `decide` is what it records once the
// bridge has taken the answer. No card offers a note yet; these hold the path the cards will use.

import test from 'node:test'
import assert from 'node:assert/strict'
import { buildSync } from 'esbuild'
import { createRequire } from 'node:module'
import { readFileSync } from 'node:fs'

const require = createRequire(import.meta.url)

function load(path) {
  const source = buildSync({
    entryPoints: [path],
    bundle: true,
    write: false,
    platform: 'node',
    format: 'cjs',
    external: ['react', 'react-dom', 'react/jsx-runtime'],
  }).outputFiles[0].text
  const module = { exports: {} }
  new Function('require', 'module', 'exports', source)(require, module, module.exports)
  return module.exports
}

const t = load('src/renderer/transcript.ts')

const waiting = (kind, request) => {
  const base = { kind, id: `${kind}-${request}`, request: { request }, decision: null }
  return kind === 'confirm' || kind === 'output' ? base : { ...base, remember: false }
}

test('a note is sent with the reply, and a blank or missing one is left out', () => {
  assert.deepEqual(t.replyParams('s', 3, 'reject', false, 'use config.toml'), {
    session: 's', request: 3, decision: 'reject', remember: false, note: 'use config.toml',
  })
  for (const blank of [undefined, '', '   ', '\n\t ']) {
    const params = t.replyParams('s', 3, 'approve', false, blank)
    assert.equal(Object.hasOwn(params, 'note'), false, `${JSON.stringify(blank)} is not sent`)
    assert.deepEqual(params, { session: 's', request: 3, decision: 'approve', remember: false })
  }
})

test('use-turn sends the params replyParams builds and records the same note', () => {
  const turn = readFileSync('src/renderer/use-turn.ts', 'utf8')
  const body = turn.slice(turn.indexOf('const answer = useCallback('), turn.indexOf('const answerQuestions = '))
  assert.match(body, /remember = false, note\?: string\)/)
  assert.match(body, /call\(METHOD\[kind\], t\.replyParams\(handle, request, decision, remember, note\)\)/)
  assert.match(body, /t\.decide\(old\.entries, kind, request, decision, remember, note\)/)
})

test('decide keeps the note on a write, a run and a call', () => {
  for (const kind of ['confirm', 'run', 'mcp-call']) {
    for (const decision of ['approve', 'reject']) {
      const [entry] = t.decide([waiting(kind, 7)], kind, 7, decision, false, 'use config.toml')
      assert.equal(entry.decision, decision)
      assert.equal(entry.note, 'use config.toml', `${kind} ${decision} keeps the note`)
    }
  }
})

test('decide keeps no blank note, no note on a standing yes, and none on other questions', () => {
  const [blank] = t.decide([waiting('confirm', 1)], 'confirm', 1, 'reject', false, '  ')
  assert.equal(Object.hasOwn(blank, 'note'), false)
  const [standing] = t.decide([waiting('run', 1)], 'run', 1, 'approve', true, 'x')
  assert.equal(standing.remember, true)
  assert.equal(Object.hasOwn(standing, 'note'), false)
  const [output] = t.decide([waiting('output', 1)], 'output', 1, 'approve', false, 'x')
  assert.equal(output.decision, 'approve')
  assert.equal(Object.hasOwn(output, 'note'), false)
  const [server] = t.decide([waiting('mcp-server', 1)], 'mcp-server', 1, 'approve', false, 'x')
  assert.equal(Object.hasOwn(server, 'note'), false)
})

test('decide records the note on the matching question only', () => {
  const entries = [waiting('confirm', 1), waiting('confirm', 2)]
  const [first, second] = t.decide(entries, 'confirm', 2, 'reject', false, 'no')
  assert.equal(first.decision, null)
  assert.equal(Object.hasOwn(first, 'note'), false)
  assert.equal(second.note, 'no')
})
