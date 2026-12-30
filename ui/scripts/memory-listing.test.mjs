// The answer to `memory.list` (MEMORY-12) as the desktop window reads and words it. The faults
// these reject are a standing worded unlike the terminal's `/memory`, a withheld path whose record
// is not mentioned, a malformed or older answer taken for a listing, and the left-in-home note lost.
import test from 'node:test'
import assert from 'node:assert/strict'
import { buildSync } from 'esbuild'
import { createRequire } from 'node:module'
import { fileURLToPath } from 'node:url'

const require = createRequire(import.meta.url)
const ui = fileURLToPath(new URL('..', import.meta.url))
const load = (contents) => {
  const source = buildSync({ stdin: { contents, resolveDir: ui, loader: 'ts' }, bundle: true, write: false, platform: 'node', format: 'cjs' }).outputFiles[0].text
  const module = { exports: {} }
  new Function('require', 'module', 'exports', source)(require, module, module.exports)
  return module.exports
}

const { parseMemoryListing, standingSentence, leftSentence, listedFor, listingProblem } = load("export * from './src/shared/memory-listing'")

const entry = (name, standing, recorded = false) => ({ name, path: `/work/.bravebot/memory/${name}.md`, standing, recorded })

test('a full answer is read as it is', () => {
  const answer = {
    memories: [entry('a', 'withheld'), entry('b', 'withheld', true), entry('c', 'notRead'), entry('d', 'empty'), entry('e', 'kept'), entry('g', 'withdrawn')],
    left: ['f'],
  }
  assert.deepEqual(parseMemoryListing(answer), answer)
  assert.deepEqual(parseMemoryListing({ memories: [], left: [] }), { memories: [], left: [] })
})

test('a malformed or older answer is no listing', () => {
  for (const value of [null, undefined, 'memories', 3, [], {}, { memories: [] }, { left: [] }, { memories: {}, left: [] }, { memories: [], left: 'f' }]) {
    assert.equal(parseMemoryListing(value), null, JSON.stringify(value))
  }
})

test('an entry with an unknown standing or a wrong field is dropped', () => {
  const kept = entry('e', 'kept')
  const listing = parseMemoryListing({
    memories: [entry('x', 'trusted'), { ...entry('y', 'kept'), recorded: 'no' }, { ...entry('z', 'kept'), path: 4 }, null, kept],
    left: ['f', 7],
  })
  assert.deepEqual(listing, { memories: [kept], left: ['f'] })
})

test('each standing says what the terminal says', () => {
  assert.equal(standingSentence(entry('a', 'withheld')), 'Withheld, since the map does not trust that path')
  assert.equal(
    standingSentence(entry('b', 'withheld', true)),
    'Withheld, since a write left that path untrusted and the record of it still names the path',
  )
  assert.equal(standingSentence(entry('c', 'notRead')), 'Not read: the path is a link, passes through one, or is not a file')
  assert.equal(standingSentence(entry('w', 'withdrawn')), 'Withdrawn by you, so it is not offered to the bot as live')
  assert.equal(standingSentence(entry('d', 'empty')), 'Nothing kept there yet')
  assert.equal(standingSentence(entry('e', 'kept')), 'A file is kept there')
})

test('the record is named only where the path is withheld', () => {
  for (const standing of ['notRead', 'empty', 'kept']) {
    assert.equal(standingSentence(entry('a', standing, true)), standingSentence(entry('a', standing)), standing)
  }
})

test('the definitions left without a memory are named first, in one note', () => {
  assert.equal(leftSentence([]), null)
  assert.equal(
    leftSentence(['notes', 'journal']),
    'notes and journal keep no memory because this session runs in your home directory or in ~/.bravebot; start bravebot in a project directory to give them one',
  )
  assert.equal(
    leftSentence(['notes', 'journal', 'scribe']),
    'notes, journal and scribe keep no memory because this session runs in your home directory or in ~/.bravebot; start bravebot in a project directory to give them one',
  )
  assert.equal(
    leftSentence(['notes']),
    'notes keeps no memory because this session runs in your home directory or in ~/.bravebot; start bravebot in a project directory to give it one',
  )
})

test('a listing that cannot be shown is one sentence of what happened and what to do', () => {
  assert.equal(listingProblem('turn_in_flight'), 'Memories cannot be listed while a turn runs; press Refresh when it ends')
  assert.equal(listingProblem('internal'), 'Memories could not be listed; press Refresh to try again')
  assert.equal(listingProblem(undefined), 'Memories could not be listed; press Refresh to try again')
  assert.equal(listingProblem(null), 'This version of the agent cannot list memories; update bravebot to see them')
  for (const code of ['turn_in_flight', 'internal', undefined, null]) {
    assert.doesNotMatch(listingProblem(code), /\.\s/, String(code))
  }
})

test("a bot's panel finds its own definition's entry and no other", () => {
  const withheld = entry('review-bot', 'withheld', true)
  const listing = { memories: [entry('review-bot-2', 'kept'), withheld, entry('other', 'kept')], left: [] }
  assert.equal(listedFor(listing, 'review-bot'), withheld)
  assert.equal(listedFor(listing, 'missing'), null)
  // A bot made before definitions has none to look up, and no listing means no session was asked.
  assert.equal(listedFor(listing, null), null)
  assert.equal(listedFor(null, 'review-bot'), null)
})
