// CHATGPT-16, BACKEND-39: the window asks which of the stored accounts' models a conversation uses
// where nothing serves its model and the person picked none. These pin when it asks, what it takes
// as the bridge's answer, and that a pick is the conversation's own, as a pick in the model picker is.
import test from 'node:test'
import assert from 'node:assert/strict'
import { createRequire } from 'node:module'
import { readFileSync } from 'node:fs'
import { buildSync } from 'esbuild'

const require = createRequire(import.meta.url)
const load = (entry) => {
  const source = buildSync({ entryPoints: [entry], bundle: true, write: false, platform: 'node', format: 'cjs' }).outputFiles[0].text
  const module = { exports: {} }
  new Function('require', 'module', 'exports', source)(require, module, module.exports)
  return module.exports
}
const { shouldAsk, parseStartOn, Declined } = load('src/renderer/account-model-ask.ts')
const { pickModel, pickedModel, rememberPickedModel } = load('src/renderer/models.ts')

const memory = () => {
  const held = new Map()
  globalThis.localStorage = {
    getItem: (key) => held.get(key) ?? null,
    setItem: (key, value) => { held.set(key, String(value)) },
    removeItem: (key) => { held.delete(key) },
  }
  return held
}

const conversation = (more = {}) => ({
  handle: 'h1',
  bot: null,
  running: false,
  model: 'brave/default',
  modelPicked: false,
  summary: { directory: '/work', id: 'a' },
  ...more,
})

const row = (id, providerKey = 'chatgpt') => ({
  id,
  name: id.toUpperCase(),
  provider: providerKey === 'xai' ? 'xAI' : 'ChatGPT',
  providerKey,
  readsEffort: true,
  premium: false,
  contextWindow: null,
})

test('an idle conversation with no model picked is asked about', () => {
  assert.equal(shouldAsk(conversation(), new Set()), true)
})

test('no conversation open is not asked about', () => {
  assert.equal(shouldAsk(null, new Set()), false)
  assert.equal(shouldAsk(undefined, new Set()), false)
})

test("a bot's conversation is never asked about, since the bot names its model", () => {
  assert.equal(shouldAsk(conversation({ bot: { slug: 'helper', grounded: true } }), new Set()), false)
})

test('a conversation is not asked about while a turn runs', () => {
  assert.equal(shouldAsk(conversation({ running: true }), new Set()), false)
})

test('a conversation is not asked about while its trust, rules or folder question is out', () => {
  assert.equal(shouldAsk(conversation({ askingTrust: '/work' }), new Set()), false)
  assert.equal(shouldAsk(conversation({ rulesQuestion: { request: 1 } }), new Set()), false)
  assert.equal(shouldAsk(conversation({ folderQuestion: { request: 2 } }), new Set()), false)
  assert.equal(shouldAsk(conversation({ askingTrust: null, rulesQuestion: null, folderQuestion: null }), new Set()), true,
    'answered questions no longer hold it')
})

test('a conversation whose model the person picked is not asked about', () => {
  assert.equal(shouldAsk(conversation({ modelPicked: true }), new Set()), false)
})

test('a conversation declined since the accounts last changed is not asked again, and is after a new sign-in', () => {
  const declined = new Declined(0)
  declined.add(0, 'h1')
  assert.equal(shouldAsk(conversation(), declined.at(0)), false)
  assert.equal(shouldAsk(conversation({ handle: 'h2' }), declined.at(0)), true, 'only the declined conversation')
  assert.equal(shouldAsk(conversation(), declined.at(1)), true, 'a new accounts revision forgets the decline')
  assert.equal(shouldAsk(conversation(), declined.at(1)), true)
})

test('an answer that asks gives its heading, rows and warnings', () => {
  const answer = {
    asks: true,
    heading: 'A ChatGPT sign-in is stored, and the account offers these models:',
    rows: [row('gpt-a'), { ...row('grok-b', 'xai'), capabilities: ['text'] }],
    warnings: ['The xAI account listed no models.'],
    warningCommands: [null],
  }
  assert.deepEqual(parseStartOn(answer), answer)
})

