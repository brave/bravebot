// The startup notices the window says once, the usage ping and crash reports. Both are one hook,
// `useStartupNotice`, which asks the bridge whether the notice is due, shows it only on an answer
// of true, and then marks it as told. The renderer has no DOM to run effects in here, so the hook is
// bundled against a small stand-in for React's `useState`, `useEffect` and `useCallback` that keeps
// each instance's slots between renders, and against a stand-in for `call` that records the
// methods it is given.

import test from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { build } from 'esbuild'

const require = createRequire(import.meta.url)

const stand_ins = {
  name: 'stand-ins',
  setup(built) {
    built.onResolve({ filter: /^react$/ }, () => ({ path: 'react', namespace: 'stand-in' }))
    built.onResolve({ filter: /^\.\/rpc$/ }, () => ({ path: 'rpc', namespace: 'stand-in' }))
    built.onLoad({ filter: /^react$/, namespace: 'stand-in' }, () => ({
      loader: 'js',
      contents: `export const useState = (...a) => globalThis.__startupNotice.useState(...a)
        export const useEffect = (...a) => globalThis.__startupNotice.useEffect(...a)
        export const useCallback = (...a) => globalThis.__startupNotice.useCallback(...a)`,
    }))
    built.onLoad({ filter: /^rpc$/, namespace: 'stand-in' }, () => ({
      loader: 'js',
      contents: 'export const call = (...a) => globalThis.__startupNotice.call(...a)',
    }))
  },
}

async function loadHook() {
  const source = (await build({
    entryPoints: ['src/renderer/use-startup-notice.ts'],
    bundle: true, write: false, platform: 'node', format: 'cjs', plugins: [stand_ins],
  })).outputFiles[0].text
  const module = { exports: {} }
  new Function('require', 'module', 'exports', source)(require, module, module.exports)
  return module.exports.useStartupNotice
}

const useStartupNotice = await loadHook()

/**
 * Two things the tests drive. `answers` says what each bridge method does (`{ ok }` resolves with
 * it, `{ fail }` rejects); `log` is every method asked, with whether any notice was shown by then.
 */
function bridge(answers) {
  const log = []
  const instances = []
  globalThis.__startupNotice = {
    current: null,
    call(method) {
      log.push({ method, shownByThen: instances.map((instance) => instance.shown()) })
      const answer = answers[method] ?? { fail: new Error('unknown method') }
      if ('defer' in answer) return answer.defer
      return 'fail' in answer ? Promise.reject(answer.fail) : Promise.resolve(answer.ok)
    },
    useState(initial) {
      const slot = this.slot(() => ({ value: initial }))
      return [slot.value, (value) => { slot.value = value }]
    },
    useEffect(run, deps) {
      const slot = this.slot(() => ({ deps: null, cleanup: undefined }))
      if (slot.deps && deps.length === slot.deps.length && deps.every((dep, i) => Object.is(dep, slot.deps[i]))) return
      slot.deps = deps
      this.effects.push({ slot, run })
    },
    useCallback(run, deps) {
      const slot = this.slot(() => ({ run, deps }))
      if (!deps.every((dep, i) => Object.is(dep, slot.deps[i]))) { slot.run = run; slot.deps = deps }
      return slot.run
    },
    slot(make) {
      const instance = this.current
      const index = instance.next++
      if (!(index in instance.slots)) instance.slots[index] = make()
      return instance.slots[index]
    },
    effects: [],
  }
  /** A mounted use of the hook. `render` is one render of it, with its effects run after. */
  function mount(methods) {
    const instance = {
      slots: {},
      next: 0,
      shown: () => instance.slots[0]?.value === true,
      /** One render, with the methods the window gives this time. A changed pair re-runs the effect, after its previous cleanup. */
      render(given = methods) {
        globalThis.__startupNotice.current = instance
        instance.next = 0
        const result = useStartupNotice(given)
        const effects = globalThis.__startupNotice.effects.splice(0)
        for (const { slot, run } of effects) {
          slot.cleanup?.()
          slot.cleanup = run()
        }
        return result
      },
      /** The window drops the notice: every effect's cleanup runs. */
      unmount() {
        for (const slot of Object.values(instance.slots)) {
          slot.cleanup?.()
          slot.cleanup = undefined
        }
      },
    }
    instances.push(instance)
    return instance
  }
  return { log, mount }
}

const flush = () => new Promise((resolve) => setImmediate(resolve))

