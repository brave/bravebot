import test from 'node:test'
import assert from 'node:assert/strict'
import { createRequire } from 'node:module'
import { buildSync } from 'esbuild'
import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync } from 'node:fs'
import { join } from 'node:path'
import { tmpdir } from 'node:os'
import { botRow, fakeBots, loadMain } from './fake-bots.mjs'

const require = createRequire(import.meta.url)
const source = buildSync({ entryPoints: ['src/shared/bots.ts'], bundle: true, write: false, platform: 'node', format: 'cjs' }).outputFiles[0].text
const module = { exports: {} }
new Function('require', 'module', 'exports', source)(require, module, module.exports)
const { withBot } =module.exports
const definition = botRow()

/** The main-process store over the bots `file` holds, with the profile Electron would name. */
function load(profile, file = fakeBots()) {
  const storage = loadMain("export * from './src/main/bots'\nexport { useBotsBridge } from './src/main/bot-store'\n", { app: { getPath: () => profile } })
  storage.useBotsBridge(file.request)
  return storage
}

test('model selection survives updates and unrelated bot edits', () => {
  const original = botRow({ model: 'provider/model-a' })
  const [changed] = withBot([original], { ...original, model: 'provider/model-b' })
  assert.equal(changed.model, 'provider/model-b')
  assert.equal(changed.avatar, definition.avatar)
  const [renamed] = withBot([changed], { ...changed, name: 'Frontend developer' })
  assert.equal(renamed.model, 'provider/model-b')
})

test('main-process storage retains model changes across a fresh module load, in the bots file and not in bravebot-ui.json', async () => {
  const profile = mkdtempSync(join(tmpdir(), 'bravebot-model-storage-'))
  const file = fakeBots()
  try {
    const storage = load(profile, file)
    await storage.saveBot(botRow({ model: 'provider/model-a' }))
    await storage.saveBot({ ...(await storage.bot(definition.slug)), model: 'provider/model-b' })
    assert.equal(file.rows[0].model, 'provider/model-b')
    assert.equal((await load(profile, file).bot(definition.slug)).model, 'provider/model-b')
    assert.equal(existsSync(join(profile, 'bravebot-ui.json')), false, 'the bots are not written to the desktop’s own preferences file')
  } finally { rmSync(profile, { recursive: true, force: true }) }
})

test('a form is made, edited and given a model by the agent, and a refusal saves no row', async () => {
  const profile = mkdtempSync(join(tmpdir(), 'bravebot-define-'))
  const file = fakeBots()
  const storage = load(profile, file)
  const sent = () => file.calls.filter(([method]) => method.startsWith('bot.') && !['bot.list', 'bot.replace'].includes(method))
  try {
    file.refuse = '/data/agents/web-dev.md: permission denied'
    await assert.rejects(storage.saveForm({ name: 'Web dev', purpose: 'Build websites' }), /permission denied/)
    assert.equal(await storage.bot('web-dev'), null)
    assert.deepEqual(file.rows, [], 'a make the agent refuses leaves no row')
    file.refuse = null
    file.calls.length = 0

    const saved = await storage.saveForm({ name: 'Web dev', purpose: 'Build websites', model: 'provider/model-a', avatar: 'seed-a', slug: 'not-held', home: '/elsewhere', directory: '/elsewhere', definition: 'other', session: 'x' })
    assert.deepEqual(sent(), [['bot.make', { dataFolder: profile, name: 'Web dev', purpose: 'Build websites', model: 'provider/model-a', avatar: 'seed-a' }]])
    assert.equal(saved.slug, 'web-dev', 'a slug the window names for a bot that is not kept is not used')
    assert.equal(saved.definition, 'web-dev')
    assert.equal(saved.home, join(profile, 'bot-homes', 'web-dev'))
    assert.equal((await storage.bot('web-dev')).purpose, 'Build websites')

    file.calls.length = 0
    const seeded = await storage.saveForm({ name: 'Web dev', purpose: 'Another' })
    const [[, made]] = sent()
    assert.match(made.avatar, /^v3:./, 'the desktop chooses the seed of a new face when the window sent none')
    assert.equal(seeded.slug, 'web-dev-2')
    assert.equal(seeded.avatar, made.avatar)
    assert.equal('model' in made, false, 'a model the form did not name is not sent')

    file.calls.length = 0
    const edited = await storage.saveForm({ slug: 'web-dev', purpose: 'Build sites', model: null })
    assert.deepEqual(sent(), [['bot.edit', { dataFolder: profile, slug: 'web-dev', purpose: 'Build sites', model: null }]])
    assert.equal(edited.model, null, 'null clears the model')
    assert.equal(edited.name, 'Web dev')

    file.calls.length = 0
    await storage.saveForm({ slug: 'web-dev', name: 'Web builder' })
    assert.deepEqual(sent(), [['bot.edit', { dataFolder: profile, slug: 'web-dev', name: 'Web builder' }]], 'an edit names only what it changes, so a model is left as it was')

    file.refuse = '/data/agents/web-dev.md: permission denied'
    await assert.rejects(storage.saveForm({ slug: 'web-dev', purpose: 'Changed' }), /permission denied/)
    file.refuse = null
    assert.equal((await storage.bot('web-dev')).purpose, 'Build sites', 'an edit the agent refuses changes nothing')

    file.calls.length = 0
    const switched = await storage.saveBotModel('web-dev', 'provider/model-b')
    assert.deepEqual(sent(), [['bot.set_model', { dataFolder: profile, slug: 'web-dev', model: 'provider/model-b' }]])
    assert.equal(switched.model, 'provider/model-b')
    assert.equal('remembered' in switched, false)
    assert.equal('quiet' in switched, false)
    await storage.saveBotModel('web-dev', null)
    assert.equal((await storage.bot('web-dev')).model, null)
    file.refuse = 'refused'
    await assert.rejects(storage.saveBotModel('web-dev', 'provider/model-c'), /refused/)
    file.refuse = null
    assert.equal((await storage.bot('web-dev')).model, null)

    await storage.saveBot(botRow({ slug: 'old-bot', model: null }))
    await storage.saveForm({ slug: 'old-bot', purpose: 'Still old' })
    await storage.saveBotModel('old-bot', 'provider/model-c')
    const old = await storage.bot('old-bot')
    assert.equal(old.definition, null)
    assert.equal(old.purpose, 'Still old')
    assert.equal(old.model, 'provider/model-c')
  } finally { rmSync(profile, { recursive: true, force: true }) }
})

