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
const noting = (text, open = false) => ({ refusal: 'Don’t write', text, setText() {}, open, setOpen() {}, refuse() {} })
const buttons = (markup) => [...markup.matchAll(/<button([^>]*)>(.*?)<\/button>/g)].map(([, attributes, label]) => ({ attributes, label }))
// Both of the toggle's labels are drawn so it keeps one width; `data-open` says which one shows.
const toggleOf = (markup) => buttons(markup).find((button) => /answer-note-toggle/.test(button.attributes))

test('a noting answers row draws the "Add a note" toggle, closed', () => {
  const markup = renderToStaticMarkup(h(Answers, { noting: { refusal: 'Don’t write', refuse() {} } }, h(Approve, { onClick() {} }, 'Apply this change')))
  const toggle = toggleOf(markup)
  assert.ok(toggle, markup)
  assert.match(toggle.attributes, /aria-expanded="false"/)
  assert.match(toggle.label, /data-open="false"><span>Add a note<\/span><span>Remove note<\/span>/)
  assert.doesNotMatch(markup, /<input/, 'the field is not open until the toggle is pressed')
})

test('the open toggle reads "Remove note" in the same cell and says it is expanded', () => {
  const toggle = toggleOf(renderToStaticMarkup(h(NoteContext.Provider, { value: noting('', true) }, h(NoteField))))
  assert.match(toggle.attributes, /aria-expanded="true"/)
  assert.match(toggle.label, /data-open="true"><span>Add a note<\/span><span>Remove note<\/span>/)
})

