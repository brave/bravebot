// Tip of the Day in the desktop window: nonzero starting index from the bridge, Previous/Next
// boundary wrapping, optional documentation link, turn-off save handling, and General Settings
// toggle synchronization with the welcome screen.

import test from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { loadComponents } from './render-support.mjs'
import { loadHooked, mount, until } from './hook-support.mjs'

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

  // Browsing past the last tip returns to the first, so the rotation has no end.
  assert.equal(tipIndexAt(2, 1, 3), 0)
  const wrappedNext = renderToStaticMarkup(React.createElement(TipOfTheDay, {
    report: reportAt(2),
    onTurnOff() {},
    initialOffset: 1,
  }))
  assert.ok(wrappedNext.includes('First tip'), wrappedNext)

  // Browsing back from the first tip reaches the last, so the rotation has no start.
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

  // The bridge answers `saved: false` as a resolved value, not a rejection, so the helper has to read `saved`.
  const unsaved = await turnOffTip(
    async () => ({ ok: { enabled: true, changeable: true, reason: null, saved: false } }),
    before,
  )
  assert.equal(unsaved.report.enabled, true)
  assert.equal(unsaved.unsaved, true)

  // A rejected request must leave the card showing the tip, since nothing was saved.
  const rejected = await turnOffTip(
    async () => { throw new Error('bridge unavailable') },
    before,
  )
  assert.equal(rejected.report.enabled, true)
  assert.equal(rejected.unsaved, true)

  // Only a confirmed save may hide the card, and it clears the unsaved note.
  const saved = await turnOffTip(
    async () => ({ ok: { enabled: false, changeable: true, reason: null, saved: true } }),
    before,
  )
  assert.equal(saved.report.enabled, false)
  assert.equal(saved.unsaved, false)
})

const EXPANDED = ['Harness', 'SettingsView', 'GeneralSettings', 'PrivacyGroup', 'LanguageGroup', 'PrivacySwitch', 'SettingsGroup', 'TipOfTheDay']

/**
 * The window as App wires it: the welcome card from `useTipOfTheDay`, the real Settings page
 * reporting a saved switch through `onTipOfTheDayChanged`, and the failure line App shows.
 */
const HARNESS = `
import { useState } from 'react'
import { useTipOfTheDay } from './src/renderer/use-tip-of-the-day'
import { SettingsView } from './src/renderer/components/SettingsView'
export function Harness() {
  const [problem, setProblem] = useState<string | null>(null)
  const [settings, setSettings] = useState(false)
  const { tipOfTheDayCard, onTipOfTheDayChanged } = useTipOfTheDay(setProblem)
  return (
    <div>
      <button data-test="open-settings" onClick={() => setSettings(true)} />
      {settings
        ? <SettingsView page="general" onPage={() => {}} onBack={() => setSettings(false)} chosen="system" running={false}
            onAppearance={() => {}} onTipOfTheDayChanged={onTipOfTheDayChanged} onChanged={() => {}} />
        : <main data-test="welcome">{tipOfTheDayCard}</main>}
      {problem !== null && <p data-test="problem">{problem}</p>}
    </div>
  )
}
`

/**
 * A bridge that keeps `tipOfTheDay` in `store` as the real one keeps it in settings.json, the calls
 * made of it, and the methods it has finished answering (`answered`, in order, whether it answered
 * or failed).
 */
function bridge({ saves = () => true, request = null } = {}) {
  const store = { enabled: true }
  const calls = []
  const answered = []
  const answer = (method, params) => {
    calls.push([method, params])
    if (request) {
      const given = request(method, params)
      if (given !== undefined) return given
    }
    if (method === 'tip_of_the_day.get') return { ok: { ...reportAt(1, store.enabled) } }
    if (method === 'tip_of_the_day.set') {
      const saved = saves()
      if (saved) store.enabled = params.enabled
      return { ok: { enabled: saved ? params.enabled : store.enabled, changeable: true, reason: null, saved } }
    }
    return { error: { code: 'bad_request', message: `unexpected ${method}` } }
  }
  const answering = async (method, params) => {
    try { return answer(method, params) } finally { answered.push(method) }
  }
  globalThis.window = { bravebot: { request: answering }, confirm: () => true }
  globalThis.document = { addEventListener() {}, removeEventListener() {}, querySelector: () => null, querySelectorAll: () => [] }
  return { store, calls, answered }
}

