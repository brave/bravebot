// CHATGPT-16, BACKEND-39: after a ChatGPT sign-in, a conversation whose model nothing serves offers,
// beside its model picker, to choose which of the account's models it uses. Drives the real window with deterministic bridge replies;
// no account is signed in and no inference is paid for. Screenshots go to bravebot-ui/ in the
// system's temporary directory.
import assert from 'node:assert/strict'
import { mkdirSync, mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { _electron as electron } from 'playwright-core'
import { COMPOSER_INPUT } from './drive-support.mjs'
import { mockedLaunchArguments } from './drive-mock.mjs'

const output = join(tmpdir(), 'bravebot-ui')
mkdirSync(output, { recursive: true })
const directory = mkdtempSync(join(tmpdir(), 'bravebot-pick-account-model-project-'))
const profile = mkdtempSync(join(tmpdir(), 'bravebot-pick-account-model-'))
const app = await electron.launch({ args: mockedLaunchArguments({ profile, x11: true }), cwd: process.cwd(), timeout: 40000 })
try {
  const page = await app.firstWindow()
  page.setDefaultTimeout(15000)
  const errors = []
  page.on('console', (message) => { if (message.type() === 'error') console.error(`CONSOLE ${message.text()}`) })
  page.on('pageerror', (error) => { errors.push(error.message); console.error(`RENDERER ${error.stack ?? error.message}`) })
  await app.evaluate(({ ipcMain, BrowserWindow, dialog }, { directory }) => {
    const defaultModel = 'brave/unserved'
    const row = (id, name, providerKey = 'chatgpt', contextWindow = 200000) =>
      ({ id, name, provider: providerKey === 'xai' ? 'xAI' : 'ChatGPT', providerKey, readsEffort: providerKey === 'chatgpt', premium: false, contextWindow })
    const rows = [row('chatgpt/gpt-5.1-codex', 'GPT-5.1 Codex', 'chatgpt', 272000), row('chatgpt/codex-mini', 'Codex Mini')]
    const xaiRows = [row('xai/grok-4.5', 'Grok 4.5', 'xai', 256000), row('xai/grok-code-fast', 'Grok Code Fast', 'xai', 256000)]
    const many = Array.from({ length: 12 }, (_, n) => row(`chatgpt/gpt-5.${n}`, `GPT-5.${n}`, 'chatgpt', 272000))
    const chatgptHeading = 'A ChatGPT sign-in is stored, and the account offers these models:'
    const xaiUnreadable = 'Could not load models from xAI, so try again, or run bravebot auth login xai in a terminal to sign in again.'
    // What models.startOn answers once signed in, by the variant a step names.
    const answers = {
      one: { asks: true, heading: chatgptHeading, rows, warnings: [], warningCommands: [] },
      warning: { asks: true, heading: chatgptHeading, rows, warnings: [xaiUnreadable], warningCommands: ['bravebot auth login xai'] },
      both: { asks: true, heading: 'A ChatGPT sign-in and an xAI sign-in are stored, and the accounts offer these models:', rows: [...rows, ...xaiRows], warnings: [], warningCommands: [] },
      many: { asks: true, heading: chatgptHeading, rows: many, warnings: [], warningCommands: [] },
      none: { asks: false, warnings: ['Your ChatGPT sign-in has ended. Sign in again to keep using it.'], warningCommands: ['bravebot auth login chatgpt'] },
    }
    globalThis.askTest = { signedIn: false, startOn: [], sent: [], attempt: 0, variant: 'one', opened: 0 }
    const window = () => BrowserWindow.getAllWindows()[0].webContents
    dialog.showOpenDialog = async () => ({ canceled: false, filePaths: [directory] })
    const account = () => ({ way: 'chatgpt', id: null, name: 'ChatGPT', standing: globalThis.askTest.signedIn ? 'signedIn' : 'notSignedIn',
      keyFrom: null, detail: null, command: 'bravebot auth login chatgpt', canSignOut: globalThis.askTest.signedIn, host: null, canEnterKey: false })
    for (const channel of ['bravebot:request', 'bravebot:signIn', 'bravebot:signIn:current']) ipcMain.removeHandler(channel)
    ipcMain.handle('bravebot:signIn:current', async () => null)
    // A sign-in that succeeds at once: stored, then said to have ended signed in.
    ipcMain.handle('bravebot:signIn', async (_, way, id) => {
      const attempt = ++globalThis.askTest.attempt
      globalThis.askTest.signedIn = true
      setTimeout(() => window().send('bravebot:signIn:event', { kind: 'ended', attempt, way, id, outcome: 'signedIn', sentence: 'Signed in to ChatGPT.' }), 100)
      return { attempt }
    })
    ipcMain.handle('bravebot:request', async (_, method, params) => {
      if (method === 'models.startOn') {
        globalThis.askTest.startOn.push(params)
        if (!globalThis.askTest.signedIn) return { ok: { asks: false } }
        return { ok: answers[globalThis.askTest.variant] }
      }
      if (method === 'models.list') return { ok: { defaultModel, warnings: [], warningCommands: [], models: [
        { id: defaultModel, name: 'Unserved default', provider: 'Brave', providerKey: 'brave', readsEffort: false, premium: false, contextWindow: 24000 },
        ...(globalThis.askTest.signedIn ? rows : []),
      ] } }
      if (method === 'accounts.list') return { ok: { accounts: [account()] } }
      if (method === 'session.list') return { ok: { sessions: [] } }
      if (method === 'session.new') {
        const where = params?.directory ?? directory
        const opened = ++globalThis.askTest.opened
        const session = opened === 1 ? 's-new' : `s-new-${opened}`
        return { ok: { session, directory: where, shownDirectory: where, branch: null, model: defaultModel } }
      }
      if (method === 'turn.send') { globalThis.askTest.sent.push(params); return { ok: { turn: 1 } } }
      if (method === 'loops.list') return { ok: { loops: [] } }
      if (method === 'agent.info') return { ok: { build: 'fixture', version: '1', home: null } }
      if (method === 'mentions.named') return { ok: {} }
      if (method === 'trust.reply') return { ok: { trusted: false, kept: null } }
      return { error: { code: 'unsupported', message: `${method} is not part of this fixture.` } }
    })
  }, { directory })
  await page.reload()
  const startOn = () => app.evaluate(() => globalThis.askTest.startOn.length)
  const dialogBox = page.locator('.pick-account-model')
  const current = page.locator('.model-current')
  const rowsShown = dialogBox.locator('[data-test="pick-account-model-row"]')
  /** Polls `check` until it holds, and fails naming `what` at the deadline. */
  const until = async (what, check, ms = 10000) => {
    const deadline = Date.now() + ms
    while (Date.now() < deadline) {
      if (await check()) return
      await page.waitForTimeout(50)
    }
    throw new Error(`Timed out after ${ms}ms waiting for ${what}`)
  }
  /** Waits out the toast's and the dialog's entrance before a screenshot. */
  const settled = () => page.waitForTimeout(400)
  // The question is offered beside the model picker and opens only when that is pressed (UI-003).
  const offerButton = page.locator('[data-test="pick-account-model-open"]')
  /** Waits for the offer, checks the chooser did not open by itself, then opens it. */
  const openOffer = async () => {
    await offerButton.waitFor()
    // No dialog is the signal here; this waits longer than one takes to open, then checks none did.
    await page.waitForTimeout(300)
    assert.equal(await dialogBox.count(), 0, 'the chooser opened by itself')
    await offerButton.click()
    await dialogBox.waitFor()
  }

  // With no sign-in, opening a conversation asks the bridge, which answers that it does not ask.
  // The trust question is asked first, and the bridge is not asked while it is out.
  await page.locator('[data-test="new-project"]').click()
  const dontTrust = page.getByRole('button', { name: "Don't trust", exact: true })
  await dontTrust.waitFor()
  assert.equal(await startOn(), 0, 'the bridge is not asked while the trust question is out')
  await dontTrust.click()
  await page.waitForFunction(() => document.querySelector('.model-current') !== null)
  await until('the bridge to be asked after the trust question', async () => (await startOn()) >= 1)
  assert.equal(await startOn(), 1, 'opening a conversation with no model picked asks the bridge once')
  assert.deepEqual(await app.evaluate(() => globalThis.askTest.startOn[0]), { session: 's-new' })
  // Nothing is drawn for an answer that does not ask, so there is no signal to wait for; this waits
  // longer than the reply takes to be handled, then checks no dialog came.
  await page.waitForTimeout(300)
  assert.equal(await dialogBox.count(), 0, 'nothing is shown where the bridge does not ask')
  assert.equal(await offerButton.count(), 0, 'nothing is offered where the bridge does not ask')
  const unpicked = await current.innerText()
  console.log('PASS: a conversation opened with no sign-in waits for the trust question, asks the bridge and shows nothing')

  // Each sign-in starts from an account not signed in, as after its sign-in ended.
  const signIn = async () => {
    await app.evaluate(() => { globalThis.askTest.signedIn = false })
    await page.getByRole('button', { name: 'Settings', exact: true }).click()
    const settings = page.locator('[data-test="settings-view"]')
    await settings.locator('[data-test="settings-page-providers"]').click()
    await settings.locator('[data-test="account-chatgpt:"] [data-test="account-sign-in"]').click()
    await settings.locator('[data-test="account-chatgpt:"] [data-test="account-sign-out"]').waitFor()
    // The question must not open while Settings are open. The page is drawn afresh for each sign-in,
    // so the result it shows is this attempt's, and the window has handled the ended notice that
    // would ask before the dialog's absence is checked.
    await settings.locator('[data-test="accounts-sign-in-result"]').waitFor({ timeout: 10000 })
    assert.equal(await dialogBox.count(), 0, 'the question waits until Settings close')
    await settings.locator('[data-test="settings-back"]').click()
  }

  // Signing in from Settings > Accounts and returning to the conversation offers the question.
  await signIn()
  await offerButton.waitFor()
  await settled()
  await page.screenshot({ path: join(output, 'pick-account-model-offered-light.png') })
  await openOffer()
  assert.equal(await startOn(), 2)
  assert.deepEqual(await rowsShown.evaluateAll((all) => all.map((row) => row.getAttribute('value'))), ['chatgpt/gpt-5.1-codex', 'chatgpt/codex-mini'])
  assert.equal(await rowsShown.evaluateAll((all) => all.filter((row) => row.getAttribute('aria-selected') === 'true').length), 0, 'nothing is preselected')
  await settled()
  await page.screenshot({ path: join(output, 'pick-account-model-light.png') })
  await rowsShown.nth(0).hover()
  await settled()
  await page.screenshot({ path: join(output, 'pick-account-model-hover-light.png') })
  console.log('PASS: signing in from Settings and returning to the conversation shows the account\'s models, none chosen')

  // Use is refused until a row is selected. Escape with a row selected declines as Not now does
  // (the later conversations decline with Not now): the model is left as it was, and the
  // conversation is not asked again until the next sign-in.
  const use = dialogBox.getByRole('button', { name: 'Use', exact: true })
  assert.equal(await use.isDisabled(), true, 'Use is enabled with no row selected')
  await rowsShown.nth(0).click()
  await until('Use to be enabled once a row is selected', async () => !(await use.isDisabled()))
  await page.keyboard.press('Escape')
  await dialogBox.waitFor({ state: 'detached' })
  assert.equal(await current.innerText(), unpicked, 'Escape with a row selected changed the model')
  await page.getByRole('button', { name: 'Settings', exact: true }).click()
  await page.locator('[data-test="settings-back"]').click()
  // A declined conversation sends nothing when Settings close, so there is no signal to wait for;
  // this waits longer than an ask and its reply take, then checks neither happened.
  await page.waitForTimeout(500)
  assert.equal(await dialogBox.count(), 0, 'a declined conversation is not asked again without a sign-in')
  assert.equal(await offerButton.count(), 0, 'nor is the question offered again')
  assert.equal(await startOn(), 2, 'nor is the bridge asked again')
  console.log('PASS: Use waits for a row; Escape leaves the model unchanged and does not ask again until the next sign-in')

  // The next sign-in asks again; a pick changes the picker's button and the next turn's model.
  await page.emulateMedia({ colorScheme: 'dark' })
  await signIn()
  await openOffer()
  assert.equal(await startOn(), 3)
  await rowsShown.nth(1).click()
  await settled()
  await page.screenshot({ path: join(output, 'pick-account-model-dark.png') })
  await page.locator('[data-test="pick-account-model-use"]').click()
  await dialogBox.waitFor({ state: 'detached' })
  const toast = page.locator('[data-test="status-toast"]').filter({ hasText: 'This conversation will use Codex Mini' })
  await toast.waitFor()
  assert.match(await toast.innerText(), /You can change it in the model picker\./)
  assert.equal(await current.innerText(), 'Codex Mini', 'the picker button shows the name the dialog showed')
  await settled()
  await page.screenshot({ path: join(output, 'pick-account-model-picked-dark.png') })
  const entry = page.locator(COMPOSER_INPUT)
  await entry.fill('Hello')
  await entry.press('Enter')
  await until('the turn to be sent', async () => (await app.evaluate(() => globalThis.askTest.sent.length)) > 0)
  const sent = await app.evaluate(() => globalThis.askTest.sent)
  assert.equal(sent[0]?.model, 'chatgpt/codex-mini', 'the next turn requests the picked model')
  console.log('PASS: a pick changes the picker button, says so, and the next turn requests chatgpt/codex-mini')

  // A conversation with a picked model is never asked, even after another sign-in.
  await page.emulateMedia({ colorScheme: 'light' })
  await app.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0].webContents.send('bravebot:event', {
    event: 'turn.done', session: 's-new', data: { id: 'A', turn: 1, reply: 'Done', archived: 0 },
  }))
  await signIn()
  // A picked conversation sends nothing, so there is no signal to wait for; this waits longer than
  // an ask and its reply take, then checks neither happened.
  await page.waitForTimeout(500)
  assert.equal(await dialogBox.count(), 0)
  assert.equal(await offerButton.count(), 0)
  assert.equal(await startOn(), 3, 'a picked conversation does not ask the bridge')
  console.log('PASS: a conversation with a picked model is not asked again')

  // Further conversations, each opened on the answer `variant` names, shot in light and dark. The
  // draft is typed while the answer may still be coming, and the offer leaves the composer focused.
  const openAsking = async (variant, draft = '') => {
    await app.evaluate((_, variant) => { globalThis.askTest.variant = variant }, variant)
    await page.locator('[data-test="new-project"]').click()
    await page.getByRole('button', { name: "Don't trust", exact: true }).click()
    const entry = page.locator(COMPOSER_INPUT)
    await entry.fill(draft)
    await offerButton.waitFor()
    assert.ok(await entry.evaluate((element) => element === document.activeElement), 'the offer took the composer\'s focus')
    await openOffer()
  }
  const shootBoth = async (name) => {
    await settled()
    await page.screenshot({ path: join(output, `${name}-light.png`) })
    await page.emulateMedia({ colorScheme: 'dark' })
    await settled()
    await page.screenshot({ path: join(output, `${name}-dark.png`) })
    await page.emulateMedia({ colorScheme: 'light' })
  }
  const decline = async () => {
    await page.locator('[data-test="pick-account-model-not-now"]').click()
    await dialogBox.waitFor({ state: 'detached' })
    await offerButton.waitFor({ state: 'detached' })
  }

  // An account that offered nothing says why above the other's rows.
  await openAsking('warning')
  assert.equal(await dialogBox.locator('[data-test="model-warning"]').count(), 1)
  await shootBoth('pick-account-model-warning')
  await decline()
  console.log('PASS: a warning shows above the rows')

  // A turn sent from the Chat menu while the chooser is open hides it, and the question is kept: it
  // is offered again once the turn ends, without opening by itself or the bridge being asked again.
  // The draft is typed before the chooser opens, since the open chooser makes the composer inert.
  await openAsking('one', 'Sent from the menu')
  const opened = await app.evaluate(() => globalThis.askTest.opened)
  const session = opened === 1 ? 's-new' : `s-new-${opened}`
  const asksWithDialog = await startOn()
  await rowsShown.nth(0).click()
  const sentBefore = await app.evaluate(() => globalThis.askTest.sent.length)
  await app.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0].webContents.send('bravebot:command', 'turn.send', null))
  await until('the menu\'s turn to be sent', async () => (await app.evaluate(() => globalThis.askTest.sent.length)) > sentBefore)
  await dialogBox.waitFor({ state: 'detached' })
  assert.equal(await current.innerText(), unpicked, 'the selected row was applied when the turn started')
  await app.evaluate(({ BrowserWindow }, session) => BrowserWindow.getAllWindows()[0].webContents.send('bravebot:event', {
    event: 'turn.done', session, data: { id: 'B', turn: 1, reply: 'Done', archived: 0 },
  }), session)
  await openOffer()
  assert.equal(await startOn(), asksWithDialog, 'the kept question asked the bridge again')
  await decline()
  console.log('PASS: a turn sent while the chooser is open hides it, and the question is offered again unanswered when the turn ends')

  // Where no account offered a row, the window says why in a toast and opens no dialog, and says
  // it once for these accounts, not again for the next conversation.
  const noneToast = page.locator('[data-test="status-toast"]').filter({ hasText: 'No model to choose' })
  const openOnNone = async () => {
    await app.evaluate(() => { globalThis.askTest.variant = 'none' })
    const asksBefore = await startOn()
    await page.locator('[data-test="new-project"]').click()
    await page.getByRole('button', { name: "Don't trust", exact: true }).click()
    await until('the bridge to be asked for the new conversation', async () => (await startOn()) === asksBefore + 1)
  }
  await openOnNone()
  await noneToast.waitFor()
  assert.equal(await dialogBox.count(), 0, 'a dialog opened with nothing to choose')
  assert.equal(await offerButton.count(), 0, 'a question was offered with nothing to choose')
  await shootBoth('pick-account-model-none')
  await noneToast.waitFor({ state: 'detached', timeout: 10000 })
  // The model picker goes on saying why after the toast has gone, with its way to sign in. The
  // stub's own `models.list` gives no warning, so the one shown is the reason the window kept.
  await page.locator('[data-test="model-trigger"]').click()
  const popover = page.locator('[data-test="model-popover"]')
  await popover.waitFor()
  const kept = popover.locator('[data-test="model-warning"]').filter({ hasText: 'Your ChatGPT sign-in has ended' })
  await kept.waitFor()
  assert.equal(await kept.locator('[data-test="sign-in-chatgpt"]').count(), 1, 'the kept reason has no sign-in button')
  await page.screenshot({ path: join(output, 'pick-account-model-none-picker-light.png') })
  await page.keyboard.press('Escape')
  await popover.waitFor({ state: 'hidden' })
  await openOnNone()
  // The toast is drawn as the reply is handled, and no toast is a signal; this waits longer than a
  // reply takes to be handled once the bridge was asked, then checks none came.
  await page.waitForTimeout(500)
  assert.equal(await noneToast.count(), 0, 'the reason was said again for the next conversation')
  assert.equal(await dialogBox.count(), 0)
  console.log('PASS: an answer naming only an account that offered nothing says why once, in a toast, with no dialog, and the model picker keeps saying it with Sign in')

  // Both accounts' rows, each with its service's mark; picking an xAI row says so in a light toast.
  await openAsking('both')
  assert.equal(await rowsShown.count(), 4)
  assert.equal(await dialogBox.locator('.model-provider-mark').count(), 4, 'each row carries its service\'s mark')
  await shootBoth('pick-account-model-both')
  await rowsShown.nth(2).click()
  await page.locator('[data-test="pick-account-model-use"]').click()
  await dialogBox.waitFor({ state: 'detached' })
  await page.locator('[data-test="status-toast"]').filter({ hasText: 'This conversation will use Grok 4.5' }).waitFor()
  assert.equal(await current.innerText(), 'Grok 4.5')
  await settled()
  await page.screenshot({ path: join(output, 'pick-account-model-picked-light.png') })
  console.log('PASS: both accounts\' rows are offered, and an xAI pick is said by its name')

  // Twelve rows at the minimum window: only the list scrolls, and the head and footer stay on screen.
  await app.evaluate(({ BrowserWindow }) => { for (const window of BrowserWindow.getAllWindows()) window.setSize(900, 560) })
  await page.setViewportSize({ width: 900, height: 560 })
  await openAsking('many')
  assert.equal(await rowsShown.count(), 12)
  const list = dialogBox.locator('[data-test="pick-account-model-list"]')
  const scroll = await list.evaluate((element) => ({ scrolls: element.scrollHeight > element.clientHeight }))
  assert.ok(scroll.scrolls, 'the list scrolls')
  for (const [what, locator] of [
    // The offer beside the model picker says the same words, so the title is looked for in the dialog.
    ['the title', dialogBox.locator('.modal-title', { hasText: /^Choose a model$/ })],
    ['Use', page.locator('[data-test="pick-account-model-use"]')],
    ['Not now', page.locator('[data-test="pick-account-model-not-now"]')],
  ]) {
    const box = await locator.boundingBox()
    assert.ok(box && box.y >= 0 && box.y + box.height <= 560, `${what} is on screen: ${JSON.stringify(box)}`)
  }
  // The arrow keys move the selection and keep the selected row in view.
  await list.focus()
  await page.keyboard.press('End')
  const lastInView = await rowsShown.nth(11).evaluate((row) => {
    const box = row.getBoundingClientRect()
    const within = row.parentElement.getBoundingClientRect()
    return box.top >= within.top - 1 && box.bottom <= within.bottom + 1
  })
  assert.ok(lastInView, 'End scrolls the last row into view')
  await list.evaluate((element) => { element.scrollTop = 0 })
  await page.keyboard.press('Home')
  await shootBoth('pick-account-model-many-900x560')
  await decline()
  console.log('PASS: twelve rows at 900×560 scroll in the list, with the head and footer on screen')

  assert.deepEqual(errors, [])
} finally {
  await app.close()
}
