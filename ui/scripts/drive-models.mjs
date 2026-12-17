// Exercise the real composer with deterministic model/session replies; no paid inference.
import assert from 'node:assert/strict'
import { mkdirSync, mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { _electron as electron } from 'playwright-core'
import { COMPOSER_INPUT, BOT_OPEN_BUTTON, BOT_GREETING, COMPOSER_SEND } from './drive-support.mjs'

// What `models.list` says of a service whose models could not be listed: a sentence, and the command
// it names beside it, which the picker draws as code (CHATGPT-9).
const WARNING_COMMAND = 'bravebot auth login chatgpt'
const WARNING = `Could not load models from ChatGPT, so try again, or run ${WARNING_COMMAND} in a terminal to sign in again.`
const MINIMUM = { width: 900, height: 560 }
// How long `modelTest.loading` holds `models.list` back, in milliseconds.
const LISTING_DELAY = 1500

// How long a wait the driver makes for a condition lasts before it fails, in milliseconds.
const PATIENCE = 5000

/**
 * `promise`, or a failure naming `what` once `ms` have passed, so a wait on something that never
 * answers (an evaluation that stalls, an animation that never ends) still ends.
 */
function within(promise, ms, what) {
  let timer
  const late = new Promise((_, reject) => { timer = setTimeout(() => reject(new Error(`timed out after ${ms} ms waiting for ${what}`)), ms) })
  return Promise.race([promise, late]).finally(() => clearTimeout(timer))
}

/** Ask `check` every 100 ms until it answers true, failing with `what` once `ms` have passed. */
async function until(check, what, ms = PATIENCE) {
  const deadline = Date.now() + ms
  for (;;) {
    const left = deadline - Date.now()
    if (left <= 0) throw new Error(`timed out after ${ms} ms waiting for ${what}`)
    if (await within(check(), left, what)) return
    await new Promise((resolve) => setTimeout(resolve, 100))
  }
}

const profile = mkdtempSync(join(tmpdir(), 'bravebot-model-picker-'))
// The bot steps run the real bridge, which writes a bot's definition under `~/.bravebot`, so the
// app gets a home of its own inside the profile and leaves the person's untouched. The state
// directory is named outright as well, since a `BRAVEBOT_HOME` the person exports outranks `HOME`.
const home = join(profile, 'home')
mkdirSync(join(home, '.bravebot'), { recursive: true })
const app = await electron.launch({ args: ['.', ...(process.platform === 'linux' ? ['--ozone-platform=x11'] : []), '--disable-renderer-backgrounding', '--disable-background-timer-throttling', `--user-data-dir=${profile}`], cwd: process.cwd(), timeout: 40000, env: { ...process.env, HOME: home, BRAVEBOT_HOME: join(home, '.bravebot') } })
try {
  const page = await app.firstWindow()
  page.setDefaultTimeout(15000)
  const errors = []
  page.on('pageerror', (error) => errors.push(error.message))
  mkdirSync('/tmp/bravebot-model-picker-project', { recursive: true })
  await app.evaluate(({ ipcMain, BrowserWindow, dialog }, { warning, delay }) => {
    const defaultModel = 'openrouter/anthropic/claude-haiku-4.5'
    const directory = '/tmp/bravebot-model-picker-project'
    const rows = ['A', 'B'].map((id) => ({ id, directory, title: `Conversation ${id}`,
      project: 'model-picker-project', branch: null, updated: 1, bytes: 1 }))
    // `picked` is the model `model.set` recorded, which a new chat opens on (BACKEND-11), and
    // `picks` each name it was sent. `statuses` holds the params of each `session.report.status`.
    globalThis.modelTest = { sent: [], fail: false, loading: false, effort: null, efforts: [], picked: null, picks: [], statuses: [] }
    // The native picker opens a project; it is answered here rather than through the channel.
    dialog.showOpenDialog = async () => ({ canceled: false, filePaths: [directory] })
    ipcMain.removeHandler('bravebot:request')
    ipcMain.handle('bravebot:request', async (_, method, params) => {
      if (method === 'models.list') {
        if (globalThis.modelTest.fail) return { error: { code: 'offline', message: 'Model listing is offline.' } }
        if (globalThis.modelTest.loading) await new Promise((resolve) => setTimeout(resolve, delay))
        // Where the account's models are listed, the warning that they could not be is not sent.
        const warned = !globalThis.modelTest.account
        const picked = globalThis.modelTest.picked
        return { ok: { defaultModel, recorded: picked, inForce: picked, outranked: !!globalThis.modelTest.outranked, warnings: warned ? [warning.sentence] : [], warningCommands: warned ? [warning.command] : [], models: [
          { id: defaultModel, name: 'Claude Haiku 4.5', provider: 'OpenRouter', providerKey: 'gateway:openrouter', readsEffort: true, premium: false, contextWindow: 200000, capabilities: ['text', 'vision', 'tools'] },
          { id: 'openrouter/anthropic/claude-sonnet-4.5', name: 'Claude Sonnet 4.5', provider: 'OpenRouter', providerKey: 'gateway:openrouter', readsEffort: true, premium: false, contextWindow: 200000, capabilities: ['text', 'vision', 'tools', 'reasoning'] },
          { id: 'brave-model', name: 'Brave model', provider: 'Brave', providerKey: 'brave', readsEffort: false, premium: false, contextWindow: 24000 },
          // The ChatGPT account's models, listed only for the scenario that needs them.
          ...(globalThis.modelTest.account ? [
            { id: 'chatgpt/gpt-5.1-codex', name: 'GPT-5.1 Codex', provider: 'ChatGPT', providerKey: 'chatgpt', readsEffort: true, premium: false, contextWindow: 272000 },
            { id: 'chatgpt/codex-mini', name: 'Codex Mini', provider: 'ChatGPT', providerKey: 'chatgpt', readsEffort: false, premium: false, contextWindow: 200000 },
          ] : []),
        ] } }
      }
      if (method === 'effort.get') return { ok: { recorded: globalThis.modelTest.effort, inForce: globalThis.modelTest.projectLevel === undefined ? globalThis.modelTest.effort : globalThis.modelTest.projectLevel, outranked: false, overriddenByProject: globalThis.modelTest.projectLevel !== undefined, sessionBegan: globalThis.modelTest.sessionBegan } }
      if (method === 'effort.set') {
        globalThis.modelTest.effort = params?.level ?? null
        globalThis.modelTest.efforts.push(params?.level ?? null)
        return { ok: { recorded: globalThis.modelTest.effort } }
      }
      if (method === 'model.set') {
        globalThis.modelTest.picks.push(params?.model)
        if (typeof params?.model !== 'string' || !params.model.trim()) return { error: { code: 'bad_request', message: 'model.set needs a model' } }
        // A valid pick the record could not hold, as the bridge answers one it could not write.
        if (globalThis.modelTest.refuseSave) return { error: { code: 'internal', message: 'The model could not be saved. Check that ~/.bravebot can be written.' } }
        globalThis.modelTest.picked = params.model
        return { ok: { recorded: params.model, inForce: params.model, outranked: false } }
      }
      if (method === 'session.list') return { ok: { sessions: rows } }
      if (method === 'session.new') {
        globalThis.modelTest.made = (globalThis.modelTest.made ?? 0) + 1
        const made = globalThis.modelTest.made
        const where = params?.directory ?? directory
        return { ok: { session: made === 1 ? 's-new' : `s-new-${made}`, directory: where, shownDirectory: where, branch: null, model: globalThis.modelTest.picked ?? defaultModel, modelSetAside: null } }
      }
      // A reopened conversation opens on the model in force, as `session.new` does (BACKEND-11).
      if (method === 'session.open') return { ok: { session: `s-${params.id}`, model: globalThis.modelTest.picked ?? defaultModel,
        record: { ...rows.find((row) => row.id === params.id), started: 1, turns: 0, tokens: 0, build: 'fixture' },
        said: [], todos: {}, context: '', trust: { known: true, rules: [] }, archived: 0,
        branchNote: null, buildNote: null, frontNote: null } }
      if (method === 'turn.send') {
        globalThis.modelTest.sent.push(params)
        return { ok: { turn: 1 } }
      }
      // The desktop's /status names the model it was asked about, as the bridge does where the
      // window names one (BACKEND-11).
      if (method === 'session.report.status') {
        globalThis.modelTest.statuses.push(params)
        return { ok: { project: directory, folders: [directory], model: params?.model ?? globalThis.modelTest.picked ?? defaultModel,
          definition: null, definitionSource: null, permissionMode: 'ask', sandboxMode: 'workspace-write', sessionId: null,
          title: null, turns: 0, tokens: 0, rulesHeldByTurn: false, rules: { paths: [], commands: [] } } }
      }
      if (method === 'loops.list') return { ok: { loops: [], soonest: null } }
      if (method === 'agent.info') return { ok: { build: 'fixture', version: '1', home: null } }
      if (method === 'trust.reply') return { ok: {} }
      if (method === 'mentions.named') return { ok: { files: [] } }
      if (method === 'connectors.list') return { ok: { connectors: [] } }
      // An empty answer is not the shape the composer's other controls read (loops, the spend
      // limit, agents), and drawing one of them from it stops the window. Nothing the picker's
      // checks need is answered here, so the rest are refused as a bridge refuses a method.
      return { error: { code: 'unsupported', message: `${method} is not in this fixture.` } }
    })
    globalThis.finishModelTurn = (session = 's-new') => BrowserWindow.getAllWindows()[0].webContents.send('bravebot:event', {
      event: 'turn.done', session, data: { id: 'A', turn: 1, reply: 'Done', archived: 0 },
    })
  }, { warning: { sentence: WARNING, command: WARNING_COMMAND }, delay: LISTING_DELAY })
  await page.reload()
  await page.locator('[data-test="new-project"]').click()
  await page.getByRole('button', { name: "Don't trust", exact: true }).click()
  const trigger = page.locator('.model-trigger')
  await trigger.waitFor()
  assert.match(await trigger.getAttribute('aria-label'), /claude-haiku-4.5/)
  assert.equal(await page.locator('.model-current').innerText(), 'claude-haiku-4.5')
  const triggerBox = await trigger.boundingBox()
  const entryBox = await page.locator(COMPOSER_INPUT).boundingBox()
  assert(triggerBox.y >= entryBox.y + entryBox.height, 'model picker is below the text entry');
  const sendBox = await page.locator(COMPOSER_SEND).boundingBox();
  assert(Math.abs(triggerBox.y + triggerBox.height / 2 - sendBox.y - sendBox.height / 2) < 2,
    'model picker and Send align in the composer toolbar');
  assert.equal(await page.locator('.conversation-toolbar .export-open').count(), 1,
    'Export is in the conversation header');

  // The first open, with the listing held back: the menu is drawn and its search field is focused
  // before the answer, the loading line is drawn, and the only row is the model already in force.
  // What is typed meanwhile narrows the rows when they arrive, and Enter chooses nothing until then.
  // This runs before any other open because the picker keeps the catalogue of an earlier one.
  await app.evaluate(() => { globalThis.modelTest.loading = true })
  const opened = Date.now()
  await trigger.click()
  await page.locator('.model-popover').waitFor({ state: 'visible' })
  assert(Date.now() - opened < LISTING_DELAY, 'the menu is drawn before the listing arrives')
  // Placeholder rows, not a spinner, stand in for the models until the listing arrives.
  await page.locator('[data-test="model-skeleton"]:not([data-delayed])').waitFor()
  const rail = await page.locator('[data-test="model-rail-all"] > leo-icon').boundingBox()
  assert.deepEqual([Math.round(rail.width), Math.round(rail.height)], [20, 20], 'the rail\'s marks are 20px')
  assert(Date.now() - opened < LISTING_DELAY, 'the placeholder rows are drawn before the listing arrives')
  assert.equal(await page.locator('.model-menu leo-progressring').count(), 0, 'the picker draws no spinner while it loads')
  await page.screenshot({ path: '/tmp/bravebot-model-skeleton.png' })
  assert.equal(await page.evaluate(() => document.activeElement?.classList.contains('model-search')), true,
    'the search field is focused before the listing arrives')
  assert.deepEqual(await page.locator('.model-menu').getByRole('option').evaluateAll((rows) => rows.map((row) => row.getAttribute('value'))),
    ['openrouter/anthropic/claude-haiku-4.5'], 'only the model in force is a row before the listing arrives')
  await page.getByRole('combobox', { name: 'Search models' }).fill('sonnet')
  assert.equal(await page.locator('.model-menu').getByRole('option').count(), 0, 'typing narrows the rows still to come')
  await page.getByRole('combobox', { name: 'Search models' }).press('Enter')
  assert.equal(await page.locator('.model-popover').isVisible(), true, 'Enter before the listing arrives leaves the menu open')
  assert.equal(await app.evaluate(() => globalThis.modelTest.sent.length), 0)
  assert.match(await trigger.getAttribute('aria-label'), /haiku/, 'Enter before the listing arrives chooses nothing')
  await page.getByRole('option', { name: /Claude Sonnet/ }).waitFor()
  assert(Date.now() - opened >= LISTING_DELAY, 'the rows arrive with the listing')
  assert.equal(await page.locator('.model-menu').getByRole('option').count(), 1, 'the typed words narrow the rows that arrive')
  assert.equal(await page.locator('[data-test="model-skeleton"]').count(), 0, 'the placeholder rows go when the rows arrive')
  await page.getByRole('combobox', { name: 'Search models' }).press('Escape')
  await page.locator('.model-popover').waitFor({ state: 'hidden' })
  await app.evaluate(() => { globalThis.modelTest.loading = false })
  console.log('PASS: the picker opens and shows placeholder rows before the listing arrives, and the typed words narrow the rows that arrive')

  // A warning the model list carries is drawn in the picker with the command it names as code, at the
  // window's size and at its minimum, in the code type role and inside the menu.
  const normal = await page.evaluate(() => ({ width: window.innerWidth, height: window.innerHeight }))
  for (const [where, size] of [['the window size', normal], ['the minimum size', MINIMUM]]) {
    await page.setViewportSize(size)
    assert((await page.evaluate(() => window.innerWidth)) <= size.width, `the window is at ${where}`)
    await trigger.click()
    const warning = page.locator('.model-notices .model-status').filter({ hasText: 'Could not load models from ChatGPT' })
    await warning.waitFor()
    // The window can start this sign-in itself, so "Sign in" follows the sentence (XAI-19).
    assert.equal((await warning.innerText()).replace(/\s*Sign in$/, ''), WARNING, `${where}: the warning is the sentence the bridge sent`)
    assert.equal(await warning.getByRole('button', { name: 'Sign in', exact: true }).count(), 1, `${where}: the warning offers the sign-in it names`)
    assert.equal(await warning.locator('code').count(), 1, `${where}: the command is drawn as code`)
    const code = warning.locator('code')
    assert.equal(await code.innerText(), WARNING_COMMAND, `${where}: the code is the command`)
    assert.equal(await code.evaluate((element) => {
      const probe = document.createElement('span')
      probe.style.font = 'var(--type-code)'
      document.body.append(probe)
      const role = getComputedStyle(probe).font
      probe.remove()
      return getComputedStyle(element).font === role
    }), true, `${where}: the command is in the code type role`)
    // The menu fades in, and its place is read once it has finished.
    await page.evaluate(() => Promise.all(document.getAnimations().map((animation) => animation.finished)))
    const box = await code.boundingBox()
    const popover = await page.locator('.model-popover').boundingBox()
    assert(box && popover && box.x >= popover.x - 1 && box.x + box.width <= popover.x + popover.width + 1, `${where}: the command stays inside the menu`)
    // The command can wrap, so its first line is probed rather than the box around both lines,
    // whose middle can be the button after it.
    assert.equal(await code.evaluate((element) => {
      const at = element.getClientRects()[0]
      return element.contains(document.elementFromPoint(at.x + at.width / 2, at.y + at.height / 2))
    }), true, `${where}: nothing is drawn over the command`)
    assert.equal(await page.locator('.model-footnote').evaluate((element) => {
      const at = element.getBoundingClientRect()
      return element.contains(document.elementFromPoint(at.x + at.width / 2, at.y + at.height / 2))
    }), true, `${where}: the menu fits the room it has, footnote and all`)
    await page.screenshot({ path: `/tmp/bravebot-model-warning-${where === 'the minimum size' ? 'minimum' : 'normal'}.png` })
    await page.getByRole('combobox', { name: 'Search models' }).press('Escape')
    await page.locator('.model-popover').waitFor({ state: 'hidden' })
  }
  await page.setViewportSize(normal)
  console.log('PASS: a picker warning draws its command as code, in the code type role and inside the menu, at the window size and at the minimum')

  await trigger.click()
  const sonnet = page.getByRole('option', { name: /Claude Sonnet/ })
  await sonnet.waitFor()
  await page.locator('leo-menu-section').hover()
  await sonnet.hover()
  assert.equal(await page.locator('.model-popover').isVisible(), true, 'hovering a model keeps the menu open')
  assert.equal(await sonnet.isVisible(), true)
  const search = page.getByRole('combobox', { name: 'Search models' })
  const models = page.locator('.model-menu')
  await search.fill('VISION')
  assert.equal(await models.getByRole('option').count(), 2)
  await search.fill('openrouter reasoning')
  assert.equal(await models.getByRole('option').count(), 1)
  assert.match(await models.getByRole('option').innerText(), /Sonnet/)
  await search.fill('brave tools')
  assert.equal(await models.getByRole('option').count(), 0)
  await search.fill('sonnet')
  assert.equal(await models.getByRole('option').count(), 1)
  await search.press('Enter')
  assert.equal(await page.locator('.model-popover').isVisible(), false)
  assert.equal(await trigger.evaluate((element) => element === document.activeElement), true)
  assert.match(await trigger.getAttribute('aria-label'), /Sonnet|sonnet/)
  assert.equal(await page.locator('.model-current').innerText(), 'Claude Sonnet 4.5')

  // The rail: All lists every service's models with each row's mark, a service lists its own
  // without one, and a search spans every service whichever is chosen.
  await trigger.click()
  await page.getByRole('option', { name: /Claude Haiku/ }).waitFor()
  const title = page.locator('[data-test="model-list-title"]')
  const marks = models.locator('[data-test="model-provider-mark"]')
  assert.equal(await models.getByRole('option').count(), 3, 'All lists every service\'s models')
  assert.equal(await title.innerText(), 'All models')
  assert.equal(await marks.count(), 3, 'every row under All carries its service\'s mark')
  assert.deepEqual(await page.locator('[data-test="model-rail"] leo-button').evaluateAll((buttons) => buttons.map((button) => button.getAttribute('data-test'))),
    ['model-rail-all', 'model-rail-gateway:openrouter', 'model-rail-brave'], 'the rail is All, then each service that has a model')
  assert.equal(await page.locator('[data-test="model-rail-all"]').getAttribute('aria-pressed'), 'true', 'the picker opens on All')
  await page.locator('[data-test="model-rail-brave"]').click()
  // Leo's button hands its click on a tick later, so the list is waited for rather than read at once.
  await page.waitForFunction(() => document.querySelector('[data-test="model-list-title"]')?.textContent === 'Brave')
  assert.equal(await title.innerText(), 'Brave')
  // The next open starts on the service this one was left on.
  await search.press('Escape')
  await page.locator('.model-popover').waitFor({ state: 'hidden' })
  await trigger.click()
  await page.waitForFunction(() => document.querySelector('[data-test="model-list-title"]')?.textContent === 'Brave', null, { timeout: 3000 })
    .catch(() => assert.fail('the picker opens on the service it was closed on'))
  assert.equal(await page.locator('[data-test="model-rail-brave"]').getAttribute('aria-pressed'), 'true')
  await page.getByRole('option', { name: /Brave model/ }).waitFor()
  assert.deepEqual(await models.getByRole('option').evaluateAll((rows) => rows.map((row) => row.getAttribute('value'))), ['brave-model'], 'a service lists its own models')
  assert.equal(await marks.count(), 0, 'one service\'s rows carry no mark')
  await search.fill('sonnet')
  assert.equal(await models.getByRole('option').count(), 1, 'a search finds a model of a service other than the one chosen')
  assert.equal(await title.innerText(), 'Results')
  assert.equal(await marks.count(), 1, 'a search\'s rows carry their mark')
  // With text in the field ArrowLeft moves the caret and not the highlight.
  const innerInput = page.locator('.model-search').locator('input')
  await innerInput.evaluate((el) => { el.selectionStart = el.selectionEnd = el.value.length })
  const caretBefore = await innerInput.evaluate((el) => el.selectionStart)
  await search.press('ArrowLeft')
  assert.ok(await innerInput.evaluate((el) => el.selectionStart) < caretBefore, 'ArrowLeft with a query moves the caret')
  assert.equal(await page.locator('.model-rail-item.active').count(), 0, 'ArrowLeft with a query leaves the rail alone')
  await search.fill('')
  // Leo hands the field's value on a tick later, so the cleared search is waited for before a key
  // that means something else with text in the field.
  await page.waitForFunction(() => document.querySelector('[data-test="model-list-title"]')?.textContent === 'Brave')
  // With the field empty ArrowLeft reaches the rail, where ArrowUp chooses the service above.
  await search.press('ArrowLeft')
  await page.locator('.model-rail-item.active').waitFor()
  await search.press('ArrowUp')
  await page.waitForFunction(() => document.querySelector('[data-test="model-list-title"]')?.textContent === 'OpenRouter')
  await search.press('ArrowUp')
  await page.waitForFunction(() => document.querySelector('[data-test="model-list-title"]')?.textContent === 'All models', null, { timeout: 3000 })
    .catch(() => assert.fail('ArrowUp in the rail chooses the entry above'))
  assert.equal(await page.locator('[data-test="model-rail-all"]').getAttribute('aria-pressed'), 'true', 'the entry chosen is pressed')
  assert.equal(await models.getByRole('option').count(), 3)
  await search.press('ArrowRight')
  // PageDown / PageUp / Home / End: with 3 rows and PAGE_SIZE 6, PageDown from row 0 clamps to the last row.
  await search.press('Home')
  await search.press('PageDown')
  assert.match(await page.locator('.model-menu leo-option.active').innerText(), /Brave model/, 'PageDown from the first row clamps to the last row')
  await search.press('PageUp')
  assert.match(await page.locator('.model-menu leo-option.active').innerText(), /Claude Haiku/, 'PageUp from the last row clamps to the first row')
  await search.press('End')
  assert.match(await page.locator('.model-menu leo-option.active').innerText(), /Brave model/, 'End lands on the last row')
  // A click chooses a model and leaves the menu open for the level.
  await page.getByRole('option', { name: /Claude Haiku/ }).click()
  assert.equal(await page.locator('.model-popover').isVisible(), true, 'a click on a model keeps the menu open')
  await page.waitForFunction(() => document.querySelector('.model-trigger')?.getAttribute('aria-label')?.includes('Haiku'))
  await page.getByRole('option', { name: /Claude Sonnet/ }).click()
  await page.waitForFunction(() => document.querySelector('.model-trigger')?.getAttribute('aria-label')?.includes('Sonnet'))
  console.log('PASS: the rail lists every service or one, rows carry marks only beside other services, a search spans every service, and a click keeps the menu open')

  // Reasoning: the recorded level is checked, a pick records it where `/effort` does, Default asks
  // for none, and a model that takes no level shows the column but records nothing.
  const level = (name) => page.locator(`[data-test="model-effort-${name}"]`)
  assert.equal(await level('default').getAttribute('aria-checked'), 'true', 'nothing recorded is Default')
  await level('xhigh').click()
  await page.waitForFunction(() => document.querySelector('[data-test="model-effort-xhigh"]')?.getAttribute('aria-checked') === 'true')
  assert.equal(await app.evaluate(() => globalThis.modelTest.effort), 'xhigh', 'a pick is recorded')
  assert.equal(await page.locator('.model-popover').isVisible(), true, 'a level keeps the menu open')
  await search.press('ArrowRight')
  await search.press('ArrowUp')
  await search.press('Enter')
  await page.waitForFunction(() => document.querySelector('[data-test="model-effort-high"]')?.getAttribute('aria-checked') === 'true')
  assert.equal(await app.evaluate(() => globalThis.modelTest.effort), 'high', 'Enter in the Reasoning column records the level highlighted')
  await search.press('ArrowLeft')
  await level('default').click()
  await page.waitForFunction(() => document.querySelector('[data-test="model-effort-default"]')?.getAttribute('aria-checked') === 'true')
  assert.equal(await app.evaluate(() => globalThis.modelTest.effort), null, 'Default removes the record')
  await page.getByRole('option', { name: /Brave model/ }).click()
  await page.locator('[data-test="model-effort-note"]').filter({ hasText: 'takes no reasoning level' }).waitFor()
  assert.equal(await level('low').getAttribute('aria-disabled'), 'true', 'a model that takes no level locks the column')
  const recorded = await app.evaluate(() => globalThis.modelTest.efforts.length)
  // Forced past the disabled state, which is what a person's click on the row meets.
  await level('low').click({ force: true })
  await page.waitForTimeout(200)
  assert.equal(await app.evaluate(() => globalThis.modelTest.efforts.length), recorded, 'a locked column records nothing')
  await page.screenshot({ path: '/tmp/bravebot-model-reasoning.png' })
  await page.getByRole('option', { name: /Claude Sonnet/ }).click()
  await page.waitForFunction(() => document.querySelector('.model-trigger')?.getAttribute('aria-label')?.includes('Sonnet'))
  await search.press('Escape')
  await page.locator('.model-popover').waitFor({ state: 'hidden' })
  console.log('PASS: the Reasoning column records a level by click and by keyboard, Default removes it, and a model that takes none locks it')
  await page.screenshot({ path: '/tmp/bravebot-model-label.png' })

  // CHATGPT-10: a model of the ChatGPT account is sent the level its conversation began with, so
  // where another is chosen the column names both. Choosing the starting level again, or a model of
  // another service, removes the note, and a model that takes no level says only that.
  const kept = page.locator('[data-test="model-effort-kept"]')
  await app.evaluate(() => Object.assign(globalThis.modelTest, { account: true, sessionBegan: 'low', effort: 'low' }))
  await trigger.click()
  await page.getByRole('option', { name: /GPT-5.1 Codex/ }).click()
  await page.waitForFunction(() => document.querySelector('.model-trigger')?.getAttribute('aria-label')?.includes('GPT-5.1 Codex'))
  assert.equal(await level('low').getAttribute('aria-checked'), 'true', 'the recorded level is checked')
  assert.equal(await kept.count(), 0, 'the level the conversation began with draws no note')
  await level('high').click()
  await kept.waitFor()
  assert.equal(await kept.getAttribute('role'), 'status', 'the note is announced')
  const keptText = await kept.innerText()
  assert.match(keptText, /\bLow\b/, 'the note names the level the conversation is sent')
  assert.match(keptText, /\bHigh\b/, 'the note names the level chosen')
  assert(keptText.indexOf('Low') < keptText.indexOf('High'), 'the level sent comes first')
  mkdirSync('/tmp/bravebot-ui', { recursive: true })
  // The large window is tall enough for both columns to show every row whole.
  for (const [size, viewport] of [['large', { width: 1440, height: 1080 }], ['minimum', MINIMUM]]) {
    await page.setViewportSize(viewport)
    // A resize can cancel an animation, whose `finished` then rejects.
    await page.evaluate(() => Promise.all(document.getAnimations().map((animation) => animation.finished.catch(() => {}))))
    // The whole note is drawn at every size: inside the menu, unclipped, and with nothing over its
    // first or last line.
    assert.deepEqual(await kept.evaluate((element) => {
      const note = element.getBoundingClientRect()
      const menu = element.closest('.model-popover').getBoundingClientRect()
      const range = document.createRange()
      range.selectNodeContents(element)
      const rects = [...range.getClientRects()]
      const seen = (at) => element.contains(document.elementFromPoint(at.x + Math.min(at.width / 2, 8), at.y + at.height / 2))
      return {
        inside: note.top >= menu.top - 1 && note.bottom <= menu.bottom + 1 && note.left >= menu.left - 1 && note.right <= menu.right + 1,
        unclipped: element.scrollHeight <= element.clientHeight + 1,
        first: seen(rects[0]),
        last: seen(rects[rects.length - 1]),
      }
    }), { inside: true, unclipped: true, first: true, last: true }, `${size}: the whole note is drawn`)
    for (const scheme of ['light', 'dark']) {
      await page.emulateMedia({ colorScheme: scheme })
      // The colours change through a transition, which is waited out so no shot is taken midway.
      await page.evaluate(() => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve))))
      await page.evaluate(() => Promise.all(document.getAnimations().map((animation) => animation.finished.catch(() => {}))))
      // The rows chosen are scrolled to the top of their columns, so the shots start on whole rows.
      await page.evaluate(() => {
        for (const row of document.querySelectorAll('.model-menu leo-option[data-current="true"]')) row.scrollIntoView({ block: 'start' })
      })
      await page.screenshot({ path: `/tmp/bravebot-ui/model-effort-kept-${size}-${scheme}.png` })
    }
  }
  await page.emulateMedia({ colorScheme: 'light' })
  await page.setViewportSize(normal)
  await level('low').click()
  await kept.waitFor({ state: 'detached' })
  await level('default').click()
  await kept.filter({ hasText: /began with, Low\. Default applies/ }).waitFor()
  await page.getByRole('option', { name: /Claude Sonnet/ }).click()
  await page.waitForFunction(() => document.querySelector('.model-trigger')?.getAttribute('aria-label')?.includes('Sonnet'))
  assert.equal(await kept.count(), 0, 'a model of another service draws no note')
  await page.getByRole('option', { name: /Codex Mini/ }).click()
  await page.locator('[data-test="model-effort-note"]').filter({ hasText: 'takes no reasoning level' }).waitFor()
  assert.equal(await kept.count(), 0, 'an account model that takes no level says only that')
  await page.getByRole('option', { name: /GPT-5.1 Codex/ }).click()
  await kept.waitFor()
  await search.press('Escape')
  await page.locator('.model-popover').waitFor({ state: 'hidden' })
  // The folder's level decides where it has one, so the notice compares the conversation's starting
  // level with it and not with the editable global record: both are High here and the folder's is
  // Low, so the note names High as kept and Low for new conversations.
  await app.evaluate(() => Object.assign(globalThis.modelTest, { effort: 'high', sessionBegan: 'high', projectLevel: 'low' }))
  await trigger.click()
  // The picker keeps the previous report until `effort.get` answers, so the wait is for the text of
  // this report and not for any note.
  await kept.filter({ hasText: /began with, High\..*Low applies to new conversations/ }).waitFor()
  const projectKept = await kept.innerText()
  assert.match(projectKept, /began with, High\./, 'the note names the level the conversation began with')
  assert.match(projectKept, /Low applies to new conversations/, 'the note names the folder\'s level for new conversations')
  await search.press('Escape')
  await page.locator('.model-popover').waitFor({ state: 'hidden' })
  await app.evaluate(() => { delete globalThis.modelTest.projectLevel; globalThis.modelTest.effort = null })
  // A report that names no open session, as a bot's does, carries no starting level and no note.
  await app.evaluate(() => { delete globalThis.modelTest.sessionBegan })
  await trigger.click()
  await page.locator('[data-test="model-effort-default"][aria-checked="true"]').waitFor()
  assert.equal(await kept.count(), 0, 'a report with no starting level draws no note')
  await page.getByRole('option', { name: /Claude Sonnet/ }).click()
  await page.waitForFunction(() => document.querySelector('.model-trigger')?.getAttribute('aria-label')?.includes('Sonnet'))
  await search.press('Escape')
  await page.locator('.model-popover').waitFor({ state: 'hidden' })
  await app.evaluate(() => Object.assign(globalThis.modelTest, { account: false, effort: null }))
  console.log('PASS: an account model names the level its conversation is sent where another is chosen, and the note goes with the starting level, another service, a model that takes no level, or no session')

  const entry = page.locator(COMPOSER_INPUT)
  await entry.fill('')
  await entry.press('Enter')
  assert.equal(await app.evaluate(() => globalThis.modelTest.sent.length), 0)
  await entry.fill('Use this conversation’s selected model')
  await entry.press('Shift+Enter')
  await entry.pressSequentially('On a second line')
  assert.equal(await entry.inputValue(), 'Use this conversation’s selected model\nOn a second line')
  assert.equal(await app.evaluate(() => globalThis.modelTest.sent.length), 0)
  await entry.press('Enter')
  // Leo writes the disabled state into its shadow root a tick after the render that set it.
  await page.waitForFunction(() => document.querySelector('.model-trigger')?.shadowRoot?.querySelector('button')?.disabled === true, null, { timeout: 3000 })
    .catch(() => assert.fail('the picker is disabled while the turn runs'))
  const sent = await app.evaluate(() => globalThis.modelTest.sent)
  assert.equal(sent[0].model, 'openrouter/anthropic/claude-sonnet-4.5')
  assert.equal(sent[0].prompt, 'Use this conversation’s selected model\nOn a second line')
  await app.evaluate(() => globalThis.finishModelTurn())
  await page.waitForFunction(() => !document.querySelector('.model-trigger')?.shadowRoot?.querySelector('button')?.disabled)

  // BACKEND-11: a pick lasts while its conversation is open and is not stored for it. With the
  // record cleared, B opens on the configured model, A keeps its pick while it stays open, and A
  // reopened after a reload opens on the record and not on the pick it last had.
  assert.deepEqual(await page.evaluate(() => Object.keys(localStorage).filter((key) => key.startsWith('bravebot.picked-model:'))), [], 'no pick is stored per conversation')
  await app.evaluate(() => { globalThis.modelTest.picked = null })
  await page.locator('.session').filter({ hasText: 'Conversation B' }).click()
  await page.waitForFunction(() => document.querySelector('.model-trigger')?.getAttribute('aria-label')?.includes('haiku'))
  assert.match(await trigger.getAttribute('aria-label'), /haiku/)
  await page.locator('.session').filter({ hasText: /Conversation A|Use this conversation/ }).click()
  await page.waitForFunction(() => document.querySelector('.model-trigger')?.getAttribute('aria-label')?.includes('sonnet'))
  assert.match(await trigger.getAttribute('aria-label'), /sonnet/, 'an open conversation keeps its pick')
  await page.reload()
  await page.locator('.session').filter({ hasText: /Conversation A|Use this conversation/ }).click()
  await page.waitForFunction(() => document.querySelector('.model-trigger')?.getAttribute('aria-label')?.includes('haiku'))
  assert.match(await trigger.getAttribute('aria-label'), /haiku/, 'a reopened conversation opens on the record, not its last pick')
  await app.evaluate(() => { globalThis.modelTest.picked = 'openrouter/anthropic/claude-sonnet-4.5' })
  await page.reload()
  await page.locator('.session').filter({ hasText: /Conversation A|Use this conversation/ }).click()
  await page.waitForFunction(() => document.querySelector('.model-trigger')?.getAttribute('aria-label')?.includes('sonnet'))
  assert.match(await trigger.getAttribute('aria-label'), /sonnet/, 'a reopened conversation opens on the recorded pick')
  console.log('PASS: a reopened conversation opens on the recorded pick, not the pick it last had')

  await trigger.click()
  await search.fill('no-such-model')
  await page.getByText('No models match your search.').waitFor()
  await search.press('Escape')
  assert.equal(await trigger.evaluate((element) => element === document.activeElement), true)
  await app.evaluate(() => { globalThis.modelTest.fail = true })
  await trigger.click()
  await page.getByRole('alert').waitFor()
  assert.match(await page.getByRole('alert').innerText(), /offline/)
  await app.evaluate(() => { globalThis.modelTest.fail = false })
  await search.fill('')
  await page.getByRole('button', { name: 'Refresh', exact: true }).click()
  await page.getByRole('option', { name: /Claude Haiku/ }).waitFor()
  await page.screenshot({ path: '/tmp/bravebot-model-picker.png' })
  await search.press('Escape')

  // BACKEND-11: with "Use for new chats" on, a pick is recorded through `model.set` and a New chat
  // opens on it. With it off, nothing is recorded and a New chat opens on the configured default.
  const newChats = page.locator('[data-test="model-new-chats-toggle"]')
  const startNewChat = async () => {
    await page.getByRole('button', { name: 'New chat', exact: true }).first().click()
    await page.getByRole('button', { name: "Don't trust", exact: true }).click()
    await page.getByRole('dialog').waitFor({ state: 'hidden' })
  }
  const triggerSays = (pattern) => page.waitForFunction((source) => new RegExp(source, 'i').test(document.querySelector('.composer .model-trigger')?.getAttribute('aria-label') ?? ''), pattern.source)
  await app.evaluate(() => { globalThis.modelTest.picked = null; globalThis.modelTest.picks = [] })
  await trigger.click()
  await page.getByRole('option', { name: /Claude Haiku/ }).waitFor()
  assert.equal(await newChats.evaluate((element) => element.checked), true, 'Use for new chats is on by default')
  assert.equal(await page.locator('[data-test="model-new-chats-note"]').count(), 0, 'no note where nothing outranks the pick')
  await page.getByRole('option', { name: /Claude Sonnet/ }).click()
  await triggerSays(/sonnet/)
  await until(() => app.evaluate(() => globalThis.modelTest.picks.length > 0), 'the fixture to receive model.set for the pick')
  assert.deepEqual(await app.evaluate(() => globalThis.modelTest.picks), ['openrouter/anthropic/claude-sonnet-4.5'], 'a pick with the toggle on is recorded')
  await search.press('Escape')
  await startNewChat()
  await triggerSays(/sonnet/)
  console.log('PASS: with Use for new chats on, a pick sends model.set and a New chat opens on it')

  await app.evaluate(() => { globalThis.modelTest.picked = null; globalThis.modelTest.picks = [] })
  await trigger.click()
  await page.getByRole('option', { name: /Claude Haiku/ }).waitFor()
  assert.equal(await newChats.evaluate((element) => element.checked), true, 'a new chat opens the picker with the toggle on')
  await page.locator('.model-new-chats-row > span').click()
  await page.waitForFunction(() => document.querySelector('[data-test="model-new-chats-toggle"]')?.checked === false)
  assert.match(await page.locator('.model-footnote').innerText(), /this chat only/)
  await page.getByRole('option', { name: /Brave model/ }).click()
  await triggerSays(/brave/)
  await search.press('Escape')
  await page.locator('.model-popover').waitFor({ state: 'hidden' })
  // No `model.set` is checked for here: nothing signals a request that was not sent. The renderer's
  // requests reach the fixture in order, so the check is made once Session Status's request has
  // arrived, below, after which a `model.set` sent for either pick would have arrived too (TS-005).
  // The switch stays where it was left while this chat is open, so a second chat-only pick here
  // needs no second turn of it.
  await trigger.click()
  await page.getByRole('option', { name: /Claude Sonnet/ }).waitFor()
  assert.equal(await newChats.evaluate((element) => element.checked), false, 'reopening the picker in the same chat keeps Use for new chats off')
  await page.getByRole('option', { name: /Claude Sonnet/ }).click()
  await triggerSays(/sonnet/)
  await search.press('Escape')
  await page.locator('.model-popover').waitFor({ state: 'hidden' })
  // Session Status asks about the model this chat sends on, the chat-only pick, and not the
  // configured default a new chat would open on.
  await app.evaluate(() => { globalThis.modelTest.statuses = [] })
  await app.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0].webContents.send('bravebot:command', 'session.status', null))
  const statusDialog = page.getByRole('dialog', { name: 'Session status', exact: true })
  await statusDialog.waitFor()
  assert.deepEqual((await app.evaluate(() => globalThis.modelTest.statuses)).map((params) => params?.model), ['openrouter/anthropic/claude-sonnet-4.5'], 'Session Status asks about the chat-only pick')
  assert.deepEqual(await app.evaluate(() => globalThis.modelTest.picks), [], 'neither conversation-only pick records anything')
  assert.match(await statusDialog.innerText(), /claude-sonnet-4\.5/)
  await page.keyboard.press('Escape')
  await statusDialog.waitFor({ state: 'hidden' })
  console.log('PASS: Session Status asks about the chat-only pick the chat sends on')
  await startNewChat()
  await triggerSays(/haiku/)
  // Another chat opens the picker with the switch on.
  await trigger.click()
  await page.getByRole('option', { name: /Claude Haiku/ }).waitFor()
  assert.equal(await newChats.evaluate((element) => element.checked), true, 'another chat opens the picker with Use for new chats on')
  await search.press('Escape')
  await page.locator('.model-popover').waitFor({ state: 'hidden' })
  // Moving to another open chat and back mounts a new picker, and the switch is still where it was
  // left, so the next pick there is still for that chat only.
  const openChat = async (name) => {
    await page.locator('.session').filter({ hasText: name }).click()
    await page.locator('.composer .model-trigger').waitFor()
  }
  const chatA = /Conversation A|Use this conversation/
  await openChat(chatA)
  await trigger.click()
  await page.getByRole('option', { name: /Claude Haiku/ }).waitFor()
  assert.equal(await newChats.evaluate((element) => element.checked), true)
  await page.locator('.model-new-chats-row > span').click()
  await page.waitForFunction(() => document.querySelector('[data-test="model-new-chats-toggle"]')?.checked === false)
  await search.press('Escape')
  await page.locator('.model-popover').waitFor({ state: 'hidden' })
  await openChat('Conversation B')
  await trigger.click()
  await page.getByRole('option', { name: /Claude Haiku/ }).waitFor()
  assert.equal(await newChats.evaluate((element) => element.checked), true, 'the other open chat keeps its switch on')
  await search.press('Escape')
  await page.locator('.model-popover').waitFor({ state: 'hidden' })
  await openChat(chatA)
  await trigger.click()
  await page.getByRole('option', { name: /Claude Haiku/ }).waitFor()
  assert.equal(await newChats.evaluate((element) => element.checked), false, 'returning to an open chat keeps Use for new chats off')
  await page.getByRole('option', { name: /Claude Haiku/ }).click()
  await triggerSays(/haiku/)
  await search.press('Escape')
  await page.locator('.model-popover').waitFor({ state: 'hidden' })
  await startNewChat()
  await triggerSays(/haiku/)
  // The New chat's trust question, which `startNewChat` answers, is asked only once its
  // `session.new` has been answered. That request reaches the fixture after any `model.set` the pick
  // above sent, so the check that none was sent is made only now (TS-005).
  assert.deepEqual(await app.evaluate(() => globalThis.modelTest.picks), [], 'a chat-only pick after moving away and back records nothing')
  console.log('PASS: with Use for new chats off, no model.set is sent, the switch stays off in that chat, also after moving to another chat and back, and a New chat opens on the configured default with it on')

  // A pick the bridge could not save is shown as a problem; the open chat still sends on the new
  // pick, and a new chat opens on the pick recorded before it.
  await app.evaluate(() => Object.assign(globalThis.modelTest, { picked: 'openrouter/anthropic/claude-sonnet-4.5', picks: [], sent: [], refuseSave: true }))
  await trigger.click()
  await page.getByRole('option', { name: /Brave model/ }).waitFor()
  assert.equal(await newChats.evaluate((element) => element.checked), true)
  await page.getByRole('option', { name: /Brave model/ }).click()
  await triggerSays(/brave/)
  await search.press('Escape')
  await page.locator('.model-popover').waitFor({ state: 'hidden' })
  await page.getByText(/The model could not be saved/).first().waitFor({ timeout: PATIENCE })
  assert.deepEqual(await app.evaluate(() => globalThis.modelTest.picks), ['brave-model'], 'the pick was asked to be recorded')
  await entry.fill('Send on the unsaved pick')
  await entry.press('Enter')
  await until(() => app.evaluate(() => globalThis.modelTest.sent.length > 0), 'the fixture to receive turn.send after a refused save')
  const unsaved = await app.evaluate(() => globalThis.modelTest.sent[0])
  assert.equal(unsaved.model, 'brave-model', 'the open chat sends on the pick it could not save')
  await app.evaluate((_, session) => globalThis.finishModelTurn(session), unsaved.session)
  await page.waitForFunction(() => !document.querySelector('.model-trigger')?.shadowRoot?.querySelector('button')?.disabled, null, { timeout: PATIENCE })
  await startNewChat()
  await triggerSays(/sonnet/)
  await app.evaluate(() => Object.assign(globalThis.modelTest, { picked: null, picks: [], sent: [], refuseSave: false }))
  console.log('PASS: a pick that could not be saved is shown, the open chat sends on it, and a new chat opens on the earlier recorded pick')

  // Every finite animation in the document and in each shadow root under it, which
  // `document.getAnimations` does not reach, run to its end, or a failure after PATIENCE.
  const settled = () => within(page.evaluate(() => {
    const roots = [document]
    for (let at = 0; at < roots.length; at++) {
      for (const element of roots[at].querySelectorAll('*')) if (element.shadowRoot) roots.push(element.shadowRoot)
    }
    const running = new Set(roots.flatMap((root) => root.getAnimations()))
    return Promise.all([...running]
      .filter((animation) => animation.effect?.getComputedTiming().endTime !== Infinity)
      .map((animation) => animation.finished.catch(() => {})))
  }).then(() => true), PATIENCE, 'the picker\'s animations to finish')

  // A settings file that names a model outranks the record, and the toggle says so.
  const shoot = async (name) => {
    // The pointer is moved off the trigger and its tooltip is waited out, and so is every finite
    // animation, the menu's fade inside Leo's shadow roots included, each wait with a deadline.
    const height = await page.evaluate(() => window.innerHeight)
    await page.mouse.move(4, height - 4)
    await page.locator('.tooltip-anchor').waitFor({ state: 'detached', timeout: PATIENCE })
    for (const scheme of ['light', 'dark']) {
      await page.emulateMedia({ colorScheme: scheme })
      await within(page.evaluate(() => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)))), PATIENCE, 'two frames to be drawn')
      await settled()
      await page.screenshot({ path: `/tmp/bravebot-ui/${name}-${scheme}.png` })
    }
  }
  const turnSwitch = async (on) => {
    await page.locator('.model-new-chats-row > span').click()
    await page.waitForFunction((want) => document.querySelector('[data-test="model-new-chats-toggle"]')?.checked === want, on)
  }
  // The model rows wholly inside the list's frame, which is what a person sees without scrolling.
  const rowsInView = () => page.locator('.model-menu leo-menu-section').evaluate((frame) => {
    const box = frame.getBoundingClientRect()
    return [...frame.querySelectorAll('leo-option')].filter((row) => {
      const at = row.getBoundingClientRect()
      return at.top >= box.top - 1 && at.bottom <= box.bottom + 1
    }).length
  })
  // The foot shares the search field's left edge: label and notes on it, the switch at the right.
  const edges = () => page.evaluate(() => {
    const left = (selector) => document.querySelector(selector)?.getBoundingClientRect().left
    return { search: left('.model-search'), label: left('.model-new-chats-row > span'), footnote: left('.model-footnote'), note: left('[data-test="model-new-chats-note"]') }
  })
  await page.setViewportSize({ width: 1440, height: 900 })
  await trigger.click()
  await page.getByRole('option', { name: /Claude Haiku/ }).waitFor()
  assert.equal(await page.locator('.model-footnote').innerText(), 'The reasoning level applies to every chat. Brave Bot uses text and tools; pricing is not supplied by this catalogue.')
  const at = await edges()
  assert(Math.abs(at.label - at.search) <= 1 && Math.abs(at.footnote - at.search) <= 1, `the foot is on the search field's left edge: ${JSON.stringify(at)}`)
  await shoot('model-new-chats-on')
  await search.press('Escape')
  await page.locator('.model-popover').waitFor({ state: 'hidden' })

  await app.evaluate(() => { globalThis.modelTest.outranked = true })
  await trigger.click()
  await page.locator('[data-test="model-new-chats-note"]').waitFor()
  await page.getByRole('option', { name: /Claude Haiku/ }).waitFor()
  assert.equal(await page.locator('[data-test="model-new-chats-note"]').innerText(), 'The settings file this window uses names a model, so new chats open on that one. Your pick still applies here and is saved.')
  assert(Math.abs((await edges()).note - at.search) <= 1, 'the note is on the foot\'s left edge')
  await shoot('model-new-chats-outranked')
  await turnSwitch(false)
  assert.equal(await page.locator('[data-test="model-new-chats-note"]').count(), 0, 'a conversation-only pick has no settings-file note')
  assert.match(await page.locator('.model-footnote').innerText(), /^The model applies to this chat only; the reasoning level applies to every chat\. The switch stays off for this chat and is on in other chats\./)
  await shoot('model-new-chats-off')
  await page.emulateMedia({ colorScheme: 'light' })
  // The switch stays where it is left in this chat, so it is put back on for the steps below.
  await turnSwitch(true)
  await search.press('Escape')
  await page.locator('.model-popover').waitFor({ state: 'hidden' })

  // At the minimum window the foot keeps the switch and one caption line, and the list keeps rows.
  // The account is listed, so no warning takes the list's room: the menu can be no taller than the
  // room above the composer, and a warning there leaves room for one row.
  await page.setViewportSize(MINIMUM)
  await app.evaluate(() => { globalThis.modelTest.account = true })
  for (const [name, outranked] of [['model-new-chats-minimum', false], ['model-new-chats-outranked-minimum', true]]) {
    await app.evaluate((_, value) => { globalThis.modelTest.outranked = value }, outranked)
    await trigger.click()
    await page.getByRole('option', { name: /Claude Haiku/ }).waitFor()
    // `innerText` inside Leo's menu reads hidden text too, so what is drawn is read from the boxes.
    // The picker keeps the last catalogue until the new one arrives, so the note waits on it.
    await page.locator('[data-test="model-new-chats-note"]').waitFor({ state: outranked ? 'visible' : 'detached' })
    const drawn = (selector) => page.locator(selector).evaluateAll((found) => found.map((element) => element.getClientRects().length > 0))
    assert.deepEqual(await drawn('.model-foot-more'), outranked ? [false, false] : [false], 'a short window drops the sentences that can go')
    if (outranked) {
      await page.locator('[data-test="model-new-chats-note"]').waitFor()
      assert.deepEqual(await drawn('.model-footnote'), [false], 'a short window shows the note in place of the footnote')
    } else {
      assert.deepEqual(await drawn('.model-footnote'), [true], 'the footnote\'s first sentence stays')
    }
    await settled()
    await shoot(name)
    const rows = await rowsInView()
    assert(rows >= 2, `${name}: at least two model rows show at the minimum window, not ${rows}`)
    await page.emulateMedia({ colorScheme: 'light' })
    await search.press('Escape')
    await page.locator('.model-popover').waitFor({ state: 'hidden' })
  }
  await page.setViewportSize(normal)
  await app.evaluate(() => { globalThis.modelTest.outranked = false; globalThis.modelTest.account = false })
  console.log('PASS: a settings file naming a model is noted under the toggle, the foot has one left edge, and the minimum window keeps two model rows')

  // Exercise real bot-definition IPC and disk persistence with deterministic inference.
  await app.evaluate(({ ipcMain }) => {
    ipcMain.removeHandler('bravebot:bots:send')
    ipcMain.handle('bravebot:bots:send', (_, params) => {
      globalThis.modelTest.botSent = params
      return { ok: { turn: 1 } }
    })
  })
  await page.locator('[data-test="sidebar-tabs"]').getByText('Bots', { exact: true }).click()
  await page.getByRole('button', { name: 'New bot', exact: true }).click()
  const form = page.locator('.bot-form')
  await form.getByRole('textbox', { name: 'Name', exact: true }).fill('Web dev model test')
  await form.getByRole('textbox', { name: 'Purpose', exact: true }).fill('Build accessible websites.')
  const preview = form.locator('.bot-form-avatar > .bot-avatar-frame [data-avatar]')
  const firstFace = await preview.getAttribute('data-avatar')
  const editor = form.locator('[data-test="avatar-editor"]')
  const openEditor = form.getByRole('button', { name: 'Edit avatar', exact: true })
  await openEditor.click()
  await editor.waitFor()
  assert.equal(await editor.locator('[data-body]').count(), 8, 'the editor offers the eight shapes')
  assert.equal(await editor.locator('[data-colour]').count(), 8, 'the editor offers the eight colours')
  await editor.evaluate((element) => Promise.all(element.getAnimations().map((animation) => animation.finished)))
  await page.screenshot({ path: '/tmp/bravebot-avatar-editor-create.png' })
  // Choosing the pair the editor opened on turns a generated face into the one the thumbnail shows.
  await editor.locator('[data-body][aria-pressed="true"]').click()
  assert.equal(await preview.getAttribute('data-avatar'),
    await editor.locator('[data-body][aria-pressed="true"] [data-avatar]').getAttribute('data-avatar'), 'the face is the thumbnail that was chosen')
  // A colour recolours every shape on offer and the face as soon as it is chosen.
  const other = editor.locator('[data-colour][aria-pressed="false"]').first()
  const otherColour = await other.getAttribute('data-colour')
  await other.click()
  const shapeFaces = await editor.locator('[data-body] [data-avatar]').evaluateAll((faces) => faces.map((face) => face.getAttribute('data-avatar')))
  assert.equal(shapeFaces.length, 8)
  assert.ok(shapeFaces.every((face) => face.startsWith(`pixel-${otherColour}-`)), `shapes are drawn in ${otherColour}: ${shapeFaces}`)
  assert.ok((await preview.getAttribute('data-avatar')).startsWith(`pixel-${otherColour}-`))
  // Escape closes the editor, keeps the choice and leaves the create dialog open.
  const otherFace = await preview.getAttribute('data-avatar')
  await page.keyboard.press('Escape')
  await editor.waitFor({ state: 'hidden' })
  assert.equal(await preview.getAttribute('data-avatar'), otherFace, 'Escape keeps what was chosen')
  assert.notEqual(otherFace, firstFace)
  assert.equal(await form.count(), 1, 'Escape in the editor does not close the create dialog')
  // Escape closes it from outside the panel as well, and the dialog stays.
  await openEditor.click()
  await editor.waitFor()
  await form.getByRole('textbox', { name: 'Name', exact: true }).focus()
  await page.keyboard.press('Escape')
  await editor.waitFor({ state: 'hidden' })
  assert.equal(await form.count(), 1, 'Escape with focus outside the editor does not close the create dialog')
  await openEditor.click()
  await editor.waitFor()
  await editor.getByRole('button', { name: 'Randomize', exact: true }).click()
  await page.waitForFunction((first) => document.querySelector('.bot-form-avatar > .bot-avatar-frame [data-avatar]')?.getAttribute('data-avatar') !== first, otherFace)
  await editor.getByRole('button', { name: 'Diamond', exact: true }).click()
  await editor.getByRole('button', { name: 'Cyan to indigo', exact: true }).click()
  assert.equal(await editor.getByRole('button', { name: 'Diamond', exact: true }).getAttribute('aria-pressed'), 'true')
  // A press on the backdrop closes the editor, and the create dialog stays.
  await page.mouse.click(4, 4)
  await editor.waitFor({ state: 'hidden' })
  assert.equal(await form.count(), 1, 'closing the editor does not close the create dialog')
  const chosenFace = await preview.getAttribute('data-avatar')
  assert.match(chosenFace, /^pixel-cyan-indigo-.*-diamond-/)
  const avatarBox = await preview.boundingBox()
  const nameBox = await form.getByRole('textbox', { name: 'Name', exact: true }).boundingBox()
  assert(nameBox.x > avatarBox.x + avatarBox.width, 'name is beside the avatar')
  // The form asks for no model; a new bot has none until one is picked on its page.
  assert.equal(await form.locator('.model-trigger').count(), 0, 'the creation form has no model picker')
  await form.getByRole('button', { name: 'Create', exact: true }).click()
  const botRow = page.locator('.bot').filter({ hasText: 'Web dev model test' })
  await botRow.waitFor()
  const stored = await page.evaluate(async () => (await window.bravebot.readBots())[0])
  assert.equal(stored.model, null)
  assert.equal(stored.avatar, 'v4:diamond/cyan-indigo')
  assert.equal(await botRow.locator('[data-avatar]').getAttribute('data-avatar'), chosenFace)
  // Choosing the bot's row, away from its face, squashes the face as a press on it does, and letting
  // go opens the bot. Opening it opens its conversation in its home folder, and the composer there
  // picks the bot's model.
  const squashes = () => botRow.locator('svg').first().evaluate((svg) => svg.getAnimations().filter((each) => each.effect?.getComputedTiming().fill === 'forwards').length)
  const before = await squashes()
  const name = await botRow.locator('.bot-name').boundingBox()
  await page.mouse.move(name.x + name.width / 2, name.y + name.height / 2)
  await page.mouse.down()
  assert.ok(await squashes() > before, 'pressing the row squashes the face')
  await page.mouse.up()
  await page.getByRole('button', { name: "Don't trust", exact: true }).click()
  await page.getByRole('dialog').waitFor({ state: 'hidden' })
  await page.locator(BOT_GREETING).waitFor()
  // The details in the conversation's right column edit the face with the same editor, drawn over the column rather than cut off by it.
  // The window is back at its own size, where the details are a column rather than an overlay.
  await page.setViewportSize(normal)
  const contextToggle = page.getByRole('button', { name: 'Context panel', exact: true })
  if (await contextToggle.getAttribute('aria-expanded') !== 'true') await contextToggle.click()
  const details = page.locator('[data-test="bot-details"]')
  const detailsEditor = details.locator('[data-test="avatar-editor"]')
  await details.getByRole('button', { name: 'Edit avatar', exact: true }).click()
  await detailsEditor.waitFor()
  const editorBox = await detailsEditor.boundingBox()
  const viewport = await page.evaluate(() => ({ width: innerWidth, height: innerHeight }))
  assert.ok(editorBox.x >= 0 && editorBox.x + editorBox.width <= viewport.width && editorBox.y + editorBox.height <= viewport.height, 'the editor is inside the window')
  assert.equal(await detailsEditor.locator('[data-body="diamond"]').getAttribute('aria-pressed'), 'true', 'the editor opens on the stored shape')
  assert.equal(await detailsEditor.locator('[data-colour="cyan-indigo"]').getAttribute('aria-pressed'), 'true', 'the editor opens on the stored colour')
  await detailsEditor.evaluate((element) => Promise.all(element.getAnimations().map((animation) => animation.finished)))
  await page.screenshot({ path: '/tmp/bravebot-avatar-editor-details.png' })
  // Each choice is saved as it is made, with the editor still open.
  await detailsEditor.getByRole('button', { name: 'Block', exact: true }).click()
  await page.waitForFunction(async () => (await window.bravebot.readBots())[0]?.avatar === 'v4:block/cyan-indigo')
  await detailsEditor.getByRole('button', { name: 'Chartreuse to teal', exact: true }).click()
  await page.waitForFunction(async () => (await window.bravebot.readBots())[0]?.avatar === 'v4:block/chartreuse-teal')
  assert.equal(await detailsEditor.isVisible(), true, 'the editor stays open while choosing')
  await detailsEditor.getByRole('button', { name: 'Randomize', exact: true }).click()
  await page.waitForFunction(async () => ![undefined, 'v4:block/chartreuse-teal'].includes((await window.bravebot.readBots())[0]?.avatar))
  // Escape and a click outside only close it.
  const randomised = (await page.evaluate(() => window.bravebot.readBots()))[0].avatar
  await page.keyboard.press('Escape')
  await detailsEditor.waitFor({ state: 'hidden' })
  assert.equal((await page.evaluate(() => window.bravebot.readBots()))[0].avatar, randomised, 'Escape keeps what was saved')
  await details.getByRole('button', { name: 'Edit avatar', exact: true }).click()
  await detailsEditor.waitFor()
  await detailsEditor.getByRole('button', { name: 'Block', exact: true }).click()
  await detailsEditor.getByRole('button', { name: 'Chartreuse to teal', exact: true }).click()
  await page.waitForFunction(async () => (await window.bravebot.readBots())[0]?.avatar === 'v4:block/chartreuse-teal')
  await page.locator(BOT_GREETING).click()
  await detailsEditor.waitFor({ state: 'hidden' })
  await botRow.locator('[data-avatar^="pixel-chartreuse-teal-"][data-avatar*="-block-"]').waitFor()
  const botTrigger = page.locator('.composer .model-trigger')
  // Below 1120px the details overlay the conversation, composer and all.
  if (await contextToggle.getAttribute('aria-expanded') === 'true') await contextToggle.click()
  await page.locator('#context-column').waitFor({ state: 'hidden' }).catch(() => {})
  await botTrigger.click()
  await search.fill('no-such-model')
  await search.press('Enter')
  assert.equal((await page.evaluate(() => window.bravebot.readBots()))[0].model, null, 'search Enter with no matches must not pick a model')
  await search.fill('sonnet')
  await search.press('Enter')
  await page.waitForFunction(async () => (await window.bravebot.readBots())[0]?.model === 'openrouter/anthropic/claude-sonnet-4.5')
  await page.waitForFunction(() => /sonnet/i.test(document.querySelector('.composer .model-trigger')?.getAttribute('aria-label') ?? ''))
  await botTrigger.click()
  await search.fill('haiku')
  await search.press('Enter')
  await page.waitForFunction(async () => (await window.bravebot.readBots())[0]?.model?.includes('haiku'))
  await page.reload()
  await page.locator('[data-test="sidebar-tabs"]').getByText('Bots', { exact: true }).click()
  await botRow.locator(BOT_OPEN_BUTTON).click()
  await page.getByRole('button', { name: "Don't trust", exact: true }).click()
  await page.getByRole('dialog').waitFor({ state: 'hidden' })
  await page.locator(BOT_GREETING).waitFor()
  await page.waitForFunction(() => /haiku/i.test(document.querySelector('.composer .model-trigger')?.getAttribute('aria-label') ?? ''))
  await page.locator(COMPOSER_INPUT).fill('Use the saved bot model')
  await page.locator(COMPOSER_SEND).click()
  await page.waitForFunction(() => document.querySelector('.composer .model-trigger')?.shadowRoot?.querySelector('button')?.disabled)
  const botSent = await app.evaluate(() => globalThis.modelTest.botSent)
  assert.equal(botSent.model, 'openrouter/anthropic/claude-haiku-4.5')
  assert.equal(botSent.slug, stored.slug)
  await page.screenshot({ path: '/tmp/bravebot-bot-model-persistence.png' })
  console.log('PASS: bot creation, avatar editor on create and in details, saved model, composer model changes, reload persistence, and bot turn payload')
  assert.deepEqual(errors, [])
  console.log('PASS: default, picker placement, search, keyboard/focus, turn payload, running state, empty/error/retry states')
} finally {
  await app.close()
  rmSync(profile, { recursive: true, force: true })
  rmSync('/tmp/bravebot-model-picker-project', { recursive: true, force: true })
}
