// What the window shows when the model asks that programs may reach a path outside the workspace.
//
// [SANDBOX-28](../../docs/specs/sandboxing.md#SANDBOX-28) says the person is asked, shown the path
// and whether programs may write there, and that a yes lasts for the session and saves nothing.
//
// The card is rendered through `react-dom/server` and the markup is what is asserted on.

import test from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { buildSync } from 'esbuild'
import { createRequire } from 'node:module'

const require = createRequire(import.meta.url)
const React = require('react')
const { renderToStaticMarkup } = require('react-dom/server')

function load(path) {
  const source = buildSync({
    entryPoints: [path],
    bundle: true,
    write: false,
    platform: 'node',
    format: 'cjs',
    jsx: 'automatic',
    external: ['react', 'react-dom', 'react/jsx-runtime'],
  }).outputFiles[0].text
  const module = { exports: {} }
  new Function('require', 'module', 'exports', source)(require, module, module.exports)
  return module.exports
}

const { Row } = load('src/renderer/components/Transcript.tsx')
const t = load('src/renderer/transcript.ts')

const draw = (entry) =>
  renderToStaticMarkup(
    React.createElement(Row, { entry, onDecide() {}, onAnswer() {}, onFork() {}, forkable: false }),
  )

const PATH = '/home/someone/datasets'
const WHY = 'the tests load fixtures from there'

const asked = (overrides = {}) => t.askedPath({ request: 8, shownPath: PATH, write: false, why: WHY, ...overrides })

const buttons = (markup) => [...markup.matchAll(/<(?:leo-)?button[^>]*>(.*?)<\/(?:leo-)?button>/g)].map((found) => found[1]).filter((label) => label !== 'Show' && label !== 'Hide')

test('the card draws the path in code, with read access, in a deciding row', () => {
  const markup = draw(asked())

  assert.ok(markup.includes('Let programs reach a path'), markup)
  const row = markup.match(/<div class="permission-scope" data-deciding="all">(.*?)<\/div>/)
  assert.ok(row, markup)
  assert.ok(row[1].includes('A yes lets every program this conversation starts <strong>read</strong> this path, which is outside'), row[1])
  assert.ok(row[1].includes(`<code class="reach-path">${PATH}</code>`), row[1])
})

test('a request to write says read and write', () => {
  const markup = draw(asked({ write: true }))

  assert.ok(markup.includes('<strong>read and write</strong> this path'), markup)
})

test('the head names the access, in the slot the host card counts in, and the answer waits on it', () => {
  const head = (markup) => markup.match(/<div class="confirm-head"([^>]*)>(.*?)<\/div>/)
  const read = head(draw(asked()))
  assert.ok(read, 'no head')
  assert.ok(read[1].includes('data-deciding="all"'), read[1])
  assert.ok(read[2].includes('<span class="counts">Read only</span>'), read[2])
  assert.ok(head(draw(asked({ write: true })))[2].includes('<span class="counts">Read and write</span>'))
})

test('the card draws the model’s reason', () => {
  assert.ok(draw(asked()).includes(WHY))
})

test('the card says how long a yes lasts, that nothing is saved, and that the folder is not trusted', () => {
  const markup = draw(asked())

  const rows = [...markup.matchAll(/<p class="permission-scope" data-deciding="all">(.*?)<\/p>/g)].map((found) => found[1])
  assert.deepEqual(rows, [
    'This lasts until this conversation ends. Nothing is saved, so the next conversation asks again.',
    'The folder is not marked trusted. Files in it are treated as they were before.',
  ])
})

test('a waiting question offers to keep the path out of reach or allow it, and nothing standing', () => {
  const markup = draw(asked())

  assert.deepEqual(buttons(markup), ['Keep it out of reach', 'Allow for this conversation'])
  assert.ok(!markup.includes('always'), markup)
  assert.ok(!markup.includes('session'), 'the card says conversation throughout')
})

test('a question that was answered says which way, and offers nothing further', () => {
  const allowed = draw({ ...asked(), decision: 'approve' })
  assert.ok(allowed.includes('You allowed reading this path for this conversation'), allowed)
  assert.deepEqual(buttons(allowed), [])
  const written = draw({ ...asked({ write: true }), decision: 'approve' })
  assert.ok(written.includes('You allowed reading and writing this path for this conversation'), written)

  const refused = draw({ ...asked(), decision: 'reject' })
  assert.ok(refused.includes('You kept this path out of reach'), refused)
  assert.deepEqual(buttons(refused), [])
})

test('a question whose turn ended first cannot be answered from its card', () => {
  const markup = draw({ ...asked(), interrupted: true })

  assert.deepEqual(buttons(markup), [])
  assert.ok(markup.includes('Nobody answered this'), markup)
  assert.ok(markup.includes(PATH), 'the path stays on the card')
})

test('the path and the reason are drawn as text and never as markup', () => {
  const forged = '<img src="https://example.com/x.png"><a href="https://example.com">x</a>'
  const markup = draw(asked({ shownPath: forged, why: forged }))

  for (const forbidden of ['<img', '<a ', '<a>']) {
    assert.ok(!markup.includes(forbidden), `drew ${forbidden}: ${markup}`)
  }
})

test('only an answer to this question is drawn on it', () => {
  const entries = [asked()]
  assert.equal(t.outstanding(entries).kind, 'path')

  for (const other of Object.keys(t.REPLY).filter((kind) => kind !== 'path')) {
    assert.equal(t.decide(entries, other, 8, 'approve')[0].decision, null, other)
  }
  assert.equal(t.decide(entries, 'path', 9, 'approve')[0].decision, null, 'another request')
  assert.equal(t.decide(entries, 'path', 8, 'approve')[0].decision, 'approve')
})

test('the window sends the answer on a channel the main process lets through', () => {
  assert.equal(t.REPLY.path, 'path.reply')

  // The renderer may call only the methods the main process lists, so a reply channel missing
  // from the list is an answer that is dropped and a turn that waits on it.
  const main = readFileSync('src/main/index.ts', 'utf8')
  const start = main.indexOf('const ALLOWED = new Set([')
  const end = main.indexOf('])', start)
  assert.ok(start >= 0 && end > start, 'the allow-list is not where this test looks for it')
  const allowed = new Set([...main.slice(start, end).matchAll(/'([a-z.-]+)'/g)].map((found) => found[1]))
  assert.ok(allowed.has('path.reply'), 'path.reply is not in the allow-list')
})
