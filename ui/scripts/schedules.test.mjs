// Desktop Schedules settings page and structured schedule payloads (SCHEDULE-10, SCHEDULE-11,
// SCHEDULE-12): validates strict payload parsing, 3-strikes failing badge, pending question +
// Clear control, Pause/Resume/Run now controls, all five outcome pills in sentence case with
// accessible details, plain-text rendering of untrusted text (including the bridge's `‹U+XXXX›`
// marking of characters that draw as nothing), and main-process ALLOWED set + sanitisation.

import test from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { buildSync } from 'esbuild'
import { createRequire } from 'node:module'
import { inPlaceModal, loadComponents, loadSync } from './render-support.mjs'

const require = createRequire(import.meta.url)
const React = require('react')
const { renderToStaticMarkup } = require('react-dom/server')

// `react-dom/server` renders Leo's `<leo-button>` without the `disabled` attribute, so draw it as
// a plain button to assert `isDisabled` gates on row actions.
const plainButton = {
  name: 'plain-leo-button',
  setup(built) {
    built.onResolve({ filter: /^@brave\/nala\/react\/button$/ }, () => ({ path: 'button', namespace: 'plain-leo-button' }))
    built.onLoad({ filter: /.*/, namespace: 'plain-leo-button' }, () => ({
      loader: 'js',
      resolveDir: process.cwd(),
      contents: `import { createElement } from 'react'
        export default function Button({ className, isDisabled, onClick, children, ...rest }) {
          return createElement('button', { className, disabled: !!isDisabled, onClick, 'data-test': rest['data-test'], 'aria-label': rest['aria-label'] }, children)
        }`,
    }))
  },
}

/** The opening tag of the element carrying `data-test="<name>"`. */
function tagged(markup, name) {
  const found = new RegExp(`<[^>]*data-test="${name}"[^>]*>`).exec(markup)
  assert.ok(found, `nothing is marked ${name}`)
  return found[0]
}

const isDisabled = (tag) => /\sdisabled=""/.test(tag)

/** The inner markup of the element carrying `data-test="<name>"`, for a test that reads its text. */
function innerOf(markup, name) {
  const tag = tagged(markup, name)
  const start = markup.indexOf(tag) + tag.length
  const close = markup.indexOf('</', start)
  assert.ok(close > start, `nothing closes ${name}`)
  return markup.slice(start, close)
}

/** The lines inside the pending `<pre>`, which carries no `data-test` of its own. */
function pendingLines(markup) {
  const found = /<pre class="schedule-pending-lines">([\s\S]*?)<\/pre>/.exec(markup)
  assert.ok(found, 'nothing is marked schedule-pending-lines')
  return found[1]
}

const shared = loadSync('src/shared/schedule.ts')
const sanitise = (() => {
  const source = buildSync({ entryPoints: ['src/main/sanitise.ts'], bundle: true, write: false, platform: 'node', format: 'cjs', external: ['electron'] }).outputFiles[0].text
  const mod = { exports: {} }
  const electron = { app: { getPath: () => '/nonexistent', getAppPath: () => process.cwd(), isPackaged: false } }
  new Function('require', 'module', 'exports', source)(id => id === 'electron' ? electron : require(id), mod, mod.exports)
  return mod.exports
})()

const run = (outcome, when = 1700000000, status = outcome === 'skipped' ? null : 0) => ({
  when,
  whenText: '2m ago',
  outcome,
  status,
  durationMs: outcome === 'skipped' ? 0 : 320,
  durationText: outcome === 'skipped' ? '-' : '320ms',
  session: outcome === 'skipped' ? null : '20260101T000000-ab',
})

const entry = (overrides = {}) => ({
  id: '1',
  cron: '*/15 * * * *',
  scheduler: 'crontab',
  directory: '/work/proj',
  mode: 'read',
  destination: '/opt/notify',
  quiet: false,
  prompt: 'check open builds',
  paused: false,
  failing: false,
  consecutiveFailures: 0,
  pending: null,
  recent: [run('reported', 1700000005, 0), run('quiet', 1700000004, 0)],
  ...overrides,
})

