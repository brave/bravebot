// A real desktop and bravebot-rpc, with both planner and delegates served on loopback.
// Run after building the debug bridge and Electron app, from ui/. No account is used.
import assert from 'node:assert/strict'
import { mkdirSync, rmSync } from 'node:fs'
import { join } from 'node:path'
import { runLiveScenarios } from './team-board-live-scenarios.mjs'
import { launchWorld, makeWorld, openProject, startModelService } from './drive-world.mjs'
import { approveTrust, COMPOSER_IDLE, COMPOSER_INPUT, COMPOSER_SEND, SHOTS_DIR, trustQuestion } from './drive-support.mjs'

const prompt = 'Review the release notes and check the links.'
const tasks = [
  { id: 'read-notes', kind: 'reader', title: 'Read notes', instruction: 'Review the changelog for new features.' },
  { id: 'check-links', kind: 'reader', title: 'Check links', instruction: 'Verify the changelog links.', dependencies: ['read-notes'] },
]
let loaded = false
let declared = false
let introduced = false
let finishReading
const reading = new Promise(resolve => { finishReading = resolve })
const delegates = []
let probe
// Reproduce the failed append from a planner confusing an update with a read.
// Each explanation and guessed revision differs. The fourth request either
// corrects the mistake or keeps repeating it to exercise the turn limit.
function probeBoard(body) {
  const tools = JSON.parse(body).tools
  if (tools && !tools.some(tool => tool.function.name === 'team_board') && !probe.loaded) {
    probe.loaded = true
    return { tool: { name: 'load_tool', arguments: { name: 'team_board', why: 'Check the review board.' } } }
  }
  if (probe.attempts < (probe.correct ? 3 : 4)) {
    const why = ['Check the review progress.', 'Check which tasks have finished.', 'Look for pending work.', 'Check again.']
    return { tool: { name: 'team_board', arguments: { why: why[probe.attempts], expected_revision: ++probe.attempts, tasks: [] } } }
  }
  if (probe.correct && !probe.read) {
    probe.read = true
    return { tool: { name: 'team_board', arguments: { action: 'status', why: 'Verify the two review tasks.' } } }
  }
  probe.result = body
  return { content: probe.correct ? 'Both tasks are complete. No new tasks were added.' : 'The board update was refused. No new work started.' }
}
const { service, rounds } = await startModelService(async ({ body, messages }) => {
  if (probe) return probeBoard(body)
  const planner = messages.some(message => message.role === 'user' && JSON.stringify(message.content).includes(prompt))
  if (planner && !declared) {
    const offered = JSON.parse(body).tools?.map(tool => tool.function.name) ?? []
    if (!offered.includes('team_board') && offered.includes('load_tool') && !loaded) {
      loaded = true
      return { tool: { name: 'load_tool', arguments: { name: 'team_board', why: 'Run two dependent reviews.' } } }
    }
    declared = true
    return { tool: { name: 'team_board', arguments: { tasks } } }
  }
  if (!planner && body.includes(tasks[0].instruction)) {
    delegates.push(tasks[0].id)
    await reading
    return { content: 'The changelog describes two new features.' }
  }
  if (!planner && body.includes(tasks[1].instruction)) {
    delegates.push(tasks[1].id)
    return { content: 'All of the links are valid.' }
  }
  if (delegates.length === 2) return { content: 'Both checks finished.' }
  if (introduced) return { content: 'The notes describe two new features. The link check is on hold.' }
  introduced = true
  return { content: 'I started a review of the release notes.' }
})