test('the open field names the card\'s own refusal that Enter sends', () => {
  for (const refusal of ['Don’t write', 'Don’t run', 'Don’t call']) {
    const markup = renderToStaticMarkup(h(NoteContext.Provider, { value: { ...noting('', true), refusal } }, h(NoteField)))
    assert.match(markup, new RegExp(`class="answer-note-hint"[^>]*>Enter sends it with “${refusal}”<`))
    assert.match(markup, new RegExp(`<input[^>]*aria-description="Enter sends it with “${refusal}”"`))
  }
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

// The cards that take a note (Transcript.tsx). Only a write, a run and a call draw the field;
// every other question stays buttons only (PROMPT-12). A Leo button is drawn as a plain one that
// keeps its `onClick` in `pressed`, so a test can press it, and the card's answers row is wrapped
// so the `noting` it is given, which Enter in the field calls, is kept in `noted`.
const pressed = []
const noted = []
globalThis.__answerNote = { pressed, noted }
const cardsLeo = {
  name: 'answer-note-cards',
  setup(built) {
    built.onResolve({ filter: /^@brave\/nala\/react\/button$/ }, () => ({ path: 'button', namespace: 'answer-note' }))
    built.onResolve({ filter: /\/Approval$/ }, ({ importer }) =>
      importer.endsWith('Transcript.tsx') ? { path: 'approval', namespace: 'answer-note' } : undefined)
    built.onLoad({ filter: /^button$/, namespace: 'answer-note' }, () => ({
      loader: 'js',
      resolveDir: process.cwd(),
      contents: `import { createElement } from 'react'
        export default function Button({ className, isDisabled, onClick, children }) {
          globalThis.__answerNote.pressed.push({ className, children, onClick })
          return createElement('button', { className, disabled: !!isDisabled }, children)
        }`,
    }))
    built.onLoad({ filter: /^approval$/, namespace: 'answer-note' }, () => ({
      loader: 'tsx',
      resolveDir: process.cwd(),
      contents: `import * as real from './src/renderer/components/Approval.tsx'
        export * from './src/renderer/components/Approval.tsx'
        export function Answers(props) {
          globalThis.__answerNote.noted.push(props.noting)
          return real.Answers(props)
        }`,
    }))
  },
}

const cards = await (async () => {
  const source = (await build({
    stdin: {
      contents: `export * from './src/renderer/components/Transcript.tsx'
        export { NoteContext } from './src/renderer/components/Approval.tsx'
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
    plugins: [cardsLeo],
  })).outputFiles[0].text
  const module = { exports: {} }
  new Function('require', 'module', 'exports', source)(require, module, module.exports)
  return module.exports
})()

const { CASES } = await import('./shown-cases.mjs')
const ENTRY = {
  confirm: t.asked, run: t.askedRun, output: t.askedOutput, vet: t.askedVet, vouch: t.askedVouch, fetch: t.askedFetch,
  server: t.askedServer, manifest: t.askedManifest, exposure: t.askedExposure, 'mcp-server': t.askedMcpServer,
  'mcp-tools': t.askedMcpTools, 'mcp-call': t.askedMcpCall, 'mcp-move': t.askedMcpMove, host: t.askedHost, path: t.askedPath, 'plugin-hook': t.askedPluginHook,
}
const NOTED = new Set(['confirm', 'run', 'mcp-call'])
const caseOf = (kind) => Object.values(CASES).find((found) => found.kind === kind)

const drawCard = (entry, onDecide = () => {}) => {
  pressed.length = 0
  noted.length = 0
  return renderToStaticMarkup(h(cards.Row, { entry, onDecide, onAnswer() {}, onFork() {}, forkable: true }))
}

test('a write, a run and a call draw the note toggle, and no other card does', () => {
  for (const kind of ['output', 'vouch', 'vet', 'fetch', 'host', 'path', 'plugin-hook', 'manifest']) assert.ok(caseOf(kind), `${kind} is among the cases`)
  for (const [name, found] of Object.entries(CASES)) {
    if (!(found.kind in ENTRY)) continue
    const markup = drawCard(ENTRY[found.kind](found.request))
    if (NOTED.has(found.kind)) {
      assert.match(markup, /answer-note-toggle[^>]*>.*?<span>Add a note<\/span>/, `${name} draws the toggle\n${markup}`)
      assert.ok(typeof noted[0]?.refuse === 'function', `${name} gives its answers row a noting`)
    } else {
      assert.doesNotMatch(markup, /Add a note|answer-note/, `${name} draws no note field`)
      assert.ok(noted.every((noting) => noting === undefined), `${name} gives its answers row no noting`)
    }
  }
})

test('Enter in a card\'s field sends the plain no with the note', () => {
  for (const kind of NOTED) {
    const found = caseOf(kind)
    const calls = []
    drawCard(ENTRY[kind](found.request), (...args) => calls.push(args))
    noted[0].refuse('use config.toml')
    assert.deepEqual(calls, [[kind, found.request.request, false, false, 'use config.toml']])
  }
})

test('each card names its own refusal and says whether it holds a standing answer', () => {
  const REFUSAL = { confirm: 'Don’t write', run: 'Don’t run', 'mcp-call': 'Don’t call' }
  for (const kind of NOTED) {
    const found = caseOf(kind)
    const markup = drawCard(ENTRY[kind](found.request))
    assert.equal(noted[0].refusal, REFUSAL[kind])
    assert.ok(markup.includes(`>${REFUSAL[kind]}<`), `${kind} has a button reading ${REFUSAL[kind]}`)
    const standing = /approve always/.test(markup)
    assert.equal(!!noted[0].standing, standing, `${kind}: standing is ${standing}`)
  }
  const run = caseOf('run').request
  drawCard(t.askedRun({ ...run, canBeRemembered: true }))
  assert.equal(noted[0].standing, true)
  drawCard(t.askedRun({ ...run, canBeRemembered: false }))
  assert.equal(noted[0].standing, false)
  const call = caseOf('mcp-call').request
  drawCard(t.askedMcpCall({ ...call, mayStand: true }))
  assert.equal(noted[0].standing, true)
  drawCard(t.askedMcpCall({ ...call, mayStand: false }))
  assert.equal(noted[0].standing, false)
})

// The card's own reject and plain approve, drawn in a row whose note already holds text.
const pressedIn = (note, element) => {
  pressed.length = 0
  renderToStaticMarkup(h(cards.ShownContext.Provider, { value: MEASURED },
    h(cards.NoteContext.Provider, { value: note === null ? null : noting(note) }, element)))
  return pressed
}

test('pressing the reject or the plain approve with a note calls onDecide with the note', () => {
  for (const kind of NOTED) {
    const calls = []
    const onDecide = (...args) => calls.push(args)
    pressedIn('use config.toml', h(cards.NotedReject, { kind, request: 7, onDecide }, 'Don’t'))[0].onClick()
    pressedIn('use config.toml', h(cards.NotedApprove, { kind, request: 7, onDecide }, 'Once'))[0].onClick()
    assert.deepEqual(calls, [[kind, 7, false, false, 'use config.toml'], [kind, 7, true, false, 'use config.toml']])
  }
})

test('without a note the reject and the plain approve answer as before', () => {
  for (const note of [null, '']) {
    const calls = []
    const onDecide = (...args) => calls.push(args)
    pressedIn(note, h(cards.NotedReject, { kind: 'confirm', request: 7, onDecide }, 'Don’t'))[0].onClick()
    pressedIn(note, h(cards.NotedApprove, { kind: 'confirm', request: 7, onDecide }, 'Once'))[0].onClick()
    assert.deepEqual(calls, [['confirm', 7, false], ['confirm', 7, true]])
  }
})

test('a decided card says the note that went with the answer', () => {
  const write = caseOf('confirm').request
  const [refused] = t.decide([t.asked(write)], 'confirm', write.request, 'reject', false, 'use config.toml')
  // The verdict, then the subject, then the note in its own span, so the note is the part cut.
  const NOTE = (note) => new RegExp(`<span class="decided-note" data-whole="false" data-tooltip="${note}">with the note “${note}”</span>`)
  const line = drawCard(refused)
  assert.match(line, /<span class="decided-text">You refused this write<\/span><code class="decided-subject"[^>]*>[^<]+<\/code><span class="decided-note"/)
  assert.match(line, NOTE('use config.toml'))
  const [plain] = t.decide([t.asked(write)], 'confirm', write.request, 'reject', false)
  assert.doesNotMatch(drawCard(plain), /decided-note|with the note/)
  const run = caseOf('run').request
  const [ran] = t.decide([t.askedRun(run)], 'run', run.request, 'approve', false, 'then stop')
  assert.match(drawCard(ran), /You ran this once<\/span>/)
  assert.match(drawCard(ran), NOTE('then stop'))
  const call = caseOf('mcp-call').request
  const [called] = t.decide([t.askedMcpCall(call)], 'mcp-call', call.request, 'reject', false, 'not today')
  assert.match(drawCard(called), /You refused this call( and the later ones listed with it)?<\/span>/)
  assert.match(drawCard(called), NOTE('not today'))
})

test('a 500-character note is drawn whole on the decided line and in its tooltip', () => {
  const write = caseOf('confirm').request
  const long = 'Put these in config.toml instead '.repeat(16).slice(0, NOTE_LIMIT)
  const [refused] = t.decide([t.asked(write)], 'confirm', write.request, 'reject', false, long)
  assert.match(drawCard(refused), new RegExp(`data-tooltip="${long}">with the note “${long}”</span>`))
})
