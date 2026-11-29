// A note sent with a plain yes or no to a write, a run or a call (docs/specs/prompting.md,
// PROMPT-12), as the renderer's answer path carries it.
//
// `replyParams` is what `use-turn.ts::answer` sends, and `decide` is what it records once the
// bridge has taken the answer. The tests after those hold the note field in the answers row.

import test from 'node:test'
import assert from 'node:assert/strict'
import { build, buildSync } from 'esbuild'
import { createRequire } from 'node:module'
import { readFileSync } from 'node:fs'
import { plainLeo } from './shown-markup.mjs'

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

// The note field in the answers row (Approval.tsx), drawn with the plain stand-ins for the Leo
// controls that shown.test.mjs uses. Approval.tsx and shown.ts are bundled as one, so the row and
// the test share one
// `ShownContext`.
const approval = await (async () => {
  const source = (await build({
    stdin: {
      contents: `export * from './src/renderer/components/Approval.tsx'
        export { ShownContext } from './src/renderer/shown.ts'`,
      resolveDir: process.cwd(),
      loader: 'ts',
    },
    bundle: true,
    write: false,
    platform: 'node',
    format: 'cjs',
    jsx: 'automatic',
    external: ['react', 'react-dom', 'react/jsx-runtime'],
    plugins: [plainLeo],
  })).outputFiles[0].text
  const module = { exports: {} }
  new Function('require', 'module', 'exports', source)(require, module, module.exports)
  return module.exports
})()

const React = require('react')
const { renderToStaticMarkup } = require('react-dom/server')
const h = React.createElement
const { Answers, Approve, NoteField, NoteContext, ShownContext, NOTE_LIMIT, STANDING_TAKES_NO_NOTE } = approval

const MEASURED = { measured: true, left: 0, standing: 0, note: 'left', now: () => true }
const noting = (text, open = false) => ({ text, setText() {}, open, setOpen() {}, refuse() {} })
const buttons = (markup) => [...markup.matchAll(/<button([^>]*)>(.*?)<\/button>/g)].map(([, attributes, label]) => ({ attributes, label }))

test('a noting answers row draws the "Add a note" toggle, closed', () => {
  const markup = renderToStaticMarkup(h(Answers, { noting() {} }, h(Approve, { onClick() {} }, 'Apply this change')))
  const toggle = buttons(markup).find((button) => button.label === 'Add a note')
  assert.ok(toggle, markup)
  assert.match(toggle.attributes, /answer-note-toggle/)
  assert.doesNotMatch(markup, /<input/, 'the field is not open until the toggle is pressed')
})

test('a row without noting draws no toggle', () => {
  const markup = renderToStaticMarkup(h(Answers, null, h(Approve, { onClick() {} }, 'Apply this change')))
  assert.doesNotMatch(markup, /Add a note|answer-note/)
})

test('the open field is one line of at most 500 characters, labelled for the planner', () => {
  assert.equal(NOTE_LIMIT, 500)
  const markup = renderToStaticMarkup(h(NoteContext.Provider, { value: noting('use config.toml', true) }, h(NoteField)))
  assert.match(markup, /<input[^>]*maxLength="500"/i)
  assert.match(markup, /<input[^>]*value="use config.toml"/)
  assert.match(markup, /Sent with your answer to the planner/)
  assert.doesNotMatch(markup, /<textarea/)
})

const approves = (note) => renderToStaticMarkup(
  h(ShownContext.Provider, { value: MEASURED },
    h(NoteContext.Provider, { value: note === null ? null : noting(note) },
      h(Approve, { standing: true, onClick() {} }, 'Trust command and output'),
      h(Approve, { onClick() {} }, 'Run once'))))

const SHUT = /(^|\s)disabled=""/

test('a standing approve is shut while the note holds text, says why, and the plain approve is not', () => {
  const [standing, plain] = buttons(approves('use config.toml'))
  assert.equal(standing.label, 'Trust command and output')
  assert.match(standing.attributes, SHUT)
  assert.match(standing.attributes, /aria-disabled="true"/)
  assert.match(standing.attributes, new RegExp(`aria-description="${STANDING_TAKES_NO_NOTE}"`))
  assert.equal(plain.label, 'Run once')
  assert.doesNotMatch(plain.attributes, SHUT)
  assert.doesNotMatch(plain.attributes, /aria-description/)
})

test('a standing approve is open with a blank note or no note field', () => {
  for (const note of [null, '', '   ']) {
    for (const button of buttons(approves(note))) {
      assert.doesNotMatch(button.attributes, SHUT, `${JSON.stringify(note)}: ${button.label}`)
    }
  }
})

test('a standing approve waiting on rows still says how many are left, note or none', () => {
  const waiting = { ...MEASURED, left: 2 }
  const markup = renderToStaticMarkup(
    h(ShownContext.Provider, { value: waiting },
      h(NoteContext.Provider, { value: noting('use config.toml') },
        h(Approve, { standing: true, onClick() {} }, 'Trust command and output'))))
  const [standing] = buttons(markup)
  assert.match(standing.attributes, SHUT)
  assert.doesNotMatch(standing.attributes, new RegExp(STANDING_TAKES_NO_NOTE))
})