const { root, project, profile, env } = makeWorld('bravebot-board-', { service, settings: { swarm: true } })
mkdirSync(SHOTS_DIR, { recursive: true })
let app, page, errors
const launch = async () => {
  ;({ app, page, errors } = await launchWorld({ profile, env, linuxArgs: ['--disable-gpu'], viewport: { width: 1440, height: 900 } }))
}
const at = name => page.locator(`[data-test="${name}"]`)
const board = () => at('team-board')
const shoot = name => page.screenshot({ path: join(SHOTS_DIR, `team-board-live-${name}.png`), animations: 'disabled' })
const idle = async () => {
  await page.locator(COMPOSER_IDLE).waitFor()
  await page.getByRole('button', { name: 'Stop', exact: true }).waitFor({ state: 'hidden' })
}
try {
  await launch()
  await openProject(page, app, project)
  if (!await page.locator('.app.right-folded').count()) {
    await page.getByRole('button', { name: 'Context panel', exact: true }).click()
  }
  await page.locator('.app.right-folded').waitFor()
  await page.locator(COMPOSER_INPUT).fill(prompt)
  await page.locator(COMPOSER_SEND).click()
  await page.locator('#context-column [data-test="team-board"]').waitFor()
  assert.equal(await page.getByRole('dialog').count(), 0)
  await board().locator('[data-status="running"] [data-board-task="read-notes"]').waitFor()
  await page.mouse.move(2, 2)
  await page.waitForTimeout(400)
  await shoot('automatic')
  await board().locator('[data-status="waiting"] [data-board-task="check-links"]').click()
  await board().getByText('Waiting for read-notes', { exact: true }).waitFor()
  await shoot('running')

  // Leave the first delegate in flight until we know the hold reached the driver.
  await at('board-hold').click()
  await at('board-hold').filter({ hasText: 'Resume' }).waitFor()
  finishReading()
  await board().getByText('New starts on hold', { exact: true }).waitFor()
  await idle()
  assert.deepEqual(delegates, ['read-notes'])
  await shoot('held')

  await at('board-hold').click()
  await at('board-apply').filter({ hasText: 'Apply and run ready tasks' }).waitFor()
  await at('board-apply').click()
  await board().getByText('All tasks finished', { exact: true }).waitFor()
  await idle()
  assert.deepEqual(delegates, tasks.map(task => task.id))
  assert.equal(JSON.parse(rounds.at(-1)).tools, undefined, 'the release report offers no tools')
  assert.deepEqual(errors, [])
  await app.close()
  app = undefined

  // Relaunch with the same disposable profile. This reads the saved record in a new bridge.
  const calls = rounds.length
  await launch()
  await page.locator('.session').first().click()
  const asked = trustQuestion(page)
  await asked.waitFor({ timeout: 1500 }).catch(() => undefined)
  if (await asked.isVisible()) await approveTrust(asked)
  await at('team-board-open').click()
  await board().getByText('All tasks finished', { exact: true }).waitFor()
  const finished = board().locator('[data-status="finished"]')
  await finished.locator('.panel-title').click()
  await finished.locator('[data-board-task="check-links"]').click()
  await finished.locator('.board-detail').getByRole('button', { name: 'read-notes' }).waitFor()
  assert.equal(await finished.locator('[data-board-task]').count(), 2)
  assert.equal(rounds.length, calls, 'opening a board starts no turn')
  assert.deepEqual(errors, [])
  await at('board-activity').filter({ hasText: 'Resumed ready tasks' }).waitFor()
  assert.doesNotMatch(await page.locator('.entries').innerText(), /Report the outcome of the released board tasks/)
  await shoot('reopened')
  await at('team-board-back').click()
  await board().waitFor({ state: 'hidden' })
  console.log('Team board passed live hold, drain, release and persisted dependency checks.')

  for (const correct of [true, false]) {
    probe = { correct, attempts: 0 }
    await page.locator(COMPOSER_INPUT).fill(correct ? 'Check the status of both reviews.' : 'Check for any remaining tasks.')
    await page.locator(COMPOSER_SEND).click()
    await page.getByText(correct ? 'Both tasks are complete. No new tasks were added.' : 'The board update was refused. No new work started.', { exact: true }).waitFor()
    await idle()
    assert.match(probe.result, /repetition limit reached/)
    assert.match(probe.result, /no new tasks were supplied/)
    const run = at('tool-run').last()
    const notice = run.locator('[data-test="board-notice"]')
    await page.locator('#context-column [data-test="team-board"]').waitFor()
    const fold = run.locator('summary:not(.board-notice > summary)')
    await page.waitForFunction(() => ![...document.querySelectorAll('.tool-run')].at(-1)?.classList.contains('open'))
    await fold.click()
    await notice.waitFor()
    await page.waitForTimeout(400)
    assert.equal(await notice.count(), 1)
    assert.equal(await notice.locator('li').count(), correct ? 3 : 4)
    if (correct) await finished.locator('.panel-title').click()
    await finished.locator('[data-board-task="check-links"]').waitFor()
    assert.equal(await finished.locator('[data-board-task]').count(), 2)
    if (correct) {
      assert.match(probe.result, /Board revision 1, target \d+\. 2 of 2 finished\. read-notes=finished, check-links=finished/)
      await at('board-check').getByText('2 of 2 finished', { exact: true }).waitFor()
      await page.mouse.move(2, 2)
      await page.waitForTimeout(350)
      await shoot('status')
      await notice.locator('summary').focus()
      await page.keyboard.press('Enter')
      await notice.locator('li').last().waitFor()
      await notice.scrollIntoViewIfNeeded()
      await page.waitForTimeout(350)
      await shoot('attempts')
    } else {
      assert.equal(JSON.parse(probe.result).tools, undefined, 'persistent repeats lead to a tool-free report')
      assert.match(probe.result, /Further calls are paused/)
    }
  }
  assert.deepEqual(errors, [])
  console.log('Team board passed recovery, read-only status, grouped attempts and persistent repeat checks.')
} catch (error) {
  await shoot('failure').catch(() => {})
  console.error({ rounds: rounds.length, loaded, declared, delegates, errors })
  throw error
} finally {
  finishReading()
  await app?.close().catch(() => {})
  service.close()
  rmSync(root, { recursive: true, force: true })
}

await runLiveScenarios()
