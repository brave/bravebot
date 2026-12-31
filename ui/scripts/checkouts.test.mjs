// The checkouts dialog (#1050): what its rows say, that a change nobody vouched for keeps its
// marks, and that an apply holds the session until its one `done` or `error`.

import test from 'node:test'
import assert from 'node:assert/strict'
import { createRequire } from 'node:module'
import { readFileSync } from 'node:fs'
import React from 'react'
import { renderToStaticMarkup } from 'react-dom/server'
import { inPlaceModal, loadComponents, loadSync } from './render-support.mjs'
import { loadHooked, mount, until } from './hook-support.mjs'

const require = createRequire(import.meta.url)

// Leo draws its own elements from a `.svelte` bundle, so plain ones stand in for them here.
const plainNala = {
  name: 'plain-nala',
  setup(built) {
    built.onResolve({ filter: /^\.\.\/nala$/ }, () => ({ path: 'nala', namespace: 'plain-nala' }))
    built.onLoad({ filter: /.*/, namespace: 'plain-nala' }, () => ({
      loader: 'js',
      resolveDir: process.cwd(),
      contents: `import { createElement } from 'react'
        const tag = (name) => ({ children, className }) => createElement(name, { className }, children)
        export const Icon = ({ name }) => createElement('i', { 'data-icon': name })
        export const Button = ({ children, isDisabled, 'aria-label': label }) => createElement('button', { disabled: isDisabled, 'aria-label': label }, children)
        export const Label = tag('mark')
        export const Alert = tag('div')
        export const ProgressRing = tag('span')`,
    }))
  },
}

const { CheckoutRows, CheckoutChanges } = await loadComponents('src/renderer/components/Checkouts.tsx', [plainNala, inPlaceModal])
const { shortCommit, sizeWords, writtenLines } = loadSync('src/renderer/checkouts.ts')
const { apply } = loadSync('src/renderer/apply.ts')

const ROW = {
  id: 'c1', path: '/scratch/checkouts/c1', commit: '0123456789abcdef0123456789abcdef01234567', workedIn: true,
  written: ['src/a.rs', 'src/b.rs'], writtenMore: 0, referenced: 0, sizeBytes: 3 * 1024 * 1024, sizeWhole: true, applied: false,
}

const draw = (component, props) => renderToStaticMarkup(React.createElement(component, props))
const rows = (list, disabled = false) => draw(CheckoutRows, { rows: list, disabled, onShow() {}, onApply() {} })

test('a row gives the id, short commit, path, files written, size and whether it was brought back', () => {
  const markup = rows([ROW, { ...ROW, id: 'c2', applied: true }])
  for (const part of ['c1', '0123456789ab<', ROW.path, 'Written: src/a.rs, src/b.rs', '3,145,728 bytes on disk', 'Not brought back', 'Already brought back', 'aria-label="Apply c2"']) {
    assert.ok(markup.includes(part), part)
  }
  assert.doesNotMatch(markup, /remove|delete/i)
  assert.match(rows([ROW], true), /<button disabled=""[^>]*aria-label="Apply c1"/)
  assert.match(rows([]), /keeps no checkout/)
})

test('the words for a row say what was not listed, recorded or measured', () => {
  assert.equal(shortCommit(ROW.commit), '0123456789ab')
  assert.deepEqual(writtenLines({ ...ROW, writtenMore: 4, referenced: 2 }), [
    'Written: src/a.rs, src/b.rs and 4 more',
    '2 writes through a reference, whose paths were not recorded',
  ])
  assert.deepEqual(writtenLines({ ...ROW, written: [], referenced: 1 }), ['1 write through a reference, whose path was not recorded'])
  assert.deepEqual(writtenLines({ ...ROW, written: [] }), ['No written file was recorded'])
  assert.deepEqual(writtenLines({ ...ROW, written: [], workedIn: false }), ['Nothing was recorded done in it'])
  assert.equal(sizeWords(null, true), 'Size not measured')
  assert.equal(sizeWords(1, true), '1 byte on disk')
  assert.equal(sizeWords(1536, true), '1,536 bytes on disk')
  assert.equal(sizeWords(20 * 1024, false), 'At least 20,480 bytes on disk')
})

const file = (path, more = {}) => ({
  request: 0, path, shownPath: path, intent: 'overwrite', untrusted: false, remark: null, exact: true,
  changes: [{ kind: 'removed', line: 1, text: 'old line' }, { kind: 'added', line: 1, text: 'new line' }], ...more,
})

