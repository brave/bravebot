// Renaming a conversation from the sidebar (CMD's `/rename`, in the window). The rename dialog and
// the row's actions menu are rendered through `react-dom/server`. `Modal` draws through a portal,
// which that cannot render, so here it is drawn in place.

import test from 'node:test'
import assert from 'node:assert/strict'
import { inPlaceModal, loadComponents } from './render-support.mjs'
import { createRequire } from 'node:module'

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
  contents: "export { RenameDialog } from './src/renderer/components/RenameDialog.tsx'\nexport { SessionActions } from './src/renderer/components/Sessions.tsx'",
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
  assert.ok(busy.includes('data-subtitle="A turn is running. The new name is written when it ends."'), busy)
  assert.equal(disabled(tagged(busy, 'rename-confirm')), false)
  assert.ok(!dialog(RenameDialog, { title: 'Parser work' }).includes('data-subtitle'), 'no such line between turns')
})

test('a row offers Rename conversation between Pin and Archive, archived or not, and choosing it asks to rename', async () => {
  const { SessionActions } = await components()
  for (const archived of [false, true]) {
    const markup = renderToStaticMarkup(React.createElement(SessionActions, { pinned: false, archived, choose() {} }))
    const pin = markup.indexOf('Pin conversation')
    const rename = markup.indexOf('Rename conversation')
    const archive = markup.indexOf(archived ? 'Restore conversation' : 'Archive conversation')
    assert.ok(pin >= 0 && pin < rename && rename < archive, markup)
  }
  const chosen = []
  const items = SessionActions({ pinned: false, archived: false, choose: (id) => chosen.push(id) }).props.children
  const item = items.find((each) => each && each.props['data-test'] === 'session-rename')
  item.props.onClick()
  assert.deepEqual(chosen, ['rename'])
})