const USAGE = { due: 'usage_ping.notice_due', mark: 'usage_ping.mark_notice_shown' }
const CRASH = { due: 'crash_reports.notice_due', mark: 'crash_reports.mark_notice_shown' }

test('a notice starts hidden, asks its own method, and shows before it marks when the answer is true', async () => {
  const { log, mount } = bridge({ [USAGE.due]: { ok: { due: true } }, [USAGE.mark]: { ok: {} } })
  const notice = mount(USAGE)
  assert.equal(notice.render().shown, false, 'hidden until the bridge answers')
  await flush()
  assert.deepEqual(log.map((entry) => entry.method), [USAGE.due, USAGE.mark])
  assert.deepEqual(log.map((entry) => entry.shownByThen[0]), [false, true], 'shown before it is marked')
  assert.equal(notice.render().shown, true)
  assert.equal(log.length, 2, 'a later render does not ask again')
})

test('an answer that is not true shows and marks nothing', async () => {
  for (const answer of [{ due: false }, {}, { due: 'true' }, { due: 1 }]) {
    const { log, mount } = bridge({ [CRASH.due]: { ok: answer }, [CRASH.mark]: { ok: {} } })
    const notice = mount(CRASH)
    notice.render()
    await flush()
    assert.deepEqual(log.map((entry) => entry.method), [CRASH.due], JSON.stringify(answer))
    assert.equal(notice.render().shown, false, JSON.stringify(answer))
  }
})

test('a failed due check shows and marks nothing', async () => {
  const { log, mount } = bridge({ [USAGE.due]: { fail: new Error('refused') }, [USAGE.mark]: { ok: {} } })
  const notice = mount(USAGE)
  notice.render()
  await flush()
  assert.deepEqual(log.map((entry) => entry.method), [USAGE.due])
  assert.equal(notice.render().shown, false)
})

test('a failed mark does not hide the notice', async () => {
  const { log, mount } = bridge({ [CRASH.due]: { ok: { due: true } }, [CRASH.mark]: { fail: new Error('not written') } })
  const notice = mount(CRASH)
  notice.render()
  await flush()
  assert.deepEqual(log.map((entry) => entry.method), [CRASH.due, CRASH.mark])
  assert.equal(notice.render().shown, true)
})

test('dismiss hides only its own notice, and is the same function on every render', async () => {
  const { log, mount } = bridge({
    [USAGE.due]: { ok: { due: true } }, [USAGE.mark]: { ok: {} },
    [CRASH.due]: { ok: { due: true } }, [CRASH.mark]: { ok: {} },
  })
  const usage = mount(USAGE)
  const crash = mount(CRASH)
  const first = { usage: usage.render(), crash: crash.render() }
  await flush()
  assert.deepEqual(log.map((entry) => entry.method).sort(), [CRASH.due, CRASH.mark, USAGE.due, USAGE.mark].sort(), 'each asks its own pair and no other')
  const both = { usage: usage.render(), crash: crash.render() }
  assert.ok(both.usage.shown && both.crash.shown, 'both visible')
  assert.equal(both.usage.dismiss, first.usage.dismiss, 'the usage ping dismiss keeps its identity')
  assert.equal(both.crash.dismiss, first.crash.dismiss, 'the crash reports dismiss keeps its identity')
  assert.notEqual(both.usage.dismiss, both.crash.dismiss)

  both.usage.dismiss()
  assert.equal(usage.render().shown, false)
  assert.equal(crash.render().shown, true, 'dismissing the usage ping leaves the crash reports notice')
  assert.equal(usage.render().dismiss, first.usage.dismiss)

  both.crash.dismiss()
  assert.equal(crash.render().shown, false)
})

test('dismissing the crash reports notice leaves the usage ping notice', async () => {
  const { mount } = bridge({
    [USAGE.due]: { ok: { due: true } }, [USAGE.mark]: { ok: {} },
    [CRASH.due]: { ok: { due: true } }, [CRASH.mark]: { ok: {} },
  })
  const usage = mount(USAGE)
  const crash = mount(CRASH)
  usage.render()
  crash.render()
  await flush()
  crash.render().dismiss()
  assert.equal(crash.render().shown, false)
  assert.equal(usage.render().shown, true)
})