test('a change nobody vouched for is marked in the dialog as its approval card marks it', () => {
  const marked = draw(CheckoutChanges, { diff: { id: 'c1', files: [file('a.md', { untrusted: true })], left: [] } })
  const plain = draw(CheckoutChanges, { diff: { id: 'c1', files: [file('a.md')], left: [] } })
  for (const mark of [/class="confirm untrusted"/, /Untrusted source/, /nobody vouched for/]) {
    assert.match(marked, mark)
    assert.doesNotMatch(plain, mark)
  }
  // Nothing is answered from the dialog.
  assert.doesNotMatch(marked, /Don’t write|Approve/)
})

test('a removal is drawn as removed lines, and what is not offered is said', () => {
  const unshown = '(the file is not UTF-8 text or could not be read, so what it holds is not shown here)'
  const markup = draw(CheckoutChanges, { diff: { id: 'c1', files: [file('data.bin', { intent: 'remove', changes: [{ kind: 'removed', line: 1, text: unshown }] })], left: ['link.txt is a symbolic link, so it is not offered.'] } })
  assert.match(markup, />Delete</)
  assert.match(markup, /class="line removed"/)
  assert.ok(markup.includes(unshown))
  assert.ok(markup.includes('link.txt is a symbolic link'))
  assert.match(draw(CheckoutChanges, { diff: { id: 'c1', files: [], left: [] } }), /would ask about no file/)
})

function liveSession() {
  const session = { live: { handle: 's-1', entries: [], turns: {}, running: false, thinking: '', tokens: 0, rewind: [{ steps: 1 }] } }
  session.send = (event, data) => apply({ event, data }, (update) => { session.live = update(session.live) }, () => {}, () => {})
  return session
}

const DONE = { id: 'c1', applied: true, text: 'files from checkout c1 were brought back:\na.md was written', rewindable: true, trust: { rules: [] }, rewind: [{ steps: 1, files: ['a.md'] }] }

test('an apply holds the session until done, whose text is drawn as a notice', () => {
  const session = liveSession()
  session.send('checkouts.started', { id: 'c1' })
  assert.equal(session.live.running, true)
  session.send('confirm.request', file('a.md', { request: 7 }))
  assert.equal(session.live.entries.at(-1).kind, 'confirm')
  assert.equal(session.live.running, true)
  session.send('checkouts.done', DONE)
  assert.equal(session.live.running, false)
  assert.equal(session.live.entries.at(-1).kind, 'narration')
  assert.equal(session.live.entries.at(-1).text, DONE.text)
  // The question nobody answered can no longer be answered.
  assert.equal(session.live.entries.find((entry) => entry.kind === 'confirm').interrupted, true)
  // What was written joined the newest rewind point, so the list the event sends replaces the one held.
  assert.deepEqual(session.live.rewind, DONE.rewind)
})

test('an apply no rewind covers says Undo will not put the files back', () => {
  const session = liveSession()
  session.send('checkouts.started', { id: 'c1' })
  session.send('checkouts.done', { ...DONE, rewindable: false, rewind: [] })
  assert.deepEqual(session.live.entries.map((entry) => entry.kind), ['narration', 'narration'])
  assert.equal(session.live.entries[0].text, DONE.text)
  assert.match(session.live.entries[1].text, /^Undo does not cover these files/)
})

test('a rename answered while an apply asked leaves no Undo point, and the notice says so', () => {
  for (const [event, data] of [['checkouts.done', DONE], ['checkouts.error', { id: 'c1', message: 'refused', rewind: DONE.rewind }]]) {
    const session = liveSession()
    session.send('checkouts.started', { id: 'c1' })
    session.live = { ...session.live, rewind: [], renamedInTurn: true }
    session.send(event, data)
    assert.deepEqual(session.live.rewind, [], event)
    assert.equal(session.live.renamedInTurn, false, event)
    if (event === 'checkouts.done') assert.match(session.live.entries.at(-1).text, /^Undo does not cover these files/)
  }
})

test('an apply that failed frees the session and says why', () => {
  const session = liveSession()
  session.send('checkouts.started', { id: 'c9' })
  session.send('checkouts.error', { id: 'c9', message: 'this session keeps no checkout c9', rewind: [{ steps: 1 }] })
  assert.equal(session.live.running, false)
  assert.deepEqual(session.live.entries.map((entry) => entry.kind), ['error'])
  assert.ok(JSON.stringify(session.live.entries[0]).includes('this session keeps no checkout c9'))
})

// What the mounted dialog imports, with the modal's actions drawn in place and `call` held by the test.
const dialogStubs = {
  name: 'dialog-stubs',
  setup(built) {
    built.onResolve({ filter: /^(\.\.\/nala|\.\/Modal|\.\.\/request)$/ }, (args) => (
      args.path === './Modal' || args.importer.endsWith('Checkouts.tsx') ? { path: args.path, namespace: 'dialog-stubs' } : undefined))
    built.onLoad({ filter: /.*/, namespace: 'dialog-stubs' }, () => ({
      loader: 'js',
      resolveDir: process.cwd(),
      contents: `import { createElement } from 'react'
        export const call = (method, params) => globalThis.__checkoutCall(method, params)
        export function Modal({ children, actions }) { return createElement('div', null, children, createElement('footer', null, actions)) }
        export function Alert({ children }) { return createElement('div', { 'data-test': 'alert' }, children) }
        export function Button() { return null }
        export function Icon() { return null }`,
    }))
  },
}

