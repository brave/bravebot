// Setup that the drivers running against the live session list share.
//
// A launch given no user-data directory uses the real profile: no `--user-data-dir` is passed, so
// the app reads and writes the person's own `bravebot-ui.json` and `experience.json`, and the agent
// it starts uses their `HOME`. `ui/docs/testing.md` lists which drivers do that. A driver that
// launches through this module without a user-data directory is on that list.
//
// `playwright-core` is loaded when a launch happens, so the helpers that only take a page can be
// tested without a browser driver installed.
import assert from 'node:assert/strict'
import { setTimeout as delay } from 'node:timers/promises'

/** The directory the drivers write their screenshots to. */
export const SHOTS_DIR = '/tmp/bravebot-ui'
/** The composer's text box, and the same while it accepts input (no turn is running). */
export const COMPOSER_INPUT = '.composer textarea'
export const COMPOSER_IDLE = '.composer textarea:not([disabled])'
/** The left column's tabs: Chats first, Bots second. */
export const SIDEBAR_TAB = '.sidebar-tabs [role="option"]'
/** The composer's send button, which reads Stop while a turn runs. */
export const COMPOSER_SEND = '.composer .send'
/** The accessible name of the composer's text box. */
export const COMPOSER_NAME = 'Message the agent'
/** A reply from the agent in the transcript. */
export const ASSISTANT_BUBBLE = '.bubble.assistant'
/** A prompt from the person in the transcript. */
export const USER_BUBBLE = '.bubble.user'
/** The button on a bot's row that opens its page. */
export const BOT_OPEN_BUTTON = '.bot-open-button'
/** The greeting a bot's page shows before its first turn. */
export const BOT_GREETING = '[data-test="bot-greeting"]'
/** The yes on a trust question. */
export const TRUST_APPROVE = '[data-test="trust-approve"]'
/**
 * An answering button of a question in a `.confirm-actions` row. Each is a `leo-button` host
 * whose label is slotted light-DOM text; `.confirm-actions button` instead pierces the host's
 * open shadow root and matches its inner native `<button>`, whose own text is never set, so
 * reading a label through it reads empty text (#3659).
 */
export const CONFIRM_BUTTON = '.confirm-actions leo-button'
/** The yes of a question in a `.confirm-actions` row. Variants append to it, as in `${APPROVE_BUTTON}:not(.always)`. */
export const APPROVE_BUTTON = '.confirm-actions .approve'
/** The no of a question in a `.confirm-actions` row. */
export const REJECT_BUTTON = '.confirm-actions .reject'

/** The trust question, which is a dialog named "Project trust". */
export const trustQuestion = (page) => page.getByRole('dialog', { name: 'Project trust', exact: true })

/**
 * Scroll every box in the question through, the dialog's own body and the path box inside it, and
 * back to the top. The yes is held shut until every row it rests on has been on screen, so a
 * driver that means to press it reads the question first. A question that fits needs no scrolling
 * and this does nothing to it. It runs in the page, so it names nothing outside itself.
 */
export function readTrust(question) {
  return question.evaluate(async (host) => {
    const settle = () => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(() => setTimeout(resolve, 120))))
    const scrolls = (element) => /auto|scroll/.test(getComputedStyle(element).overflowY) && element.scrollHeight > element.clientHeight + 1
    const outer = [...(host.shadowRoot?.querySelectorAll('*') ?? [])].filter(scrolls)
    const inner = [...host.querySelectorAll('*')].filter(scrolls)
    const through = async (element, step) => {
      const last = element.scrollHeight - element.clientHeight
      for (let at = 0; ; at = Math.min(last, at + step)) {
        element.scrollTo({ top: at, behavior: 'instant' })
        await settle()
        if (at >= last) break
      }
      element.scrollTo({ top: 0, behavior: 'instant' })
      await settle()
    }
    const insides = async () => {
      for (const element of inner) {
        const box = element.getBoundingClientRect()
        const showing = Math.min(box.bottom, innerHeight) - Math.max(box.top, 0)
        if (showing >= Math.min(element.clientHeight, 80)) await through(element, Math.max(16, showing * 0.3))
      }
    }
    await insides()
    for (const element of outer) {
      const last = element.scrollHeight - element.clientHeight
      const step = Math.max(40, element.clientHeight * 0.3)
      for (let at = 0; ; at = Math.min(last, at + step)) {
        element.scrollTo({ top: at, behavior: 'instant' })
        await settle()
        await insides()
        if (at >= last) break
      }
      element.scrollTo({ top: 0, behavior: 'instant' })
      await settle()
    }
    return { outer: outer.length, inner: inner.length }
  })
}

