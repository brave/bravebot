// Renaming a conversation from the sidebar (CMD's `/rename`, in the window). The rename dialog and
// the row's actions menu are rendered through `react-dom/server`. `Modal` draws through a portal,
// which that cannot render, so here it is drawn in place.

import test from 'node:test'
import assert from 'node:assert/strict'
import { inPlaceModal, loadComponents } from './render-support.mjs'
import { createRequire } from 'node:module'
import { readFileSync } from 'node:fs'
import { buildSync } from 'esbuild'

const require = createRequire(import.meta.url)
const React = require('react')
const { renderToStaticMarkup } = require('react-dom/server')

// `react-dom/server` draws a Leo button or field as a bare `<leo-button>` or `<leo-input>`, with none
// of the props that shut it or fill it, so here each is drawn as the plain element it stands for.
const plainButton = {
  name: 'plain-button',
  setup(built) {
    built.onResolve({ filter: /^@brave\/nala\/react\/input$/ }, () => ({ path: 'input', namespace: 'plain-leo-input' }))
    built.onLoad({ filter: /.*/, namespace: 'plain-leo-input' }, () => ({
      loader: 'js',
      resolveDir: process.cwd(),
      contents: `import { createElement } from 'react'
        export default function Input({ value, children, ...rest }) {
          return createElement('label', null, children, createElement('input', { value, readOnly: true, 'data-test': rest['data-test'] }))
        }`,
    }))
    built.onResolve({ filter: /^@brave\/nala\/react\/button$/ }, () => ({ path: 'button', namespace: 'plain-leo-button' }))
    built.onLoad({ filter: /.*/, namespace: 'plain-leo-button' }, () => ({
      loader: 'js',
      resolveDir: process.cwd(),
      contents: `import { createElement } from 'react'
        export default function Button({ className, isDisabled, onClick, children, ...rest }) {
          return createElement('button', { className, disabled: !!isDisabled, onClick, 'data-test': rest['data-test'] }, children)
        }`,
    }))
  },
}

/** A renderer module as one bundle, run here. */
function load(path) {
  const source = buildSync({ entryPoints: [path], bundle: true, write: false, platform: 'node', format: 'cjs', external: ['electron'] }).outputFiles[0].text
  const module = { exports: {} }
  new Function('require', 'module', 'exports', source)((id) => require(id), module, module.exports)
  return module.exports
}

let bundle
const components = () => (bundle ??= loadComponents({
  contents: "export { RenameDialog } from './src/renderer/components/RenameDialog.tsx'\nexport { SessionActions } from './src/renderer/components/Sessions.tsx'\nexport { CONTEXT, command, NOTHING_OPEN, isEnabled } from './src/shared/commands.ts'",
}, [plainButton, inPlaceModal]))

/** The opening tag of the element carrying `data-test="<name>"`. */
function tagged(markup, name) {
  const found = new RegExp(`<[^>]*data-test="${name}"[^>]*>`).exec(markup)
  assert.ok(found, `nothing is marked ${name}`)
  return found[0]
}

const disabled = (tag) => /\sdisabled=""/.test(tag)

const dialog = (RenameDialog, props) =>
  renderToStaticMarkup(React.createElement(RenameDialog, { running: false, onCancel() {}, onRename: async () => true, ...props }))

test('the rename dialog starts with the name the conversation has', async () => {
  const { RenameDialog } = await components()
  const markup = dialog(RenameDialog, { title: 'Parser <work>' })
  assert.ok(markup.includes('data-title="Rename conversation"'), markup)
  assert.match(tagged(markup, 'rename-name'), /value="Parser &lt;work&gt;"/)
  assert.equal(disabled(tagged(markup, 'rename-confirm')), false)
  assert.equal(disabled(tagged(markup, 'rename-cancel')), false)
  assert.ok(markup.indexOf('data-test="rename-cancel"') < markup.indexOf('data-test="rename-confirm"'), 'Cancel just before Rename')
})

test('Rename is disabled while the name is blank', async () => {
  const { RenameDialog } = await components()
  assert.equal(disabled(tagged(dialog(RenameDialog, { title: '' }), 'rename-confirm')), true)
  assert.equal(disabled(tagged(dialog(RenameDialog, { title: '   ' }), 'rename-confirm')), true)
})

test('during a turn the dialog says the name is written when the turn ends, and still renames', async () => {
  const { RenameDialog } = await components()
  const busy = dialog(RenameDialog, { title: 'Parser work', running: true })
  assert.ok(busy.includes('data-subtitle="The new name is saved when this turn ends."'), busy)
  assert.equal(disabled(tagged(busy, 'rename-confirm')), false)
  assert.ok(!dialog(RenameDialog, { title: 'Parser work' }).includes('data-subtitle'), 'no such line between turns')
})

