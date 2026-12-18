// Exercise interactive states that are difficult to stop on with a live model.
// The companion live driver covers persistence and the real scheduler.
import assert from 'node:assert/strict'
import { mkdirSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { eventsFor, installBridge, makeProfile } from './acceptance-fixture.mjs'
import { launchMocked } from './drive-mock.mjs'
import { COMPOSER_NAME, SHOTS_DIR } from './drive-support.mjs'

const review = {
  title: 'Desktop sign-in review',
  project: 'bravebot',
  affected: ['compare-results', 'review-fix', 'draft-summary'],
  said: [
    { kind: 'user', text: 'Review the desktop sign-in changes with a team. Look for regressions in the browser handoff and session restore. Ask me before making any changes.' },
    { kind: 'assistant', text: 'I’ve mapped the sign-in flow from the browser callback to the first authenticated request.\n\n### Review plan\n\n- **Browser handoff** — check cancellation and duplicate callbacks.\n- **Session restore** — check what happens when the saved token expires.\n- **Desktop UI** — verify that the window returns to the right conversation.\n\nI’ll compare the findings before proposing a fix. You can follow each task on the team board.' },
  ],
}
const task = (id, n, seconds, dependencies = []) => ({ id, delegate: 'd' + n, elapsedMillis: seconds * 1000, waiting: null, dependencies })
const waiting = (id, dependencies, blockedBy = []) => ({ id, delegate: null, elapsedMillis: 0, dependencies,
  waiting: dependencies.length ? { unfinished: dependencies, blockedBy } : 'slot' })
const finished = [task('map-sign-in', 1, 14), task('inspect-ui', 2, 32, ['map-sign-in'])]
const active = [task('trace-callback', 3, 23, ['map-sign-in']), task('restore-session', 4, 18, ['map-sign-in'])]
const blocked = {
  finished: [...finished, active[0]],
  failed: [{ ...active[1], retryEligible: true, previous: ['stopped'] }],
  waiting: [
    waiting('compare-results', ['restore-session'], ['restore-session']),
    waiting('review-fix', ['compare-results'], ['compare-results']),
    waiting('draft-summary', ['review-fix'], ['review-fix']),
  ],
}
export async function reviewBoard() {
  const { profile, directory: base, state } = makeProfile({ conversations: [] })
  const directory = join(base, review.project)
  mkdirSync(directory)
  writeFileSync(join(state, 'bots.json'), JSON.stringify({ bots: [] }))
  writeFileSync(join(profile, 'bravebot-ui.json'), JSON.stringify({ recents: [directory] }))
  const { app, page, errors } = await launchMocked({
    profile, env: { BRAVEBOT_HOME: state }, x11: true, viewport: { width: 1430, height: 905 },
  })
  const at = name => page.locator('[data-test="' + name + '"]')
  const row = id => page.locator('[data-board-task="' + id + '"]')
  const board = at('team-board')
  const shot = async name => {
    await page.mouse.move(2, 2)
    await page.waitForTimeout(350)
    await page.screenshot({ path: join(SHOTS_DIR, 'team-board-' + name + '.png'), animations: 'disabled' })
  }
  let sequence = 0
  const publish = async (rows, extra = {}) => {
    const value = { boardId: 'sign-in', sequence: ++sequence, target: 2, limit: 8, swarm: true, controls: true,
      groups: ['waiting', 'running', 'finished', 'failed', 'stopped'].map(status => ({
        status, tasks: rows[status] ?? [], count: rows[status]?.length ?? 0,
      })), ...extra }
    await app.evaluate((_, value) => {
      globalThis.ux.board = value
      globalThis.ux.emit('board', value)
    }, value)
  }
  try {
    await installBridge(app, { directory, review })
    const { emit } = eventsFor(app)
    await page.reload()
    await page.locator('.session').filter({ hasText: review.title }).first().click()
    await page.getByRole('textbox', { name: COMPOSER_NAME }).waitFor()
    if (await page.locator('.app.right-folded').count()) {
      await page.getByRole('button', { name: 'Context panel', exact: true }).click()
    }
    await at('agents-open').click()
    await at('swarm-guidance').waitFor()
    await shot('guidance')
    await at('agents-done').click()
    await publish(blocked)
    await at('team-board-open').click()
    await row('review-fix').click()
    await board.locator('.board-detail').getByRole('button', { name: 'restore-session' }).waitFor()
    await shot('blocked')
    await board.locator('.board-detail').getByRole('button', { name: 'restore-session' }).click()
    await board.locator('.board-detail').getByRole('button', { name: 'map-sign-in' }).waitFor()
    await at('board-retry').click()
    await at('board-retry-review').waitFor()
    await board.getByRole('button', { name: 'Cancel' }).waitFor()
    await shot('retry')
    await page.keyboard.press('Escape')
    await at('board-retry-review').waitFor({ state: 'hidden' })
    await app.evaluate(() => { globalThis.ux.affected = Array.from({ length: 63 }, (_, n) => 'item-' + n) })
    await at('board-retry').click()
    const confirm = at('board-confirm-retry').locator('button')
    await at('board-retry-review').waitFor()
    await page.waitForFunction(() => document.activeElement?.shadowRoot?.activeElement?.textContent?.includes('Cancel')
      || document.activeElement?.textContent?.includes('Cancel'))
    assert.ok(await confirm.isDisabled())
    await board.locator('.board-affected').press('End')
    await page.waitForFunction(() => document.querySelector('[data-test="board-confirm-retry"]').shadowRoot.querySelector('button').disabled === false)
    await confirm.evaluate(button => { button.click(); button.click() })
    await at('board-retry-review').waitFor({ state: 'hidden' })
    const calls = await app.evaluate(() => globalThis.ux.sent)
    assert.equal(calls.filter(call => call.method === 'board.confirmRetry').length, 1)
    assert.ok(calls.some(call => call.method === 'board.cancelRetry'))
    await app.evaluate(() => { delete globalThis.ux.affected })
    await at('board-retry').click()
    await at('board-retry-review').waitFor()
    await publish(blocked, { target: 0 })
    await at('board-retry-review').waitFor({ state: 'hidden' })
    assert.equal(await at('board-retry').count(), 0)
    await publish(blocked, { swarm: false })
    await board.getByText('Swarm is off', { exact: false }).first().waitFor()
    assert.equal(await at('board-hold').count(), 0)
    await shot('readonly')
    await publish({ finished, waiting: [waiting('restore-session', [])] }, { target: 0 })
    await at('board-hold').click()
    const input = at('board-target-input').locator('input')
    assert.equal(await input.inputValue(), '2')
    await at('board-apply').filter({ hasText: 'Apply and run ready tasks' }).waitFor()
    await shot('resume')
    await page.keyboard.press('Escape')
    await at('board-hold').click()
    await at('board-apply').click()
    await board.getByText(/Applied for now/).waitFor()
    assert.equal(await app.evaluate(() => globalThis.ux.sent.at(-1).runReady), true)
    await app.evaluate(() => { globalThis.ux.loseReply = true })
    await at('board-hold').click()
    await board.getByText(/Could not confirm/).waitFor()
    await board.getByText('New starts on hold', { exact: true }).waitFor()
    assert.equal(await app.evaluate(() => globalThis.ux.sent.filter(call => call.method === 'board.setTarget').length), 2)
    await at('team-board-back').click()
    await board.waitFor({ state: 'hidden' })
    sequence += 2
    await emit('turn.started', { turn: 2 })
    const progress = { finished, running: active, waiting: [waiting('compare-results', ['trace-callback', 'restore-session']),
      waiting('review-fix', ['compare-results']), waiting('draft-summary', ['review-fix'])] }
    await publish(progress)
    await at('team-board-open').click()
    await row('compare-results').click()
    await board.locator('.board-detail').getByRole('button', { name: 'review-fix' }).waitFor()
    await shot('running')
    await at('board-edit-target').click()
    for (const [value, disabled] of [['65', true], ['64', false], ['0', false], ['-1', true], ['1', false]]) {
      await input.fill(value)
      assert.equal(await at('board-apply').locator('button').isDisabled(), disabled, value)
    }
    await page.keyboard.press('Escape')
    const gate = { ...waiting('review-fix', []), waiting: { unfinished: [], blockedBy: [] }, requiresAcceptance: true }
    await publish({ finished: [...finished, ...active, task('compare-results', 5, 11)], waiting: [gate, waiting('draft-summary', ['review-fix'])] })
    await emit('ask.request', { request: 27, teamAcceptance: true, prompts: [
      { header: 'Team review', question: 'Accept the review and release review-fix?', rows: [
        { index: 0, label: 'Accept', detail: 'Let the team continue.' },
        { index: 1, label: 'Decline', detail: 'Keep the task waiting.' },
      ], multiple: false, key: 'accept', place: null, last: true },
    ] })
    await at('board-question').click()
    await page.locator('.choice:focus').waitFor()
    assert.equal(await page.locator('.ask-question .typed').count(), 0)
    await shot('acceptance')
    await page.locator('.choice').filter({ hasText: 'Decline' }).click()
    await page.getByRole('button', { name: 'Answer', exact: true }).click()
    await at('board-question').waitFor({ state: 'hidden' })
    assert.equal(await app.evaluate(() => globalThis.ux.replies.length), 1)
    await at('team-board-back').click()
    await page.setViewportSize({ width: 980, height: 810 })
    await page.evaluate(() => document.documentElement.setAttribute('data-theme', 'dark'))
    await publish(progress)
    await at('team-board-open').click()
    await page.getByRole('dialog').waitFor()
    await row('trace-callback').click()
    await shot('compact')
    assert.deepEqual(errors, [])
  } catch (error) {
    await shot('diagnostic')
    throw error
  } finally {
    await app.close()
  }
}
