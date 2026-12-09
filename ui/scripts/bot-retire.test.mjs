import test from 'node:test'
import assert from 'node:assert/strict'
import { buildSync } from 'esbuild'
import { createRequire } from 'node:module'
import { readFileSync } from 'node:fs'

const require = createRequire(import.meta.url)
const source = buildSync({ entryPoints: ['src/renderer/bot-retire.ts'], bundle: true, write: false, platform: 'node', format: 'cjs' }).outputFiles[0].text
const module = { exports: {} }
new Function('require', 'module', 'exports', source)(require, module, module.exports)
const { settleBotRetire } = module.exports

test('an archive or a restore that fails stays on the banner after the list is read', async () => {
  let shown = 'earlier'
  const order = []
  const failure = new Error('Could not archive this bot because its list could not be read (the lock was held), so try again once the bots file can be read.')
  await settleBotRetire(
    Promise.reject(failure),
    (problem) => { order.push('setProblem'); shown = problem },
    async () => { order.push('readBots'); shown = null },
  )
  assert.deepEqual(order, ['readBots', 'setProblem'])
  assert.equal(shown, String(failure))
})

test('a retire that finds no bot reads the list and leaves the banner', async () => {
  let shown = 'earlier'
  let read = false
  await settleBotRetire(Promise.resolve(null), (problem) => { shown = problem }, async () => { read = true })
  assert.equal(read, true)
  assert.equal(shown, 'earlier')
})

test('the archive control shows the failure instead of ignoring it', () => {
  const app = readFileSync('src/renderer/App.tsx', 'utf8')
  assert.match(app, /settleBotRetire\(window\.bravebot\.retireBot\(slug, retired\), setProblem, readBots\)/)
  assert.doesNotMatch(app, /retireBot\(slug, retired\)\.catch/)
})
