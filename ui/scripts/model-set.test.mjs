// What the main process forwards to the bridge for `model.set` (BACKEND-11): the model the window
// picked, and the folder of the session it names, never a folder the window states itself.
import test from 'node:test'
import assert from 'node:assert/strict'
import { createRequire } from 'node:module'
import { readFileSync } from 'node:fs'
import { buildSync } from 'esbuild'

const require = createRequire(import.meta.url)

/** The main process's sanitiser, bundled with Electron left out as `crash-reports-notice.test.mjs` does. */
function loadSanitiser() {
  const source = buildSync({ entryPoints: ['src/main/sanitise.ts'], bundle: true, write: false, platform: 'node', format: 'cjs', external: ['electron'] }).outputFiles[0].text
  const module = { exports: {} }
  new Function('require', 'module', 'exports', source)(require, module, module.exports)
  return module.exports
}

// The folders the main process holds for each session handle, as `rootForSession` answers them.
const roots = new Map([['s-1', '/work/project']])
const rootOf = (session) => roots.get(session) ?? '/home/someone'

test('model.set forwards the picked model and the folder of the session it names', () => {
  const { modelSetParams } = loadSanitiser()
  assert.deepEqual(
    modelSetParams({ session: 's-1', model: 'openrouter/z-ai/glm-4.5' }, rootOf),
    { model: 'openrouter/z-ai/glm-4.5', directory: '/work/project' },
  )
})

test('a folder the window states for model.set is replaced by the session\'s, and other fields are dropped', () => {
  const { modelSetParams } = loadSanitiser()
  assert.deepEqual(
    modelSetParams({ session: 's-1', model: 'picked', directory: '/etc', path: '/etc/passwd', scope: 'every' }, rootOf),
    { model: 'picked', directory: '/work/project' },
  )
})

test('model.set naming no session is ranked against the folder an unnamed session answers', () => {
  const { modelSetParams } = loadSanitiser()
  assert.deepEqual(modelSetParams({ model: 'picked', directory: '/etc' }, rootOf), { model: 'picked', directory: '/home/someone' })
  assert.deepEqual(modelSetParams(null, rootOf), { model: undefined, directory: '/home/someone' })
})

// The handler lives in the Electron entry point, which no test can load, so its source is pinned to
// forwarding what `modelSetParams` builds, with the root the main process keeps per session.
test('the request handler forwards model.set as modelSetParams builds it', () => {
  const index = readFileSync('src/main/index.ts', 'utf8')
  assert.match(index, /method === 'model\.set'\s*\?\s*await bridge\.request\(method, modelSetParams\(params, rootForSession\)\)/)
})
