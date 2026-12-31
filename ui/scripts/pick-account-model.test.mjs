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
const { shouldAsk, parseStartOn, Declined, declinedKeys } = load('src/renderer/account-model-ask.ts')
const { visibleFormatting } = load('src/renderer/visible-text.ts')
const { pickModel, reopenedModel } = load('src/renderer/models.ts')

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

test('a conversation is not asked about while its trust, rules, folder or skills question is out', () => {
  assert.equal(shouldAsk(conversation({ askingTrust: '/work' }), new Set()), false)
  assert.equal(shouldAsk(conversation({ rulesQuestion: { request: 1 } }), new Set()), false)
  assert.equal(shouldAsk(conversation({ folderQuestion: { request: 2 } }), new Set()), false)
  assert.equal(shouldAsk(conversation({ sharedSkillsQuestion: { request: 3 } }), new Set()), false)
  assert.equal(shouldAsk(conversation({ askingTrust: null, rulesQuestion: null, folderQuestion: null, sharedSkillsQuestion: null }), new Set()), true,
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

test('a decline is kept under the conversation’s keys, so the same record opened again under a new handle is not asked', () => {
  const declined = new Declined(0)
  const keys = ['/work\u0000a', '/work\u0000h1']
  declined.add(0, declinedKeys(conversation({ keys })))
  assert.equal(shouldAsk(conversation({ handle: 'h9', keys: ['/work\u0000a', '/work\u0000h9'] }), declined.at(0)), false,
    'reopening the saved record forgot the decline')
  assert.equal(shouldAsk(conversation({ handle: 'h2', keys: ['/work\u0000b', '/work\u0000h2'] }), declined.at(0)), true,
    'another conversation is still asked')
  assert.equal(shouldAsk(conversation({ handle: 'h9', keys: ['/work\u0000a'] }), declined.at(1)), true,
    'a change to the accounts forgets it')
  assert.deepEqual(declinedKeys(conversation()), ['h1'], 'a conversation with no keys is kept under its handle')
})

test('formatting and control characters in a model’s name are written out, and other text is left as it is', () => {
  assert.equal(visibleFormatting('GPT‮5.1'), 'GPT<U+202E>5.1')
  assert.equal(visibleFormatting('a​b⁦c\u0007'), 'a<U+200B>b<U+2066>c<U+0007>')
  assert.equal(visibleFormatting('Grok 4.5 · 256,000 context tokens'), 'Grok 4.5 · 256,000 context tokens')
})

// What the window shows where the bridge does not ask: an answer naming an account that offered no
// row is said in a toast that needs no answer, once per accounts revision, and opens no dialog.
test('an answer that does not ask but says why an account offered nothing is said once, in a toast', () => {
  const app = readFileSync(new URL('../src/renderer/App.tsx', import.meta.url), 'utf8')
  const branch = app.match(/if \(!answer\.asks\) \{[\s\S]*?\n {8}return\n {6}\}/)?.[0] ?? ''
  assert.ok(branch !== '', 'the branch for an answer that does not ask was not found')
  assert.match(branch, /warnings\.length > 0 && toldNoAccountModel\.current !== revision/, 'the reason is not said, or said for every conversation')
  assert.match(branch, /toldNoAccountModel\.current = revision/, 'saying it is not recorded for the revision')
  assert.match(branch, /showToast\(words\.uiPickAccountModelNoneTitle\(\), warnings\.join\(' '\), 'note'\)/, 'the reason is not a toast')
  assert.doesNotMatch(branch, /withAsk\(asks, current\.handle, \{/, 'an answer with nothing to choose opens the dialog')
})

// Each conversation's question is its own: a reply for a second conversation does not replace the
// first one's while neither is answered, so switching back still offers the first.
test('a question is kept per conversation, and answering one leaves the others out', () => {
  const { withAsk } = load('src/renderer/account-model-ask.ts')
  const a = { handle: 'a' }
  const b = { handle: 'b' }
  const both = withAsk(withAsk({}, 'a', a), 'b', b)
  assert.equal(both.a, a, "the second conversation's reply replaced the first's question")
  assert.equal(both.b, b)
  const left = withAsk(both, 'b', null)
  assert.deepEqual(left, { a }, 'answering one dropped another, or kept the answered one')
  assert.equal(withAsk(left, 'z', null), left, 'dropping a question that is not out changed the others')
  const app = readFileSync(new URL('../src/renderer/App.tsx', import.meta.url), 'utf8')
  assert.match(app, /const accountModelAsk = \(live && accountModelAsks\[live\.handle\]\) \|\| null\n/,
    'the open conversation does not read its own question')
  assert.doesNotMatch(app, /setAccountModelAsks\(\{ handle/, 'a reply replaces every question with its own')
  // Every write merges into the questions already out: a reply that started from an empty map
  // would replace A's question with B's again.
  const writes = app.match(/setAccountModelAsks\(\(asks\) => withAsk\([^,]+,/g) ?? []
  assert.deepEqual(writes, [
    'setAccountModelAsks((asks) => withAsk(asks,',
    'setAccountModelAsks((asks) => withAsk(asks,',
  ], 'a reply or an answer drops the other conversations\' questions')
  const reply = app.match(/setAccountModelAsks\(\(asks\) => withAsk\(asks, current\.handle, \{/g) ?? []
  assert.equal(reply.length, 1, 'the reply that asks does not add its question to those already out')
  assert.equal((app.match(/setAccountModelAsks\(/g) ?? []).length, 3,
    'something other than a reply, dropping one question and a change of accounts sets the questions')
})

// A turn sent from the Chat menu while the dialog is out makes the conversation one that is not
// asked: the dialog is hidden, and Use then keeps the question rather than drop it. The question is
// offered beside the model picker and the dialog opens only once the person presses that (UI-003).
test('the question is shown and answered only while its conversation may be asked', () => {
  const app = readFileSync(new URL('../src/renderer/App.tsx', import.meta.url), 'utf8')
  assert.match(app, /const offeredAccountModel = accountModelAsk && live\?\.handle === accountModelAsk\.handle && !settings && mayAskNow\(live\)\n/)
  assert.match(app, /accountModelAsk && offeredAccountModel === accountModelAsk\.handle && accountModelOpened === offeredAccountModel && \(/)
  assert.match(app, /if \(offeredAccountModel === null\) setAccountModelOpened\(null\)/, 'a hidden dialog opens again by itself')
  assert.equal((app.match(/setAccountModelOpened\(offeredAccountModel\)/g) ?? []).length, 1, 'the dialog opens other than from the offer')
  const composer = readFileSync(new URL('../src/renderer/components/Composer.tsx', import.meta.url), 'utf8')
  assert.match(composer, /accountModel\.offer\?\.handle === session && !running && \(/)
  assert.match(composer, /onClick=\{accountModel\.offer\.open\}/)
  const pick = app.match(/const pickAccountModel = useCallback\([\s\S]*?\n {2}\}, \[/)?.[0] ?? ''
  assert.ok(pick.indexOf('if (!mayAskNow(now)) return') >= 0, 'Use does not recheck the conversation')
  assert.ok(pick.indexOf('if (!mayAskNow(now)) return') < pick.lastIndexOf('dropAccountModelAsk(ask.handle)'),
    'Use drops the question before it rechecks the conversation')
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

test('a pick is the conversation’s own: it is picked, stored nowhere, and not asked about again while open', () => {
  const held = memory()
  const live = conversation()
  const answer = parseStartOn({ asks: true, heading: 'Heading', rows: [row('gpt-a')], warnings: [] })
  const picked = pickModel(live, answer.rows[0].id)
  assert.equal(picked.model, 'gpt-a')
  assert.equal(picked.modelPicked, true)
  assert.equal(held.size, 0)
  assert.equal(shouldAsk(picked, new Set()), false)
  // Reopened, it opens on the model in force with nothing picked (BACKEND-11).
  assert.equal(reopenedModel(null, null, 'brave/default').modelPicked, false)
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

// A model's name and details come from a service's listing, so the one row body both the model
// picker and the chooser draw writes out their formatting characters, and neither draws a row of its own.
test('both lists draw their rows with the one body, which writes out formatting characters', () => {
  const read = (file) => readFileSync(new URL(`../src/renderer/components/${file}`, import.meta.url), 'utf8')
  const body = read('ModelOptionBody.tsx')
  assert.match(body, /const name = visibleFormatting\(row\.name\)/)
  assert.match(body, /data-tooltip=\{name\}>\{name\}</, 'the name or its tooltip is drawn unescaped')
  assert.match(body, /\{visibleFormatting\(\[\.\.\.before, context, \.\.\.after\]\.filter\(Boolean\)\.join\(' · '\)\)\}/)
  assert.doesNotMatch(body, /\{row\.name\}/, 'the raw name is drawn')
  for (const file of ['ModelPicker.tsx', 'PickAccountModel.tsx']) {
    const source = read(file)
    assert.match(source, /<ModelOptionBody row=\{row\}/, `${file} does not draw its rows with ModelOptionBody`)
    assert.doesNotMatch(source, />\{row\.name\}<|data-tooltip=\{row\.name\}/, `${file} draws a model's name itself`)
  }
})

// Where no account offered a model the toast says why once; the model picker keeps saying it, with
// its way to sign in, after the toast has gone, and does not say a reason its own listing gives.
test('the model picker adds why no account offered a model to its own warnings, each once', () => {
  const { withUnserved, setAccountModelUnserved, accountModelState } = load('src/renderer/account-model-offer.ts')
  const unserved = { warnings: ['The account offered no model.', 'Sign in again.'], commands: [null, '/login'] }
  assert.deepEqual(withUnserved(['Sign in again.'], ['/login'], unserved), {
    warnings: ['Sign in again.', 'The account offered no model.'],
    commands: ['/login', null],
  })
  assert.deepEqual(withUnserved([], undefined, unserved), { warnings: unserved.warnings, commands: unserved.commands })
  assert.deepEqual(withUnserved(['A listing failed.'], undefined, null), { warnings: ['A listing failed.'], commands: [null] })
  setAccountModelUnserved(unserved)
  assert.equal(accountModelState().unserved, unserved)
  setAccountModelUnserved(null)
  assert.equal(accountModelState().unserved, null)
})

// What the picker keeps is set from the bridge's answer that asks nothing, cleared by one that asks,
// and cleared when the accounts change.
test('the window keeps why no account offered a model only under the accounts it was said for', () => {
  const app = readFileSync(new URL('../src/renderer/App.tsx', import.meta.url), 'utf8')
  assert.match(app, /setAccountModelAsks\(\{\}\); setAccountModelUnserved\(null\) \}, \[accountsRevision\]\)/)
  // An answer that asks nothing and names no reason (the ended sign-in was already removed) keeps
  // the reason said before it, with its way to sign in, until the accounts change.
  const branch = app.match(/if \(!answer\.asks\) \{[\s\S]*?\n {8}return\n {6}\}/)?.[0] ?? ''
  assert.match(branch, /if \(warnings\.length > 0\) \{\n\s*setAccountModelUnserved\(\{ warnings,/)
  assert.doesNotMatch(branch, /setAccountModelUnserved\(null\)|: null\)/, 'a reply with no reason clears the kept one')
  assert.equal((app.match(/setAccountModelUnserved\(/g) ?? []).length, 3)
  // The picker is the store's one reader of the kept reasons, and draws them with its own warnings.
  const picker = readFileSync(new URL('../src/renderer/components/ModelPicker.tsx', import.meta.url), 'utf8')
  assert.match(picker, /const \{ unserved \} = useAccountModelState\(\)/)
  // A listing that failed leaves no catalogue, and the kept reason is still drawn with its sign-in.
  assert.match(picker, /\{\(catalogue \|\| unserved\) && <ModelWarnings \{\.\.\.withUnserved\(catalogue\?\.warnings \?\? \[\], catalogue\?\.warningCommands, unserved\)\}/,
    'the model picker draws only its own listing\'s warnings, or none where its listing failed')
})