test('a row offers Rename conversation… between Pin and Archive, archived or not, and choosing it asks to rename', async () => {
  const { SessionActions } = await components()
  for (const archived of [false, true]) {
    const markup = renderToStaticMarkup(React.createElement(SessionActions, { pinned: false, archived, renamable: true, choose() {} }))
    const pin = markup.indexOf('Pin conversation')
    const rename = markup.indexOf('Rename conversation…')
    const archive = markup.indexOf(archived ? 'Restore conversation' : 'Archive conversation')
    assert.ok(pin >= 0 && pin < rename && rename < archive, markup)
  }
  const chosen = []
  const items = SessionActions({ pinned: false, archived: false, renamable: true, choose: (id) => chosen.push(id) }).props.children
  const item = items.find((each) => each && each.props['data-test'] === 'session-rename')
  item.props.onClick()
  assert.deepEqual(chosen, ['rename'])
})

test('a row nothing can rename offers no Rename conversation…', async () => {
  const { SessionActions } = await components()
  const markup = renderToStaticMarkup(React.createElement(SessionActions, { pinned: false, archived: false, renamable: false, choose() {} }))
  assert.ok(!markup.includes('Rename conversation…'), markup)
  assert.ok(markup.includes('Archive conversation'), markup)
  const row = readFileSync('src/renderer/components/Sessions.tsx', 'utf8')
  assert.match(row, /renamable=\{!heldInBackground\(session\) && !info\?\.unsent\}/)
})

test('a draft kept with no chat open is listed as unsent, and an open draft or a record is not', () => {
  const { listSessions } = load('src/renderer/session-list.ts')
  const { conversationKey } = load('src/shared/experience.ts')
  const open = { handle: 'h-1', draftId: 'draft:open', summary: { id: null, directory: '/p', title: 'New Chat', project: 'p', branch: null }, entries: [], running: false }
  const listing = listSessions({
    sessions: [{ id: 'saved', directory: '/p', title: 'Saved', project: 'p', branch: null, updated: 1, bytes: 1 }],
    opened: [open],
    conversations: { [conversationKey('/p', 'draft:kept')]: { draft: 'half a prompt' } },
    bots: [],
    now: 600,
    currentKey: '',
  })
  assert.ok(listing.ownSessions.some((row) => row.id === 'draft:kept'), 'the kept draft is listed')
  assert.equal(listing.info[conversationKey('/p', 'draft:kept')]?.unsent, true)
  assert.equal(listing.info[conversationKey('/p', 'draft:open')]?.unsent, undefined)
  assert.equal(listing.info[conversationKey('/p', 'saved')]?.unsent, undefined)
})

test('a right-click on a conversation offers Rename…, and one on a chat a background process holds does not (BG-11)', async () => {
  const { CONTEXT } = await components()
  assert.deepEqual(CONTEXT.session.map((each) => [each.id, each.label]), [
    ['context.session.open', 'Open'],
    ['context.session.close', 'Close Chat'],
    ['context.session.copy-path', 'Copy Project Path'],
    ['context.session.rename', 'Rename…'],
  ])
  assert.deepEqual(CONTEXT['session-background'].map((each) => each.id), ['context.session.copy-path', 'context.session.stop-background'])
})

test('the Chat menu offers Rename Chat… next to Add Note…, on an open chat, during a turn too', async () => {
  const { command, NOTHING_OPEN, isEnabled } = await components()
  const rename = command('session.rename')
  assert.equal(rename.label, 'Rename Chat…')
  assert.equal(rename.requires, 'session')
  assert.equal(isEnabled(rename.requires, NOTHING_OPEN), false)
  assert.equal(isEnabled(rename.requires, { ...NOTHING_OPEN, hasSession: true }), true)
  assert.equal(isEnabled(rename.requires, { ...NOTHING_OPEN, hasSession: true, running: true }), true)
  assert.match(readFileSync('src/main/menu.ts', 'utf8'), /item\('session\.note'\),\s*item\('session\.rename'\)/)
})

