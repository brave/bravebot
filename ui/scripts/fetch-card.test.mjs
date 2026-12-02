// What the fetch card puts in front of a person, and what an answer to it reaches.
//
// [FETCH-2](../../docs/specs/tools/fetch-url.md#FETCH-2) says every fetch asks, and that whoever
// is asked is shown the address and, separately, the host it reaches. This window is the third
// surface that asks, so it owes the same two lines, and what FETCH-1 and FETCH-3 state: no answer
// here trusts what comes back, and only the answer for this chat outlasts the one fetch.
//
// The card is rendered through `react-dom/server` and the markup is what is asserted on, because
// what a person can press and what a click could follow are properties of the markup. The reply
// table is read by importing it and the allow-list by reading its source: the main process is not
// something a test can import without an Electron to run it in.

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

const { Row, FetchAnswers } = load('src/renderer/components/Transcript.tsx')
const t = load('src/renderer/transcript.ts')

/** The card, and every answer pressing something on it sent. */
function draw(entry) {
  const sent = []
  const markup = renderToStaticMarkup(
    React.createElement(Row, {
      entry,
      onDecide: (...answer) => sent.push(answer),
      onAnswer() {},
      onFork() {},
      forkable: false,
    }),
  )
  return { markup, sent }
}

/** The question as the bridge sends it. */
const asked = (overrides = {}) =>
  t.askedFetch({
    request: 7,
    url: 'https://docs.example.com/api',
    host: 'docs.example.com',
    ambient: [],
    summary: 'fetch from docs.example.com',
    ...overrides,
  })

const buttons = (markup) => [...markup.matchAll(/<(?:leo-)?button[^>]*>(.*?)<\/(?:leo-)?button>/g)].map((found) => found[1]).filter((label) => label !== 'Show' && label !== 'Hide')

test('the host is drawn on a line of its own, as the agent read it', () => {
  // An address written to be misread: a person skimming it takes the first name, and the request
  // goes to the second. The card draws what it was sent and works nothing out from the address.
  const { markup } = draw(asked({ url: 'https://example.com@evil.test/docs', host: 'evil.test' }))

  assert.ok(markup.includes('<code class="path" data-deciding="first">https://example.com@evil.test/docs</code>'), markup)
  assert.match(markup, /Talking to:<\/strong> <code>evil\.test<\/code>/)
})

test('nothing on the card is something a click follows or a load fetches', () => {
  const { markup } = draw(asked())

  for (const forbidden of ['<a ', 'href=', 'src=', '<img', '<iframe']) {
    assert.ok(!markup.includes(forbidden), `drew ${forbidden}: ${markup}`)
  }
})

test('the card says what a yes does not grant', () => {
  const { markup } = draw(asked())

  assert.ok(markup.includes('What comes back stays confined however you answer'), markup)
  assert.ok(markup.includes('the next fetch asks again'), markup)
})

test('a fetch the bridge offers no session answer for offers a refusal and one fetch', () => {
  for (const maySession of [false, undefined]) {
    const { markup } = draw(asked({ maySession }))
    assert.deepEqual(buttons(markup), ['Don’t fetch', 'Fetch once'], String(maySession))
    assert.ok(!markup.includes('for this chat'), markup)
  }
})

// FETCH-3: the card offers to fetch the rest of the site for the chat where the bridge says it
// may, says what that covers beside the buttons, and pressing it sends the standing answer. A
// redirect is asked with two answers, so its card offers none.
test('a fetch the bridge offers it for has a third answer for this chat, which sends the standing answer', () => {
  const { markup, sent } = draw(asked({ maySession: true }))

  assert.deepEqual(buttons(markup), ['Don’t fetch', 'Fetch from this site for this chat', 'Fetch once'])
  assert.ok(markup.includes('without showing it to you, until the chat ends or the'), markup)
  assert.ok(markup.includes('<code>docs.example.com</code>'), markup)
  assert.equal(sent.length, 0)

  // Each button's own press, read off the element the card would render.
  const pressed = []
  const answers = FetchAnswers({ request: 7, host: 'docs.example.com', onDecide: (...answer) => pressed.push(answer) })
  const [refuse, session, once] = answers.props.children
  refuse.props.onClick()
  session.props.onClick()
  once.props.onClick()
  assert.deepEqual(pressed, [
    ['fetch', 7, false],
    ['fetch', 7, true, true],
    ['fetch', 7, true],
  ])

  const { markup: redirect } = draw(asked({ maySession: false, redirectedFrom: 'docs.example.com', host: 'elsewhere.test' }))
  assert.deepEqual(buttons(redirect), ['Don’t fetch', 'Fetch once'])
})

