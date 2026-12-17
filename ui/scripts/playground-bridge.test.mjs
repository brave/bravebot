// The playground bridge stands in for the agent. A reply it writes has to be in the transcript a
// fork cuts and a closed conversation reads back, and a scenario continues only after the reply
// that carried an answer has resolved.

import test, { mock } from 'node:test'
import assert from 'node:assert/strict'
import { buildSync } from 'esbuild'
import { createRequire } from 'node:module'

const require = createRequire(import.meta.url)

const store = new Map()
globalThis.localStorage = {
  getItem: (key) => store.get(key) ?? null,
  setItem: (key, value) => { store.set(key, String(value)) },
  removeItem: (key) => { store.delete(key) },
}
const frames = []
globalThis.requestAnimationFrame = (fn) => { frames.push(fn); return frames.length }
globalThis.cancelAnimationFrame = () => undefined
globalThis.document = { querySelector: () => null, querySelectorAll: () => [] }
globalThis.window = globalThis

function load(path) {
  const source = buildSync({
    entryPoints: [path],
    bundle: true,
    write: false,
    platform: 'node',
    format: 'cjs',
    jsx: 'automatic',
  }).outputFiles[0].text
  const module = { exports: {} }
  new Function('require', 'module', 'exports', source)(require, module, module.exports)
  return module.exports
}

const { install, play, playground, readConfigured } = load('playground/bridge.ts')
install()

const request = (method, params) => window.bravebot.request(method, params)
const tide = 'Why does the import drop the last row?'

async function settle() {
  while (frames.length) frames.shift()()
  await new Promise((resolve) => setTimeout(resolve, 0))
}

async function conversation() {
  const created = await request('session.new', { directory: '/work/app' })
  const handle = created.ok.session
  playground.reply = async (script) => { script.done('First reply.') }
  await request('turn.send', { session: handle, prompt: 'First question' })
  await settle()
  playground.reply = async (script) => { script.done('Second reply.') }
  await request('turn.send', { session: handle, prompt: 'Second question' })
  await settle()
  return handle
}

test('a fork at a later prompt includes the earlier reply', async () => {
  const handle = await conversation()
  const forked = await request('session.fork', { session: handle, prompt: 1, text: 'Second question' })
  assert.deepEqual(forked.ok.said.map((entry) => entry.kind), ['user', 'assistant'])
  assert.equal(forked.ok.said[0].text, 'First question')
  assert.equal(forked.ok.said[1].text, 'First reply.')
})

test('a scenario continues after the answer has been returned', async () => {
  const created = await request('session.new', { directory: '/work/app' })
  const handle = created.ok.session
  const order = []
  play(handle, 'race', async (script) => {
    await script.ask('manifest', 4, 'reject')
    order.push('resumed')
  })
  order.push('asked')
  const pending = request('manifest.reply', { session: handle, request: 4, decision: 'reject' })
  order.push('called')
  await pending
  order.push('returned')
  assert.deepEqual(order, ['asked', 'called', 'returned'])
  await new Promise((resolve) => setTimeout(resolve, 0))
  assert.deepEqual(order, ['asked', 'called', 'returned', 'resumed'])
})

test('closing a new chat and opening it again reads the replies it wrote', async () => {
  const handle = await conversation()
  const listed = await request('session.list')
  const row = listed.ok.sessions.find((session) => session.title === 'First question')
  assert.ok(row, 'the new conversation is in the list')
  await request('session.close', { session: handle })
  const opened = await request('session.open', { id: row.id, directory: row.directory })
  const texts = opened.ok.said.map((entry) => entry.text)
  assert.ok(texts.includes('First reply.'), texts.join('\n'))
  assert.ok(texts.includes('Second reply.'), texts.join('\n'))
  assert.ok(!texts.includes(tide), texts.join('\n'))
})

test('a reload reads the unconfigured choice', () => {
  localStorage.setItem('playground:configured', 'false')
  const again = load('playground/bridge.ts')
  assert.equal(again.playground.configured, false)
  assert.equal(again.readConfigured(), false)
  again.writeConfigured(true)
  const restored = load('playground/bridge.ts')
  assert.equal(restored.playground.configured, true)
  assert.equal(readConfigured(), true)
})

test('auto-answer ends the scenario when no button can be pressed', async () => {
  mock.timers.enable({ apis: ['setTimeout', 'Date'] })
  playground.auto = true
  const heard = []
  const created = await request('session.new', { directory: '/work/app' })
  const handle = created.ok.session
  const stop = window.bravebot.onEvent((event) => {
    if (event.event === 'turn.error' && event.session === handle) heard.push(event)
  })
  try {
    play(handle, 'stuck', async (script) => { await script.ask('confirm', 9, 'approve') })
    for (let step = 0; step < 80 && heard.length === 0; step++) {
      mock.timers.tick(500)
      await Promise.resolve()
    }
    assert.equal(heard.length, 1)
    assert.match(heard[0].data.message, /No enabled answer for confirm was on screen within 15 seconds/)
  } finally {
    stop()
    playground.auto = false
    mock.timers.reset()
  }
})