/** The window with its welcome card drawn from the bridge. `strict` replays state updaters, as StrictMode does in development. */
async function openWindow({ strict = false, ...options } = {}) {
  const world = bridge(options)
  const { Harness } = await loadHooked({ contents: HARNESS }, [])
  const view = mount(() => React.createElement(Harness), (type) => EXPANDED.includes(type.name), { strict })
  await until(() => view.find('tip-of-the-day'), 'the welcome card read from tip_of_the_day.get')
  return { ...world, view }
}

const sets = (calls) => calls.filter(([method]) => method === 'tip_of_the_day.set')
const gets = (calls) => calls.filter(([method]) => method === 'tip_of_the_day.get').length
const answeredSets = (answered) => answered.filter((method) => method === 'tip_of_the_day.set').length

/** The General Settings switch once it is drawn from the bridge and not mid-save, as `checked` says. */
const switchAt = (view, checked) => () => {
  const control = view.find('tip-of-the-day-control')
  return control && !control.props.disabled && control.props.checked === checked ? control : undefined
}

async function openSettings(view, checked) {
  view.find('open-settings').props.onClick()
  return until(switchAt(view, checked), `the General Settings switch drawn ${checked ? 'on' : 'off'}`)
}

const closeWindow = () => { delete globalThis.window; delete globalThis.document }

test('General Settings off and on show and hide the welcome card in the same window, each save kept', async (context) => {
  context.after(closeWindow)
  const { view, store, calls } = await openWindow()
  assert.ok(view.find('tip-of-the-day'), 'the card shows while the tip is on')

  // Off in Settings: the switch saved, so the card is gone once the page is left.
  const control = await openSettings(view, true)
  control.props.onChange({ checked: false })
  await until(switchAt(view, false), 'the switch to settle off after the save')
  assert.deepEqual(sets(calls), [['tip_of_the_day.set', { enabled: false }]])
  assert.equal(store.enabled, false, 'the bridge was asked to keep it off')
  view.find('settings-back').props.onClick()
  assert.ok(view.find('welcome'), 'back on the welcome screen')
  assert.equal(view.find('tip-of-the-day'), undefined, 'the card is hidden without a relaunch')

  // On again: the card comes back with the catalog read afresh from the bridge.
  const off = await openSettings(view, false)
  const readsBefore = gets(calls)
  off.props.onChange({ checked: true })
  await until(switchAt(view, true), 'the switch to settle on after the save')
  assert.equal(store.enabled, true)
  await until(() => gets(calls) > readsBefore, 'the catalog to be read again once the tip is on')
  view.find('settings-back').props.onClick()
  assert.equal(view.text('.tip-title'), 'Second tip', 'the card is restored with the bridge tip')
  assert.equal(view.find('problem'), undefined)
})