test('an answer that does not ask is kept with its warnings, and its warnings default to none', () => {
  assert.deepEqual(parseStartOn({ asks: false }), { asks: false, warnings: [] })
  assert.deepEqual(parseStartOn({ asks: false, warnings: ['Ended.'], warningCommands: ['bravebot login'] }),
    { asks: false, warnings: ['Ended.'], warningCommands: ['bravebot login'] })
})

test('a malformed answer is not taken as one', () => {
  const good = { asks: true, heading: 'Heading', rows: [row('gpt-a')], warnings: [] }
  for (const bad of [
    null,
    undefined,
    'asks',
    [],
    {},
    { asks: 'yes' },
    { asks: false, warnings: 'none' },
    { asks: false, warnings: [1] },
    { asks: false, warnings: [], warningCommands: [1] },
    { ...good, heading: undefined },
    { ...good, heading: '' },
    { ...good, rows: [] },
    { ...good, rows: 'gpt-a' },
    { ...good, rows: [null] },
    { ...good, rows: [{ ...row('gpt-a'), id: '' }] },
    { ...good, rows: [{ ...row('gpt-a'), id: 7 }] },
    { ...good, rows: [{ ...row('gpt-a'), readsEffort: 'yes' }] },
    { ...good, rows: [{ ...row('gpt-a'), contextWindow: '128k' }] },
    { ...good, rows: [{ ...row('gpt-a'), capabilities: [1] }] },
  ]) assert.equal(parseStartOn(bad), null, JSON.stringify(bad))
  assert.notEqual(parseStartOn(good), null)
})

test('a pick is the conversation’s own: it is picked, stored for that conversation, and not asked about again', () => {
  memory()
  const live = conversation()
  const answer = parseStartOn({ asks: true, heading: 'Heading', rows: [row('gpt-a')], warnings: [] })
  const picked = pickModel(live, answer.rows[0].id)
  rememberPickedModel(live.summary.directory, live.summary.id, picked)
  assert.equal(picked.model, 'gpt-a')
  assert.equal(picked.modelPicked, true)
  assert.equal(pickedModel('/work', 'a'), 'gpt-a')
  assert.equal(pickedModel('/work', 'b'), null)
  assert.equal(shouldAsk(picked, new Set()), false)
})

test('declining picks nothing and stores nothing', () => {
  const held = memory()
  const declined = new Declined(3)
  const live = conversation()
  declined.add(3, live.handle)
  assert.equal(live.modelPicked, false)
  assert.equal(held.size, 0)
  assert.equal(shouldAsk(live, declined.at(3)), false)
})

// Only a change to the accounts asks again: the Providers page's sign-ins, keys and sign-outs reach
// `onAccountsChanged`, which is what moves the accounts revision, and the Agent page's run override
// reaches only `onChanged`, which checks the backend and leaves a decline in place.
test('only the Providers page of Settings moves the accounts revision, and a run override does not', () => {
  const settings = readFileSync(new URL('../src/renderer/components/SettingsView.tsx', import.meta.url), 'utf8')
  const app = readFileSync(new URL('../src/renderer/App.tsx', import.meta.url), 'utf8')
  const providers = settings.match(/<ProvidersSettings\b[^\n]*\/>/)?.[0] ?? ''
  const agent = settings.match(/<AgentSettings\b[^\n]*\/>/)?.[0] ?? ''
  assert.match(providers, /onAccountsChanged\(\)/, 'the Providers page does not say the accounts changed')
  assert.ok(agent !== '', 'the Agent page was not found')
  assert.doesNotMatch(agent, /onAccountsChanged/, 'the Agent page says the accounts changed')
  const view = app.match(/<SettingsView\b[\s\S]*?\/>/)?.[0] ?? ''
  assert.match(view, /onAccountsChanged=\{\(\) => \{ setAccountsRevision\(/, 'onAccountsChanged does not move the revision')
  const changed = view.match(/onChanged=\{[^\n]*/)?.[0] ?? ''
  assert.ok(changed !== '', 'onChanged was not found')
  assert.doesNotMatch(changed, /setAccountsRevision/, 'any Settings change moves the revision')
  const bumps = app.match(/setAccountsRevision\(/g) ?? []
  assert.equal(bumps.length, 2, 'something other than a sign-in and the Providers page moves the revision')
})
