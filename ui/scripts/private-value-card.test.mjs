// What the run card and the fetch card draw for an action that holds a value the person
// registered as private (issue 4502, `permissions.privateValues`).
//
// The bridge sends `privateValue`, a phrase such as "an email address", and never the value. For
// such a run it sends `canBeRemembered: false`, and for such a fetch `maySession: false`, so the
// rule that nothing lasts is the agent's (`RunRequest::can_be_remembered`,
// `FetchRequest::may_keep_the_host`) and the card carries no copy of it. The card draws one row with
// the phrase, the sentence the terminal says (`prompt-private-value`), and offers the answers those
// two fields allow: here, no "Trust command and output", no "Remembered approval" line and no
// "Fetch from this site for this chat". The one-time yes still sends the plain answer. A card whose
// payload has no `privateValue` draws as it always did.
//
// The card is rendered through `react-dom/server` and the markup is what is asserted on. A press is
// read off the element the card gave the answer, as answer-note.test.mjs does.
//
// The plausible wrong implementations these tests exist for:
//  - a card that draws no row for the phrase, so the person is asked without being told why no
//    answer is remembered;
//  - a card that still draws "Trust command and output", "Remembered approval:" or "Fetch from this
//    site for this chat" beside the phrase for a payload that says it cannot be remembered, or one
//    that hides a standing answer the payload offers because a phrase is there (a second copy of
//    the agent's rule in the card);
//  - a card that draws the phrase and sends the standing answer from its one yes.

import test from 'node:test'
import assert from 'node:assert/strict'
import { build } from 'esbuild'
import { createRequire } from 'node:module'

const require = createRequire(import.meta.url)
const React = require('react')
const { renderToStaticMarkup } = require('react-dom/server')

// Every `Approve` the card draws, with the `onClick` the card gave it. The real `Approve` is wrapped
// rather than replaced, so the markup is the real one, and the card's own handler is read without
// the measured-on-screen gate that a server render can never open.
const approves = []
globalThis.__privateValueCard = { approves }
const recordApproves = {
  name: 'record-approves',
  setup(built) {
    built.onResolve({ filter: /\/Approval$/ }, ({ importer }) =>
      importer.endsWith('Transcript.tsx') ? { path: 'approval', namespace: 'private-value' } : undefined)
    built.onLoad({ filter: /^approval$/, namespace: 'private-value' }, () => ({
      loader: 'tsx',
      resolveDir: process.cwd(),
      contents: `import * as real from './src/renderer/components/Approval.tsx'
        export * from './src/renderer/components/Approval.tsx'
        export function Approve(props) {
          globalThis.__privateValueCard.approves.push(props)
          return real.Approve(props)
        }`,
    }))
  },
}

async function load(path, plugins = []) {
  const source = (await build({
    entryPoints: [path],
    bundle: true,
    write: false,
    platform: 'node',
    format: 'cjs',
    jsx: 'automatic',
    external: ['react', 'react-dom', 'react/jsx-runtime'],
    plugins,
  })).outputFiles[0].text
  const module = { exports: {} }
  new Function('require', 'module', 'exports', source)(require, module, module.exports)
  return module.exports
}

const { Row } = await load('src/renderer/components/Transcript.tsx', [recordApproves])
const t = await load('src/renderer/transcript.ts')