test('a General Settings save that was not kept leaves the welcome card showing and says so on the switch', async (context) => {
  context.after(closeWindow)
  const { view, store } = await openWindow({ saves: () => false })
  const control = await openSettings(view, true)
  control.props.onChange({ checked: false })
  await until(() => view.find('tip-of-the-day-error') && switchAt(view, true)(), 'the save error beside the switch, drawn on again')
  assert.equal(store.enabled, true)
  assert.match(view.text('tip-of-the-day-error'), /Couldn't save the tip of the day setting/)
  view.find('settings-back').props.onClick()
  assert.ok(view.find('tip-of-the-day'), 'a change nothing kept does not hide the card')
})

const unsavedLine = /Couldn't save the tip of the day setting/

test('Turn off tips on the welcome card hides it once the bridge kept the choice', async (context) => {
  context.after(closeWindow)
  const { view, store, calls, answered } = await openWindow()
  view.find('tip-turn-off').props.onClick()
  await until(() => answeredSets(answered) === 1, 'the bridge to answer the save')
  assert.deepEqual(sets(calls), [['tip_of_the_day.set', { enabled: false }]])
  assert.equal(store.enabled, false)
  assert.equal(view.find('tip-of-the-day'), undefined, 'a kept choice leaves the card hidden')
  assert.equal(view.find('problem'), undefined, 'a kept choice says nothing')
})

test('Turn off tips restores the card and shows the save error when the bridge answers saved: false', async (context) => {
  context.after(closeWindow)
  const { view, store, calls } = await openWindow({ saves: () => false })
  view.find('tip-turn-off').props.onClick()
  // Hidden while the save is in flight, as the card shows what the person asked for.
  assert.equal(view.find('tip-of-the-day'), undefined, 'the card hides as soon as it is pressed')
  await until(() => view.find('tip-of-the-day') && view.find('problem'), 'the card restored with the save error')
  assert.equal(sets(calls).length, 1)
  assert.equal(store.enabled, true)
  assert.equal(view.text('.tip-title'), 'Second tip')
  assert.match(view.text('problem'), unsavedLine)
})

test('a failed Turn off tips brings the card back on the tip the person had browsed to', async (context) => {
  context.after(closeWindow)
  const { view } = await openWindow({ saves: () => false })
  assert.equal(view.text('.tip-title'), 'Second tip', 'the bridge starts on its own index')
  view.find('tip-next').props.onClick()
  assert.equal(view.text('.tip-title'), 'Third tip')
  view.find('tip-turn-off').props.onClick()
  await until(() => view.find('tip-of-the-day') && view.find('problem'), 'the card restored with the save error')
  assert.equal(view.text('.tip-title'), 'Third tip', 'the card came back on the tip being read and not on the bridge\'s own index')
})

test('Turn off tips restores the card and shows the save error when the request is rejected', async (context) => {
  context.after(closeWindow)
  const { view, calls } = await openWindow({
    request: (method) => { if (method === 'tip_of_the_day.set') throw new Error('bridge unavailable') },
  })
  view.find('tip-turn-off').props.onClick()
  assert.equal(view.find('tip-of-the-day'), undefined, 'the card hides as soon as it is pressed')
  await until(() => view.find('tip-of-the-day') && view.find('problem'), 'the card restored with the save error')
  assert.equal(sets(calls).length, 1)
  assert.match(view.text('problem'), unsavedLine)
})

test('one press of Turn off tips sends one save when state updaters are replayed as StrictMode does', async (context) => {
  context.after(closeWindow)
  const { view, calls, answered, store } = await openWindow({ strict: true })
  view.find('tip-turn-off').props.onClick()
  await until(() => answeredSets(answered) >= 1, 'the bridge to answer the save')
  // A second request, if one was sent, is answered within the same timer turn it was sent in.
  await until(() => true, 'a further turn')
  assert.equal(sets(calls).length, 1, 'a replayed updater sent the save again')
  assert.equal(store.enabled, false)
  assert.equal(view.find('tip-of-the-day'), undefined)
})

test('a second Turn off after a failed save clears the earlier error before the new answer', async (context) => {
  context.after(closeWindow)
  let saves = false
  const { view, answered } = await openWindow({ saves: () => saves })
  view.find('tip-turn-off').props.onClick()
  await until(() => view.find('tip-of-the-day') && view.find('problem'), 'the card restored with the save error')
  assert.match(view.text('problem'), unsavedLine)
  saves = true
  view.find('tip-turn-off').props.onClick()
  assert.equal(view.find('problem'), undefined, 'the earlier error is cleared as soon as it is pressed again')
  await until(() => answeredSets(answered) === 2, 'the bridge to answer the second save')
  assert.equal(view.find('tip-of-the-day'), undefined)
  assert.equal(view.find('problem'), undefined, 'the earlier error is gone once the save is kept')
})

test('Tip of the Day methods are allowlisted in the main process', () => {
  const main = readFileSync('src/main/index.ts', 'utf8')
  for (const method of ['tip_of_the_day.get', 'tip_of_the_day.set']) {
    assert.ok(main.includes(`'${method}'`), `${method} is not allowed from the window`)
  }
})
