// Picking the agent a desktop chat stands under (ADDRESS-3).
//
// The window reaches the bridge's `session.agent` only if the main process forwards it. A bot's chat
// runs under the bot's own definition, so the main process refuses a pick there itself.
import test from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { buildSync } from 'esbuild'
import { allowedMethods } from './allow-list.mjs'
import { loadComponents } from './render-support.mjs'

const require = createRequire(import.meta.url)
const React = require('react')
const { renderToStaticMarkup } = require('react-dom/server')
const COMPONENT = 'src/renderer/components/AgentPicker.tsx'
const { AgentMenu, agentSentence, defaultOf, defaultSubtitle } = await loadComponents(COMPONENT)
const { ErrorCard } = await loadComponents('src/renderer/components/ErrorCard.tsx')
const sending = { exports: {} }
new Function('require', 'module', 'exports', buildSync({
  stdin: { contents: `export { sendFailed } from './src/renderer/use-turn'\nexport { RequestFailed } from './src/renderer/rewind'`, resolveDir: process.cwd(), loader: 'ts' },
  bundle: true, write: false, platform: 'node', format: 'cjs', external: ['electron', 'react'],
}).outputFiles[0].text)(require, sending, sending.exports)
const { sendFailed, RequestFailed } = sending.exports

const OPEN = { definition: null, source: null, offered: ['lantern', 'reviewer'], fixed: false }
const menu = (read, { fallback = null, running = false } = {}) =>
  renderToStaticMarkup(React.createElement(AgentMenu, { read, fallback, running, onPick() {} }))
const items = (markup) => [...markup.matchAll(/<leo-menu-item[^>]*>/g)].map(([tag]) => ({
  test: /data-test="([^"]+)"/.exec(tag)[1],
  checked: /aria-checked="true"/.test(tag),
}))
const source = buildSync({ entryPoints: ['src/main/addressing.ts'], bundle: true, write: false, platform: 'node', format: 'cjs', external: ['electron'] }).outputFiles[0].text
const module = { exports: {} }
const electron = { app: { getPath: () => '/nonexistent', getAppPath: () => process.cwd(), isPackaged: false } }
new Function('require', 'module', 'exports', source)((id) => (id === 'electron' ? electron : require(id)), module, module.exports)
const { refusedAgentPick } = module.exports

/** Two open chats, one in a bot's home and one in a project. */
const services = {
  folderOf: (session) => ({ bots: '/homes/ada', project: '/work/site' })[session],
  ownerOf: async (_session, folder) => (folder === '/homes/ada' ? 'ada' : undefined),
}

test('the main process lets the window call session.agent', () => {
  const allowed = allowedMethods(readFileSync('src/main/index.ts', 'utf8'))
  assert.ok(allowed.includes('session.agent'), 'session.agent is in ALLOWED')
})

test('before the first turn the menu lists Default and each name, and marks the pick', () => {
  assert.deepEqual(items(menu(OPEN)), [
    { test: 'agent-default', checked: true },
    { test: 'agent-option-lantern', checked: false },
    { test: 'agent-option-reviewer', checked: false },
  ])
  assert.ok(menu(OPEN).includes('>No agent</span>'))
  const picked = menu({ ...OPEN, definition: 'reviewer', source: 'chosen' })
  assert.deepEqual(items(picked).map(({ checked }) => checked), [false, false, true])
  assert.ok(picked.includes('data-agent="reviewer"'), picked)
})

test('a name from the setting or the record is the default, so Default is marked and not its row', () => {
  for (const source of ['setting', 'recorded']) {
    const markup = menu({ ...OPEN, definition: 'lantern', source })
    assert.deepEqual(items(markup).map(({ checked }) => checked), [true, false, false], source)
    assert.ok(markup.includes('data-agent="lantern"'), 'the trigger shows what the first turn would run under')
  }
})