/** The card, and every answer pressing something on it sent. */
function draw(entry) {
  const sent = []
  approves.length = 0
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

const PHRASE = 'an email address'

/** What the bridge sends beside the phrase: no answer that lasts, from the agent's own accessors. */
const heldRun = { privateValue: PHRASE, canBeRemembered: false }
const heldFetch = { privateValue: PHRASE, maySession: false }

/** A run as the bridge sends it, one that could be remembered unless it holds a private value. */
const askedRun = (overrides = {}) =>
  t.askedRun({
    request: 3,
    line: 'make release',
    plan: '/usr/bin/make release',
    stages: [{ program: 'make', resolved: '/usr/bin/make', shownBinary: '/usr/bin/make', args: ['release'], display: 'make release' }],
    directory: '/home/someone/project',
    shownDirectory: '/home/someone/project',
    releasesPrivate: false,
    ambient: [],
    confinement: null,
    unconfined: false,
    canBeRemembered: true,
    vouches: [{ program: '/usr/bin/make', args: ['release'], display: 'make release' }],
    summary: 'run 1 step in /home/someone/project',
    ...overrides,
  })

/** A fetch as the bridge sends it, one the host could be kept for unless it holds a private value. */
const askedFetch = (overrides = {}) =>
  t.askedFetch({
    request: 7,
    url: 'https://docs.example.com/api',
    host: 'docs.example.com',
    ambient: [],
    maySession: true,
    summary: 'fetch from docs.example.com',
    ...overrides,
  })

// The run card also draws the note toggle (PROMPT-12), which is not an answer, so it is left out.
const buttons = (markup) => [...markup.matchAll(/<(?:leo-)?button[^>]*>(.*?)<\/(?:leo-)?button>/g)].map((found) => found[1]).filter((label) => label !== 'Show' && label !== 'Hide' && !label.includes('Add a note'))

const element = (markup, name) => {
  const found = markup.match(new RegExp(`<(\\w+)[^>]*data-test="${name}"[^>]*>([\\s\\S]*?)</\\1>`))
  return found && { attributes: found[0].slice(0, found[0].indexOf('>')), body: found[2] }
}

test('a run holding a private value draws one row with the phrase, as a row the approval waits on', () => {
  const { markup } = draw(askedRun(heldRun))

  const row = element(markup, 'private-value')
  assert.ok(row, markup)
  assert.match(row.attributes, /class="permission-scope"/)
  assert.match(row.attributes, /data-deciding="all"/)
  assert.ok(row.body.includes(`<strong>Private value:</strong> this holds ${PHRASE} you registered as private`), row.body)
  assert.ok(row.body.includes('no answer here is remembered'), row.body)
  assert.equal(markup.split('data-test="private-value"').length, 2, 'the row is drawn once')
})

test('a run holding a private value offers no lasting answer where the payload says it cannot be remembered', () => {
  const { markup } = draw(askedRun(heldRun))

  for (const lasting of ['Trust command and output', 'Remembered approval:', 'approve always', 'Revoke through Permissions']) {
    assert.ok(!markup.includes(lasting), `drew ${lasting}: ${markup}`)
  }
  assert.deepEqual(buttons(markup), ['Don’t run', 'Run once'])
  assert.ok(!markup.includes('data-deciding="standing"'), markup)
})

test('a run holding a private value is still answered once with the plain yes', () => {
  const { markup, sent } = draw(askedRun(heldRun))
  assert.ok(markup.includes('Run once'), markup)
  assert.equal(sent.length, 0, 'drawing the card answered it')

  // The one yes the card draws is the plain one, and pressing it answers (kind, request, true) with
  // no `remember`: nothing on a card holding a private value can send the standing answer.
  assert.deepEqual(approves.map((approve) => [approve.children, !!approve.standing]), [['Run once', false]])
  approves[0].onClick()
  assert.deepEqual(sent, [['run', 3, true]])

  const answered = t.decide([askedRun(heldRun)], 'run', 3, 'approve')
  assert.equal(answered[0].decision, 'approve')
  assert.equal(answered[0].remember, false, 'a one-time yes was recorded as a standing one')
  assert.ok(draw(answered[0]).markup.includes('You ran this once'))
})

test('a run without a private value draws as before: no row, and the standing answers where it could be remembered', () => {
  const { markup } = draw(askedRun())

  assert.equal(element(markup, 'private-value'), null, markup)
  assert.ok(!markup.includes('registered as private'), markup)
  assert.deepEqual(buttons(markup), ['Don’t run', 'Trust command and output', 'Run once'])
  assert.ok(markup.includes('Remembered approval:'), markup)

  const forbidden = draw(askedRun({ canBeRemembered: false })).markup
  assert.deepEqual(buttons(forbidden), ['Don’t run', 'Run once'])
})

test('a fetch holding a private value draws one row with the phrase, as a row the approval waits on', () => {
  const { markup } = draw(askedFetch(heldFetch))

  const row = element(markup, 'private-value')
  assert.ok(row, markup)
  assert.match(row.attributes, /class="permission-scope"/)
  assert.match(row.attributes, /data-deciding="all"/)
  assert.ok(row.body.includes(`<strong>Private value:</strong> this holds ${PHRASE} you registered as private`), row.body)
  assert.equal(markup.split('data-test="private-value"').length, 2, 'the row is drawn once')
  assert.ok(markup.includes('docs.example.com'), 'the host stays on the card')
})

test('a fetch holding a private value offers no session answer where the payload says it may not be kept', () => {
  const { markup } = draw(askedFetch(heldFetch))

  assert.deepEqual(buttons(markup), ['Don’t fetch', 'Fetch once'])
  for (const lasting of ['Fetch from this site for this chat', 'for this chat', 'approve always', 'without showing it to you']) {
    assert.ok(!markup.includes(lasting), `drew ${lasting}: ${markup}`)
  }
  assert.ok(markup.includes('the next fetch asks again'), markup)
})

test('a fetch holding a private value is still answered once with the plain yes', () => {
  const { markup, sent } = draw(askedFetch(heldFetch))
  assert.equal(sent.length, 0, 'drawing the card answered it')
  assert.deepEqual(approves.map((approve) => [approve.children, !!approve.standing]), [['Fetch once', false]])
  approves[0].onClick()
  assert.deepEqual(sent, [['fetch', 7, true]])
  assert.ok(!markup.includes('for this chat'), markup)

  const entries = [askedFetch(heldFetch)]
  const approved = t.decide(entries, 'fetch', 7, 'approve')
  assert.equal(approved[0].decision, 'approve')
  assert.equal(approved[0].remember, false, 'a one-time yes was recorded as keeping the host')
  assert.ok(draw(approved[0]).markup.includes('You allowed this fetch'))
})

test('a fetch without a private value draws as before: no row, and the session answer where it may be kept', () => {
  const kept = draw(askedFetch()).markup
  assert.equal(element(kept, 'private-value'), null, kept)
  assert.ok(!kept.includes('registered as private'), kept)
  assert.deepEqual(buttons(kept), ['Don’t fetch', 'Fetch from this site for this chat', 'Fetch once'])

  const once = draw(askedFetch({ maySession: false })).markup
  assert.deepEqual(buttons(once), ['Don’t fetch', 'Fetch once'])
})

test('the phrase is drawn as text and never as markup', () => {
  // The phrase comes from the bridge, but nothing on the card turns it into markup.
  const forged = '<img src="https://example.com/x.png"><a href="https://example.com">x</a>'
  for (const entry of [askedRun({ ...heldRun, privateValue: forged }), askedFetch({ ...heldFetch, privateValue: forged })]) {
    const { markup } = draw(entry)
    for (const forbidden of ['<img', '<a ', '<a>']) {
      assert.ok(!markup.includes(forbidden), `drew ${forbidden}: ${markup}`)
    }
    assert.ok(markup.includes('&lt;img src=&quot;https://example.com/x.png&quot;&gt;'), markup)
  }
})

test('a private-value card that was answered or whose turn ended offers nothing further', () => {
  for (const [make, held] of [[askedRun, heldRun], [askedFetch, heldFetch]]) {
    const answered = draw({ ...make(held), decision: 'approve' }).markup
    assert.deepEqual(buttons(answered), [])
    for (const lasting of ['Trust command and output', 'Remembered approval:', 'Fetch from this site for this chat']) {
      assert.ok(!answered.includes(lasting), lasting)
    }

    const interrupted = draw({ ...make(held), interrupted: true }).markup
    assert.deepEqual(buttons(interrupted), [])
    assert.ok(interrupted.includes('Nobody answered this'), interrupted)
  }
})