/** Read the question through, then press its yes. The press waits for the yes to open. */
export async function approveTrust(question) {
  await readTrust(question)
  await question.locator(TRUST_APPROVE).click()
}

/**
 * Answer the trust question when the open session asks it, then wait `settle` ms. A session whose
 * record kept no trust map asks again on open, and trusting is what lets a turn get as far as
 * wanting to run something.
 */
export async function approveTrustIfAsked(page, settle = 600) {
  if (await page.locator('.trust').isVisible().catch(() => false)) {
    await approveTrust(trustQuestion(page))
    await page.waitForTimeout(settle)
  }
}

/**
 * Count the session rows. With none, print the skip result, close the app and exit 0, since a
 * driver has nothing to open.
 */
export async function sessionsOrSkip(app, page) {
  const sessions = await page.locator('.session').count()
  if (sessions === 0) {
    console.log('RESULT: skipped — no sessions to open')
    await app.close()
    process.exit(0)
  }
  return sessions
}

/**
 * Open the first session, wait `settle` ms for it to load, and answer its trust question if it
 * asks one. Skips the run when there is no session (see `sessionsOrSkip`).
 */
export async function openFirstSession(app, page, { settle = 1500 } = {}) {
  await sessionsOrSkip(app, page)
  await page.locator('.session').first().click()
  await page.waitForTimeout(settle)
  await approveTrustIfAsked(page)
}

/**
 * The held-turn helpers of a driver whose model service holds a reply until the driver lets it go.
 * `hold()` returns a promise for the service handler to await, `release()` settles every promise
 * held so far, and `waiting` lists the ones still held, so `waiting.length > 0` says a turn has
 * reached the model.
 */
export function heldTurns() {
  const waiting = []
  const hold = () => new Promise((resolve) => waiting.push(resolve))
  const release = () => waiting.splice(0).forEach((resolve) => resolve())
  return { hold, release, waiting }
}

/**
 * A polling wait on `page`: `until(check, what)` runs `check` now and then every 50 ms, returns when
 * it is truthy, and fails with `what` after `tries` checks, which is `defaultTries` unless the call
 * gives its own.
 */
export function untilIn(page, defaultTries = 200) {
  return async (check, what, tries = defaultTries) => {
    for (let n = 0; n < tries; n++) {
      if (await check()) return
      await page.waitForTimeout(50)
    }
    assert.fail(what)
  }
}

/**
 * A polling wait with an elapsed-time deadline: `until(check, label)` runs `check` now and then
 * every 50 ms, returns when it is truthy, and fails with `label timed out; fixture errors: ...`
 * once `ms` have passed, which is `defaultMs` unless the call gives its own. `failures` is the
 * driver's list of fixture errors, read when the wait fails. `now` and `sleep` stand in for the
 * clock in tests.
 */
export function untilWithin(failures, defaultMs = 20000, { now = Date.now, sleep = delay } = {}) {
  return async (check, label, ms = defaultMs) => {
    const deadline = now() + ms
    while (!await check()) {
      assert(now() < deadline, `${label} timed out; fixture errors: ${failures}`)
      await sleep(50)
    }
  }
}

/** The `check` helper every driver prints with, and the list of what failed. */
export function checker() {
  const problems = []
  const check = (ok, what) => {
    console.log(`${ok ? '  ok  ' : ' FAIL '} ${what}`)
    if (!ok) problems.push(what)
  }
  return { check, problems }
}

/**
 * Wait for the page to stop animating before a screenshot. A control that has just been enabled
 * fades into its colours, and a capture taken mid-fade shows it looking disabled, so this waits
 * two animation frames and then every finite animation of the document and of each shadow root.
 * An animation that is cancelled while waited for is ignored, and one that never ends is not
 * waited for.
 */
export async function settleAnimations(page) {
  await page.evaluate(async () => {
    await new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)))
    const roots = [document, ...[...document.querySelectorAll('*')].flatMap((element) => element.shadowRoot ? [element.shadowRoot] : [])]
    await Promise.all(roots.flatMap((root) => root.getAnimations())
      .filter((animation) => Number.isFinite(animation.effect?.getComputedTiming().endTime))
      .map((animation) => animation.finished.catch(() => {})))
  })
}

export const launchArguments = (userData) => ['.', ...(userData ? [`--user-data-dir=${userData}`] : [])]

/**
 * Launch the app against `userData`, or against the real profile when none is given, as the
 * development build runs.
 */