// Rejects an effect with no stale guard: one that shows the notice and marks it from whatever answer
// arrives, even after the methods changed and the effect's cleanup ran. The answer to the first
// pair's question is held back, the window renders again with another pair, and only then does the
// first answer arrive as due. It must neither show the notice nor mark the first pair; the second
// pair's own answer still shows and marks as before.
test('an answer that arrives after the notice methods changed shows and marks nothing', async () => {
  const A = { due: 'a.notice_due', mark: 'a.mark_notice_shown' }
  const B = { due: 'b.notice_due', mark: 'b.mark_notice_shown' }
  let answerA
  const heldA = new Promise((resolve) => { answerA = resolve })
  const { log, mount } = bridge({
    [A.due]: { defer: heldA }, [A.mark]: { ok: {} },
    [B.due]: { ok: { due: false } }, [B.mark]: { ok: {} },
  })
  const notice = mount(A)
  notice.render()
  assert.deepEqual(log.map((entry) => entry.method), [A.due])
  notice.render(B)
  await flush()
  assert.deepEqual(log.map((entry) => entry.method), [A.due, B.due], 'the new pair is asked')
  answerA({ due: true })
  await flush()
  assert.equal(notice.render(B).shown, false, 'the late answer for the old pair shows nothing')
  assert.deepEqual(log.map((entry) => entry.method), [A.due, B.due], 'the old pair is not marked')

  // The current pair is unaffected: its own answer shows and marks.
  const current = bridge({ [A.due]: { defer: new Promise(() => {}) }, [B.due]: { ok: { due: true } }, [B.mark]: { ok: {} } })
  const second = current.mount(A)
  second.render()
  second.render(B)
  await flush()
  assert.deepEqual(current.log.map((entry) => entry.method), [A.due, B.due, B.mark])
  assert.equal(second.render(B).shown, true)

  // An unmount also marks the pending answer stale.
  let answerC
  const heldC = new Promise((resolve) => { answerC = resolve })
  const gone = bridge({ [A.due]: { defer: heldC }, [A.mark]: { ok: {} } })
  const unmounted = gone.mount(A)
  unmounted.render()
  unmounted.unmount()
  answerC({ due: true })
  await flush()
  assert.deepEqual(gone.log.map((entry) => entry.method), [A.due], 'an unmounted notice marks nothing')
  assert.equal(unmounted.shown(), false)
})

test('the window gives each banner its own pair, hides the one the button was on, and draws the usage ping first', () => {
  const app = readFileSync('src/renderer/App.tsx', 'utf8')
  assert.match(
    app,
    /const \{ shown: usagePingNoticeShown, dismiss: dismissUsagePingNotice \} = useStartupNotice\(\{\s*due: 'usage_ping\.notice_due',\s*mark: 'usage_ping\.mark_notice_shown',\s*\}\)/,
    'the usage ping banner uses the usage ping pair',
  )
  assert.match(
    app,
    /const \{ shown: crashReportsNoticeShown, dismiss: dismissCrashReportsNotice \} = useStartupNotice\(\{\s*due: 'crash_reports\.notice_due',\s*mark: 'crash_reports\.mark_notice_shown',\s*\}\)/,
    'the crash reports banner uses the crash reports pair',
  )
  assert.equal(app.match(/useStartupNotice\(/g)?.length, 2, 'one use for each notice')
  assert.match(app, /<UsagePingNotice onSettings=\{\(\) => \{ dismissUsagePingNotice\(\); openSettingsPage\('general'\) \}\}\s*onDismiss=\{dismissUsagePingNotice\} \/>/)
  assert.match(app, /<CrashReportsNotice onSettings=\{\(\) => \{ dismissCrashReportsNotice\(\); openSettingsPage\('general'\) \}\}\s*onDismiss=\{dismissCrashReportsNotice\} \/>/)
  assert.match(app, /<>\{usagePingNotice\}\{crashReportsNotice\}<\/>/, 'the usage ping comes first')
})

test('the hook names no method itself and asks before it marks', () => {
  const hook = readFileSync('src/renderer/use-startup-notice.ts', 'utf8')
  assert.doesNotMatch(hook, /usage_ping|crash_reports/, 'a notice supplies its own methods')
  const asked = hook.indexOf('call<{ due?: boolean }>(due)')
  const guard = hook.indexOf('answer.due !== true) return', asked)
  const shown = hook.indexOf('setShown(true)', asked)
  const marked = hook.indexOf('call(mark)', asked)
  assert.ok(asked > 0 && asked < guard && guard < shown && shown < marked, 'asked, then checked for true, then shown, then marked')
})
