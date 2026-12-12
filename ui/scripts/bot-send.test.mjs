import test from 'node:test'
import assert from 'node:assert/strict'
import { mkdtempSync, rmSync } from 'node:fs'
import { join } from 'node:path'
import { tmpdir } from 'node:os'
import { botRow, fakeBots, loadMain } from './fake-bots.mjs'

const ENTRY = "export { sendBotTurn } from './src/main/bot-send'\nexport { useBotsBridge } from './src/main/bot-store'\n"

function load(profile, file) {
  const main = loadMain(ENTRY, { app: { getPath: () => profile, getAppPath: () => process.cwd(), isPackaged: false } })
  main.useBotsBridge(file.request)
  return main
}

function world(folder, sent) {
  return {
    request: async (method, params) => { sent.push([method, params]); return { accepted: true } },
    folderOf: () => folder,
    adopt() {},
    noteCarry() {},
    carry(_session, params) { return params },
    failure: (error) => ({ code: 'internal', message: String(error) }),
  }
}

test('a folder the bot has not been given, and a works_in error, send no turn', async () => {
  const profile = mkdtempSync(join(tmpdir(), 'bravebot-bot-send-'))
  const home = mkdtempSync(join(tmpdir(), 'bravebot-bot-home-'))
  const file = fakeBots([botRow({ slug: 'custodian', name: 'Custodian', home, definition: 'custodian' })])
  const main = load(profile, file)
  const held = file.rows[0]
  try {
    const denied = []
    const refusal = await main.sendBotTurn(world('/tmp/not-this-bots-folder', denied), 'session-1', held, 'hello', {})
    assert.deepEqual(denied, [])
    assert.equal(refusal.error?.code, 'not_this_bots_folder')

    const failed = []
    main.useBotsBridge(async (method, params) => {
      if (method === 'bot.works_in') throw new Error('the folder check failed')
      return file.request(method, params)
    })
    const broken = await main.sendBotTurn(world(home, failed), 'session-1', held, 'hello', {})
    assert.equal(broken.error.code, 'internal')
    assert.match(broken.error.message, /the folder check failed/)
    assert.deepEqual(failed, [])
  } finally {
    rmSync(profile, { recursive: true, force: true })
    rmSync(home, { recursive: true, force: true })
  }
})

test('a legacy bot is sent under the migrated definition, and only after the migration succeeds', async () => {
  const profile = mkdtempSync(join(tmpdir(), 'bravebot-bot-send-'))
  const home = mkdtempSync(join(tmpdir(), 'bravebot-bot-home-'))
  const file = fakeBots([botRow({ slug: 'custodian', name: 'Custodian', home, definition: null })])
  const main = load(profile, file)
  const held = { ...file.rows[0] }
  const log = []
  main.useBotsBridge(async (method, params) => {
    log.push(method)
    return file.request(method, params)
  })
  try {
    file.refuse = 'the migration was refused'
    const blocked = []
    const refused = await main.sendBotTurn({
      ...world(home, blocked),
      request: async (method, params) => { log.push(method); blocked.push(params); return { accepted: true } },
    }, 'session-1', held, 'hello', {})
    assert.deepEqual(blocked, [])
    assert.equal(log.includes('turn.send'), false)
    assert.equal(refused.error?.code, 'no_definition')
    assert.equal(file.rows.find((row) => row.slug === 'custodian').definition, null)

    log.length = 0
    file.refuse = null
    file.migrateName = 'web-dev-2'
    const sent = []
    const answer = await main.sendBotTurn({
      ...world(home, sent),
      request: async (method, params) => { log.push(method); sent.push(params); return { accepted: true } },
    }, 'session-1', held, 'hello', {})
    assert.equal(answer.ok.accepted, true)
    assert.equal(sent.length, 1)
    assert.equal(sent[0].definition, 'web-dev-2')
    assert.deepEqual(log, ['bot.works_in', 'bot.owes_carry_over', 'bot.migrate', 'turn.send'])
  } finally {
    rmSync(profile, { recursive: true, force: true })
    rmSync(home, { recursive: true, force: true })
  }
})

test('a migration that answers with a definition that is not a slug sends no turn', async () => {
  const profile = mkdtempSync(join(tmpdir(), 'bravebot-bot-send-'))
  const home = mkdtempSync(join(tmpdir(), 'bravebot-bot-home-'))
  const file = fakeBots([botRow({ slug: 'custodian', name: 'Custodian', home, definition: null })])
  const main = load(profile, file)
  const held = { ...file.rows[0] }
  const log = []
  const sent = []
  main.useBotsBridge(async (method, params) => {
    log.push(method)
    if (method === 'bot.migrate') {
      const row = file.rows.find((each) => each.slug === params.slug)
      return { bot: { ...row, definition: '../x' } }
    }
    return file.request(method, params)
  })
  try {
    const answer = await main.sendBotTurn({
      ...world(home, sent),
      request: async (method, params) => { log.push(method); sent.push(params); return { accepted: true } },
    }, 'session-1', held, 'hello', {})
    assert.ok(answer.error)
    assert.equal(log.includes('turn.send'), false)
    assert.equal(log.includes('bot.migrate'), true)
    assert.equal(file.rows.find((row) => row.slug === 'custodian').definition, null)
  } finally {
    rmSync(profile, { recursive: true, force: true })
    rmSync(home, { recursive: true, force: true })
  }
})

test('a missing bridge sends no turn', async () => {
  const profile = mkdtempSync(join(tmpdir(), 'bravebot-bot-send-'))
  const home = mkdtempSync(join(tmpdir(), 'bravebot-bot-home-'))
  const file = fakeBots([botRow({ slug: 'custodian', name: 'Custodian', home, definition: 'custodian' })])
  const main = load(profile, file)
  const held = file.rows[0]
  const sent = []
  try {
    const refusal = await main.sendBotTurn({ ...world(home, sent), request: null }, 'session-1', held, 'hello', {})
    assert.equal(refusal.error?.code, 'no_bridge')
    assert.deepEqual(sent, [])
  } finally {
    rmSync(profile, { recursive: true, force: true })
    rmSync(home, { recursive: true, force: true })
  }
})

test('a carry-over check that throws sends no turn and does not migrate', async () => {
  const profile = mkdtempSync(join(tmpdir(), 'bravebot-bot-send-'))
  const home = mkdtempSync(join(tmpdir(), 'bravebot-bot-home-'))
  const file = fakeBots([botRow({ slug: 'custodian', name: 'Custodian', home, definition: null })])
  const main = load(profile, file)
  const held = { ...file.rows[0] }
  const log = []
  const sent = []
  main.useBotsBridge(async (method, params) => {
    log.push(method)
    if (method === 'bot.owes_carry_over') throw new Error('the carry-over could not be read')
    return file.request(method, params)
  })
  try {
    const refusal = await main.sendBotTurn({
      ...world(home, sent),
      request: async (method, params) => { log.push(method); sent.push(params); return { accepted: true } },
    }, 'session-1', held, 'hello', {})
    assert.equal(refusal.error.code, 'internal')
    assert.match(refusal.error.message, /the carry-over could not be read/)
    assert.equal(log.includes('turn.send'), false)
    assert.equal(log.includes('bot.migrate'), false)
    assert.deepEqual(sent, [])
  } finally {
    rmSync(profile, { recursive: true, force: true })
    rmSync(home, { recursive: true, force: true })
  }
})
