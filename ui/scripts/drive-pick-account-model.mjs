// CHATGPT-16, BACKEND-39: after a ChatGPT sign-in, a conversation whose model nothing serves asks
// which of the account's models it uses. Drives the real window with deterministic bridge replies;
// no account is signed in and no inference is paid for. Screenshots go to /tmp/bravebot-ui/.
import assert from 'node:assert/strict'
import { mkdirSync, mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { _electron as electron } from 'playwright-core'
import { COMPOSER_INPUT } from './drive-support.mjs'
import { mockedLaunchArguments } from './drive-mock.mjs'

const output = '/tmp/bravebot-ui'
mkdirSync(output, { recursive: true })
const directory = '/tmp/bravebot-pick-account-model-project'
mkdirSync(directory, { recursive: true })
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
    const rows = [
      { id: 'chatgpt/gpt-5.1-codex', name: 'GPT-5.1 Codex', provider: 'ChatGPT', providerKey: 'chatgpt', readsEffort: true, premium: false, contextWindow: 272000 },
      { id: 'chatgpt/codex-mini', name: 'Codex Mini', provider: 'ChatGPT', providerKey: 'chatgpt', readsEffort: false, premium: false, contextWindow: 200000 },
    ]
    globalThis.askTest = { signedIn: false, startOn: [], sent: [], attempt: 0 }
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
        return { ok: { asks: true, heading: 'A ChatGPT sign-in is stored. Which of its models should this conversation use?', rows, warnings: [], warningCommands: [] } }
      }
      if (method === 'models.list') return { ok: { defaultModel, warnings: [], warningCommands: [], models: [
        { id: defaultModel, name: 'Unserved default', provider: 'Brave', providerKey: 'brave', readsEffort: false, premium: false, contextWindow: 24000 },
        ...(globalThis.askTest.signedIn ? rows : []),
      ] } }
      if (method === 'accounts.list') return { ok: { accounts: [account()] } }
      if (method === 'session.list') return { ok: { sessions: [] } }
      if (method === 'session.new') {
        const where = params?.directory ?? directory
        return { ok: { session: 's-new', directory: where, shownDirectory: where, branch: null, model: defaultModel } }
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

  // With no sign-in, opening a conversation asks the bridge, which answers that it does not ask.
  await page.locator('[data-test="new-project"]').click()
  await page.getByRole('button', { name: "Don't trust", exact: true }).click()
  await page.waitForFunction(() => document.querySelector('.model-current') !== null)
  await page.waitForTimeout(300)
  assert.equal(await startOn(), 1, 'opening a conversation with no model picked asks the bridge once')
  assert.deepEqual(await app.evaluate(() => globalThis.askTest.startOn[0]), { session: 's-new' })
  assert.equal(await dialogBox.count(), 0, 'nothing is shown where the bridge does not ask')
  const unpicked = await current.innerText()
  console.log('PASS: a conversation opened with no sign-in asks the bridge and shows nothing')

  // Each sign-in starts from an account not signed in, as after its sign-in ended.
  const signIn = async () => {
    await app.evaluate(() => { globalThis.askTest.signedIn = false })
    await page.getByRole('button', { name: 'Settings', exact: true }).click()
    const settings = page.locator('[data-test="settings-view"]')
    await settings.locator('[data-test="settings-page-providers"]').click()
    await settings.locator('[data-test="account-chatgpt:"] [data-test="account-sign-in"]').click()
    await settings.locator('[data-test="account-chatgpt:"] [data-test="account-sign-out"]').waitFor()
    await page.waitForTimeout(300)
    assert.equal(await dialogBox.count(), 0, 'the question waits until Settings close')
    await settings.locator('[data-test="settings-back"]').click()
  }

  // Signing in from Settings > Accounts and returning to the conversation asks.
  await signIn()
  await dialogBox.waitFor()
  assert.equal(await startOn(), 2)
  const rowsShown = dialogBox.locator('[data-test="pick-account-model-row"]')
  assert.deepEqual(await rowsShown.evaluateAll((all) => all.map((row) => row.getAttribute('value'))), ['chatgpt/gpt-5.1-codex', 'chatgpt/codex-mini'])
  assert.equal(await rowsShown.evaluateAll((all) => all.filter((row) => row.getAttribute('aria-selected') === 'true').length), 0, 'nothing is preselected')
  await page.waitForTimeout(300)
  await page.screenshot({ path: join(output, 'pick-account-model-light.png') })
  console.log('PASS: signing in from Settings and returning to the conversation shows the account\'s models, none chosen')

  // Not now leaves the model as it was, and the conversation is not asked again until the next sign-in.
  await page.locator('[data-test="pick-account-model-not-now"]').click()
  await dialogBox.waitFor({ state: 'detached' })
  assert.equal(await current.innerText(), unpicked, 'Not now leaves the model unchanged')
  await page.getByRole('button', { name: 'Settings', exact: true }).click()
  await page.locator('[data-test="settings-back"]').click()
  await page.waitForTimeout(500)
  assert.equal(await dialogBox.count(), 0, 'a declined conversation is not asked again without a sign-in')
  assert.equal(await startOn(), 2, 'nor is the bridge asked again')
  console.log('PASS: Not now leaves the model unchanged and does not ask again until the next sign-in')

  // The next sign-in asks again; a pick changes the picker's button and the next turn's model.
  await page.emulateMedia({ colorScheme: 'dark' })
  await signIn()
  await dialogBox.waitFor()
  assert.equal(await startOn(), 3)
  await rowsShown.nth(1).click()
  await page.waitForTimeout(300)
  await page.screenshot({ path: join(output, 'pick-account-model-dark.png') })
  await page.locator('[data-test="pick-account-model-use"]').click()
  await dialogBox.waitFor({ state: 'detached' })
  await page.locator('[data-test="status-toast"]').filter({ hasText: 'This conversation will use Codex Mini' }).waitFor()
  assert.equal(await current.innerText(), 'codex-mini', 'the picker button shows the pick')
  await page.screenshot({ path: join(output, 'pick-account-model-picked-dark.png') })
  const entry = page.locator(COMPOSER_INPUT)
  await entry.fill('Hello')
  await entry.press('Enter')
  for (let tries = 0; tries < 50 && (await app.evaluate(() => globalThis.askTest.sent.length)) === 0; tries++) await page.waitForTimeout(100)
  const sent = await app.evaluate(() => globalThis.askTest.sent)
  assert.equal(sent[0]?.model, 'chatgpt/codex-mini', 'the next turn requests the picked model')
  console.log('PASS: a pick changes the picker button, says so, and the next turn requests chatgpt/codex-mini')

  // A conversation with a picked model is never asked, even after another sign-in.
  await page.emulateMedia({ colorScheme: 'light' })
  await app.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0].webContents.send('bravebot:event', {
    event: 'turn.done', session: 's-new', data: { id: 'A', turn: 1, reply: 'Done', archived: 0 },
  }))
  await signIn()
  await page.waitForTimeout(500)
  assert.equal(await dialogBox.count(), 0)
  assert.equal(await startOn(), 3, 'a picked conversation does not ask the bridge')
  console.log('PASS: a conversation with a picked model is not asked again')

  assert.deepEqual(errors, [])
} finally {
  await app.close()
}
