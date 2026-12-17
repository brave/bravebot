import test from 'node:test'
import assert from 'node:assert/strict'
import { createRequire } from 'node:module'
import { buildSync } from 'esbuild'

const require = createRequire(import.meta.url)
const load = (entry) => {
  const source = buildSync({ entryPoints: [entry], bundle: true, write: false, platform: 'node', format: 'cjs' }).outputFiles[0].text
  const module = { exports: {} }
  new Function('require', 'module', 'exports', source)(require, module, module.exports)
  return module.exports
}

const memory = () => {
  const held = new Map()
  globalThis.localStorage = {
    getItem: (key) => held.get(key) ?? null,
    setItem: (key, value) => { held.set(key, String(value)) },
    removeItem: (key) => { held.delete(key) },
  }
  return held
}

const models = load('src/renderer/models.ts')
const { earlierPickedModel, reopenedModel, pickModel } = models

const earlierKey = (directory, id) => `bravebot.picked-model:${JSON.stringify([directory, id])}`

// BACKEND-11: a resumed session opens on the recorded pick and not on a conversation-only one, so
// the model `session.open` reports is the one a reopened conversation shows.
test('a reopened conversation shows the model in force that session.open reported', () => {
  assert.equal(reopenedModel(undefined, null, 'recorded/pick').model, 'recorded/pick')
  assert.equal(reopenedModel(null, null, 'recorded/pick').model, 'recorded/pick')
  assert.equal(reopenedModel(undefined, null, null).model, null)
})

// A definition's model outranks a recorded pick, so a bot's chat shows the bot's model.
test('a bot\'s model wins over the model in force', () => {
  assert.equal(reopenedModel('bot/model', null, 'recorded/pick').model, 'bot/model')
  assert.equal(reopenedModel('bot/model', 'stored/pick', null).model, 'bot/model')
})

test('a pick changes the model the open conversation shows and keeps the rest', () => {
  const shown = { model: 'recorded/pick', handle: 's-1' }
  assert.deepEqual(pickModel(shown, 'picked/model'), { model: 'picked/model', modelPicked: true, handle: 's-1' })
})

// COMPAT-001: an earlier build stored a pick per conversation under `bravebot.picked-model:`. The
// conversation it was stored for reopens on it, over the recorded pick; any other conversation
// reopens on the recorded pick, so the stored one never becomes the pick for new chats.
test('a pick an earlier build stored reopens its own conversation and no other', () => {
  const held = memory()
  held.set(earlierKey('/work', 'a'), 'stored/pick')
  assert.equal(earlierPickedModel('/work', 'a'), 'stored/pick')
  assert.equal(earlierPickedModel('/work', 'b'), null)
  assert.equal(earlierPickedModel('/elsewhere', 'a'), null)
  assert.equal(reopenedModel(undefined, earlierPickedModel('/work', 'a'), 'recorded/pick').model, 'stored/pick')
  assert.equal(reopenedModel(undefined, earlierPickedModel('/work', 'b'), 'recorded/pick').model, 'recorded/pick')
  assert.equal(reopenedModel(undefined, 'stored/pick', 'recorded/pick').modelPicked, true)
  assert.equal(reopenedModel(undefined, null, 'recorded/pick').modelPicked, false)
  assert.equal(reopenedModel('bot/model', 'stored/pick', null).modelPicked, false)
})

// An older build stored every model a conversation showed under `bravebot.conversation-model:`,
// checkout defaults included (BACKEND-33), so those entries cannot be told apart from picks and are
// not read as one.
test('an entry under the older conversation-model key is not read as a pick', () => {
  const held = memory()
  held.set(`bravebot.conversation-model:${JSON.stringify(['/work', 'a'])}`, 'checkout/default')
  assert.equal(earlierPickedModel('/work', 'a'), null)
  assert.equal(reopenedModel(undefined, earlierPickedModel('/work', 'a'), 'recorded/pick').model, 'recorded/pick')
})

// A conversation-only pick lasts while the conversation is open: nothing is stored for it, and
// the entry an earlier build left is read and not rewritten.
test('no pick is stored for a conversation', () => {
  const held = memory()
  held.set(earlierKey('/work', 'a'), 'stored/pick')
  const picked = pickModel(reopenedModel(undefined, earlierPickedModel('/work', 'a'), 'recorded/pick'), 'picked/model')
  assert.equal(picked.model, 'picked/model')
  assert.deepEqual([...held.entries()], [[earlierKey('/work', 'a'), 'stored/pick']])
  assert.deepEqual(Object.keys(models).sort(), ['earlierPickedModel', 'knownModelName', 'nameModel', 'pickModel', 'reopenedModel'])
})

// A store that cannot be read is no earlier pick, not a failure to reopen.
test('an unreadable store is no earlier pick', () => {
  globalThis.localStorage = { getItem: () => { throw new Error('unavailable') } }
  assert.equal(earlierPickedModel('/work', 'a'), null)
})