test('the path scenario puts a path card up and finishes on path.reply', async () => {
  const { SCENARIOS } = load('playground/scenarios.ts')
  const scenario = SCENARIOS.find((each) => each.id === 'path')
  assert.ok(scenario, 'the playground lists a path scenario')
  const created = await request('session.new', { directory: '/work/app' })
  const handle = created.ok.session
  const heard = []
  const stop = window.bravebot.onEvent((event) => { if (event.session === handle) heard.push(event) })
  const until = async (name) => {
    const deadline = Date.now() + 10000
    while (!heard.some((event) => event.event === name)) {
      if (Date.now() > deadline) throw new Error(`no ${name} event`)
      await new Promise((resolve) => setTimeout(resolve, 20))
    }
    return heard.find((event) => event.event === name).data
  }
  try {
    assert.ok(play(handle, scenario.title, scenario.run))
    const asked = await until('path.request')
    assert.deepEqual(Object.keys(asked).sort(), ['request', 'shownPath', 'why', 'write'])
    const wrong = await request('host.reply', { session: handle, request: asked.request, decision: 'approve' })
    assert.ok(wrong.error, 'a host reply does not answer the path question')
    const answered = await request('path.reply', { session: handle, request: asked.request, decision: 'approve' })
    assert.ok(answered.ok, JSON.stringify(answered))
    const done = await until('turn.done')
    assert.equal(done.reply, 'That went ahead as you allowed.')
  } finally {
    stop()
  }
})

test('background.list answers with a session in each state, as the bridge words them', async () => {
  const listed = await request('background.list')
  const groups = listed.ok.groups
  assert.deepEqual(groups.map((group) => group.state), ['needs-input', 'interrupted', 'working', 'idle', 'stopped'])
  assert.deepEqual(groups.map((group) => group.heading), ['Needs input', 'Interrupted', 'Working', 'Ready', 'Stopped'])
  const sessions = groups.flatMap((group) => group.sessions)
  for (const group of groups) {
    assert.equal(group.count, group.sessions.length)
    assert.ok(group.sessions.every((row) => row.state === group.state))
  }
  for (const row of sessions) {
    assert.deepEqual(Object.keys(row).sort(), ['directory', 'held', 'id', 'name', 'prompt', 'short', 'state', 'updated', 'words'])
    assert.equal(row.short, row.id.slice(0, 8))
    assert.equal(row.held !== null, row.state === 'needs-input')
  }
})

test('the plugin stubs answer as the bridge does, in shapes the shared parsers read', async () => {
  const p = load('src/shared/plugins.ts')
  const listed = p.parsePluginList((await request('plugins.list', {})).ok)
  assert.ok(listed && listed.plugins.length > 0)
  const events = []
  const stop = window.bravebot.onEvent((event) => events.push(event))
  const next = async (name) => {
    const until = Date.now() + 5000
    while (!events.some((event) => event.event === name)) {
      if (Date.now() > until) throw new Error(`no ${name} event`)
      await new Promise((resolve) => setTimeout(resolve, 20))
    }
    return events.splice(events.findIndex((event) => event.event === name), 1)[0].data
  }
  try {
    const job = p.parseJob((await request('plugins.add', { source: '/Users/example/plugins/greeter' })).ok)
    const asked = p.parsePluginQuestion(await next('plugins.question'))
    assert.equal(asked?.kind, 'install')
    await request('plugins.reply', { job, question: asked.question, yes: true })
    const ended = p.parsePluginsEnded(await next('plugins.ended'))
    assert.equal(ended?.outcome, 'installed')
    assert.ok(ended.plugins.some((plugin) => plugin.name === 'greeter'))

    const update = p.parseJob((await request('plugins.update', { name: 'greeter' })).ok)
    assert.equal(p.parsePluginQuestion(await next('plugins.question'))?.kind, 'update')
    await request('plugins.cancel', { job: update })
    assert.equal(p.parsePluginsEnded(await next('plugins.ended'))?.outcome, 'declined')

    const disabled = p.parsePluginList((await request('plugins.disable', { name: 'greeter' })).ok)
    assert.equal(disabled.plugins.find((plugin) => plugin.name === 'greeter').enabled, false)
    const removed = p.parsePluginList((await request('plugins.remove', { name: 'greeter' })).ok)
    assert.ok(!removed.plugins.some((plugin) => plugin.name === 'greeter'))
  } finally {
    stop()
  }
})