test('saves from a window run one at a time and an edit changes only the fields it names', async () => {
  const profile = mkdtempSync(join(tmpdir(), 'bravebot-saves-'))
  const file = fakeBots()
  const storage = load(profile, file)
  try {
    assert.equal(await storage.saveForm(null), null)
    assert.equal(await storage.saveForm('a bot'), null)
    await assert.rejects(storage.saveForm({ name: '   ', purpose: 'x' }), /blank/, 'the refusal of a blank name is the agent’s and reaches the caller')
    await assert.rejects(storage.saveForm({ purpose: 'no name' }), /name/)

    const events = []
    let release
    const held = new Promise((resolve) => { release = resolve })
    let started
    const making = new Promise((resolve) => { started = resolve })
    storage.useBotsBridge(async (method, params) => {
      if (method === 'bot.make') { events.push([method, params.name]); started(); await held }
      else if (method === 'bot.edit') events.push([method, params.slug, params.avatar])
      return file.request(method, params)
    })
    const first = storage.saveForm({ name: 'Form bot', purpose: 'Fill in forms', avatar: 'seed-a' })
    const second = storage.saveForm({ slug: 'form-bot', avatar: 'seed-b' })
    await making
    await new Promise((resolve) => setImmediate(resolve))
    assert.deepEqual(events, [['bot.make', 'Form bot']], 'the second save has not reached the agent')
    release()
    await Promise.all([first, second])

    assert.deepEqual(events, [['bot.make', 'Form bot'], ['bot.edit', 'form-bot', 'seed-b']])
    assert.deepEqual(file.rows.map((row) => row.slug), ['form-bot'], 'the second save read the row the first left')
    const row = await storage.bot('form-bot')
    assert.equal(row.avatar, 'seed-b')
    assert.equal(row.purpose, 'Fill in forms')

    // A save the agent refuses does not stop the ones after it.
    file.refuse = 'refused'
    await assert.rejects(storage.saveForm({ slug: 'form-bot', purpose: 'Refused' }), /refused/)
    file.refuse = null
    const after = await storage.saveForm({ slug: 'form-bot', purpose: 'Allowed' })
    assert.equal(after.purpose, 'Allowed')
    assert.equal(after.avatar, 'seed-b')
  } finally { rmSync(profile, { recursive: true, force: true }) }
})

