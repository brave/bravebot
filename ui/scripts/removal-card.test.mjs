// What the approval card says where the write it asks about removes a file
// ([CHECKOUT-14](../../docs/specs/checkouts.md#CHECKOUT-14)).
//
// The card is rendered through `react-dom/server` and the markup is what is asserted on.

import test from 'node:test'
import assert from 'node:assert/strict'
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

const removal = (decision = null) => ({
  ...t.asked({
    request: 6,
    path: 'old.txt',
    shownPath: 'old.txt',
    intent: 'remove',
    existing: true,
    untrusted: false,
    remark: null,
    exact: true,
    changes: [{ kind: 'removed', line: 1, text: 'old line' }],
  }),
  decision,
})

const buttons = (markup) => [...markup.matchAll(/<(?:leo-)?button[^>]*>(.*?)<\/(?:leo-)?button>/g)].map((found) => found[1].replace(/<[^>]*>/g, ''))

test('a removal is answered with buttons that keep or delete the file', () => {
  const labels = buttons(draw(removal()))

  assert.ok(labels.includes('Keep the file'), labels.join(' | '))
  assert.ok(labels.includes('Delete this file'), labels.join(' | '))
  for (const write of ['Apply this change', 'Create this file', 'Don’t write']) {
    assert.ok(!labels.includes(write), labels.join(' | '))
  }
})

test('an answered removal says whether the file was deleted or kept', () => {
  const approved = draw(removal('approve'))
  const refused = draw(removal('reject'))

  assert.ok(approved.includes('You approved this deletion'), approved)
  assert.ok(refused.includes('You kept this file'), refused)
  assert.doesNotMatch(approved + refused, /You (approved|refused) this write/)
})
