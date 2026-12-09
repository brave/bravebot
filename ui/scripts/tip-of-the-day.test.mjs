// Tip of the Day in the desktop window: nonzero starting index from the bridge, Previous/Next
// boundary wrapping, optional documentation link, turn-off save handling, and General Settings
// toggle synchronization with the welcome screen.

import test from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { loadComponents } from './render-support.mjs'
import { loadHooked, mount } from './hook-support.mjs'

const require = createRequire(import.meta.url)
const React = require('react')
const { renderToStaticMarkup } = require('react-dom/server')

const SAMPLE_TIPS = [
  { id: 'first', title: 'First tip', body: 'First body text.', docUrl: 'https://brave.github.io/bravebot/using/shell-mode' },
  { id: 'second', title: 'Second tip', body: 'Second body text.', docUrl: null },
  { id: 'third', title: 'Third tip', body: 'Third body text.', docUrl: 'https://brave.github.io/bravebot/using/rewind' },
]

function reportAt(index, enabled = true) {
  return {
    enabled,
    changeable: true,
    reason: null,
    index,
    count: SAMPLE_TIPS.length,
    tip: SAMPLE_TIPS[index],
    tips: SAMPLE_TIPS,
  }
}

test('starts from a nonzero bridge index, renders optional doc links, and wraps across boundaries', async () => {
  const { TipOfTheDay, tipIndexAt } = await loadComponents('src/renderer/components/TipOfTheDay.tsx')

  // Starts at nonzero index 2 (last item in catalog) with a docUrl.
  const atLast = renderToStaticMarkup(React.createElement(TipOfTheDay, {
    report: reportAt(2),
    onTurnOff() {},
  }))
  assert.ok(atLast.includes('data-test="tip-of-the-day"'), atLast)
  assert.ok(atLast.includes('Third tip'), atLast)
  assert.ok(atLast.includes('data-test="tip-doc-link"'), atLast)
  assert.ok(atLast.includes('https://brave.github.io/bravebot/using/rewind'), atLast)
  assert.ok(atLast.includes('data-test="tip-prev"'), atLast)
  assert.ok(atLast.includes('data-test="tip-next"'), atLast)
  assert.ok(atLast.includes('data-test="tip-turn-off"'), atLast)

  // Next from last index wraps to 0 (first tip).
  assert.equal(tipIndexAt(2, 1, 3), 0)
  const wrappedNext = renderToStaticMarkup(React.createElement(TipOfTheDay, {
    report: reportAt(2),
    onTurnOff() {},
    initialOffset: 1,
  }))
  assert.ok(wrappedNext.includes('First tip'), wrappedNext)

  // Previous from index 0 wraps to last index (2).
  assert.equal(tipIndexAt(0, -1, 3), 2)
  const wrappedPrev = renderToStaticMarkup(React.createElement(TipOfTheDay, {
    report: reportAt(0),
    onTurnOff() {},
    initialOffset: -1,
  }))
  assert.ok(wrappedPrev.includes('Third tip'), wrappedPrev)

  // A tip with docUrl: null omits the documentation link cleanly.
  const withoutDoc = renderToStaticMarkup(React.createElement(TipOfTheDay, {
    report: reportAt(1),
    onTurnOff() {},
  }))
  assert.ok(withoutDoc.includes('Second tip'), withoutDoc)
  assert.ok(!withoutDoc.includes('data-test="tip-doc-link"'), withoutDoc)
})

