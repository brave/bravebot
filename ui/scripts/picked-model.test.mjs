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
const { reopenedModel, pickModel } = models

// BACKEND-11: a resumed session opens on the recorded pick and not on a conversation-only one, so
// the model `session.open` reports is the one a reopened conversation shows.
test('a reopened conversation shows the model in force that session.open reported', () => {
  assert.equal(reopenedModel(undefined, 'recorded/pick').model, 'recorded/pick')
  assert.equal(reopenedModel(null, 'recorded/pick').model, 'recorded/pick')
  assert.equal(reopenedModel(undefined, null).model, null)
})

// A definition's model outranks a recorded pick, so a bot's chat shows the bot's model.
test('a bot\'s model wins over the model in force', () => {
  assert.equal(reopenedModel('bot/model', 'recorded/pick').model, 'bot/model')
  assert.equal(reopenedModel('bot/model', null).model, 'bot/model')
})

test('a pick changes the model the open conversation shows and keeps the rest', () => {
  const shown = { model: 'recorded/pick', handle: 's-1' }
  assert.deepEqual(pickModel(shown, 'picked/model'), { model: 'picked/model', modelPicked: true, handle: 's-1' })
})

// A conversation-only pick lasts while the conversation is open. Nothing is stored for it, so a
// pick left under `bravebot.picked-model:` by an earlier build is not read either.
test('no pick is stored for a conversation and an old stored pick is not read', () => {
  const held = memory()
  held.set(`bravebot.picked-model:${JSON.stringify(['/work', 'a'])}`, 'stored/pick')
  const picked = pickModel(reopenedModel(undefined, 'recorded/pick'), 'picked/model')
  assert.equal(picked.model, 'picked/model')
  assert.deepEqual([...held.keys()], [`bravebot.picked-model:${JSON.stringify(['/work', 'a'])}`])
  assert.equal(reopenedModel(undefined, 'recorded/pick').model, 'recorded/pick')
  assert.deepEqual(Object.keys(models).sort(), ['knownModelName', 'nameModel', 'pickModel', 'reopenedModel'])
})