const listPayload = (schedules = [entry()]) => ({
  state: '/home/me/.bravebot',
  writable: true,
  schedules,
})

/** Extract the literal string entries inside `const ALLOWED = new Set([ ... ])` in main/index.ts. */
function allowedMethodsInMain() {
  const main = readFileSync('src/main/index.ts', 'utf8')
  const match = main.match(/const ALLOWED = new Set\(\[([\s\S]*?)\]\)/)
  assert.ok(match, 'could not locate ALLOWED set in src/main/index.ts')
  return new Set([...match[1].matchAll(/'([^']+)'/g)].map((m) => m[1]))
}

test('parseScheduleList keeps valid entries, nullable skipped status, pending lines and failing streak', () => {
  const failing = entry({
    id: '2',
    quiet: true,
    failing: true,
    consecutiveFailures: 3,
    pending: ['Pick: Which branch?', '1. main'],
    recent: [
      run('failed', 105, 1),
      run('refused', 104, 4),
      run('skipped', 103, null),
      run('failed', 102, 1),
      run('quiet', 101, 0),
      run('reported', 100, 0),
    ],
  })
  const parsed = shared.parseScheduleList(listPayload([entry(), failing]))
  assert.deepEqual(parsed, listPayload([entry(), failing]))
  assert.deepEqual(shared.parseScheduleList(listPayload([])).schedules, [])
})

test('parseScheduleList refuses any malformed schedule or outcome whole', () => {
  const broken = [
    null,
    [],
    { state: null, writable: true, schedules: [] },
    { state: '/x', writable: 'yes', schedules: [] },
    listPayload([entry({ id: '' })]),
    listPayload([entry({ mode: 'auto' })]),
    listPayload([entry({ quiet: 'true' })]),
    listPayload([entry({ consecutiveFailures: -1 })]),
    listPayload([entry({ pending: [42] })]),
    listPayload([entry({ recent: [run('unknown')] })]),
    listPayload([entry({ recent: [{ ...run('reported'), status: '0' }] })]),
    listPayload([entry({ recent: [{ ...run('reported'), durationMs: -5 }] })]),
  ]
  for (const [index, bad] of broken.entries()) {
    assert.equal(shared.parseScheduleList(bad), null, `case ${index}`)
  }
})

test('parseScheduleFinished validates schedule.finished payloads', () => {
  const valid = { id: '3', lines: ['schedule 3 ran, status 0, session -'], refused: false }
  assert.deepEqual(shared.parseScheduleFinished(valid), valid)
  assert.equal(shared.parseScheduleFinished({ id: '', lines: [], refused: false }), null)
  assert.equal(shared.parseScheduleFinished({ id: '3', lines: [1], refused: false }), null)
  assert.equal(shared.parseScheduleFinished({ id: '3', lines: [], refused: 'no' }), null)
})

test('ScheduleRow renders active, paused, failing 3-strikes, quiet, pending+Clear, accessible sentence-case outcome pills, and disabled button gates', async () => {
  const { ScheduleRow } = await loadComponents('src/renderer/components/Schedules.tsx', [plainButton, inPlaceModal])
  const noop = () => {}

  // Active failing + quiet + pending + all 5 outcomes + HTML-injection prompt
  const failing = entry({
    id: '7',
    quiet: true,
    failing: true,
    consecutiveFailures: 3,
    prompt: '<img src=x onerror=alert(1)> check',
    pending: ['Pick: Deploy <script>x</script>?'],
    recent: [
      run('failed', 105, 1),
      run('refused', 104, 4),
      run('skipped', 103, null),
      run('quiet', 102, 0),
      run('reported', 101, 0),
    ],
  })
  const failingMarkup = renderToStaticMarkup(React.createElement(ScheduleRow, {
    entry: failing, busy: false, locked: false, running: false,
    onTogglePause: noop, onRunNow: noop, onClearPending: noop,
  }))
  assert.ok(failingMarkup.includes('data-test="schedule-7"'), failingMarkup)
  assert.ok(failingMarkup.includes('Failing (3 in a row)'), failingMarkup)
  assert.ok(failingMarkup.includes('data-test="schedule-quiet"'), failingMarkup)
  assert.ok(failingMarkup.includes('data-test="schedule-pending"'), failingMarkup)
  assert.ok(failingMarkup.includes('data-test="schedule-clear-pending"'), failingMarkup)
  assert.ok(failingMarkup.includes('Pause'), failingMarkup)
  assert.ok(failingMarkup.includes('Run now'), failingMarkup)
  assert.ok(failingMarkup.includes('id="schedule-outcomes-7"'), failingMarkup)
  assert.ok(failingMarkup.includes('aria-labelledby="schedule-outcomes-7"'), failingMarkup)
  for (const [kind, label] of [
    ['reported', 'Reported'],
    ['quiet', 'Quiet'],
    ['failed', 'Failed'],
    ['refused', 'Refused'],
    ['skipped', 'Skipped'],
  ]) {
    assert.ok(failingMarkup.includes(`data-outcome="${kind}"`), `missing outcome pill ${kind}`)
    assert.ok(failingMarkup.includes(`>${label}<`), `outcome pill ${kind} must render in sentence case (${label})`)
    assert.ok(failingMarkup.includes(`role="img" tabindex="0" aria-label="${label}: `), `outcome pill ${kind} must carry role="img" and accessible detail`)
  }
  assert.ok(failingMarkup.includes('Skipped: 2m ago · not started · -'), failingMarkup)
  assert.ok(!failingMarkup.includes('<img src=x'), 'prompt must render as escaped plain text')
  assert.ok(!failingMarkup.includes('<script>x</script>'), 'pending question must render as escaped plain text')
  assert.equal(isDisabled(tagged(failingMarkup, 'schedule-toggle-pause')), false, 'Pause is enabled when active and writable')
  assert.equal(isDisabled(tagged(failingMarkup, 'schedule-run-now')), false, 'Run now is enabled when active, idle, and writable')
  assert.equal(isDisabled(tagged(failingMarkup, 'schedule-clear-pending')), false, 'Clear is enabled when writable')

  // Paused entry shows Paused badge, Resume button enabled, Run now disabled, and empty outcomes message
  const pausedMarkup = renderToStaticMarkup(React.createElement(ScheduleRow, {
    entry: entry({ id: '8', paused: true, failing: true, consecutiveFailures: 4, recent: [] }),
    busy: false, locked: false, running: false,
    onTogglePause: noop, onRunNow: noop, onClearPending: noop,
  }))
  assert.ok(pausedMarkup.includes('Paused'), pausedMarkup)
  assert.ok(pausedMarkup.includes('Resume'), pausedMarkup)
  assert.ok(pausedMarkup.includes('No runs recorded yet.'), pausedMarkup)
  assert.equal(isDisabled(tagged(pausedMarkup, 'schedule-toggle-pause')), false, 'Resume stays enabled when paused')
  assert.equal(isDisabled(tagged(pausedMarkup, 'schedule-run-now')), true, 'Run now must be disabled when entry is paused')

  // Running entry disables Run now and labels it Running… while Pause stays enabled
  const runningMarkup = renderToStaticMarkup(React.createElement(ScheduleRow, {
    entry: entry({ id: '9', paused: false }),
    busy: false, locked: false, running: true,
    onTogglePause: noop, onRunNow: noop, onClearPending: noop,
  }))
  assert.ok(runningMarkup.includes('Running…'), runningMarkup)
  assert.equal(isDisabled(tagged(runningMarkup, 'schedule-run-now')), true, 'Run now must be disabled while running')
  assert.equal(isDisabled(tagged(runningMarkup, 'schedule-toggle-pause')), false, 'Pause stays enabled while running')

  // Locked (non-writable state dir) disables Pause, Run now, and Clear
  const lockedMarkup = renderToStaticMarkup(React.createElement(ScheduleRow, {
    entry: entry({ id: '10', pending: ['Pick: Proceed?'] }),
    busy: false, locked: true, running: false,
    onTogglePause: noop, onRunNow: noop, onClearPending: noop,
  }))
  assert.equal(isDisabled(tagged(lockedMarkup, 'schedule-toggle-pause')), true, 'Pause must be disabled when locked')
  assert.equal(isDisabled(tagged(lockedMarkup, 'schedule-run-now')), true, 'Run now must be disabled when locked')
  assert.equal(isDisabled(tagged(lockedMarkup, 'schedule-clear-pending')), true, 'Clear must be disabled when locked')
})

// The bridge writes each character that draws as nothing out as `‹U+XXXX›` (SCHEDULE-12,
// LAYER-3). This pins the renderer side of that boundary: a bound string is drawn as text, so the
// marking reaches the prompt, directory, destination and pending cells verbatim and a `<` in a line
// is escaped rather than drawn as markup.
test('ScheduleRow draws marked fields and a marked pending question as escaped plain text', async () => {
  const { ScheduleRow } = await loadComponents('src/renderer/components/Schedules.tsx', [plainButton, inPlaceModal])
  const noop = () => {}
  const marked = {
    prompt: 'check‹U+200B›status',
    directory: '/work/pro‹U+200B›j',
    destination: '/opt/deploy‹U+202E›bin',
    pending: ['Pick: deploy‹U+E0041 A›?', '1. <main> branch'],
  }

  const markup = renderToStaticMarkup(React.createElement(ScheduleRow, {
    entry: entry({ id: '11', ...marked }),
    busy: false, locked: false, running: false,
    onTogglePause: noop, onRunNow: noop, onClearPending: noop,
  }))
  assert.equal(innerOf(markup, 'schedule-prompt'), marked.prompt)
  assert.equal(innerOf(markup, 'schedule-directory'), marked.directory)
  assert.ok(innerOf(markup, 'schedule-destination').includes(marked.destination), markup)

  const lines = pendingLines(markup)
  assert.ok(lines.includes(marked.pending[0]), markup)
  assert.ok(lines.includes('1. &lt;main&gt; branch'), markup)
  assert.ok(!lines.includes('<main>'), 'a bound pending line must not draw markup')

  // The renderer holds no list of characters of its own: it draws the raw character the bridge
  // would have written out as it received it, so the marking has one implementation.
  // The escape is the braced form, so the fixture holds the single tag character U+E0041. A
  // four-digit `\uXXXX` escape stops after four hex digits and would leave U+E004 plus `1`.
  const rawTag = [...'Pick: deploy\u{E0041}?'].filter((character) => character.codePointAt(0) > 0xffff)
  assert.deepEqual(rawTag, ['\u{E0041}'], 'the fixture must hold the single tag character U+E0041')
  const unmarked = renderToStaticMarkup(React.createElement(ScheduleRow, {
    entry: entry({ id: '12', pending: ['Pick: deploy\u{E0041}?'] }),
    busy: false, locked: false, running: false,
    onTogglePause: noop, onRunNow: noop, onClearPending: noop,
  }))
  assert.ok(pendingLines(unmarked).includes('Pick: deploy\u{E0041}?'), unmarked)

  // A marked line is a string like any other, so the strict parser keeps it whole.
  const payload = listPayload([entry({ id: '13', ...marked })])
  assert.deepEqual(shared.parseScheduleList(payload), payload)
})

test('SettingsView lists Schedules and main process ALLOWED set permits and sanitises all five structured schedule RPC methods', () => {
  const settings = readFileSync('src/renderer/components/SettingsView.tsx', 'utf8')
  assert.match(settings, /id: 'schedules', label: 'Schedules', icon: 'clock'/)
  assert.match(settings, /shown === 'schedules'\s*\?\s*<Schedules \/>/)

  const allowed = allowedMethodsInMain()
  for (const method of ['schedule.list', 'schedule.pause', 'schedule.resume', 'schedule.clear', 'schedule.run']) {
    assert.ok(allowed.has(method), `${method} is not in ALLOWED in src/main/index.ts`)
  }
  assert.ok(!allowed.has('schedule.history'), 'unused schedule.history must not be in ALLOWED')

  assert.deepEqual(sanitise.sanitised('schedule.list', { extra: true }), {})
  for (const method of ['schedule.pause', 'schedule.resume', 'schedule.clear', 'schedule.run']) {
    assert.deepEqual(sanitise.sanitised(method, { id: '2', extra: 'drop-me' }), { id: '2' }, method)
  }
})