export const launch = async (userData) => {
  const { _electron: electron } = await import('playwright-core')
  return electron.launch({ args: launchArguments(userData), cwd: process.cwd(), timeout: 40000 })
}

// The left column has two tabs and remembers which was last open, so a run after somebody left it
// on the bots — or after a run of `drive-bots.mjs` that was interrupted before its teardown — would
// find the session list present in the DOM and invisible, and every click below would time out
// against an element that is right there. Everything here is about that list, so it is put back on
// screen first: a driver leaves the window as the next one expects to find it, and does not assume
// it was left that way.
export async function showSessions(page) {
  await page
    .locator(SIDEBAR_TAB)
    .first()
    .waitFor({ state: 'visible', timeout: 15000 })
    .catch(() => undefined)
  await page
    .locator(SIDEBAR_TAB)
    .first()
    .click({ timeout: 3000 })
    .catch(() => undefined)
  await page.waitForTimeout(250)
}

// One CDP session per page. A drag is a stream of `Input.dispatchDragEvent` calls, and the
// browser keeps its state for it per session, so the whole of a drag and a cancel of it go through
// the same one.
const dragSessions = new WeakMap()
async function dragSession(page) {
  let session = dragSessions.get(page)
  if (!session) {
    session = await page.context().newCDPSession(page)
    dragSessions.set(page, session)
  }
  return session
}

/**
 * Drag `files` (absolute paths) over the middle of the first element `selector` matches, by default
 * the composer's text box, and let go there unless `drop` is false. It is a trusted drag driven
 * through Chromium's input pipeline, so the preload sees the `drop` an operating system drag would
 * make. Chromium lets go only onto a target whose answer to the last dragover allowed a drop, and
 * that answer comes back from the renderer asynchronously, so three dragovers, spaced out, go
 * before the drop, as a person's stream of them does.
 */
export async function dragFiles(page, files, { selector = COMPOSER_INPUT, drop = true } = {}) {
  const cdp = await dragSession(page)
  const box = await page.locator(selector).first().boundingBox()
  const x = Math.round(box.x + box.width / 2), y = Math.round(box.y + box.height / 2)
  const data = { items: [], files, dragOperationsMask: 1 }
  await cdp.send('Input.dispatchDragEvent', { type: 'dragEnter', x, y, data })
  for (let i = 0; i < 3; i++) {
    await cdp.send('Input.dispatchDragEvent', { type: 'dragOver', x, y, data })
    await page.waitForTimeout(100)
  }
  if (drop) await cdp.send('Input.dispatchDragEvent', { type: 'drop', x, y, data })
}

/** End a drag of `files` that `dragFiles` left open with `drop: false`. It rejects when the browser does. */
export async function cancelDrag(page, files) {
  const cdp = await dragSession(page)
  await cdp.send('Input.dispatchDragEvent', { type: 'dragCancel', x: 0, y: 0, data: { items: [], files, dragOperationsMask: 1 } })
}

/**
 * A solid picture of `size` pixels in `colour` (RGBA bytes), or noise, which no PNG encoder can
 * shrink, as base64 PNG. The main process draws it.
 */
export const picture = (app, size, colour, noise = false) => app.evaluate(({ nativeImage }, [size, colour, noise]) => {
  const pixels = Buffer.alloc(size * size * 4)
  for (let i = 0; i < size * size; i++) {
    pixels.set(noise ? [Math.random() * 256, Math.random() * 256, Math.random() * 256, 0xff] : colour, i * 4)
  }
  return nativeImage.createFromBitmap(pixels, { width: size, height: size }).toPNG().toString('base64')
}, [size, colour, noise])

/** Put a base64 PNG, and optionally text beside it, on the operating system's clipboard. */
export const copyImage = (app, png, text) => app.evaluate(async ({ clipboard, ClipboardItem }, [png, text]) => {
  const entry = { 'image/png': new Blob([Buffer.from(png, 'base64')], { type: 'image/png' }) }
  if (text) entry['text/plain'] = text
  await clipboard.write([new ClipboardItem(entry)])
}, [png, text])

/** The menu's Paste: `webContents.paste()` on the first window. */
export const menuPaste = (app) => app.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0].webContents.paste())

/** Each driver sets its own wait after this returns. */
export async function launchLive(start = launch) {
  const app = await start()
  const page = await app.firstWindow()
  await page.waitForLoadState('domcontentloaded')
  await showSessions(page)
  page.on('pageerror', (e) => console.log('PAGE ERROR:', e.message))
  page.on('console', (m) => m.type() === 'error' && console.log('CONSOLE ERROR:', m.text()))
  return { app, page }
}