test('a session answer is recorded as one and drawn as one', () => {
  const entries = [asked({ maySession: true })]
  const kept = t.decide(entries, 'fetch', 7, 'approve', true)
  assert.equal(kept[0].decision, 'approve')
  assert.equal(kept[0].remember, true)
  assert.ok(draw(kept[0]).markup.includes('You allowed fetching from docs.example.com for this chat'))
  const once = t.decide(entries, 'fetch', 7, 'approve')
  assert.equal(once[0].remember, false)
  assert.ok(draw(once[0]).markup.includes('You allowed this fetch'))
  const refused = t.decide(entries, 'fetch', 7, 'reject', true)
  assert.equal(refused[0].remember, false, 'a refusal kept the host')
})

test('a fetch that was answered says which way, and offers nothing further', () => {
  const approved = draw({ ...asked(), decision: 'approve' }).markup
  assert.ok(approved.includes('You allowed this fetch'), approved)
  assert.deepEqual(buttons(approved), [])

  const refused = draw({ ...asked(), decision: 'reject' }).markup
  assert.ok(refused.includes('You refused this fetch'), refused)
  assert.deepEqual(buttons(refused), [])
})

test('a fetch whose turn ended first cannot be answered', () => {
  // The question is no longer waiting, so a button here would send an approval of nothing. The
  // address and the host stay, because the record of what was asked is still true.
  const { markup } = draw({ ...asked(), interrupted: true })

  assert.deepEqual(buttons(markup), [])
  assert.ok(markup.includes('Nobody answered this'), markup)
  assert.ok(markup.includes('docs.example.com'), markup)
})

test('reaching a metadata service says what is being handed over', () => {
  const { markup } = draw(
    asked({
      url: 'http://169.254.169.254/latest/meta-data/',
      host: '169.254.169.254',
      ambient: [{ authority: 'metadata-service', named: '169.254.169.254' }],
    }),
  )

  assert.ok(markup.includes('spends access that is yours elsewhere'), markup)
  assert.ok(markup.includes('hands out the credentials of the role it runs as'), markup)
  assert.ok(markup.includes('class="confirm fetch spends"'), markup)
})

test('an ordinary host says nothing of the sort', () => {
  for (const ambient of [[], undefined]) {
    const { markup } = draw(asked({ ambient }))
    assert.ok(!markup.includes('spends access that is yours elsewhere'), markup)
    assert.ok(!markup.includes('spends"'), markup)
  }
})

test('only an answer to a fetch is drawn on a fetch', () => {
  const entries = [asked()]
  assert.equal(t.outstanding(entries).kind, 'fetch')

  for (const other of Object.keys(t.REPLY).filter((kind) => kind !== 'fetch')) {
    assert.equal(t.decide(entries, other, 7, 'approve')[0].decision, null, other)
  }
  assert.equal(t.decide(entries, 'fetch', 8, 'approve')[0].decision, null, 'another request')
  assert.equal(t.decide(entries, 'fetch', 7, 'approve')[0].decision, 'approve')
  assert.equal(t.outstanding(t.decide(entries, 'fetch', 7, 'reject')), null)
})

test('a turn ending leaves the fetch unanswerable and out of an export', () => {
  const ended = t.interruptPending([asked()])

  assert.equal(t.outstanding(ended), null)
  assert.equal(t.decide(ended, 'fetch', 7, 'approve')[0].decision, null)
  assert.deepEqual(t.conversation([asked()], true), [])
  assert.equal(t.plainText(asked()), null)
})

test('every question answered with a yes or a no has a method, an event and a way through', () => {
  // The table is where a kind is written down, and three other places have to agree with it for
  // an answer to arrive: the union that declares the entry, the reducer that draws the question
  // when the agent asks it, and the main process, which forwards no method it was not told of.
  const transcript = readFileSync('src/renderer/transcript.ts', 'utf8')
  const apply = readFileSync('src/renderer/apply.ts', 'utf8')
  const main = readFileSync('src/main/index.ts', 'utf8')
  const allowed = main.slice(main.indexOf('const ALLOWED = new Set(['), main.indexOf('])', main.indexOf('const ALLOWED = new Set([')))

  assert.equal(t.REPLY.fetch, 'fetch.reply')
  for (const [kind, method] of Object.entries(t.REPLY)) {
    assert.equal(method, `${kind}.reply`)
    assert.ok(transcript.includes(`kind: '${kind}'`), `${kind} is not an entry`)
    assert.ok(apply.includes(`case '${kind}.request':`), `${kind}.request is not drawn`)
    assert.ok(allowed.includes(`'${method}'`), `${method} is not forwarded to the agent`)
  }
})
