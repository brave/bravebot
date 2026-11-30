// The build the sessions column shows (#3820).
//
// `agent.ready` is sent once, when the agent starts. A packaged app starts the agent for its first
// bots read before the page is loaded, so the event reaches a window with no listener and is not
// sent again. The page asks `agent.info` at start, and `takeAgentInfo` takes the build from that
// answer as well. The fault this rejects is a page that sets the build only from the event, which
// leaves `data-build` off the sessions column whenever the event came first.
import test from 'node:test'
import assert from 'node:assert/strict'
import { buildSync } from 'esbuild'
import { createRequire } from 'node:module'

const require = createRequire(import.meta.url)
const load = (contents) => {
  const source = buildSync({ stdin: { contents, resolveDir: process.cwd(), loader: 'ts' }, bundle: true, write: false, platform: 'node', format: 'cjs', external: ['electron'] }).outputFiles[0].text
  const module = { exports: {} }
  new Function('require', 'module', 'exports', source)((id) => require(id), module, module.exports)
  return module.exports
}

const { takeAgentInfo } = load("export { takeAgentInfo } from './src/renderer/agent-info'")
const { apply } = load("export { apply } from './src/renderer/apply'")

/** What the page holds, and the setters that write it. */
function page() {
  const held = { build: null, ready: undefined }
  return { held, setBuild: (build) => { held.build = build }, setReady: (ready) => { held.ready = ready } }
}

test('the build comes from the agent.info answer when agent.ready was sent before the page listened', () => {
  const { held, setBuild, setReady } = page()
  // The event was sent to a window with no listener, so `apply` never saw it.
  takeAgentInfo({ build: 'abc1234 2026-11-30', configured: true }, setBuild, setReady)

  assert.equal(held.build, 'abc1234 2026-11-30')
  assert.equal(held.ready, true)
})

test('an agent.info answer with no build string leaves the build the event set', () => {
  for (const build of [undefined, null, '', 7]) {
    const { held, setBuild, setReady } = page()
    held.build = 'from the event'
    takeAgentInfo({ build, configured: false }, setBuild, setReady)

    assert.equal(held.build, 'from the event', JSON.stringify(build))
    assert.equal(held.ready, false)
  }
})

test('an answer that does not say whether the agent is configured leaves that unknown', () => {
  const { held, setBuild, setReady } = page()
  takeAgentInfo({ build: 'b' }, setBuild, setReady)

  assert.equal(held.ready, null)
})

test('the agent.ready event still sets the build, for an agent that restarts while the page is open', () => {
  const { held, setBuild } = page()
  apply({ event: 'agent.ready', data: { build: 'restarted' } }, () => { throw new Error('no session change') }, setBuild, () => {})

  assert.equal(held.build, 'restarted')
})