test('a row names an open chat by its handle when the dialog opens', () => {
  const app = readFileSync('src/renderer/App.tsx', 'utf8')
  assert.match(app, /onRename=\{askRename\}/)
  assert.match(app, /const askRename = useCallback\(\(summary: SessionSummary\) => \{\s*const open = [^\n]*\(item\.summary\.id \?\? item\.draftId\) === summary\.id[^\n]*\n\s*setRenaming\(open \? \{ handle: open\.handle,/)
  // The dialog's Rename goes through `rename`, which the tests below drive, with the window's own chats and state.
  assert.match(app, /await rename\(summary, name, \{\s*opened: \(\) => openedLives\.current\.values\(\),\s*byHandle: \(handle\) => openedLives\.current\.get\(handle\),\s*call: \(params\) => call<RenamedSession>\('session\.rename', params\),\s*updateSession,\s*\}\)/)
})

/** `rename` against a window holding `chats`, answering every request with `answer`. */
async function renameIn(chats, renaming, name, answer) {
  const { rename } = load('src/renderer/renaming.ts')
  const sent = []
  await rename(renaming, name, {
    opened: () => chats.values(),
    byHandle: (handle) => chats.get(handle),
    call: async (params) => { sent.push(params); return answer },
    updateSession: (handle, update) => { chats.set(handle, update(chats.get(handle) ?? null)) },
  })
  return sent
}

test('a rename of an open chat sends its handle and gives the chat the name with no Undo points', async () => {
  const point = { turn: 1, prompt: 'a question' }
  const chats = new Map([['h-1', live({ summary: { ...live().summary, id: 'saved-1', title: 'Old' }, rewind: [point] })]])
  const sent = await renameIn(chats, { id: 'saved-1', directory: '/p', title: 'Old' }, 'Parser work', { renamed: 'now', title: 'Parser work' })
  assert.deepEqual(sent, [{ session: 'h-1', name: 'Parser work' }])
  assert.equal(chats.get('h-1').summary.title, 'Parser work')
  assert.deepEqual(chats.get('h-1').rewind, [], 'Undo is still offered after the rename gave up its points')
  assert.equal(chats.get('h-1').named, true)
})

/** An open chat as the window holds it, with only what renaming reads. */
const live = (over = {}) => ({ handle: 'h-1', draftId: 'draft:1', summary: { id: null, directory: '/p', title: 'New Chat', project: 'p', branch: null }, entries: [], running: false, rewind: [], ...over })

test('a draft whose first turn gave it an id while the dialog was up is renamed through the handle taken when it opened', async () => {
  const { openFor, renameParams } = load('src/renderer/renaming.ts')
  // The row was the draft's: its id was the draft id, and the dialog took the handle.
  const asked = { handle: 'h-1', id: null, directory: '/p', title: 'New Chat' }
  // Since then the first turn ended and the chat has a saved id.
  const promoted = live({ summary: { ...live().summary, id: 'saved-1' } })
  const opened = new Map([['h-1', promoted]])
  assert.deepEqual(await renameIn(opened, asked, 'Parser work', { renamed: 'now', title: 'Parser work' }), [{ session: 'h-1', name: 'Parser work' }])
  assert.equal(opened.get('h-1').summary.title, 'Parser work')
  opened.set('h-1', promoted)
  const open = openFor(asked, opened.values(), (handle) => opened.get(handle))
  assert.equal(open, promoted)
  assert.deepEqual(renameParams(asked, open, 'Parser work'), { session: 'h-1', name: 'Parser work' })
  // Looked up by the row's draft id instead, the chat is not found and nothing names it.
  const byRow = openFor({ id: 'draft:1', directory: '/p', title: 'New Chat' }, opened.values(), (handle) => opened.get(handle))
  assert.equal(byRow, undefined, 'the draft id still finds the promoted chat')
  assert.deepEqual(renameParams({ id: 'draft:1', directory: '/p', title: 'New Chat' }, byRow, 'Parser work'), { directory: '/p', id: 'draft:1', name: 'Parser work' })
})

test('a chat the window does not have open is renamed by folder and id, and one that closed with no id is not sent', () => {
  const { openFor, renameParams } = load('src/renderer/renaming.ts')
  const none = new Map()
  const stored = { id: 'abc', directory: '/p', title: 'Old' }
  assert.deepEqual(renameParams(stored, openFor(stored, none.values(), (h) => none.get(h)), 'New'), { directory: '/p', id: 'abc', name: 'New' })
  const gone = { handle: 'h-9', id: null, directory: '/p', title: 'New Chat' }
  assert.equal(renameParams(gone, openFor(gone, none.values(), (h) => none.get(h)), 'New'), null)
})

test('a rename drops the Undo points, and the end of a turn it was answered in offers none either (SESSION-19)', () => {
  const { renamedLive } = load('src/renderer/renaming.ts')
  const { apply } = load('src/renderer/apply.ts')
  const point = { turn: 1, prompt: 'a question' }
  const idle = renamedLive(live({ rewind: [point] }), { renamed: 'now', title: 'Parser work' })
  assert.deepEqual(idle.rewind, [])
  assert.equal(idle.summary.title, 'Parser work')
  assert.notEqual(idle.renamedInTurn, true, 'a rename between turns holds back the next turn\'s points')

  // `now` too: a turn lets go of the chat before its end, already listed, reaches the window.
  for (const renamed of ['afterTurn', 'now']) {
    for (const event of ['turn.done', 'turn.error']) {
      let state = renamedLive(live({ running: true, rewind: [point], entries: [], turns: {}, todos: [], agents: [] }), { renamed, title: 'Parser work' })
      assert.equal(state.renamedInTurn, true)
      // The turn listed its points before the name was written, and its end reaches the window after the answer.
      const data = { turn: 1, reply: 'done', rewind: [point], prompt: null, archived: 0, contextTokens: 0, kind: 'failed', message: 'x' }
      apply({ event, data }, (update) => { state = update(state) }, () => {}, () => {})
      assert.deepEqual(state.rewind, [], `${event} after a rename answered ${renamed} brought back a point it gave up`)
      assert.equal(state.renamedInTurn, false)
      // The next turn's points are its own.
      state = { ...state, running: true }
      apply({ event, data }, (update) => { state = update(state) }, () => {}, () => {})
      assert.deepEqual(state.rewind, [point], `${event} after the next turn lost its points`)
    }
  }
})

test('a rename during a plan run, a compaction or before a turn began leaves the next turn its Undo points', () => {
  const { renamedLive } = load('src/renderer/renaming.ts')
  const { apply } = load('src/renderer/apply.ts')
  const { compactionEnded } = load('src/renderer/compacting.ts')
  const point = { turn: 2, prompt: 'next question' }
  const send = (state, event, data) => { apply({ event, data }, (update) => { state = update(state) }, () => {}, () => {}); return state }
  const running = () => renamedLive(live({ running: true, entries: [], turns: {}, todos: [], agents: [] }), { renamed: 'afterTurn', title: 'Parser work' })
  const ended = {
    'manifest.done': (state) => send(state, 'manifest.done', { reply: 'done', record: null }),
    'manifest.error': (state) => send(state, 'manifest.error', { kind: 'failed', message: 'x' }),
    compaction: (state) => compactionEnded(state),
    'turn.started': (state) => state,
  }
  for (const [what, end] of Object.entries(ended)) {
    let state = end(running())
    state = send(state, 'turn.started', { turn: 2 })
    state = send(state, 'turn.done', { turn: 2, reply: 'done', rewind: [point], prompt: null, archived: 0, contextTokens: 0 })
    assert.deepEqual(state.rewind, [point], `the turn after a rename during ${what} lost its points`)
  }
})

test('a chat the person named "New Chat" keeps the name when its first prompt is sent, reopened too', () => {
  const { titledBy } = load('src/renderer/live.ts')
  const { renamedLive } = load('src/renderer/renaming.ts')
  assert.equal(titledBy(live(), 'fix the parser').title, 'fix the parser', 'an unnamed chat takes its first prompt')
  const named = renamedLive(live(), { renamed: 'now', title: 'New Chat' })
  assert.equal(titledBy(named, 'fix the parser').title, 'New Chat')
  // Reopened, or renamed while closed and then opened: the window has the record's title and no flag.
  const reopened = live({ summary: { ...live().summary, id: 'saved-1', title: 'New Chat' } })
  assert.equal(titledBy(reopened, 'fix the parser').title, 'New Chat', 'a saved chat lost its name to the prompt')
  const use = readFileSync('src/renderer/use-turn.ts', 'utf8')
  assert.match(use, /summary: titledBy\(old, task\)/)
})

test('the router sends the right-click and the menu item to their rename actions', () => {
  let listener = null
  globalThis.window = { bravebot: { onCommand: (handler) => { listener = handler; return () => {} } } }
  const react = { useRef: (current) => ({ current }), useEffect: (effect) => { effect() } }
  const source = buildSync({ entryPoints: ['src/renderer/commands.ts'], bundle: true, write: false, platform: 'node', format: 'cjs', external: ['react'] }).outputFiles[0].text
  const module = { exports: {} }
  new Function('require', 'module', 'exports', source)((name) => (name === 'react' ? react : require(name)), module, module.exports)
  const called = []
  module.exports.useCommandRouter(new Proxy({}, { get: (_, name) => (...args) => called.push([name, ...args]) }))
  listener('context.session.rename', { kind: 'session', id: 'abc' })
  listener('session.rename')
  assert.deepEqual(called, [['renameSession', 'abc'], ['rename']])
  delete globalThis.window
})
