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

const require = createRequire(import.meta.url)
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
