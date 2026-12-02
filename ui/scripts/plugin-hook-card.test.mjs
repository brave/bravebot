// What the window shows before a hook a plugin carries first runs.
//
// [HOOK-11](../../docs/specs/hooks.md#HOOK-11) says the question names the plugin, the moment and
// every word of the argv, that the plugin's text is marked, and that the person is told whether a
// yes is saved.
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
const { apply } = load('src/renderer/apply.ts')

const draw = (entry) =>
  renderToStaticMarkup(
    React.createElement(Row, { entry, onDecide() {}, onAnswer() {}, onFork() {}, forkable: false }),
  )

const ARGV = ['/plugins/demo/run.sh', 'two words', '--last']
const REQUEST = { request: 8, plugin: 'demo-plugin', moment: 'turn-started', argv: ARGV, records: true, hidden: 0, hiddenNote: null }

const asked = (overrides = {}) => t.askedPluginHook({ ...REQUEST, ...overrides })

const buttons = (markup) => [...markup.matchAll(/<(?:leo-)?button[^>]*>(.*?)<\/(?:leo-)?button>/g)].map((found) => found[1]).filter((label) => label !== 'Show' && label !== 'Hide')

test('the card names the plugin and the moment, and lists every word on a row of its own, in order', () => {
  const markup = draw(asked())

  assert.match(markup, /<div class="plugin-hook-name"><code>demo-plugin<\/code><\/div>/, markup)
  assert.match(markup, /Moment:<\/strong><div class="plugin-hook-moment"><code>turn-started<\/code><\/div>/, markup)
  assert.match(markup, /Runs, one word to a row:<\/strong><ol class="plugin-hook-argv">/, markup)
  const list = markup.match(/<ol class="plugin-hook-argv">(.*?)<\/ol>/)?.[1]
  assert.deepEqual([...list.matchAll(/<li><code>(.*?)<\/code><\/li>/g)].map((found) => found[1]), ARGV)
})

test('two words that join to the same line are drawn apart from one', () => {
  assert.notEqual(draw(asked({ argv: ['sh', 'a b'] })), draw(asked({ argv: ['sh', 'a', 'b'] })))
})

const paragraphs = (markup) => [...markup.matchAll(/<p class="permission-scope" data-deciding="all">(.*?)<\/p>/g)].map((found) => found[1])

test('the card says when the program starts, and in a paragraph of its own what a yes and a no do', () => {
  const starts = 'This hook starts a program the plugin carries, with your own access, at every <code>turn-started</code>.'
  assert.deepEqual(paragraphs(draw(asked())), [
    starts,
    'A yes is saved in ~/.bravebot/hooks-approved, so this exact hook and these plugin files are not asked about again. A no is not saved, and a later conversation asks again.',
  ])
  assert.deepEqual(paragraphs(draw(asked({ records: false }))), [
    starts,
    'A yes lasts until this conversation ends and is not saved. A no is not asked again in this conversation.',
  ])
})

test('the card draws the agent’s sentence about characters that draw as nothing, and none without it', () => {
  const note = 'Zq9 sentence the agent worded'
  const noted = draw(asked({ hidden: 1, hiddenNote: note }))
  assert.ok(noted.includes(note), noted)
  assert.ok(noted.indexOf(note) < noted.indexOf('plugin-hook-name'), 'the sentence is above the plugin’s rows')
  assert.ok(!draw(asked()).includes('hidden-characters'))
})

test('a waiting question offers one no and one yes, and the yes says whether it is saved', () => {
  assert.deepEqual(buttons(draw(asked())), ['Don’t run it', 'Allow and save'])
  assert.deepEqual(buttons(draw(asked({ records: false }))), ['Don’t run it', 'Allow for this conversation'])
})

test('a question that was answered says which way, and folds without the plugin’s text', () => {
  for (const [decision, said] of [['approve', 'You allowed this plugin’s hook'], ['reject', 'You refused this plugin’s hook']]) {
    const markup = draw({ ...asked(), decision })
    assert.ok(markup.includes(said), markup)
    assert.deepEqual(buttons(markup), [])
    for (const text of ['demo-plugin', ...ARGV]) assert.ok(!markup.includes(text), `${text} is drawn outside its marked container: ${markup}`)
  }
})

test('a question whose turn ended first cannot be answered from its card', () => {
  const markup = draw({ ...asked(), interrupted: true })

  assert.deepEqual(buttons(markup), [])
  assert.ok(markup.includes('Nobody answered this'), markup)
  for (const word of ARGV) assert.ok(markup.includes(word), 'the words stay on the card')
})

test('the plugin’s name and words are drawn as text and never as markup', () => {
  const forged = '<img src="https://example.com/x.png"><a href="https://example.com">x</a>'
  const markup = draw(asked({ plugin: forged, argv: [forged] }))

  for (const forbidden of ['<img', '<a ', '<a>']) {
    assert.ok(!markup.includes(forbidden), `drew ${forbidden}: ${markup}`)
  }
})

test('only an answer to this question is drawn on it', () => {
  const entries = [asked()]
  assert.equal(t.outstanding(entries).kind, 'plugin-hook')

  for (const other of Object.keys(t.REPLY).filter((kind) => kind !== 'plugin-hook')) {
    assert.equal(t.decide(entries, other, 8, 'approve')[0].decision, null, other)
  }
  assert.equal(t.decide(entries, 'plugin-hook', 9, 'approve')[0].decision, null, 'another request')
  assert.equal(t.decide(entries, 'plugin-hook', 8, 'approve')[0].decision, 'approve')
})

test('find in the conversation reaches the plugin, the moment and every word', () => {
  const text = t.searchableText(asked())
  for (const word of ['demo-plugin', 'turn-started', ...ARGV]) assert.ok(text.includes(word), word)
})

test('the request that arrives becomes a waiting card', () => {
  let live = { entries: [], turns: {} }
  apply({ event: 'plugin-hook.request', session: 's', data: REQUEST }, (change) => { live = change(live) }, () => {}, () => {})

  assert.equal(live.entries.length, 1)
  assert.equal(live.entries[0].kind, 'plugin-hook')
  assert.equal(live.entries[0].decision, null)
  assert.deepEqual(live.entries[0].request, REQUEST)
})

test('the window sends the answer on a channel the main process lets through', () => {
  assert.equal(t.REPLY['plugin-hook'], 'plugin-hook.reply')

  // The renderer may call only the methods the main process lists, so a reply channel missing
  // from the list is an answer that is dropped and a turn that waits on it.
  const main = readFileSync('src/main/index.ts', 'utf8')
  const start = main.indexOf('const ALLOWED = new Set([')
  const end = main.indexOf('])', start)
  assert.ok(start >= 0 && end > start, 'the allow-list is not where this test looks for it')
  const allowed = new Set([...main.slice(start, end).matchAll(/'([a-z.-]+)'/g)].map((found) => found[1]))
  assert.ok(allowed.has('plugin-hook.reply'), 'plugin-hook.reply is not in the allow-list')
})
