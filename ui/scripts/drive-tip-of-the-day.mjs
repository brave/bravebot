// INPUT-55 in the desktop window: Tip of the Day welcome card (Previous/Next browsing across
// catalog boundaries, Turn off tips with saved: false and rejected requests) and the General
// Settings toggle synchronizing the welcome card without relaunching.
import { mkdirSync, readFileSync, rmSync } from 'node:fs'
import { join } from 'node:path'
import { checker } from './drive-support.mjs'
import { launchWorld, makeWorld, startModelService } from './drive-world.mjs'

const { check, problems } = checker()
const { service } = await startModelService(async () => ({ content: 'Done.' }))

const world = makeWorld('bravebot-tip-of-the-day-', { service })
const settingsFile = join(world.home, '.bravebot/settings.json')

const CARD = '[data-test="tip-of-the-day"]'
const TITLE = `${CARD} .tip-title`
const PREV = '[data-test="tip-prev"]'
const NEXT = '[data-test="tip-next"]'
const TURN_OFF = '[data-test="tip-turn-off"]'
const TOGGLE = '[data-test="settings-view"] [data-test="tip-of-the-day-control"]'
const BACK = '[data-test="settings-view"] .settings-back'

/** Resolves once the General Settings switch is enabled again (the save has answered) and shows `checked`. */
async function switchSettled(page, checked) {
  await page.waitForFunction(
    ([selector, expected]) => {
      const control = document.querySelector(selector)
      return control && !control.hasAttribute('disabled') && control.checked === expected
    },
    [TOGGLE, checked],
    { timeout: 5000 },
  )
}

async function openGeneral({ app, page }) {
  await app.evaluate(({ BrowserWindow }) => {
    BrowserWindow.getAllWindows()[0].webContents.send('bravebot:command', 'view.theme', null)
  })
  const toggle = page.locator(TOGGLE)
  await toggle.waitFor()
  await page.waitForFunction(() => {
    const control = document.querySelector('[data-test="settings-view"] [data-test="tip-of-the-day-control"]')
    return control && !control.hasAttribute('disabled') && control.checked !== undefined
  })
  return toggle
}

async function leaveSettings(page) {
  await page.locator(BACK).click()
  await page.locator('[data-test="settings-view"]').waitFor({ state: 'detached' })
}

async function waitForTipTitle(page, expected) {
  await page.waitForFunction(
    ([selector, title]) => document.querySelector(selector)?.textContent?.trim() === title,
    [TITLE, expected],
    { timeout: 3000 },
  )
  return (await page.locator(TITLE).innerText()).trim()
}

let current
try {
  current = await launchWorld({ profile: world.profile, env: world.env, timeout: 15000, viewport: { width: 1280, height: 860 } })
  const { page, app, errors } = current
  await page.waitForSelector('.app')
  await page.locator(CARD).waitFor()

  // 1. Read the bridge's starting index and catalog, then click Next and Previous across boundaries.
  const report = await page.evaluate(async () => (await window.bravebot.request('tip_of_the_day.get')).ok)
  check(report && report.enabled === true && Array.isArray(report.tips) && report.tips.length > 1, 'bridge returned enabled tip catalog')
  const total = report.tips.length
  const startIndex = report.index
  check((await page.locator(TITLE).innerText()).trim() === report.tips[startIndex].title, 'welcome card displays bridge starting index tip')

  // Walk forward past the end of the catalog to index 0 and back to startIndex.
  let offset = 0
  for (let step = 1; step <= total; step++) {
    await page.locator(NEXT).click()
    offset += 1
    const expected = report.tips[((startIndex + offset) % total + total) % total].title
    const actual = await waitForTipTitle(page, expected)
    check(actual === expected, `Next step ${step} shows ${expected}`)
  }
  // Step backward across index 0 -> total - 1 boundary.
  for (let step = 1; step <= startIndex + 2; step++) {
    await page.locator(PREV).click()
    offset -= 1
    const expected = report.tips[((startIndex + offset) % total + total) % total].title
    const actual = await waitForTipTitle(page, expected)
    check(actual === expected, `Previous step ${step} shows ${expected}`)
  }

  // 2. Toggle off and back on in General Settings without relaunching; welcome card hides and restores.
  const toggleOff = await openGeneral({ app, page })
  check(await toggleOff.evaluate((el) => el.checked) === true, 'General Settings toggle starts on')
  await toggleOff.click()
  await switchSettled(page, false)
  check(JSON.parse(readFileSync(settingsFile, 'utf8')).tipOfTheDay === false, 'turning off persisted tipOfTheDay: false')
  await leaveSettings(page)
  check(await page.locator(CARD).count() === 0, 'welcome card hidden immediately after turning off in General Settings')

  const toggleOn = await openGeneral({ app, page })
  check(await toggleOn.evaluate((el) => el.checked) === false, 'General Settings toggle reflects off state')
  await toggleOn.click()
  await switchSettled(page, true)
  check(JSON.parse(readFileSync(settingsFile, 'utf8')).tipOfTheDay === true, 'turning on persisted tipOfTheDay: true')
  await leaveSettings(page)
  await page.locator(CARD).waitFor()
  check(await page.locator(CARD).count() === 1, 'welcome card restored immediately after turning on in General Settings')

  // 3a. Click welcome-card Turn off tips when the real bridge returns saved: false (unwritable settings.json).
  rmSync(settingsFile, { force: true })
  mkdirSync(settingsFile, { recursive: true })
  await page.locator(TURN_OFF).click()
  await page.locator('.toast-stack [role="alert"]').waitFor()
  await page.locator(CARD).waitFor()
  const unsavedToast = await page.locator('.toast-stack [role="alert"]').innerText()
  check(/Couldn't save the tip of the day setting/.test(unsavedToast), `saved: false surfaced save error (${unsavedToast})`)
  check(await page.locator(CARD).count() === 1, 'welcome card returned after saved: false')

  // Dismiss toast before exercising a rejected request.
  await page.locator('.toast-stack [role="alert"] leo-button, .toast-stack [role="alert"] button').first().click().catch(() => {})
  await page.locator('.toast-stack [role="alert"]').waitFor({ state: 'detached' })

  // 3b. Click welcome-card Turn off tips when the main-process IPC request rejects.
  await app.evaluate(({ ipcMain }) => {
    ipcMain.removeHandler('bravebot:request')
    ipcMain.handle('bravebot:request', async (_event, method) => {
      if (method === 'tip_of_the_day.set') throw new Error('bridge unavailable')
      return { error: { code: 'rejected', message: 'rejected in test' } }
    })
  })
  await page.locator(TURN_OFF).click()
  await page.locator('.toast-stack [role="alert"]').waitFor()
  await page.locator(CARD).waitFor()
  const rejectedToast = await page.locator('.toast-stack [role="alert"]').innerText()
  check(/Couldn't save the tip of the day setting/.test(rejectedToast), `rejected request surfaced save error (${rejectedToast})`)
  check(await page.locator(CARD).count() === 1, 'welcome card returned after rejected request')

  check(errors.length === 0, `no renderer errors (${errors.join('; ')})`)
  await app.close()
} finally {
  await current?.app?.close().catch(() => {})
  rmSync(world.root, { recursive: true, force: true })
  await service.close()
}

if (problems.length > 0) {
  console.error('\nFailed checks:\n' + problems.map((p) => `  - ${p}`).join('\n'))
  process.exit(1)
}
console.log('drive-tip-of-the-day: all checks passed')
