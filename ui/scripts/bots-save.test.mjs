// What the error toast shows after a bot form save (`saveBot` in `use-bots.ts`). A model refusal
// from the details pane stays on screen until something clears it, and a save that succeeded has
// to be one of those things. A save that failed shows its own error, and a problem with the bots
// file that the read after the save finds is still put up.
import test from 'node:test'
import assert from 'node:assert/strict'
import { createRequire } from 'node:module'
import { build } from 'esbuild'

const require = createRequire(import.meta.url)

/** `use-bots.ts` with a React that keeps no state across renders and runs no effects. */
async function loadHook() {
  const reactStub = {
    name: 'react-stub',
    setup(built) {
      built.onResolve({ filter: /^react$/ }, () => ({ path: 'react', namespace: 'react-stub' }))
      built.onLoad({ filter: /.*/, namespace: 'react-stub' }, () => ({
        loader: 'js',
        contents: `export const useCallback = (fn) => fn
          export const useEffect = () => {}
          export const useRef = (initial) => ({ current: initial })
          export const useState = (initial) => [initial, () => {}]`,
      }))
    },
  }
  const built = await build({
    entryPoints: ['src/renderer/use-bots.ts'], bundle: true, write: false, platform: 'node', format: 'cjs',
    plugins: [reactStub],
  })
  const module = { exports: {} }
  new Function('require', 'module', 'exports', built.outputFiles[0].text)(require, module, module.exports)
  return module.exports
}

const REFUSAL = 'Error: the agent refused that model'
const BROKEN = '/home/someone/.bravebot/bots.json: expected value at line 1'
const FORM = { name: 'Helper', slug: 'helper' }

/**
 * The toast as App holds it, starting on a model refusal, and the bridge as a save finds it.
 * `toast()` is what is on screen after each call.
 */
function harness({ writeBot, botsProblem = null }) {
  let shown = REFUSAL
  const order = []
  globalThis.window = {
    bravebot: {
      writeBot: async (bot) => { order.push('writeBot'); return writeBot(bot) },
      readBots: async () => { order.push('readBots'); return [] },
      readBotsProblem: async () => botsProblem,
    },
  }
  const args = {
    openedLives: { current: new Map() },
    updateSession() {},
    setLive() {},
    setProblem: (problem) => { shown = problem },
  }
  return { args, toast: () => shown, order }
}

test('a form save that succeeds clears the refusal an earlier model change left on screen', async () => {
  const { useBots } = await loadHook()
  const world = harness({ writeBot: async (bot) => bot })
  const { saveBot } = useBots(world.args)
  assert.equal(world.toast(), REFUSAL)
  assert.equal(await saveBot(FORM), true)
  assert.equal(world.toast(), null)
})

test('a form save the agent refuses shows its own error in place of the earlier one and returns false', async () => {
  const { useBots } = await loadHook()
  const world = harness({ writeBot: async () => null })
  const { saveBot } = useBots(world.args)
  assert.equal(await saveBot(FORM), false)
  assert.equal(world.toast(), 'Error: Could not save bot.')
})

test('a form save whose write throws shows that error and returns false', async () => {
  const { useBots } = await loadHook()
  const world = harness({ writeBot: async () => { throw new Error('disk full') } })
  const { saveBot } = useBots(world.args)
  assert.equal(await saveBot(FORM), false)
  assert.equal(world.toast(), 'Error: disk full')
})

test('a problem with the bots file that the read after a save finds is shown, not cleared', async () => {
  const { useBots } = await loadHook()
  const world = harness({ writeBot: async (bot) => bot, botsProblem: BROKEN })
  const { saveBot } = useBots(world.args)
  assert.equal(await saveBot(FORM), true)
  assert.deepEqual(world.order, ['writeBot', 'readBots'])
  assert.equal(world.toast(), BROKEN)
})

test('a problem with the bots file shown before a save is shown again after the save while it lasts', async () => {
  const { useBots } = await loadHook()
  const world = harness({ writeBot: async (bot) => bot, botsProblem: BROKEN })
  const { readBots, saveBot } = useBots(world.args)
  await readBots()
  assert.equal(world.toast(), BROKEN)
  assert.equal(await saveBot(FORM), true)
  assert.equal(world.toast(), BROKEN)
})
