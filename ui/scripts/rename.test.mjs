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
    const markup = renderToStaticMarkup(React.createElement(SessionActions, { pinned: false, archived, choose() {} }))
    const pin = markup.indexOf('Pin conversation')
    const rename = markup.indexOf('Rename conversation…')
    const archive = markup.indexOf(archived ? 'Restore conversation' : 'Archive conversation')
    assert.ok(pin >= 0 && pin < rename && rename < archive, markup)
  }
  const chosen = []
  const items = SessionActions({ pinned: false, archived: false, choose: (id) => chosen.push(id) }).props.children
  const item = items.find((each) => each && each.props['data-test'] === 'session-rename')
  item.props.onClick()
  assert.deepEqual(chosen, ['rename'])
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

test('a row names an open chat by its handle when the dialog opens, and a rename drops the Undo points', () => {
  const app = readFileSync('src/renderer/App.tsx', 'utf8')
  // A draft chat whose first turn ends while the dialog is up gets an id the row did not have.
  assert.match(app, /onRename=\{askRename\}/)
  assert.match(app, /const askRename = useCallback\(\(summary: SessionSummary\) => \{\s*const open = [^\n]*\(item\.summary\.id \?\? item\.draftId\) === summary\.id[^\n]*\n\s*setRenaming\(open \? \{ handle: open\.handle,/)
  // The bridge closes the rewind points on a rename (SESSION-19), so the window offers none.
  assert.match(app, /updateSession\(open\.handle, \(old\) => \(old \? \{ \.\.\.old, rewind: \[\], summary: \{ \.\.\.old\.summary, title \} \}/)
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
