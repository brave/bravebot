// Tip of the Day in the desktop window: nonzero starting index from the bridge, Previous/Next
// boundary wrapping, optional documentation link, turn-off save handling, and General Settings
// toggle synchronization with the welcome screen.

import test from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { loadComponents } from './render-support.mjs'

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

test('welcome turn-off checks saved and General Settings switch syncs the welcome card', () => {
  const app = readFileSync('src/renderer/App.tsx', 'utf8')
  const general = readFileSync('src/renderer/components/GeneralSettings.tsx', 'utf8')
  const settingsView = readFileSync('src/renderer/components/SettingsView.tsx', 'utf8')
  const main = readFileSync('src/main/index.ts', 'utf8')

  // Welcome card turn-off verifies `saved === true` and reverts + surfaces an error otherwise.
  const turnOffBlock = app.slice(app.indexOf('const turnOffTipOfTheDay'), app.indexOf('const handleTipOfTheDayChanged'))
  assert.match(turnOffBlock, /'tip_of_the_day\.set'/, 'turn-off sends tip_of_the_day.set')
  assert.match(turnOffBlock, /answer\?\.saved === true/, 'turn-off verifies saved === true')
  assert.match(turnOffBlock, /enabled: true/, 'turn-off reverts enabled when not saved')
  assert.match(turnOffBlock, /uiSettingsTipOfTheDayUnsaved/, 'turn-off surfaces save failure')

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