// `sanitised` lives in the Electron entry point, which no test can load, so this pins its source:
// a window's `turn.send` loses the `definition` it claims, and the only place that parameter is set
// is the send this process composes from a bot's row. Rejects the fault of forgetting the strip, which
// would let a window address a turn to any definition on the machine (MEMORY-10).
test('a window cannot name the definition a turn is addressed to', () => {
  const main = readFileSync('src/main/index.ts', 'utf8')
  const sender = readFileSync('src/main/bot-send.ts', 'utf8')
  const strip = readFileSync('src/main/sanitise.ts', 'utf8')
  assert.match(strip, /definition: _definition/, 'the strip no longer removes `definition` from a window’s turn.send')
  assert.equal([...main.matchAll(/params\.definition\s*=/g)].length, 0, 'the entry point sets a definition a window could have named')
  assert.equal([...sender.matchAll(/params\.definition\s*=/g)].length, 1, 'more than one place in the bot send sets the definition')
  assert.match(main, /return deliverBotTurn\(/, 'the entry point does not send through sendBotTurn')
  assert.match(sender, /params\.definition = held\.definition/, 'the definition is not the bot row’s')
  assert.equal(/\bground\(/.test(sender), false, 'sendBotTurn calls ground')
  for (const name of ['nudgeDue', 'noteBotNudged', 'noteBotMemory', 'keepingMemoryMark']) {
    assert.equal(main.includes(name), false, `${name} still counts a quiet turn`)
  }
  const refusal = sender.indexOf('not_this_bots_folder')
  const send = sender.indexOf("services.request('turn.send'")
  assert.ok(refusal !== -1 && send !== -1 && refusal < send, 'a folder outside the three is refused before the turn is sent')
  assert.match(sender, /carryStillOwed\(held\.slug, folder\)/)
  assert.match(sender, /if \(held\.definition === null\) \{[\s\S]*?definitionForTurn\(held\.slug\)/, 'a bot that already has a definition is not migrated on the way into the turn')
  for (const name of ['migrateBot', 'owesCarryOver', 'oldMemoryFolder']) {
    assert.equal(sender.includes(name), false, name)
  }
})

test('a bot with a definition keeps its memory where the agent keeps that definition’s', async () => {
  const profile = mkdtempSync(join(tmpdir(), 'bravebot-memory-path-'))
  const file = fakeBots()
  const { memoryPath } = load(profile, file)
  try {
    const defined = botRow({ definition: 'web-dev-2' })
    const legacy = botRow({ slug: 'old-bot' })
    // The memory is the definition's, named after it and not after the slug the row is known by.
    assert.equal(memoryPath(defined), '.bravebot/memory/web-dev-2.md')
    assert.equal(memoryPath(legacy), '.bravebot-ui/bots/old-bot.md')
  } finally { rmSync(profile, { recursive: true, force: true }) }
})

test('a bot made before definitions is migrated through the bridge, and a failure leaves the row', async () => {
  const profile = mkdtempSync(join(tmpdir(), 'bravebot-migrate-'))
  const file = fakeBots()
  const storage = load(profile, file)
  const old = botRow({ model: 'provider/model-a', definition: null })
  try {
    await storage.saveBot(old)
    storage.useBotsBridge(null)
    await assert.rejects(storage.definitionForTurn(old.slug), /not running/)
    storage.useBotsBridge(file.request)
    file.refuse = 'refused'
    await assert.rejects(storage.definitionForTurn(old.slug), /refused/)
    file.refuse = null
    storage.useBotsBridge(async (method, params) => {
      if (method === 'bot.migrate') {
        const held = file.rows.find((row) => row.slug === params.slug)
        return { bot: { ...held, definition: '../x' } }
      }
      return file.request(method, params)
    })
    await assert.rejects(storage.definitionForTurn(old.slug), /The agent did not name the bot’s definition\./)
    storage.useBotsBridge(file.request)
    assert.equal((await storage.bot(old.slug)).definition, null, 'a definition that is not a slug leaves the bot as it was')
    assert.equal(file.calls.filter(([method]) => method === 'bot.replace').length, 1, 'the failed migrations did not write the row again')

    file.calls.length = 0
    file.migrateName = 'web-dev-2'
    const migrated = await storage.definitionForTurn(old.slug)
    assert.equal(migrated.definition, 'web-dev-2', 'the name stored is the one the agent answered with')
    assert.equal((await storage.bot(old.slug)).definition, 'web-dev-2')
    const sent = file.calls.filter(([method]) => method === 'bot.migrate')
    assert.equal(sent.length, 1)
    assert.deepEqual(Object.keys(sent[0][1]).sort(), ['dataFolder', 'slug'])
    assert.equal(sent[0][1].dataFolder, profile)
    assert.equal(sent[0][1].slug, 'web-dev')

    file.migrateName = '../x'
    const again = await storage.definitionForTurn(old.slug)
    assert.equal(again.definition, 'web-dev-2', 'a bot that already has a definition is not migrated again')

    file.calls.length = 0
    const prompt = await storage.consolidationTurn('compaction', migrated)
    assert.ok(prompt.includes('.bravebot/memory/web-dev-2.md'), prompt)
    assert.ok(!prompt.includes('.bravebot-ui'), prompt)
    assert.deepEqual(
      file.calls.filter(([method]) => method === 'bot.consolidation_turn').map(([, params]) => params),
      [{ dataFolder: profile, definition: 'web-dev-2', kind: 'compaction' }],
    )
  } finally { rmSync(profile, { recursive: true, force: true }) }
})

test('whether a carry-over is owed is the bridge’s answer, and the prompt names both files', async () => {
  const profile = mkdtempSync(join(tmpdir(), 'bravebot-carry-over-'))
  const file = fakeBots()
  const { carryStillOwed, consolidationTurn } = load(profile, file)
  try {
    file.owesAnswer = true
    assert.equal(await carryStillOwed('web-dev', '/work/site'), true)
    file.owesAnswer = false
    assert.equal(await carryStillOwed('web-dev', '/work/site'), false, 'the main process does not decide the folder itself')
    assert.deepEqual(
      file.calls.filter(([method]) => method === 'bot.owes_carry_over').map(([, params]) => params),
      [
        { dataFolder: profile, slug: 'web-dev', folder: '/work/site' },
        { dataFolder: profile, slug: 'web-dev', folder: '/work/site' },
      ],
    )
    file.owesAnswer = null
    await assert.rejects(carryStillOwed('web-dev', '/work/site'), /carry-over/)

    const prompt = await consolidationTurn('carry-over', { slug: 'web-dev', definition: 'web-dev-2' })
    assert.ok(prompt.includes('`.bravebot-ui/bots/web-dev.md`'), prompt)
    assert.ok(prompt.includes('`.bravebot/memory/web-dev-2.md`'), prompt)
    assert.ok(!prompt.includes('—'), 'no em-dash')
    assert.deepEqual(
      file.calls.filter(([method]) => method === 'bot.consolidation_turn').map(([, params]) => params),
      [{ dataFolder: profile, slug: 'web-dev', definition: 'web-dev-2', kind: 'carry-over' }],
    )
  } finally { rmSync(profile, { recursive: true, force: true }) }
})

test('a consolidation turn is refused when the definition or the prompt is missing', async () => {
  const profile = mkdtempSync(join(tmpdir(), 'bravebot-consolidation-refuse-'))
  const file = fakeBots()
  const { consolidationTurn } = load(profile, file)
  try {
    await assert.rejects(consolidationTurn('compaction', { slug: 'web-dev', definition: null }), /no definition/)
    await assert.rejects(consolidationTurn('carry-over', { slug: 'web-dev', definition: null }), /no definition/)
    assert.equal(
      file.calls.filter(([method]) => method === 'bot.consolidation_turn').length,
      0,
      'a missing definition sent the turn',
    )
    const bundle = loadMain(
      "export * from './src/main/bots'\nexport { useBotsBridge } from './src/main/bot-store'\n",
      { app: { getPath: () => profile } },
    )
    bundle.useBotsBridge(file.request)
    const sent = []
    const answerWith = (body) => async (method) => {
      sent.push(method)
      return method === 'bot.consolidation_turn' ? body : null
    }
    bundle.useBotsBridge(answerWith({ prompt: '' }))
    await assert.rejects(
      bundle.consolidationTurn('compaction', { slug: 'web-dev', definition: 'web-dev' }),
      /did not write the turn/,
    )
    bundle.useBotsBridge(answerWith({}))
    await assert.rejects(
      bundle.consolidationTurn('compaction', { slug: 'web-dev', definition: 'web-dev' }),
      /did not write the turn/,
    )
    assert.equal(sent.filter((method) => method === 'bot.consolidation_turn').length, 2)
  } finally { rmSync(profile, { recursive: true, force: true }) }
})

test('a consolidation turn for a folder where the memory is withdrawn is no turn, and the folder is sent', async () => {
  const profile = mkdtempSync(join(tmpdir(), 'bravebot-consolidation-withdrawn-'))
  const file = fakeBots()
  const { consolidationTurn } = load(profile, file)
  try {
    const bundle = loadMain(
      "export * from './src/main/bots'\nexport { useBotsBridge } from './src/main/bot-store'\n",
      { app: { getPath: () => profile } },
    )
    const seen = []
    bundle.useBotsBridge(async (method, params) => {
      seen.push([method, params])
      return method === 'bot.consolidation_turn' ? { prompt: null, withdrawn: true } : null
    })
    const bot = { slug: 'web-dev', definition: 'web-dev-2' }
    assert.equal(await bundle.consolidationTurn('compaction', bot, '/work/site'), null)
    assert.equal(await bundle.consolidationTurn('carry-over', bot, '/work/site'), null)
    assert.deepEqual(
      seen.filter(([method]) => method === 'bot.consolidation_turn').map(([, params]) => params.folder),
      ['/work/site', '/work/site'],
      'the folder the turn would be sent in was not asked about',
    )
    const prompt = await consolidationTurn('compaction', bot)
    assert.equal(typeof prompt, 'string')
    assert.equal(
      file.calls.filter(([method]) => method === 'bot.consolidation_turn').every(([, params]) => !('folder' in params)),
      true,
      'a call with no folder named one',
    )
    const index = readFileSync(join(import.meta.dirname, '..', 'src', 'main', 'index.ts'), 'utf8')
    assert.ok(/consolidationToSend\(kind, held, rootForSession\(session\)/.test(index), 'the window does not name the folder')
    assert.ok(/if \(oweCarryOver\) owedCarryOver\.add\(session\)/.test(index), 'the window does not keep what is owed')
  } finally { rmSync(profile, { recursive: true, force: true }) }
})

test('nothing is sent where the memory is withdrawn, and only a carry-over stays owed', async () => {
  const profile = mkdtempSync(join(tmpdir(), 'bravebot-consolidation-to-send-'))
  try {
    const bundle = loadMain(
      "export * from './src/main/bots'\nexport { useBotsBridge } from './src/main/bot-store'\n",
      { app: { getPath: () => profile } },
    )
    const bot = { slug: 'web-dev', definition: 'web-dev-2' }
    const answering = (body) => bundle.useBotsBridge(async (method) => (method === 'bot.consolidation_turn' ? body : null))

    answering({ prompt: null, withdrawn: true })
    assert.deepEqual(await bundle.consolidationToSend('carry-over', bot, '/work/site'), { prompt: null, oweCarryOver: true })
    assert.deepEqual(await bundle.consolidationToSend('compaction', bot, '/work/site'), { prompt: null, oweCarryOver: false })

    answering({ prompt: 'bring it up to date' })
    assert.deepEqual(await bundle.consolidationToSend('carry-over', bot, '/work/site'), { prompt: 'bring it up to date', oweCarryOver: false })
    assert.deepEqual(await bundle.consolidationToSend('compaction', bot, '/work/site'), { prompt: 'bring it up to date', oweCarryOver: false })

    answering({ prompt: '' })
    assert.deepEqual(await bundle.consolidationToSend('carry-over', bot, '/work/site'), { prompt: null, oweCarryOver: false }, 'a turn the agent did not write was owed')
    assert.deepEqual(
      await bundle.consolidationToSend('carry-over', { slug: 'web-dev', definition: null }, '/work/site'),
      { prompt: null, oweCarryOver: false },
    )
  } finally { rmSync(profile, { recursive: true, force: true }) }
})

test('ui/src no longer holds the migration copies, the briefing, or the quiet counters', () => {
  const names = ['migrateBot', 'owesCarryOver', 'oldMemoryFolder', 'groundText', 'seedProjectMemory', 'nudgeDue', 'noteBotNudged', 'noteBotMemory', 'keepingMemoryMark']
  const groundCall = /\bground\(/
  assert.equal(groundCall.test('background('), false)
  assert.equal(groundCall.test('foreground('), false)
  assert.equal(groundCall.test('ground('), true)
  const files = []
  const walk = (dir) => {
    for (const name of readdirSync(dir)) {
      const path = join(dir, name)
      if (statSync(path).isDirectory()) walk(path)
      else files.push(path)
    }
  }
  walk('src')
  for (const path of files) {
    const text = readFileSync(path, 'utf8')
    for (const name of names) assert.equal(text.includes(name), false, `${path} names ${name}`)
    assert.equal(groundCall.test(text), false, `${path} names ground(`)
  }
})
