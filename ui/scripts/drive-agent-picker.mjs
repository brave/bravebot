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
  const refused = page.locator('[data-test="agent-refused"]')
  await refused.waitFor()
  assert.match(await refused.innerText(), /^there is no definition called ledger/, 'the bridge’s sentence, with no code in front of it')
  await agentIs('')
  await shoot('refused')

  // ---- a pick runs every turn, and is fixed after the first --------------------------------------
  await trigger().click()
  await option('lantern').click()
  await agentIs('lantern')
  await refused.waitFor({ state: 'detached' })
  await shoot('picked')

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
  await shoot('fixed')
  assert.deepEqual(errors, [])
  await app.close()

  // ---- the Default row of a new chat names the setting's agent ------------------------------------
  const settingsFile = join(home, '.bravebot/settings.json')
  writeFileSync(settingsFile, JSON.stringify({ ...JSON.parse(readFileSync(settingsFile, 'utf8')), agent: 'lantern' }))
  ;({ app, page, errors } = await launchWorld({ profile, env, viewport: { width: 1440, height: 900 } }))
  await page.getByRole('button', { name: 'New chat', exact: true }).first().click()
  const question = trustQuestion(page)
  await question.waitFor({ timeout: 2000 }).catch(() => undefined)
  if (await question.isVisible()) {
    await approveTrust(question)
    await question.waitFor({ state: 'hidden' })
  }
  await agentIs('lantern')
  await trigger().click()
  await page.locator('[data-test="agent-default"]').waitFor()
  assert.match(await page.locator('[data-test="agent-default"]').innerText(), /Default\s+lantern, from the agent setting/)
  await shoot('setting')
  await page.keyboard.press('Escape')

  // ---- a bot's chat has no control, before its first turn or after it ------------------------------
  await page.evaluate(() => window.bravebot.writeBot({ name: 'Harbour', purpose: 'Answer every message.' }))
  await page.reload()
  const answerTrust = async () => {
    await question.waitFor({ timeout: 1000 }).catch(() => undefined)
    if (!(await question.isVisible())) return
    await approveTrust(question)
    await question.waitFor({ state: 'hidden' })
  }
  await page.locator('[data-test="sidebar-tabs"] [role="option"]').nth(1).click()
  await answerTrust()
  await page.locator('.bot').filter({ has: page.locator('.bot-name:text-is("Harbour")') }).locator(BOT_OPEN_BUTTON).click()
  await answerTrust()
  const control = page.locator('.composer .agent-picker')
  const inBotChat = async (when) => {
    await page.locator(COMPOSER_INPUT).waitFor()
    await page.waitForTimeout(1000)
    assert.equal(await control.count(), 0, `a bot's chat has no agent control ${when}`)
  }
  await inBotChat('before its first turn')
  await send('Hello Harbour')
  await inBotChat('after its first turn')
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
