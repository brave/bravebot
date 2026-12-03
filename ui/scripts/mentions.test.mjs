// What the window does with a pick of the `@` list (NAME-9, NAME-14).
//
// The splice rules (the gap space, the caret, the removal of an earlier pick's marker) are the
// `bravebot-mentions` crate's, tested in Rust through the bridge's `mentions.take`. What is tested
// here is what the window sends for a pick and how it takes the answer: the path as the offer
// listed it and not as it is written, a result kept only while the draft is the one it was asked
// for, and a result out of shape applied as nothing.
import test from 'node:test'
import assert from 'node:assert/strict'
import { buildSync } from 'esbuild'

const source = buildSync({ stdin: { contents: `export * from './src/shared/mentions'`, resolveDir: process.cwd(), loader: 'ts' }, bundle: true, write: false, platform: 'node', format: 'cjs' }).outputFiles[0].text
const module = { exports: {} }
new Function('module', 'exports', source)(module, module.exports)
const { definitionOf, markerPick, offerOf, referencePick, takenIfCurrent, takenOf } = module.exports

const folder = { path: 'My Documents/', shownPath: 'My Documents/', written: 'My\\ Documents/', directory: true, kind: 'directory', description: null, marker: null }
const main = { path: 'src/main.rs', shownPath: 'src/main.rs', written: 'src/main.rs', directory: false, kind: 'file', description: null, marker: null }

test('a reference pick carries the path as the offer listed it and whether it is a directory', () => {
  // Rejects: sending `written`, which the bridge would escape a second time.
  assert.deepEqual(referencePick(folder), { kind: 'reference', path: 'My Documents/', directory: true })
  assert.deepEqual(referencePick(main), { kind: 'reference', path: 'src/main.rs', directory: false })
})

test('a definition pick carries its marker and the earlier pick’s marker, or null', () => {
  assert.deepEqual(markerPick('[@lantern]', null), { kind: 'definition', marker: '[@lantern]', earlier: null })
  assert.deepEqual(markerPick('[@Ada]', '[@lantern]'), { kind: 'definition', marker: '[@Ada]', earlier: '[@lantern]' })
})

test('the bridge’s draft and caret are applied exactly as they came', () => {
  // Rejects: a caret taken from the end of the draft or from the caret that was sent.
  assert.deepEqual(takenOf({ draft: '@src/main.rs explain this', caret: 13 }), { draft: '@src/main.rs explain this', caret: 13 })
  assert.deepEqual(takenOf({ draft: 'a ', caret: 0 }), { draft: 'a ', caret: 0 })
})

test('a null answer, or one out of shape, applies nothing', () => {
  for (const answer of [null, undefined, 'x', {}, { draft: 'a' }, { caret: 1 }, { draft: 1, caret: 1 }, { draft: 'a', caret: 1.5 }, { draft: 'a', caret: -1 }, { draft: 'a', caret: 2 }]) {
    assert.equal(takenOf(answer), null, JSON.stringify(answer))
  }
})

test('an answer is dropped when the draft changed while the bridge was asked', () => {
  const answer = { draft: 'read @src/main.rs ', caret: 17 }
  assert.deepEqual(takenIfCurrent('read @sr', 'read @sr', answer), answer)
  // Rejects: applying a result made for the old text over what was typed since.
  assert.equal(takenIfCurrent('read @sr', 'read @src', answer), null)
  assert.equal(takenIfCurrent('read @sr', 'read @sr', null), null)
})

// ADDRESS-2: the composer asks for definition rows, and a definition row is staged to answer the
// message instead of being written as an `@` name. The faults these reject are the offer dropping
// a row's kind or description on its way to the list, and a definition row read as a file.
const definitionRow = { path: 'lantern', shownPath: 'lantern', written: 'lantern', directory: false, kind: 'definition', description: 'Keeps the lights.', marker: '[@lantern]' }
const fileRow = { path: 'lantern.md', shownPath: 'lantern.md', written: 'lantern.md', directory: false, kind: 'file', description: null, marker: null }

test('a definition row reaches the composer with its kind and description, ahead of the files', () => {
  const offer = offerOf({ typed: 'lan', word: '@lan', entries: [definitionRow, fileRow], completes: true })
  assert.deepEqual(offer.entries.map((row) => [row.path, row.kind, row.description]), [
    ['lantern', 'definition', 'Keeps the lights.'],
    ['lantern.md', 'file', null],
  ])
  assert.equal(offer.completes, true)
})

test('an offer out of shape offers nothing', () => {
  assert.deepEqual(offerOf(undefined), { typed: null, word: null, entries: [], completes: false })
  assert.deepEqual(offerOf({ typed: 'lan' }), { typed: null, word: null, entries: [], completes: false })
})

test('a definition row is addressed when picked, and a file row is written as a name', () => {
  assert.deepEqual(definitionOf(definitionRow), { name: 'lantern', description: 'Keeps the lights.', marker: '[@lantern]' })
  assert.equal(definitionOf({ ...definitionRow, marker: null }), null, 'a definition row with no marker picks nothing')
  assert.equal(definitionOf(fileRow), null)
  assert.equal(definitionOf({ ...fileRow, kind: 'directory', directory: true }), null)
})
