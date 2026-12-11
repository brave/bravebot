// Desktop Schedules settings page and structured schedule payloads (SCHEDULE-10, SCHEDULE-11,
// SCHEDULE-12): validates strict payload parsing, 3-strikes failing badge, pending question +
// Clear control, Pause/Resume/Run now controls, all five outcome pills in sentence case with
// accessible details, plain-text rendering of untrusted text, and main-process ALLOWED set +
// sanitisation.

import test from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { buildSync } from 'esbuild'
import { createRequire } from 'node:module'
import { loadComponents, loadSync } from './render-support.mjs'

const require = createRequire(import.meta.url)
const React = require('react')
const { renderToStaticMarkup } = require('react-dom/server')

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

test('ScheduleRow renders active, paused, failing 3-strikes, quiet, pending+Clear, and accessible sentence-case outcome pills', async () => {
  const { ScheduleRow } = await loadComponents('src/renderer/components/Schedules.tsx')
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

  // Paused entry shows Paused badge, Resume button, and empty outcomes message
  const pausedMarkup = renderToStaticMarkup(React.createElement(ScheduleRow, {
    entry: entry({ id: '8', paused: true, failing: true, consecutiveFailures: 4, recent: [] }),
    busy: false, locked: false, running: false,
    onTogglePause: noop, onRunNow: noop, onClearPending: noop,
  }))
  assert.ok(pausedMarkup.includes('Paused'), pausedMarkup)
  assert.ok(pausedMarkup.includes('Resume'), pausedMarkup)
  assert.ok(pausedMarkup.includes('No runs recorded yet.'), pausedMarkup)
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