test('the dialog closes only once an apply is accepted, and a read given up on draws nothing', async () => {
  const calls = []
  globalThis.__checkoutCall = (method, params) => new Promise((resolve, reject) => calls.push({ method, params, resolve, reject }))
  const { Checkouts } = await loadHooked('src/renderer/components/Checkouts.tsx', [dialogStubs, plainNala])
  let closed = 0
  const view = mount(() => React.createElement(Checkouts, { session: 's-1', running: false, onClose: () => { closed += 1 } }),
    ['Checkouts', 'CheckoutRows', 'CheckoutChanges', 'Modal', 'Alert'])
  calls[0].resolve({ checkouts: [ROW, { ...ROW, id: 'c2' }] })
  await until(() => view.find('checkout-show-c1'), 'the rows')

  view.find('checkout-show-c1').props.onClick()
  view.find('.modal-leading').props.onClick()
  view.find('checkout-show-c2').props.onClick()
  calls[2].resolve({ id: 'c2', files: [file('b.md')], left: ['link.txt is not offered'] })
  await until(() => view.find('checkout-left'), 'the changes of c2')
  calls[1].resolve({ id: 'c1', files: [], left: [] })
  await new Promise((resolve) => setTimeout(resolve, 5))
  assert.ok(view.find('checkout-left'), 'the read given up on replaced the later one')

  view.find('checkout-apply').props.onClick()
  assert.deepEqual([calls[3].method, calls[3].params], ['checkouts.apply', { session: 's-1', id: 'c2' }])
  assert.equal(closed, 0)
  calls[3].reject(new Error('this session is busy'))
  await until(() => view.find('alert'), 'the error')
  assert.equal(view.text('alert'), 'this session is busy')
  assert.equal(closed, 0)

  view.find('checkout-apply').props.onClick()
  calls[4].resolve({})
  await until(() => closed === 1, 'the dialog to close')
})

test('a dialog opened during a turn reads the list once no turn runs, and drops an earlier refusal', async () => {
  const calls = []
  globalThis.__checkoutCall = (method) => new Promise((resolve, reject) => calls.push({ method, resolve, reject }))
  const { Host } = await loadHooked({ contents: `import { useState } from 'react'
    import { Checkouts } from './src/renderer/components/Checkouts'
    export function Host({ held }) {
      const [running, setRunning] = useState(true)
      held.setRunning = setRunning
      return <Checkouts session="s-1" running={running} onClose={() => {}} />
    }` }, [dialogStubs, plainNala])
  const held = {}
  let skeleton = false
  const view = mount(() => React.createElement(Host, { held }), (type) => {
    if (type.name === 'Skeleton') skeleton = true
    return ['Host', 'Checkouts', 'CheckoutRows', 'Modal', 'Alert'].includes(type.name)
  })
  assert.equal(calls.length, 0, 'the list was read while a turn ran')
  assert.equal(skeleton, false, 'a list that is not being read was drawn as loading')

  held.setRunning(false)
  assert.deepEqual(calls.map((each) => each.method), ['checkouts.list'])
  calls[0].reject(new Error('this session is busy'))
  await until(() => view.find('alert'), 'the refusal')

  held.setRunning(true)
  held.setRunning(false)
  assert.equal(view.find('alert'), undefined)
  calls[1].resolve({ checkouts: [ROW] })
  await until(() => view.find('checkout-show-c1'), 'the rows')
})

test('the methods are allowed, the dialog is opened from the header, and it closes once an apply starts', () => {
  const main = readFileSync('src/main/index.ts', 'utf8')
  for (const method of ['checkouts.list', 'checkouts.diff', 'checkouts.apply']) assert.ok(main.includes(`'${method}',`), method)
  const transcript = readFileSync('src/renderer/components/Transcript.tsx', 'utf8')
  assert.match(transcript, /setCheckouts\(true\)[\s\S]{0,120}Checkouts…/)
  assert.match(transcript, /<Checkouts key=\{live\.handle\} session=\{live\.handle\} running=\{live\.running\}/)
  const dialog = readFileSync('src/renderer/components/Checkouts.tsx', 'utf8')
  assert.match(dialog, /await call\('checkouts\.apply', \{ session, id \}\)\n\s*onClose\(\)/)
})