test('the Default row says what a chat with no pick runs under', () => {
  assert.equal(defaultSubtitle(defaultOf(OPEN)), 'No agent')
  assert.equal(defaultSubtitle(defaultOf({ ...OPEN, definition: 'lantern', source: 'setting' })), 'lantern, from the agent setting')
  assert.equal(defaultSubtitle(defaultOf({ ...OPEN, definition: 'lantern', source: 'recorded' })), 'lantern, saved with this chat')
  // A pick hides the default, so the answer is not read as one.
  assert.equal(defaultSubtitle(defaultOf({ ...OPEN, definition: 'lantern', source: 'chosen' })), 'What this chat uses without a pick')
  const markup = menu({ ...OPEN, definition: 'reviewer', source: 'chosen' }, { fallback: { definition: 'lantern', source: 'setting' } })
  assert.match(markup, /menu-subtitle">lantern, from the agent setting</, 'the default read before the pick stays on the row')
})

test('once a turn runs or has fixed it, the name is drawn with nothing to press', () => {
  const under = { ...OPEN, definition: 'lantern', source: 'chosen' }
  for (const markup of [menu({ ...under, fixed: true }), menu(under, { running: true })]) {
    assert.match(markup, /data-test="agent-fixed"[^>]*data-agent="lantern"/)
    assert.ok(!/leo-button|leo-menu-item|agent-trigger/.test(markup), markup)
  }
  assert.equal(agentSentence({ ...under, fixed: true }, true), 'Agent for this chat, set at the first turn: lantern')
  assert.equal(menu({ ...OPEN, fixed: true }), '', 'a chat that went on with no agent shows nothing')
})

test('nothing is drawn where nothing can be picked, or for a bot’s agent', () => {
  assert.equal(menu({ ...OPEN, offered: [] }), '')
  for (const fixed of [true, false]) assert.equal(menu({ ...OPEN, definition: 'ada', source: 'bot', fixed }), '')
})

test('a divider sets Default apart from the agents, and is left out where no agent is listed', () => {
  assert.match(menu(OPEN), /data-test="agent-default"[^]*<div class="agent-menu-divider" role="separator"><\/div><leo-menu-item[^>]*agent-option-lantern/)
  assert.ok(!menu({ ...OPEN, offered: [], definition: 'lantern', source: 'setting' }).includes('agent-menu-divider'))
})

test('a refused pick goes to the window’s error toast, and the menu is read again', () => {
  const source = readFileSync(COMPONENT, 'utf8')
  assert.match(source, /onRefused\(error instanceof RequestFailed \? error\.reason[^\n]*\n\s*await call<SessionAgent>\('session\.agent', \{ session \}\)/)
  const transcript = readFileSync('src/renderer/components/Transcript.tsx', 'utf8')
  assert.match(transcript, /onAgentRefused=\{agentRefused\}/)
  assert.match(transcript, /const agentRefused = useEvent\(\(reason: string\) => \{[^}]*setDismissed\(null\)\s*onProblem\(reason\)/)
})

/** The card for a turn the bridge refused with `code`, with every action the window can offer. */
const card = (code) => {
  const entry = sendFailed(new RequestFailed(code, 'lantern uses ollama/m, and no provider named ollama is set up.'))
  const actions = { onRetry() {}, onModel() {}, onAgent() {}, onSettings() {} }
  return renderToStaticMarkup(React.createElement(ErrorCard, { category: entry.category, detail: entry.text, ...actions }))
}

test('a turn the chat’s agent refused says why in the card, and offers what fixes it', () => {
  for (const [code, title, offered] of [
    ['agent_model_unusable', 'The agent’s model cannot be used', ['error-agent', 'error-settings']],
    ['agent_missing', 'The agent no longer exists', ['error-agent']],
  ]) {
    const markup = card(code)
    assert.ok(markup.includes(`<span slot="title">${title}</span>`), markup)
    assert.match(markup, /<p>lantern uses ollama\/m, and no provider named ollama is set up\.<\/p>/)
    assert.deepEqual([...markup.matchAll(/data-test="(error-(?!card)[a-z]+)"/g)].map(([, test]) => test), offered)
    assert.ok(!markup.includes(code) && !markup.includes('Error:'), markup)
  }
})

test('any other refused send keeps its own card', () => {
  const markup = card('bad_request')
  assert.ok(markup.includes('Error: bad_request: lantern uses'), markup)
  assert.deepEqual([...markup.matchAll(/data-test="(error-(?!card)[a-z]+)"/g)].map(([, test]) => test), ['error-retry', 'error-model', 'error-details'])
})

test('the composer shows the control in a chat that is no bot’s, and it reads and picks through session.agent', () => {
  const composer = readFileSync('src/renderer/components/Composer.tsx', 'utf8')
  assert.match(composer, /\{!botChat && <AgentPicker [^>]*session=\{session\} askingTrust=\{askingTrust\} running=\{running\}/)
  assert.equal(composer.match(/<AgentPicker /g).length, 1)
  const transcript = readFileSync('src/renderer/components/Transcript.tsx', 'utf8')
  assert.match(transcript, /<Composer\n[^]*?botChat=\{botChat\}/)
  const source = readFileSync(COMPONENT, 'utf8')
  assert.match(source, /call<SessionAgent>\('session\.agent', \{ session \}\)/, 'a read names no agent')
  assert.match(source, /call<SessionAgent>\('session\.agent', \{ session, name \}\)/, 'a pick names one, or null for Default')
  assert.match(source, /message\.event === 'session\.agent'/, 'read again when a turn settles the agent')
  assert.match(source, /\}, \[session, askingTrust, running\]\)/)
})

test('a pick, or dropping one, is refused in a bot’s chat', async () => {
  for (const name of ['lantern', null, '']) {
    const answer = await refusedAgentPick(services, { session: 'bots', name })
    assert.equal(answer?.error.code, 'bad_request', JSON.stringify(name))
    assert.match(answer.error.message, /bot’s own agent/)
  }
})

test('a pick in a project chat goes on to the bridge', async () => {
  for (const name of ['lantern', null]) {
    assert.equal(await refusedAgentPick(services, { session: 'project', name }), null)
  }
})

test('reading the agent is allowed in any chat, a bot’s included', async () => {
  for (const session of ['bots', 'project']) assert.equal(await refusedAgentPick(services, { session }), null)
})

test('a pick for a session whose folder is not known is refused', async () => {
  for (const session of ['gone', undefined, 7]) {
    const answer = await refusedAgentPick(services, { session, name: 'lantern' })
    assert.deepEqual(answer, { error: { code: 'bad_request', message: 'that session is not open' } })
  }
})

test('the request handler checks a session.agent pick with the app’s own services before forwarding it', () => {
  const index = readFileSync('src/main/index.ts', 'utf8')
  const gate = /\n    if \(method === 'session\.agent'\) \{\s*const refused = await refusedAgentPick\(summonServices\(\), params\)\s*if \(refused\) return refused\s*\}/.exec(index)
  assert.ok(gate, 'the handler returns the refusal')
  assert.ok(index.indexOf('bridge.request(method', gate.index) > gate.index, 'and does so before the request is forwarded')
})
