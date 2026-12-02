// The one edit the composer makes to its draft when a name is chosen (NAME-9, NAME-8).
//
// The word being replaced and the way a name is written come from the bridge, which takes them from
// the code the terminal uses. The faults these reject are the window working the word out itself
// (a `\S+$` stops at the space inside `@My\ Doc` and leaves the line unchanged) and writing the
// path unescaped (`read @My Documents/` names `My`, a different path).
import test from 'node:test'
import assert from 'node:assert/strict'
import { buildSync } from 'esbuild'

const source = buildSync({ entryPoints: ['src/shared/mentions.ts'], bundle: true, write: false, platform: 'node', format: 'cjs' }).outputFiles[0].text
const module = { exports: {} }
new Function('module', 'exports', source)(module, module.exports)
const { acceptMention, definitionOf, offerOf } = module.exports

const folder = { path: 'My Documents/', written: 'My\\ Documents/', directory: true }

test('a directory with a space is written escaped, so the word stays one word', () => {
  assert.deepEqual(acceptMention('read @My', 8, folder, '@My'), { draft: 'read @My\\ Documents/', caret: 20 })
})

test('a half-typed name that already holds an escaped space is completed over the whole word', () => {
  assert.deepEqual(acceptMention('read @My\\ Doc', 13, folder, '@My\\ Doc'), { draft: 'read @My\\ Documents/', caret: 20 })
})

test('a file gets a trailing space and a directory does not', () => {
  const file = { path: 'My Documents/notes.md', written: 'My\\ Documents/notes.md', directory: false }
  const done = 'read @My\\ Documents/notes.md '
  assert.deepEqual(acceptMention('read @My\\ Documents/no', 22, file, '@My\\ Documents/no'), { draft: done, caret: done.length })
})

test('a draft whose last word is no name is left as it is', () => {
  assert.equal(acceptMention('read My', 7, folder, 'My'), null)
  assert.equal(acceptMention('read @My', 8, folder, null), null)
  // An offer that is out of date for the draft changes nothing rather than splicing at the wrong place.
  assert.equal(acceptMention('read @Other', 11, folder, '@My'), null)
  // An offer made for another caret: the text before this caret does not end in the word.
  assert.equal(acceptMention('read @My more', 13, folder, '@My'), null)
})

// A reference written in front of text already in the box (NAME-9). The word before the caret is
// replaced and the text after it is kept. The faults these reject are replacing the end of the
// draft instead of the word before the caret, dropping the tail, leaving no space between the path
// and a tail that starts with a letter, doubling the space where the tail already starts with one,
// and putting the caret at the end of the draft instead of after the written path.
const main = { path: 'src/main.rs', shownPath: 'src/main.rs', written: 'src/main.rs', directory: false, kind: 'file', description: null, marker: null }
const src = { path: 'src/', shownPath: 'src/', written: 'src/', directory: true, kind: 'directory', description: null, marker: null }

test('a file picked in front of text keeps the text and puts a space between them, the caret after it', () => {
  // Rejects: replacing the end of the draft (`explain this` lost or `@src/ma` left behind), dropping the tail,
  // no gap (`@src/main.rsexplain this`), and the caret at the end of the draft.
  assert.deepEqual(acceptMention('@src/maexplain this', 7, main, '@src/ma'), { draft: '@src/main.rs explain this', caret: 13 })
})

test('a file picked in front of text that starts with a space adds no second space, the caret after the one there', () => {
  // Rejects: a gap written unconditionally (`@src/main.rs  explain this`) and the caret before that space.
  assert.deepEqual(acceptMention('@src/ma explain this', 7, main, '@src/ma'), { draft: '@src/main.rs explain this', caret: 13 })
  // A tab or a newline already separates the words, so nothing is added and the caret steps over it.
  assert.deepEqual(acceptMention('@src/ma\nexplain', 7, main, '@src/ma'), { draft: '@src/main.rs\nexplain', caret: 13 })
})

test('a directory picked in front of text leaves the caret right after its slash, so typing goes on into it', () => {
  // Rejects: the caret after the gap space, which ends the word, and the caret at the end of the draft.
  assert.deepEqual(acceptMention('@sr explain this', 3, src, '@sr'), { draft: '@src/ explain this', caret: 5 })
  // The gap is still written where the tail starts with a letter, so the tail is not read as part of the path.
  assert.deepEqual(acceptMention('@srexplain this', 3, src, '@sr'), { draft: '@src/ explain this', caret: 5 })
})

test('a name written in front of text, after other words, replaces only the word before the caret', () => {
  // Rejects: replacing from the first `@` or the end of the draft, which takes `and more` with it.
  assert.deepEqual(acceptMention('read @src/ma and more', 12, main, '@src/ma'), { draft: 'read @src/main.rs and more', caret: 18 })
  // A name earlier in the draft is not the word before the caret and stays as it is.
  assert.deepEqual(acceptMention('see @a.md then @src/ma and more', 22, main, '@src/ma'), { draft: 'see @a.md then @src/main.rs and more', caret: 28 })
})

test('a name with an escaped space in front of text is replaced over the whole word and the tail kept', () => {
  // Rejects: a word split at the space inside `@My\ Doc`, which would replace only `Doc` or nothing.
  const file = { path: 'My Documents/notes.md', written: 'My\\ Documents/notes.md', directory: false }
  const done = 'read @My\\ Documents/notes.md and more'
  assert.deepEqual(acceptMention('read @My\\ Doc and more', 13, file, '@My\\ Doc'), { draft: done, caret: 'read @My\\ Documents/notes.md '.length })
  assert.deepEqual(acceptMention('read @My\\ Doc and more', 13, folder, '@My\\ Doc'), { draft: 'read @My\\ Documents/ and more', caret: 'read @My\\ Documents/'.length })
})

test('a caret in the middle of a word completes the part before it and keeps the rest as text after the name', () => {
  // Rejects: reading the word to the end of the line (`@src/main` as the word), which finds no `@src/ma` before the caret.
  assert.deepEqual(acceptMention('@src/main', 7, main, '@src/ma'), { draft: '@src/main.rs in', caret: 13 })
  assert.equal(acceptMention('@src/main', 7, main, '@src/main'), null)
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