test('pressing Next and Previous steps the displayed tip from the bridge index and wraps at both ends of the catalog', async () => {
  const { TipOfTheDay } = await loadHooked('src/renderer/components/TipOfTheDay.tsx')
  const shown = (card) => card.text('.tip-title')
  const press = (card, control) => card.find(control).props.onClick()

  // The bridge says today's tip is the last one: Next wraps to the first, and on to the second.
  const fromLast = mount(() => React.createElement(TipOfTheDay, { report: reportAt(2), onTurnOff() {} }), ['TipOfTheDay'])
  assert.equal(shown(fromLast), 'Third tip')
  press(fromLast, 'tip-next')
  assert.equal(shown(fromLast), 'First tip')
  press(fromLast, 'tip-next')
  assert.equal(shown(fromLast), 'Second tip')
  press(fromLast, 'tip-prev')
  press(fromLast, 'tip-prev')
  assert.equal(shown(fromLast), 'Third tip', 'Previous undoes Next')
  press(fromLast, 'tip-prev')
  assert.equal(shown(fromLast), 'Second tip')

  // Today's tip is the first one: Previous wraps to the last, and the optional link follows the tip.
  const fromFirst = mount(() => React.createElement(TipOfTheDay, { report: reportAt(0), onTurnOff() {} }), ['TipOfTheDay'])
  assert.equal(shown(fromFirst), 'First tip')
  press(fromFirst, 'tip-prev')
  assert.equal(shown(fromFirst), 'Third tip')
  assert.equal(fromFirst.find('tip-doc-link').props.href, 'https://brave.github.io/bravebot/using/rewind')
  press(fromFirst, 'tip-next')
  press(fromFirst, 'tip-next')
  assert.equal(shown(fromFirst), 'Second tip')
  assert.equal(fromFirst.find('tip-doc-link'), undefined, 'a tip with no documentation draws no link')

  // A full lap in either direction comes back to the starting tip.
  for (let step = 0; step < SAMPLE_TIPS.length; step++) press(fromFirst, 'tip-next')
  assert.equal(shown(fromFirst), 'Second tip')
})

test('turnOffTip reverts and flags unsaved on saved: false or rejection, and hides on saved: true', async () => {
  const { turnOffTip } = await loadComponents('src/renderer/components/TipOfTheDay.tsx')
  const before = reportAt(1, true)

  // Bridge resolves with saved: false -> card stays enabled and unsaved is true.
  const unsaved = await turnOffTip(
    async () => ({ ok: { enabled: true, changeable: true, reason: null, saved: false } }),
    before,
  )
  assert.equal(unsaved.report.enabled, true)
  assert.equal(unsaved.unsaved, true)

  // Bridge request rejects -> card reverts to enabled and unsaved is true.
  const rejected = await turnOffTip(
    async () => { throw new Error('bridge unavailable') },
    before,
  )
  assert.equal(rejected.report.enabled, true)
  assert.equal(rejected.unsaved, true)

  // Bridge resolves with saved: true -> card hides and unsaved is false.
  const saved = await turnOffTip(
    async () => ({ ok: { enabled: false, changeable: true, reason: null, saved: true } }),
    before,
  )
  assert.equal(saved.report.enabled, false)
  assert.equal(saved.unsaved, false)
})

test('welcome turn-off uses turnOffTip and General Settings switch syncs the welcome card', () => {
  const app = readFileSync('src/renderer/App.tsx', 'utf8')
  const general = readFileSync('src/renderer/components/GeneralSettings.tsx', 'utf8')
  const settingsView = readFileSync('src/renderer/components/SettingsView.tsx', 'utf8')
  const main = readFileSync('src/main/index.ts', 'utf8')

  const turnOffBlock = app.slice(app.indexOf('const turnOffTipOfTheDay'), app.indexOf('const handleTipOfTheDayChanged'))
  assert.match(turnOffBlock, /turnOffTip\(/, 'turn-off reuses turnOffTip / changeUsagePing')
  assert.match(turnOffBlock, /'tip_of_the_day\.set'/, 'turn-off sends tip_of_the_day.set')
  assert.match(turnOffBlock, /if \(unsaved\) setProblem\(i18n\.uiSettingsTipOfTheDayUnsaved\(\)\)/, 'turn-off surfaces save failure')

  // General Settings toggle forwards `onSaved` -> `SettingsView` -> `App.handleTipOfTheDayChanged`.
  assert.match(general, /id="tip-of-the-day"\s+method="tip_of_the_day"[\s\S]*?onSaved=\{onTipOfTheDayChanged\}/)
  assert.match(general, /if \(!next\.unsaved && next\.report\) onSaved\?\.\(next\.report\.enabled\)/)
  assert.match(settingsView, /onTipOfTheDayChanged=\{onTipOfTheDayChanged\}/)
  assert.match(app, /onTipOfTheDayChanged=\{handleTipOfTheDayChanged\}/)
  assert.match(app, /tipReport\?\.enabled\s*\?\s*<TipOfTheDay/)

  // Both methods are allowlisted in the main process.
  for (const method of ['tip_of_the_day.get', 'tip_of_the_day.set']) {
    assert.ok(main.includes(`'${method}'`), `${method} is not allowed from the window`)
  }
})
