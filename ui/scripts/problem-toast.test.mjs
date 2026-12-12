// The error toast `Transcript` draws for the `problem` it is given, mounted as the window mounts it.
//
// Dismissing the toast hides that message. Once `problem` has gone to null, the same message
// raised again is a new failure and shows again, which every caller of the toast relies on (the
// welcome card's save error, a refused paste, a refused agent). The tip tests use a harness with
// no `Transcript`, so this is the test that mounts the toast itself.

import test from 'node:test'
import assert from 'node:assert/strict'
import { createRequire } from 'node:module'
import { loadHooked, mount } from './hook-support.mjs'

const require = createRequire(import.meta.url)
const React = require('react')

const HARNESS = `
import { useState } from 'react'
import { Transcript } from './src/renderer/components/Transcript'
export function Harness() {
  const [problem, setProblem] = useState<string | null>(null)
  const props: any = {
    live: null, reading: null, botView: null, bots: [], summons: [], queued: [],
    collapsed: { left: false, right: false }, attention: 0, draft: '', storageKey: '',
    problem, onProblem: setProblem, onNew() {},
  }
  return (
    <div>
      <button data-test="raise" onClick={() => setProblem('The save failed.')} />
      <button data-test="clear" onClick={() => setProblem(null)} />
      <Transcript {...props} />
    </div>
  )
}
`

function window() {
  globalThis.window = {
    bravebot: { readRecents: async () => [], onDrop: () => () => {}, onPaste: () => () => {} },
    matchMedia: () => ({ matches: false }),
  }
  globalThis.document = { addEventListener() {}, removeEventListener() {}, querySelector: () => null, querySelectorAll: () => [] }
}

const closeWindow = () => { delete globalThis.window; delete globalThis.document }

test('a dismissed problem shows again once the problem has been cleared and raised again', async (context) => {
  context.after(closeWindow)
  window()
  const { Harness } = await loadHooked({ contents: HARNESS }, [])
  const view = mount(() => React.createElement(Harness), ['Harness', 'Transcript'])

  assert.equal(view.find('problem-toast'), undefined, 'no toast without a problem')
  view.find('raise').props.onClick()
  assert.match(view.text('.problem-text'), /The save failed\./)

  view.find('problem-dismiss').props.onClick()
  assert.equal(view.find('problem-toast'), undefined, 'a dismissed toast stays hidden while the problem stands')

  view.find('clear').props.onClick()
  assert.equal(view.find('problem-toast'), undefined)
  view.find('raise').props.onClick()
  assert.match(view.text('.problem-text'), /The save failed\./, 'the same words raised again are a new problem and show again')
})
