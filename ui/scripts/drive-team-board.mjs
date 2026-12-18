// Run after building the UI. Cover legacy events before exercising ordered interactive boards.
import { reviewBoard } from './team-board-review.mjs'
import assert from 'node:assert/strict'
import { mkdirSync } from 'node:fs'
import { join } from 'node:path'
import { eventsFor, installBridge, makeProfile } from './acceptance-fixture.mjs'
import { launchMocked } from './drive-mock.mjs'
import { COMPOSER_NAME, SHOTS_DIR } from './drive-support.mjs'

mkdirSync(SHOTS_DIR, { recursive: true })
const { profile, directory, state } = makeProfile()
const { app, page, errors } = await launchMocked({
  profile, env: { BRAVEBOT_HOME: state }, x11: true, viewport: { width: 1280, height: 820 },
})
const longId = 'x'.repeat(64)
const rows = {
  waiting: [
    { id: longId, delegate: null, elapsedMillis: 0, waiting: { unfinished: ['root'], blockedBy: ['root'] } },
    { id: 'ready', delegate: null, elapsedMillis: 0, waiting: 'slot' },
  ],
  failed: [{ id: 'root', delegate: 'd7', elapsedMillis: 1234, waiting: null }],
}
const snapshot = {
  groups: ['waiting', 'running', 'finished', 'failed', 'stopped'].map(status => ({
    status, tasks: rows[status] ?? [], count: rows[status]?.length ?? 0,
  })),
}
try {
  await installBridge(app, { directory })
  const { emit } = eventsFor(app)
  await page.reload()
  const first = page.locator('.session').filter({ hasText: 'Review the sample project' }).first()
  await first.click()
  await page.getByRole('textbox', { name: COMPOSER_NAME }).waitFor()
  if (!await page.locator('.app.right-folded').count()) {
    await page.getByRole('button', { name: 'Context panel', exact: true }).click()
  }
  await page.locator('.app.right-folded').waitFor()
  const trigger = page.locator('[data-test="team-board-open"]')
  const board = page.locator('[data-test="team-board"]')
  assert.equal(await trigger.count(), 0)
  const composer = page.getByRole('textbox', { name: COMPOSER_NAME })
  await composer.focus()
  await emit('board', snapshot)
  await board.getByText('Blocked by root').waitFor()
  await page.locator('.app:not(.right-folded) #context-column [data-test="team-board"]').waitFor()
  assert.equal(await page.getByRole('dialog').count(), 0)
  assert.ok(await composer.evaluate(field => field.matches(':focus')), 'auto-open must preserve composer focus')
  assert.ok(await trigger.evaluate(el => el.closest('.head-row').scrollWidth <= el.closest('.head-row').clientWidth + 1))
  assert.equal(await board.locator('li').count(), 3)
  assert.ok(await board.getByText('Ready for next turn').isVisible())
  await page.locator('#context-column').evaluate(node => { node.style.setProperty('--col-right-open', '240px'); node.style.width = '240px' })
  for (const theme of ['light', 'dark']) {
    await page.evaluate(theme => document.documentElement.setAttribute('data-theme', theme), theme)
    await board.getByText(longId).waitFor()
    assert.ok(await board.evaluate(node => node.scrollWidth <= node.clientWidth))
    await page.screenshot({ path: join(SHOTS_DIR, 'team-board-' + theme + '.png') })
  }
  await board.locator('[data-test="team-board-back"] button').focus()
  await page.keyboard.press('Escape')
  await board.waitFor({ state: 'hidden' })
  await page.locator('.app.right-folded').waitFor()
  assert.ok(await trigger.locator('button').evaluate(button => button.matches(':focus')))
  await emit('board', snapshot)
  await trigger.waitFor()
  assert.equal(await board.count(), 0, 'an update must not reopen a dismissed board')
  await page.locator('.session').filter({ hasText: 'Plan the next iteration' }).first().click()
  await trigger.waitFor({ state: 'hidden' })
  await first.click()
  await page.setViewportSize({ width: 960, height: 720 })
  await emit('turn.started', { turn: 4 })
  await emit('tool.started', { call: 22, verb: 'Team', boardOperation: 'status', target: '', shownTarget: '', shownFile: '', note: null, why: 'Check progress', changes: [], failed: false, untrusted: false })
  await page.locator('.tool.running').waitFor()
  assert.equal(await page.getByRole('dialog').count(), 0)
  await trigger.click()
  await page.getByRole('dialog').waitFor()
  await board.waitFor()
  await page.getByRole('button', { name: 'Done', exact: true }).click()
  await board.waitFor({ state: 'hidden' })
  assert.equal(await app.evaluate(() => globalThis.ux.sent.length), 0)
  assert.deepEqual(errors, [])
} finally {
  await app.close()
}
await reviewBoard()
