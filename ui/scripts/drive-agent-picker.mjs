// That an agent picked in the composer runs every turn of a chat (ADDRESS-2, ADDRESS-3): the control
// lists Default and the definitions, a pick and a return to Default show on it, a name the bridge no
// longer resolves is refused beside it, two turns run under the picked definition, and after the
// first the name is drawn with nothing to press. The `agent` setting is named by the Default row of a
// new chat, and a bot's chat has no control.
//
// The real app and the real bridge, against a model service this script serves itself. Nothing is
// paid for. Screenshots of each state are taken in the light and the dark theme.
//
// Needs `bravebot-rpc` built (`pnpm run bridge`) and the app built (`electron-vite build`), which
// `pnpm run drive:agent-picker` does first.
import assert from 'node:assert/strict'
import { mkdirSync, readFileSync, rmSync, unlinkSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { launchWorld, makeWorld, openProject, startModelService } from './drive-world.mjs'
import { approveTrust, BOT_OPEN_BUTTON, COMPOSER_INPUT, COMPOSER_SEND, SHOTS_DIR, trustQuestion } from './drive-support.mjs'

const PURPOSE = 'You are lantern, and you keep the lights on in this project.'

const { service, rounds } = await startModelService(() => ({ content: 'done' }))
const { root, home, project, profile, env } = makeWorld('bravebot-agent-picker-', { service, dirs: ['home/.bravebot/agents'] })
const define = (name, purpose) => writeFileSync(join(home, `.bravebot/agents/${name}.md`), `---\nname: ${name}\ndescription: Keeps the ${name}.\nkind: reader\n---\n\n${purpose}\n`)
define('lantern', PURPOSE)
define('ledger', 'You are ledger.')
define('a-definition-with-a-very-long-name', 'You are long.')

mkdirSync(SHOTS_DIR, { recursive: true })
let app, page, errors
try {
  ;({ app, page, errors } = await launchWorld({ profile, env, viewport: { width: 1440, height: 900 } }))
  await openProject(page, app, project)

  const trigger = () => page.locator('[data-test="agent-trigger"]')
  const option = (name) => page.locator(`[data-test="agent-option-${name}"]`)
  const agentIs = (wanted) => page.waitForFunction((wanted) =>
    document.querySelector('[data-test="agent-trigger"]')?.getAttribute('data-agent') === wanted, wanted)
  const shoot = async (name) => {
    for (const scheme of ['light', 'dark']) {
      await page.emulateMedia({ colorScheme: scheme })
      await page.waitForTimeout(300)
      await page.screenshot({ path: join(SHOTS_DIR, `agent-picker-${name}-${scheme}.png`) })
    }
  }

  // ---- Default and the definitions are listed, and a pick shows ----------------------------------
  await trigger().waitFor()
  await agentIs('')
  await trigger().click()
  await option('lantern').waitFor()
  assert.match(await page.locator('[data-test="agent-default"]').innerText(), /Default\s+No agent/)
  assert.deepEqual(await page.locator('[data-test="agent-default"], [data-test^="agent-option-"]').evaluateAll(
    (items) => items.map((item) => item.getAttribute('role'))).then((roles) => [...new Set(roles)]), ['menuitemradio'])
  await shoot('menu')
  await option('a-definition-with-a-very-long-name').click()
  await agentIs('a-definition-with-a-very-long-name')
  await page.setViewportSize({ width: 900, height: 560 })
  await shoot('long-name-minimum')
  // The toolbar keeps every control inside the box at the minimum window size.
  const box = await page.locator('.composer-box').boundingBox()
  const sendButton = await page.locator(COMPOSER_SEND).boundingBox()
  assert.ok(sendButton.x + sendButton.width <= box.x + box.width, 'Send stays inside the box')
  await page.setViewportSize({ width: 1440, height: 900 })
  await trigger().click()
  await page.locator('[data-test="agent-default"]').click()
  await agentIs('')

  // ---- a name that is gone is refused beside the control, and nothing changes ---------------------
  await trigger().click()
  await option('ledger').waitFor()
  unlinkSync(join(home, '.bravebot/agents/ledger.md'))
  await option('ledger').click()
  const refused = page.locator('[data-test="problem-toast"]')
  await refused.waitFor()
  assert.equal(await refused.locator('.problem-text').innerText(), 'The agent ledger no longer exists. Pick another agent.')
  assert.equal(await refused.getAttribute('role'), 'alert')
  await agentIs('')
  await option('ledger').waitFor({ state: 'detached' })
  const toastBox = await refused.boundingBox()
  assert.ok(toastBox.y + toastBox.height <= (await page.locator('.composer-box').boundingBox()).y, 'the toast does not cover the composer')
  await shoot('refused')
  await refused.getByRole('button', { name: 'Dismiss' }).click()

  // ---- a pick runs every turn, and is fixed after the first --------------------------------------
  await trigger().click()
  await option('lantern').click()
  await agentIs('lantern')
  await refused.waitFor({ state: 'detached' })
  await shoot('picked')
  assert.ok(await page.locator('.agent-menu-divider').count() === 1, 'a divider sets Default apart')

  const send = async (text) => {
    const before = rounds.length
    await page.locator(COMPOSER_INPUT).fill(text)
    await page.locator(COMPOSER_SEND).click()
    for (let waited = 0; rounds.length === before; waited += 100) {
      assert.ok(waited < 60000, 'the turn sent a request')
      await page.waitForTimeout(100)
    }
    await page.locator('.composer .stop').waitFor({ state: 'hidden', timeout: 60000 })
    return rounds.at(-1)
  }
  const fixed = page.locator('[data-test="agent-fixed"]')
  for (const text of ['light the porch', 'and the hall']) {
    assert.ok((await send(text)).includes(PURPOSE), `"${text}" ran under lantern`)
    await fixed.waitFor()
    assert.equal(await fixed.getAttribute('data-agent'), 'lantern')
    assert.equal(await trigger().count(), 0, 'nothing is left to press')
  }
  const note = page.locator('[data-test="agent-note"]')
  const labels = page.locator('[data-test="address-label"]')
  // The note's icon, the chip's icon and the reply's words start on one edge, and the note stands
  // clear of the chip under it.
  const oneEdge = async () => {
    const left = async (locator) => (await locator.boundingBox()).x
    const text = await left(page.locator('.bubble.assistant p').first())
    for (const icon of [note.locator('leo-icon'), labels.first().locator('leo-icon')]) {
      assert.ok(Math.abs(await left(icon) - text) < 1, `an icon is at ${await left(icon)} and the reply at ${text}`)
    }
    const above = await note.boundingBox()
    const gap = (await labels.first().boundingBox()).y - above.y - above.height
    assert.ok(gap >= 12, `${gap}px between the note and the chip`)
  }
  // The icon sits on the first line of the note, however many there are.
  const onFirstLine = async () => {
    const [icon, words] = [await note.locator('leo-icon').boundingBox(), await note.locator('span').boundingBox()]
    assert.ok(Math.abs(icon.y - words.y) <= 2, `the icon is at ${icon.y} and the words at ${words.y}`)
  }
  assert.equal(await note.innerText(), 'Every turn runs under lantern. Type @ and a name to use another agent for one turn.')
  assert.equal(await labels.count(), 2, 'each standing reply has its chip')
  await oneEdge()
  await onFirstLine()
  await shoot('fixed')
  // At rest the fixed name is no stronger than the model beside it, and its tooltip says why it is fixed.
  await fixed.hover()
  await page.locator('.tooltip-text').filter({ hasText: 'Agent for this chat, set at the first turn' }).waitFor({ timeout: 5000 })
  await shoot('fixed-tooltip')
  assert.deepEqual(errors, [])
  await app.close()

  const settingsFile = join(home, '.bravebot/settings.json')
  const setAgent = (agent) => writeFileSync(settingsFile, JSON.stringify({ ...JSON.parse(readFileSync(settingsFile, 'utf8')), agent }))
  const answered = async (timeout = 2000) => {
    const asked = trustQuestion(page)
    await asked.waitFor({ timeout }).catch(() => undefined)
    if (!(await asked.isVisible())) return
    await approveTrust(asked)
    await asked.waitFor({ state: 'hidden' })
  }
  const relaunch = async () => {
    ;({ app, page, errors } = await launchWorld({ profile, env, viewport: { width: 1440, height: 900 } }))
  }
  const newChat = async () => {
    await page.getByRole('button', { name: 'New chat', exact: true }).first().click()
    await answered()
    await page.locator(COMPOSER_INPUT).waitFor()
  }
  const reopen = async () => {
    await page.locator('.session').filter({ hasText: 'light the porch' }).first().click()
    await answered()
    await page.locator('.bubble.assistant').first().waitFor()
  }
  const at = (selector) => page.locator(`[data-test="${selector}"]`)

  // ---- a chat reopened under its recorded agent is settled, fixed and labelled --------------------
  await relaunch()
  await reopen()
  await agentIs('lantern')
  assert.equal(await at('address-label').count(), 2, 'reopened standing replies have their chips')
  await send('and the stairs')
  await at('agent-fixed').waitFor()
  assert.equal(await at('agent-fixed').getAttribute('data-agent'), 'lantern')
  assert.equal(await at('agent-note').innerText(), 'Every turn runs under lantern. Type @ and a name to use another agent for one turn.')
  assert.equal(await at('address-label').count(), 3)
  await page.locator('.entries').hover()
  await shoot('recorded')
  await app.close()

  // ---- a recorded agent that is gone is a warning of one sentence ---------------------------------
  unlinkSync(join(home, '.bravebot/agents/lantern.md'))
  await relaunch()
  await reopen()
  await send('and the cellar')
  await at('agent-note').waitFor()
  assert.equal(await at('agent-note').innerText(), 'The agent lantern no longer exists, so this chat runs without an agent.')
  assert.equal(await at('agent-note').locator('leo-icon').getAttribute('name'), 'warning-triangle-outline')
  assert.equal(await at('agent-note').evaluate((node) => getComputedStyle(node).fontStyle), 'normal')
  assert.equal(await at('agent-fixed').count(), 0, 'a chat with no agent shows none')
  await shoot('recorded-gone')

  // ---- so is a name in the setting that does not exist --------------------------------------------
  define('lantern', PURPOSE)
  setAgent('removed-agent')
  await newChat()
  await send('light the attic')
  await at('agent-note').waitFor()
  assert.equal(await at('agent-note').innerText(), 'The agent removed-agent, named by the agent setting, does not exist, so this chat runs without an agent.')
  await shoot('setting-gone')

  // ---- a chat the setting settles says so in the note and in Session Status -----------------------
  setAgent('lantern')
  await newChat()
  await agentIs('lantern')
  await send('light the shed')
  await at('agent-fixed').waitFor()
  assert.equal(await at('address-label').count(), 1)
  assert.match(await at('agent-note').innerText(), /^Every turn runs under lantern, chosen by the agent setting\. Type @/)
  await shoot('setting-chose')
  await page.setViewportSize({ width: 900, height: 560 })
  await shoot('setting-chose-minimum')
  {
    const [icon, words] = [await at('agent-note').locator('leo-icon').boundingBox(), await at('agent-note').locator('span').boundingBox()]
    assert.ok(words.height > 24, 'the note wraps here')
    assert.ok(Math.abs(icon.y - words.y) <= 2, 'the icon stays on the first line of a note that wraps')
  }
  await page.setViewportSize({ width: 1440, height: 900 })
  await app.evaluate(({ Menu }) => { Menu.getApplicationMenu().getMenuItemById('session.status').click() })
  const status = page.getByRole('dialog', { name: 'Session status', exact: true })
  await status.waitFor()
  assert.match(await status.innerText(), /lantern · every turn, chosen by the agent setting/)
  await shoot('status')
  await page.keyboard.press('Escape')

  // ---- an agent whose model cannot be used refuses the turn, and the card says how to fix it -------
  writeFileSync(join(home, '.bravebot/agents/lantern.md'), `---\nname: lantern\ndescription: Keeps the lantern.\nkind: reader\nmodel: ollama/some-model\n---\n\n${PURPOSE}\n`)
  define('ledger', 'You are ledger.')
  await newChat()
  await agentIs('lantern')
  const asked = rounds.length
  await page.locator(COMPOSER_INPUT).fill('light the well')
  await page.locator(COMPOSER_SEND).click()
  const card = at('error-card')
  await card.waitFor()
  assert.equal(rounds.length, asked, 'nothing was sent')
  const said = await card.innerText()
  assert.match(said, /The agent’s model cannot be used/)
  assert.match(said, /lantern uses ollama\/some-model, and no provider named ollama is set up\. Pick another agent or add the provider in Settings\./)
  assert.doesNotMatch(said, /bad_request|Error:|Draft continuation|Choose another model|Technical details/)
  await agentIs('lantern')
  await shoot('model-refused')
  await at('error-agent').click()
  await option('ledger').waitFor()
  await shoot('model-refused-menu')
  await page.keyboard.press('Escape')
  await at('error-settings').click()
  await at('settings-view').waitFor()
  await shoot('model-refused-settings')
  await at('settings-back').click()
  // Picking another agent lets the same chat go on.
  await trigger().click()
  await option('ledger').click()
  await agentIs('ledger')
  assert.ok((await send('light the well')).includes('You are ledger.'))
  assert.equal(await at('agent-fixed').getAttribute('data-agent'), 'ledger')
  define('lantern', PURPOSE)
  assert.deepEqual(errors, [])
  await app.close()

  // ---- the Default row of a new chat names the setting's agent ------------------------------------
  await relaunch()
  // The reads the composer's pickers send, in the order the main process receives them.
  await app.evaluate(({ ipcMain }) => {
    const bridge = ipcMain._invokeHandlers.get('bravebot:request')
    globalThis.pickerReads = []
    ipcMain.removeHandler('bravebot:request')
    ipcMain.handle('bravebot:request', (event, method, params) => {
      if (method === 'session.agent' || method === 'session.variant') globalThis.pickerReads.push({ method, session: params?.session })
      return bridge(event, method, params)
    })
  })
  const pickerReads = () => app.evaluate(() => globalThis.pickerReads)
  await newChat()
  await agentIs('lantern')
  const projectReads = await pickerReads()
  assert.ok(projectReads.some(({ method }) => method === 'session.agent'), "a project chat's agent control reads its agent")
  await trigger().click()
  await page.locator('[data-test="agent-default"]').waitFor()
  assert.match(await page.locator('[data-test="agent-default"]').innerText(), /Default\s+lantern, from the agent setting/)
  await shoot('setting')
  await page.keyboard.press('Escape')

  // ---- a bot's chat has no control, before its first turn or after it ------------------------------
  await page.evaluate(() => window.bravebot.writeBot({ name: 'Harbour', purpose: 'Answer every message.' }))
  await page.reload()
  const answerTrust = () => answered(1000)
  await page.locator('[data-test="sidebar-tabs"] [role="option"]').nth(1).click()
  await answerTrust()
  const control = page.locator('.composer .agent-picker')
  // The variant picker is drawn beside the agent control and after it, and reads when it is drawn and
  // when a turn starts and ends, as the agent control does. Once its reads have arrived, a read by an
  // agent control would have arrived before them.
  const shownReads = async () => {
    const shown = await page.locator('main.transcript').getAttribute('data-drop-session')
    if (projectReads.some(({ session }) => session === shown)) return []
    return (await pickerReads()).filter(({ session }) => session === shown).map(({ method }) => method)
  }
  const variants = (methods) => methods.filter((method) => method === 'session.variant').length
  const inBotChat = async (when, wanted) => {
    await page.locator(COMPOSER_INPUT).waitFor()
    const deadline = Date.now() + 10000
    let methods = await shownReads()
    while (variants(methods) < wanted) {
      assert.ok(Date.now() < deadline, `the variant picker did not read ${wanted} time(s) ${when}: ${methods}`)
      await page.waitForTimeout(50)
      methods = await shownReads()
    }
    assert.ok(!methods.includes('session.agent'), `a bot's chat reads no agent ${when}: ${methods}`)
    assert.equal(await control.count(), 0, `a bot's chat has no agent control ${when}`)
  }
  await page.locator('.bot').filter({ has: page.locator('.bot-name:text-is("Harbour")') }).locator(BOT_OPEN_BUTTON).click()
  await answerTrust()
  await inBotChat('before its first turn', 1)
  const beforeTurn = variants(await shownReads())
  await send('Hello Harbour')
  await inBotChat('after its first turn', beforeTurn + 2)
  await shoot('bot-chat')
  assert.deepEqual(errors, [])
  console.log(`PASS: the composer listed Default and the definitions, refused a name that is gone, ran two turns under the picked agent, drew it fixed after the first, and named the setting's agent on Default. Screenshots in ${SHOTS_DIR}/agent-picker-*.png`)
} catch (error) {
  if (page) await page.screenshot({ path: join(SHOTS_DIR, 'agent-picker-failure.png') }).catch(() => undefined)
  throw error
} finally {
  await app?.close().catch(() => undefined)
  await new Promise((resolve) => service.close(resolve))
  rmSync(root, { recursive: true, force: true })
}
