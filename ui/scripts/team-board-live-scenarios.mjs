// Tests against the real Rust bridge. The saved fixtures give each action a precise
// starting point without teaching the model stub how to induce failures.
import assert from 'node:assert/strict'
import { randomUUID } from 'node:crypto'
import { existsSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { bridge, launchWorld, makeWorld, startModelService } from './drive-world.mjs'
import { COMPOSER_IDLE, COMPOSER_INPUT, COMPOSER_SEND, SHOTS_DIR } from './drive-support.mjs'

const title = key => 'Board check ' + key
const followUp = 'What did we verify?'
const gate = { producer: 'build', reviewer: 'check', protected: ['ship'] }
const task = (id, status = 'waiting', dependencies = []) => ({
  id, title: id, kind: 'reader', dependencies, status,
  ...(status === 'finished' ? { attempt: 1, report: 'Verified.' } : {}),
})
const retry = [task('build', 'failed'), task('check', 'waiting', ['build'])]
const approval = [task('build', 'finished'), task('check', 'finished', ['build']), task('ship', 'waiting', ['check'])]
const cases = {
  retry, unrelated: retry, resume: [task('build'), task('check')],
  accept: approval, decline: approval, skip: approval, interrupt: approval,
}
const read = path => JSON.parse(readFileSync(path, 'utf8'))
const internal = /Report the outcome of the (?:released board tasks|board retry)/
const barrier = () => {
  let release
  const wait = new Promise(resolve => { release = resolve })
  return { wait, release }
}

// Let the bridge create all the metadata and trust map, then change just the saved
// graph in each closed, disposable record. No active session file is ever edited.
async function seed(world) {
  const rpc = bridge(world.env)
  const records = {}
  const stores = join(world.home, '.bravebot/sessions')
  try {
    for (const [key, rows] of Object.entries(cases)) {
      const { session } = await rpc.call('session.new', { directory: world.project })
      await rpc.call('trust.reply', { session, trusted: true }).catch(error => {
        if (!/no_such_request/.test(error.message)) throw error
      })
      await rpc.call('turn.send', { session, prompt: title(key), messageId: randomUUID() })
      const ended = await rpc.event(event => event.session === session && /^turn\.(done|error)$/.test(event.event))
      assert.equal(ended.event, 'turn.done', JSON.stringify(ended))
      await rpc.call('session.close', { session })
      const id = ended.data.id
      const path = readdirSync(stores).map(folder => join(stores, folder, id + '.json')).find(existsSync)
      assert.ok(path, 'missing seed session ' + key)
      const record = read(path)
      record.conversation.board = rows.map(row => ({ ...row, instruction: 'Run probe-' + key + '-' + row.id }))
      record.conversation.board[0].board_target = key === 'resume' ? 0 : 2
      record.conversation.board_revision = 1
      if (rows === approval) record.conversation.acceptance = gate
      writeFileSync(path, JSON.stringify(record))
      records[key] = { id, path }
    }
  } finally {
    await rpc.close()
  }
  return records
}

// Interrupt the real worker while the accepted delegate is blocked at loopback.
// A live target edit need not be on disk yet. Restore exactly the saved checkpoint.
async function interrupt(world, record, blocked) {
  const params = { directory: world.project, id: record.id }
  let rpc = bridge(world.env)
  try {
    const { session } = await rpc.call('session.open', params)
    await rpc.call('turn.send', { session, prompt: 'Continue review', messageId: randomUUID() })
    const ask = await rpc.event(message => message.event === 'ask.request')
    assert.equal(ask.data.teamAcceptance, true)
    await rpc.call('ask.reply', { session, request: ask.data.request, answers: [{ chosen: [0] }] })
    const started = await rpc.event(message => message.event === 'board' &&
      message.data.groups.some(group => group.status === 'running' && group.tasks.some(task => task.id === 'ship')))
    const { boardId, sequence } = started.data
    const held = await rpc.call('board.setTarget', { session, boardId, sequence, target: 0, runReady: false })
    assert.equal(held.board.target, 0)
    assert.equal(held.persisted, null)
  } finally {
    await rpc.close()
    blocked.release()
  }
  const saved = read(record.path).conversation
  assert.deepEqual(saved.acceptance.decision, { state: 'accepted', producer_attempt: 1, reviewer_attempt: 1 })
  assert.equal(saved.board[2].status, 'running')
  rpc = bridge(world.env)
  try {
    const { board } = await rpc.call('session.open', params)
    assert.equal(board.target, saved.board[0].board_target)
    const ship = board.groups.find(group => group.status === 'waiting').tasks.find(task => task.id === 'ship')
    assert.equal(ship.requiresAcceptance, false)
    assert.deepEqual(ship.dependencies, ['check'])
  } finally {
    await rpc.close()
  }
}

async function checkHistory(world, records) {
  const rpc = bridge(world.env)
  try {
    for (const [key, label] of [['retry', 'Retried build'], ['resume', 'Resumed ready tasks']]) {
      const opened = await rpc.call('session.open', { directory: world.project, id: records[key].id })
      assert.doesNotMatch(JSON.stringify([opened.said, opened.rewind]), internal)
      assert.equal(opened.said.find(row => row.kind === 'board_action')?.text, label)
      assert.ok(opened.rewind.some(point => point.text === label && point.prompt == null))
      if (key === 'resume') {
        const user = opened.said.find(row => row.kind === 'user' && row.text === followUp)
        assert.equal(user?.prompt, 1, 'a board action must not take a prompt number')
        const fork = await rpc.call('session.fork', { session: opened.session, prompt: user.prompt, text: user.text })
        assert.equal(fork.prefill, followUp)
        assert.equal(fork.said.find(row => row.kind === 'board_action')?.text, label)
        assert.equal(fork.board, null)
        await rpc.call('session.close', { session: fork.session })
      }
      await rpc.call('session.close', { session: opened.session })
    }
  } finally {
    await rpc.close()
  }
}

export async function runLiveScenarios() {
  mkdirSync(SHOTS_DIR, { recursive: true })
  const starts = []
  const running = barrier()
  const interrupted = barrier()
  const { service, rounds } = await startModelService(async ({ body }) => {
    const match = body.match(/Run probe-([a-z]+)-([a-z]+)/)
    if (match?.[1] === 'interrupt') {
      await interrupted.wait
    } else if (match) {
      starts.push(match[1] + '/' + match[2])
      if (match[1] === 'resume') await running.wait
    }
    return { content: 'Review complete.' }
  })
  const baseURL = 'http://127.0.0.1:' + service.address().port + '/v1'
  const world = makeWorld('bravebot-board-cases-', { service, settings: {
    swarm: true, provider: { local: { options: { baseURL }, models: { test: {}, alternate: {} } } },
  } })
  let app, page, errors
  const wide = { width: 1440, height: 900 }
  const at = name => page.locator('[data-test="' + name + '"]')
  const board = () => at('team-board')
  const shoot = name => page.screenshot({ path: join(SHOTS_DIR, 'team-board-live-' + name + '.png'), animations: 'disabled' })
  async function open(key) {
    console.log('Opening ' + key)
    const row = page.locator('.session-row').filter({ hasText: title(key) })
    await row.locator('button.session').click()
    await row.and(page.locator('.current')).waitFor()
    await page.locator(COMPOSER_IDLE).waitFor()
  }
  async function openBoard() {
    await at('team-board-open').click()
    await board().waitFor()
  }
  async function selectModel(model = 'alternate') {
    await page.locator('.model-trigger').click()
    await page.locator('.model-popover [role="option"][value="local/' + model + '"]').click()
    await page.keyboard.press('Escape')
    await page.locator('.model-current').filter({ hasText: model }).waitFor()
  }
  async function idle() {
    await page.locator(COMPOSER_IDLE).waitFor()
    await page.getByRole('button', { name: 'Stop', exact: true }).waitFor({ state: 'hidden' })
  }
  async function done(label) {
    await board().getByText('All tasks finished', { exact: true }).waitFor()
    await idle()
    const report = JSON.parse(rounds.at(-1))
    assert.equal(report.model, 'alternate')
    assert.equal(report.tools, undefined)
    assert.match(JSON.stringify(report.messages), internal)
    await at('board-activity').filter({ hasText: label }).waitFor()
    assert.doesNotMatch(await page.locator('.entries').innerText(), internal)
    await at('team-board-back').click()
  }
  try {
    const records = await seed(world)
    await interrupt(world, records.interrupt, interrupted)
    const calls = rounds.length
    ;({ app, page, errors } = await launchWorld({ ...world, viewport: wide, linuxArgs: ['--disable-gpu'] }))
    await open('retry')
    await selectModel()
    await openBoard()
    await at('board-retry').click()
    await at('board-retry-review').getByText('check', { exact: true }).waitFor()
    await shoot('retry')
    await board().getByRole('button', { name: 'Cancel', exact: true }).click()
    await at('board-retry-review').waitFor({ state: 'hidden' })
    assert.equal(rounds.length, calls, 'cancelling a preview started a request')
    await at('board-retry').click()
    await at('board-confirm-retry').click()
    await done('Retried build')
    assert.deepEqual(starts, ['retry/build', 'retry/check'])

    await open('unrelated')
    await openBoard()
    await at('board-retry').waitFor()
    assert.equal(read(records.unrelated.path).conversation.board[0].status, 'failed')
    await at('team-board-back').click()

    await open('resume')
    await selectModel()
    await openBoard()
    const selected = '[data-board-task="build"]'
    await board().locator(selected).click()
    // The selected task must survive the mount change in both directions.
    for (const size of [wide, { width: 980, height: 810 }, wide]) {
      await page.setViewportSize(size)
      const dialog = page.getByRole('dialog').filter({ has: board() })
      await dialog.waitFor({ state: size === wide ? 'hidden' : 'visible' })
      await board().locator(selected + '[aria-expanded="true"]').waitFor()
      if (size !== wide) await shoot('compact')
    }
    await at('board-hold').click()
    await at('board-target-input').locator('input').fill('1')
    await at('board-apply').click()
    await board().locator('[data-status="running"] [data-board-task="build"]').waitFor()
    await at('board-edit-target').click()
    await at('board-target-input').locator('input').fill('2')
    await at('board-apply').click()
    await board().locator('[data-status="running"] [data-board-task="check"]').waitFor()
    await shoot('raised')
    running.release()
    await done('Resumed ready tasks')
    assert.deepEqual(starts.slice(2).sort(), ['resume/build', 'resume/check'])

    for (const body of rounds.slice(calls)) {
      assert.equal(JSON.parse(body).model, 'alternate', 'the selected model applies to delegates and reports')
    }

    await selectModel('test')
    await page.locator(COMPOSER_INPUT).fill(followUp)
    await page.locator(COMPOSER_SEND).click()
    await page.locator('.entries').getByText(followUp, { exact: true }).waitFor()
    await idle()
    assert.equal(JSON.parse(rounds.at(-1)).model, 'test')

    for (const key of ['decline', 'skip', 'accept']) {
      await open(key)
      await openBoard()
      await page.locator(COMPOSER_INPUT).fill('Continue review')
      await page.locator(COMPOSER_SEND).click()
      await at('board-question').click()
      const ask = page.locator('.confirm.ask').filter({ has: page.locator('.ask-question') })
      assert.equal(await ask.locator('.typed').count(), 0)
      if (key === 'skip') {
        await ask.getByRole('button', { name: 'Leave unanswered', exact: true }).click()
      } else {
        await ask.locator('.choice').nth(key === 'accept' ? 0 : 1).click()
        if (key === 'accept') await shoot('acceptance')
        await ask.getByRole('button', { name: 'Answer', exact: true }).click()
      }
      await ask.waitFor({ state: 'hidden' })
      await idle()
      const saved = read(records[key].path).conversation
      assert.equal(saved.acceptance.decision?.state, { accept: 'accepted', decline: 'rejected' }[key])
      assert.equal(saved.board[2].status, key === 'accept' ? 'finished' : 'waiting')
      await at('team-board-back').click()
    }
    assert.deepEqual(starts.slice(4), ['accept/ship'])
    assert.deepEqual(errors, [])
    await app.close()
    app = undefined
    await checkHistory(world, records)
    console.log('Real board scenarios passed retry, isolation, model, layout, target, approval and recovery checks.')
  } catch (error) {
    await shoot('scenario-failure').catch(() => {})
    console.error({ starts, errors, rounds: rounds.length })
    throw error
  } finally {
    running.release()
    interrupted.release()
    await app?.close().catch(() => {})
    service.close()
    rmSync(world.root, { recursive: true, force: true })
  }
}
