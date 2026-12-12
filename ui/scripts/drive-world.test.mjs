// The world the stub-service drivers share: the model service, the temporary root, the launch and
// the project opening.
//
// The drivers themselves need a display and the built app. These run the helpers against a real
// local server where the helper is one, and against recording doubles for the page and the app
// where it drives them, so what each driver relied on is pinned without launching Electron.
import { after, test } from 'node:test'
import assert from 'node:assert/strict'
import { randomUUID } from 'node:crypto'
import { chmodSync, existsSync, mkdtempSync, readFileSync, realpathSync, rmSync, statSync, symlinkSync, writeFileSync } from 'node:fs'
import net from 'node:net'
import { setTimeout as delay } from 'node:timers/promises'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { attachHostWindow, bridge, inheritedEnv, launchArgs, launchThemed, launchWorld, makeWorld, openProject, startModelService, startProject } from './drive-world.mjs'

const post = (service, body) =>
  fetch(`http://127.0.0.1:${service.address().port}/v1/chat/completions`, { method: 'POST', body: JSON.stringify(body) })

/** The one chunk the service writes, read back out of its event stream. */
async function chunkOf(response) {
  const text = await response.text()
  const [data, done] = text.split('\n\n').filter(Boolean)
  assert.equal(done, 'data: [DONE]')
  assert.ok(data.startsWith('data: '))
  return JSON.parse(data.slice('data: '.length))
}

async function withService(reply, run) {
  const { service, rounds } = await startModelService(reply)
  try {
    return await run(service, rounds)
  } finally {
    service.closeAllConnections()
    await new Promise((resolve) => service.close(resolve))
  }
}

test('the model service lists one model on a GET and counts no round for it', async () => {
  await withService(() => ({ content: 'unused' }), async (service, rounds) => {
    const response = await fetch(`http://127.0.0.1:${service.address().port}/v1/models`)
    assert.equal(response.headers.get('content-type'), 'application/json')
    assert.deepEqual(await response.json(), { data: [{ id: 'test' }] })
    assert.deepEqual(rounds, [])
  })
})

test('the model service answers a content reply with one assistant chunk that stops', async () => {
  await withService(() => ({ content: 'done' }), async (service) => {
    const response = await post(service, { messages: [] })
    assert.equal(response.headers.get('content-type'), 'text/event-stream')
    assert.deepEqual(await chunkOf(response), {
      id: 'c1',
      object: 'chat.completion.chunk',
      model: 'test',
      choices: [{ index: 0, delta: { role: 'assistant', content: 'done' }, finish_reason: 'stop' }],
      usage: { prompt_tokens: 10, completion_tokens: 1, total_tokens: 11 },
    })
  })
})

test('the model service answers a tool reply with one call named for its round that finishes with tool_calls', async () => {
  await withService(() => ({ tool: { name: 'read_file', arguments: { path: '.env' } } }), async (service) => {
    for (const round of [1, 2]) {
      const chunk = await chunkOf(await post(service, { messages: [] }))
      assert.deepEqual(chunk.choices, [{
        index: 0,
        delta: {
          role: 'assistant',
          tool_calls: [{ index: 0, id: `call-${round}`, type: 'function', function: { name: 'read_file', arguments: '{"path":".env"}' } }],
        },
        finish_reason: 'tool_calls',
      }])
    }
  })
})

test('a tool call keeps the round that asked for it when a later request arrives while its reply is awaited', async () => {
  let release, arrived
  const held = new Promise((resolve) => { release = resolve })
  const firstArrived = new Promise((resolve) => { arrived = resolve })
  const reply = async ({ round }) => {
    if (round === 1) {
      arrived()
      await held
    }
    return { tool: { name: 'run', arguments: { round } } }
  }
  await withService(reply, async (service) => {
    const first = post(service, { messages: [] })
    await firstArrived
    // The second request is answered while the first waits, and a read of the round count after the wait would see it.
    const second = await chunkOf(await post(service, { messages: [] }))
    assert.equal(second.choices[0].delta.tool_calls[0].id, 'call-2')
    release()
    const early = await chunkOf(await first)
    assert.equal(early.choices[0].delta.tool_calls[0].id, 'call-1')
    assert.equal(early.choices[0].delta.tool_calls[0].function.arguments, '{"round":1}')
  })
})

test('the model service records each POST body in order and hands the reply the body, the messages and the round', async () => {
  const seen = []
  const reply = (request) => {
    seen.push(request)
    return { content: 'ok' }
  }
  await withService(reply, async (service, rounds) => {
    const first = { messages: [{ role: 'user', content: 'one' }] }
    const second = { model: 'x' }
    await (await post(service, first)).text()
    await (await post(service, second)).text()
    assert.deepEqual(rounds, [JSON.stringify(first), JSON.stringify(second)])
    assert.deepEqual(seen, [
      { body: JSON.stringify(first), messages: first.messages, round: 1 },
      { body: JSON.stringify(second), messages: [], round: 2 },
    ])
  })
})

test('the model service reads a body whole when a character is split across two chunks', async () => {
  await withService(() => ({ content: 'ok' }), async (service, rounds) => {
    const body = JSON.stringify({ messages: [{ role: 'user', content: 'a\u20acb' }] })
    const bytes = Buffer.from(body)
    const cut = bytes.indexOf(0xe2) + 1
    await new Promise((resolve, reject) => {
      const socket = net.connect(service.address().port, '127.0.0.1', async () => {
        socket.write(`POST /v1/chat/completions HTTP/1.1\r\nHost: x\r\nContent-Length: ${bytes.length}\r\nConnection: close\r\n\r\n`)
        socket.write(bytes.subarray(0, cut))
        // The first part is read as a chunk of its own before the rest is sent.
        await delay(50)
        socket.end(bytes.subarray(cut))
      })
      socket.on('data', () => undefined)
      socket.on('close', resolve)
      socket.on('error', reject)
    })
    assert.deepEqual(rounds, [body])
  })
})

test('the model service writes nothing until an awaited reply settles', async () => {
  let release
  const held = new Promise((resolve) => { release = resolve })
  await withService(async () => { await held; return { content: 'late' } }, async (service) => {
    const pending = post(service, { messages: [] })
    const outcome = await Promise.race([pending.then(() => 'answered'), new Promise((resolve) => setTimeout(resolve, 100, 'waiting'))])
    assert.equal(outcome, 'waiting')
    release()
    assert.equal((await chunkOf(await pending)).choices[0].delta.content, 'late')
  })
})

const settingsOf = (world) => JSON.parse(readFileSync(join(world.home, '.bravebot/settings.json'), 'utf8'))

function inEnvironment(changes, run) {
  const saved = Object.fromEntries(Object.keys(changes).map((key) => [key, process.env[key]]))
  for (const [key, value] of Object.entries(changes)) {
    if (value === undefined) delete process.env[key]
    else process.env[key] = value
  }
  try {
    return run()
  } finally {
    for (const [key, value] of Object.entries(saved)) {
      if (value === undefined) delete process.env[key]
      else process.env[key] = value
    }
  }
}

test('makeWorld writes the local/test provider at the service port and keeps it beside the settings it is given', () => {
  const world = makeWorld('drive-world-test-', { service: { address: () => ({ port: 4321 }) }, settings: { permissions: { allow: ['WebFetch(domain:127.0.0.1)'] } } })
  try {
    assert.deepEqual(settingsOf(world), {
      provider: { local: { options: { baseURL: 'http://127.0.0.1:4321/v1' }, models: { test: {} } } },
      model: 'local/test',
      permissions: { allow: ['WebFetch(domain:127.0.0.1)'] },
    })
  } finally {
    rmSync(world.root, { recursive: true, force: true })
  }
})

test('makeWorld writes the apiKey beside the service URL when it is given one, and no key when it is not', () => {
  const keyed = makeWorld('drive-world-test-', { service: { address: () => ({ port: 4321 }) }, apiKey: 'fake-key' })
  const plain = makeWorld('drive-world-test-', { service: { address: () => ({ port: 4321 }) } })
  try {
    assert.deepEqual(settingsOf(keyed), {
      provider: { local: { options: { baseURL: 'http://127.0.0.1:4321/v1', apiKey: 'fake-key' }, models: { test: {} } } },
      model: 'local/test',
    })
    assert.equal('apiKey' in settingsOf(plain).provider.local.options, false)
  } finally {
    rmSync(keyed.root, { recursive: true, force: true })
    rmSync(plain.root, { recursive: true, force: true })
  }
})

test('makeWorld points the provider at a base URL when it is given one and no service', () => {
  const world = makeWorld('drive-world-test-', { baseURL: 'http://127.0.0.1:9/v1' })
  try {
    assert.equal(settingsOf(world).provider.local.options.baseURL, 'http://127.0.0.1:9/v1')
  } finally {
    rmSync(world.root, { recursive: true, force: true })
  }
})

test('makeWorld creates home, profile, the project and the extra directories under its root', () => {
  const world = makeWorld('drive-world-test-', { baseURL: 'http://x/v1', dirs: ['project/src/nested', 'bin'] })
  try {
    assert.equal(world.home, join(world.root, 'home'))
    assert.equal(world.profile, join(world.root, 'profile'))
    assert.equal(world.project, join(world.root, 'project'))
    for (const path of [join(world.home, '.bravebot'), world.profile, world.project, join(world.project, 'src/nested'), join(world.root, 'bin')]) {
      assert.ok(statSync(path).isDirectory(), `${path} is a directory`)
    }
  } finally {
    rmSync(world.root, { recursive: true, force: true })
  }
})

test('makeWorld makes no project directory when told it has none', () => {
  const world = makeWorld('drive-world-test-', { baseURL: 'http://x/v1', project: false })
  try {
    assert.equal(world.project, undefined)
    assert.equal(existsSync(join(world.root, 'project')), false)
  } finally {
    rmSync(world.root, { recursive: true, force: true })
  }
})

test('makeWorld resolves its root through realpath unless told not to', { skip: process.platform === 'win32' }, () => {
  const real = mkdtempSync(join(tmpdir(), 'drive-world-real-'))
  const link = `${real}-link`
  symlinkSync(real, link)
  try {
    inEnvironment({ TMPDIR: link }, () => {
      const resolved = makeWorld('drive-world-test-', { baseURL: 'http://x/v1' })
      const verbatim = makeWorld('drive-world-test-', { baseURL: 'http://x/v1', realpath: false })
      try {
        assert.equal(dirname(resolved.root), realpathSync(real), 'the resolved root is under the real directory')
        assert.equal(dirname(verbatim.root), link, 'the verbatim root keeps the link it was made through')
      } finally {
        rmSync(resolved.root, { recursive: true, force: true })
        rmSync(verbatim.root, { recursive: true, force: true })
      }
    })
  } finally {
    rmSync(link, { force: true })
    rmSync(real, { recursive: true, force: true })
  }
})

test('makeWorld passes on only the inherited variables that are set, and adds the home, config, proxy and locale', () => {
  const changes = { PATH: '/usr/bin', DISPLAY: ':7', XAUTHORITY: undefined, WAYLAND_DISPLAY: '', LANG: 'C' }
  const env = inEnvironment(changes, () => {
    const world = makeWorld('drive-world-test-', { baseURL: 'http://x/v1' })
    rmSync(world.root, { recursive: true, force: true })
    return world
  })
  assert.equal(env.env.PATH, '/usr/bin')
  assert.equal(env.env.DISPLAY, ':7')
  assert.equal(env.env.LANG, 'C')
  assert.equal('XAUTHORITY' in env.env, false, 'an unset variable is not passed on as the word undefined')
  assert.equal('WAYLAND_DISPLAY' in env.env, false, 'an empty variable is not passed on')
  assert.equal(env.env.HOME, env.home)
  assert.equal(env.env.XDG_CONFIG_HOME, join(env.home, '.config'))
  assert.equal(env.env.NO_PROXY, '127.0.0.1,localhost')
  assert.equal(env.env.BRAVEBOT_LOCALE, 'en-US')
})

test('inheritedEnv holds only the variables that are set, in an object of its own each time', () => {
  inEnvironment({ PATH: '/usr/bin', DISPLAY: undefined, LANG: '', XDG_RUNTIME_DIR: '/run/user/1' }, () => {
    const first = inheritedEnv()
    assert.equal(first.PATH, '/usr/bin')
    assert.equal(first.XDG_RUNTIME_DIR, '/run/user/1')
    assert.equal('DISPLAY' in first, false, 'an unset variable is left out')
    assert.equal('LANG' in first, false, 'an empty variable is left out')
    assert.equal('HOME' in first, false, 'only the variables an app needs to start are passed on')
    first.PATH = 'changed'
    assert.equal(inheritedEnv().PATH, '/usr/bin')
  })
})

test('makeWorld says what it is missing when it has neither a service nor a base URL', () => {
  assert.throws(() => makeWorld('drive-world-test-'), /service or a baseURL/)
})

test('each world has an env of its own that a driver may change without touching another', () => {
  const first = makeWorld('drive-world-test-', { baseURL: 'http://x/v1' })
  const second = makeWorld('drive-world-test-', { baseURL: 'http://x/v1' })
  try {
    delete first.env.NO_PROXY
    assert.equal(second.env.NO_PROXY, '127.0.0.1,localhost')
    assert.notEqual(first.env.HOME, second.env.HOME)
  } finally {
    rmSync(first.root, { recursive: true, force: true })
    rmSync(second.root, { recursive: true, force: true })
  }
})

test('launchArgs adds --no-sandbox only on CI and the x11 flag and the extras only on Linux', () => {
  const profile = '/tmp/profile'
  const user = `--user-data-dir=${profile}`
  assert.deepEqual(launchArgs({ profile, ci: '', platform: 'darwin', linuxArgs: ['--disable-gpu'] }), ['.', user])
  assert.deepEqual(launchArgs({ profile, ci: '1', platform: 'darwin' }), ['.', '--no-sandbox', user])
  assert.deepEqual(launchArgs({ profile, ci: '', platform: 'linux' }), ['.', '--ozone-platform=x11', user])
  assert.deepEqual(
    launchArgs({ profile, ci: 'true', platform: 'linux', linuxArgs: ['--disable-gpu'] }),
    ['.', '--no-sandbox', '--ozone-platform=x11', '--disable-gpu', user],
  )
})

test('launchArgs reads CI and the platform from the process when it is not told', () => {
  const profile = '/tmp/profile'
  const onCi = inEnvironment({ CI: 'true' }, () => launchArgs({ profile }))
  const offCi = inEnvironment({ CI: undefined }, () => launchArgs({ profile }))
  assert.equal(onCi.includes('--no-sandbox'), true)
  assert.equal(offCi.includes('--no-sandbox'), false)
  assert.equal(offCi.includes('--ozone-platform=x11'), process.platform === 'linux')
})

// A page and an app that record what they were asked, in order.
function windowDouble({ firstWindowFails = false } = {}) {
  const calls = []
  const listeners = {}
  const page = {
    setDefaultTimeout: (ms) => calls.push(['setDefaultTimeout', ms]),
    setViewportSize: async (size) => calls.push(['setViewportSize', size]),
    on: (event, handler) => { listeners[event] = handler },
  }
  const app = {
    firstWindow: async () => {
      if (firstWindowFails) throw new Error('no window')
      return page
    },
    close: async () => calls.push(['close']),
  }
  return { app, page, calls, listeners }
}

test('launchWorld launches with the profile, the env as given and the 40 second launch timeout', async () => {
  const { app } = windowDouble()
  const env = { HOME: '/tmp/home' }
  const started = []
  const launched = await launchWorld({ profile: '/tmp/profile', env }, async (options) => { started.push(options); return app })
  assert.equal(launched.app, app)
  assert.equal(started.length, 1)
  assert.equal(started[0].env, env, 'the env is forwarded unchanged')
  assert.equal(started[0].timeout, 40000)
  assert.deepEqual(started[0].args, launchArgs({ profile: '/tmp/profile' }))
})

test('launchWorld sets the window timeout, then the viewport when there is one, and collects page errors', async () => {
  const { app, page, calls, listeners } = windowDouble()
  const launched = await launchWorld({ profile: 'p', env: {}, timeout: 15000, viewport: { width: 1400, height: 900 } }, async () => app)
  assert.equal(launched.page, page)
  assert.deepEqual(calls, [['setDefaultTimeout', 15000], ['setViewportSize', { width: 1400, height: 900 }]])
  listeners.pageerror({ message: 'first' })
  listeners.pageerror({ message: 'second' })
  assert.deepEqual(launched.errors, ['first', 'second'])
})

test('launchWorld refuses to launch without a profile and an env, so the app never runs on the real ones', async () => {
  const started = []
  const start = async (options) => { started.push(options); return windowDouble().app }
  await assert.rejects(launchWorld({ env: {} }, start), /profile and an env/)
  await assert.rejects(launchWorld({ profile: 'p' }, start), /profile and an env/)
  assert.deepEqual(started, [])
})

test('launchWorld waits 30 seconds by default and leaves the viewport alone when none is given', async () => {
  const { app, calls } = windowDouble()
  await launchWorld({ profile: 'p', env: {} }, async () => app)
  assert.deepEqual(calls, [['setDefaultTimeout', 30000]])
})

test('launchWorld closes the app again when its window never comes up', async () => {
  const { app, calls } = windowDouble({ firstWindowFails: true })
  await assert.rejects(launchWorld({ profile: 'p', env: {} }, async () => app), /no window/)
  assert.deepEqual(calls, [['close']])
})

// An app that runs the function it is asked to evaluate against a dialog of its own, and a page
// whose roles and locators record the clicks made through them.
function projectDouble() {
  const calls = []
  const dialog = {}
  const target = (path) => ({
    click: async () => calls.push(['click', ...path]),
    evaluate: async () => { calls.push(['read', ...path]) },
    waitFor: async (options) => calls.push(['waitFor', ...path, options]),
    locator: (selector) => target([...path, ['locator', selector]]),
    getByRole: (role, options) => target([...path, ['role', role, options]]),
  })
  const page = { getByRole: (role, options) => target([['role', role, options]]) }
  const app = { evaluate: async (run, argument) => { calls.push(['evaluate']); return run({ dialog }, argument) } }
  return { app, page, calls, dialog }
}

test('openProject answers the picker with the project, presses Open project, approves the trust question and waits for it to go', async () => {
  const { app, page, calls, dialog } = projectDouble()
  await openProject(page, app, '/tmp/project')
  assert.deepEqual(await dialog.showOpenDialog(), { canceled: false, filePaths: ['/tmp/project'] })
  const question = ['role', 'dialog', { name: 'Project trust', exact: true }]
  assert.deepEqual(calls, [
    ['evaluate'],
    ['click', ['role', 'button', { name: 'Open project', exact: true }]],
    ['read', question],
    ['click', question, ['locator', '[data-test="trust-approve"]']],
    ['waitFor', question, { state: 'hidden' }],
  ])
})

test('openProject declines the trust question when told not to trust, and approves nothing', async () => {
  const { app, page, calls } = projectDouble()
  await openProject(page, app, '/tmp/project', { trust: false })
  const question = ['role', 'dialog', { name: 'Project trust', exact: true }]
  assert.deepEqual(calls.slice(2), [
    ['click', question, ['role', 'button', { name: "Don't trust", exact: true }]],
    ['waitFor', question, { state: 'hidden' }],
  ])
})

// An app and a page that record into one list, in order, what a launch and a project opening ask of them.
function themedDouble({ failAt } = {}) {
  const calls = []
  const step = (name, ...detail) => {
    calls.push([name, ...detail])
    if (failAt === name) throw new Error(`${name} failed`)
  }
  const target = (path) => ({
    click: async () => step('click', ...path),
    evaluate: async () => step('read', ...path),
    waitFor: async (options) => step('waitFor', ...path, options),
    locator: (selector) => target([...path, ['locator', selector]]),
    getByRole: (role, options) => target([...path, ['role', role, options]]),
  })
  const page = {
    setDefaultTimeout: (ms) => step('setDefaultTimeout', ms),
    setViewportSize: async (size) => step('setViewportSize', size),
    on: () => undefined,
    emulateMedia: async (options) => step('emulateMedia', options),
    getByRole: (role, options) => target([['role', role, options]]),
  }
  const app = {
    firstWindow: async () => page,
    evaluate: async () => step('evaluate'),
    close: async () => calls.push(['close']),
  }
  return { app, page, calls }
}

const trusted = [
  ['evaluate'],
  ['click', ['role', 'button', { name: 'Open project', exact: true }]],
  ['read', ['role', 'dialog', { name: 'Project trust', exact: true }]],
  ['click', ['role', 'dialog', { name: 'Project trust', exact: true }], ['locator', '[data-test="trust-approve"]']],
  ['waitFor', ['role', 'dialog', { name: 'Project trust', exact: true }], { state: 'hidden' }],
]

test('startProject launches in a 1200 by 800 window, sets the colour scheme, then opens the project, and returns the launch', async () => {
  const { app, page, calls } = themedDouble()
  const started = await startProject({ profile: 'p', env: {}, project: '/tmp/project', theme: 'dark' }, async () => app)
  assert.equal(started.app, app)
  assert.equal(started.page, page)
  assert.deepEqual(started.errors, [])
  assert.deepEqual(calls, [
    ['setDefaultTimeout', 30000],
    ['setViewportSize', { width: 1200, height: 800 }],
    ['emulateMedia', { colorScheme: 'dark' }],
    ...trusted,
  ])
})

test('startProject takes the light scheme when no theme is given and for any theme but dark', async () => {
  for (const theme of [undefined, 'light', 'sepia']) {
    const { app, calls } = themedDouble()
    await startProject({ profile: 'p', env: {}, project: '/tmp/project', theme }, async () => app)
    assert.deepEqual(calls.find(([name]) => name === 'emulateMedia'), ['emulateMedia', { colorScheme: 'light' }], String(theme))
  }
})

test('startProject declines trust when told not to trust', async () => {
  const { app, calls } = themedDouble()
  await startProject({ profile: 'p', env: {}, project: '/tmp/project', theme: 'light', trust: false }, async () => app)
  assert.deepEqual(calls.at(-2), ['click', ['role', 'dialog', { name: 'Project trust', exact: true }], ['role', 'button', { name: "Don't trust", exact: true }]])
})

test('launchThemed sets the colour scheme and opens no project, and passes on the launch options', async () => {
  const { app, calls } = themedDouble()
  const started = []
  await launchThemed({ profile: '/tmp/profile', env: { HOME: '/h' }, theme: 'dark', timeout: 15000, viewport: { width: 900, height: 700 } }, async (options) => { started.push(options); return app })
  assert.equal(started[0].env.HOME, '/h')
  assert.deepEqual(calls, [['setDefaultTimeout', 15000], ['setViewportSize', { width: 900, height: 700 }], ['emulateMedia', { colorScheme: 'dark' }]])
})

test('startProject closes the app and rethrows when the colour scheme cannot be set', async () => {
  const { app, calls } = themedDouble({ failAt: 'emulateMedia' })
  await assert.rejects(startProject({ profile: 'p', env: {}, project: '/tmp/project', theme: 'dark' }, async () => app), /emulateMedia failed/)
  assert.deepEqual(calls.at(-1), ['close'])
  assert.equal(calls.some(([name]) => name === 'evaluate'), false, 'no project was opened')
})

test('startProject closes the app and rethrows when the project cannot be opened', async () => {
  const { app, calls } = themedDouble({ failAt: 'evaluate' })
  await assert.rejects(startProject({ profile: 'p', env: {}, project: '/tmp/project', theme: 'dark' }, async () => app), /evaluate failed/)
  assert.deepEqual(calls.at(-1), ['close'])
})

test('the drivers that start a themed project use startProject, and no driver of the six repeats the launch, colour scheme and open', () => {
  for (const driver of ['loop-status', 'aside', 'after-command', 'goal', 'loop-command', 'manifest']) {
    const source = readFileSync(join(dirname(fileURLToPath(import.meta.url)), `drive-${driver}.mjs`), 'utf8')
    assert.match(source, /startProject\(/, driver)
    assert.doesNotMatch(source, /emulateMedia/, driver)
  }
  for (const driver of ['aside', 'aside-staged']) {
    assert.match(readFileSync(join(dirname(fileURLToPath(import.meta.url)), `drive-${driver}.mjs`), 'utf8'), /launchThemed\(/, driver)
  }
})

// A browser over the debugging port, holding `contexts` of pages. A page records its listeners and
// its default wait. `attempts` are what each connection attempt does: an Error is thrown, anything
// else is the browser's contexts.
function hostBrowserDouble(attempts) {
  const connected = []
  const closed = []
  let tried = 0
  const chromium = {
    connectOverCDP: async (url) => {
      connected.push(url)
      const attempt = attempts[Math.min(tried++, attempts.length - 1)]
      if (attempt instanceof Error) throw attempt
      return { contexts: () => attempt, close: async () => closed.push(url) }
    },
  }
  return { chromium, connected, closed }
}

function hostPageDouble(url) {
  const listeners = {}
  const calls = []
  return {
    url: () => url,
    setDefaultTimeout: (ms) => calls.push(['setDefaultTimeout', ms]),
    on: (event, handler) => { listeners[event] = handler },
    listeners,
    calls,
  }
}

// A clock that moves only when the helper sleeps, and the sleeps it asked for.
function fakeClock() {
  const clock = { at: 0, slept: [] }
  clock.now = () => clock.at
  clock.sleep = async (ms) => { clock.slept.push(ms); clock.at += ms }
  return clock
}

test('attachHostWindow polls every 300 ms for the window and returns the page and the connection it was found on', async () => {
  const prototypePage = hostPageDouble('file:///app/prototype.html')
  const clock = fakeClock()
  let looks = 0
  const contexts = [{ pages: () => (++looks < 4 ? [] : [prototypePage]) }]
  const { chromium, connected } = hostBrowserDouble([contexts])
  const found = await attachHostWindow({ port: 9333, said: () => '', errors: [], chromium, now: clock.now, sleep: clock.sleep })
  assert.equal(found.page, prototypePage)
  assert.equal(found.browser.contexts(), contexts)
  assert.deepEqual(clock.slept, [300, 300, 300])
  assert.deepEqual(connected, ['http://127.0.0.1:9333'], 'the connection is made once and kept while the window is looked for')
})

test('attachHostWindow looks in every context and passes over a page whose URL is not the prototype', async () => {
  const other = hostPageDouble('file:///app/index.html')
  const prototypePage = hostPageDouble('file:///app/prototype.html?client=desktop')
  const { chromium } = hostBrowserDouble([[{ pages: () => [other] }, { pages: () => [] }, { pages: () => [other, prototypePage] }]])
  const found = await attachHostWindow({ port: 1, said: () => '', errors: [], chromium, sleep: async () => undefined })
  assert.equal(found.page, prototypePage)
})

test('attachHostWindow reconnects after a connection attempt fails', async () => {
  const prototypePage = hostPageDouble('file:///app/prototype.html')
  const { chromium, connected } = hostBrowserDouble([new Error('refused'), new Error('refused'), [{ pages: () => [prototypePage] }]])
  const clock = fakeClock()
  const found = await attachHostWindow({ port: 9400, said: () => '', errors: [], chromium, now: clock.now, sleep: clock.sleep })
  assert.equal(found.page, prototypePage)
  assert.equal(connected.length, 3)
  assert.deepEqual(clock.slept, [300, 300])
})

test('attachHostWindow gives up after 40 seconds with what the host had said by then, and closes the connection it made', async () => {
  const { chromium, closed } = hostBrowserDouble([[{ pages: () => [hostPageDouble('file:///app/index.html')] }]])
  const clock = fakeClock()
  let said = 'starting\n'
  const sleep = async (ms) => { said += 'tick\n'; await clock.sleep(ms) }
  await assert.rejects(
    attachHostWindow({ port: 9500, said: () => said, errors: [], chromium, now: clock.now, sleep }),
    (error) => error.message.startsWith('the window never came up. The host said:\n') && error.message.endsWith(said) && said.includes('tick'),
  )
  assert.ok(clock.at > 40_000 && clock.at <= 40_300, `the wait ended at ${clock.at} ms`)
  assert.deepEqual(closed, ['http://127.0.0.1:9500'])
})

test('attachHostWindow sets the page wait to 20 seconds once', async () => {
  const prototypePage = hostPageDouble('file:///app/prototype.html')
  const { chromium } = hostBrowserDouble([[{ pages: () => [prototypePage] }]])
  await attachHostWindow({ port: 1, said: () => '', errors: [], chromium })
  assert.deepEqual(prototypePage.calls, [['setDefaultTimeout', 20_000]])
})

test('attachHostWindow collects page errors and console errors, and not a failed resource load or other console messages', async () => {
  const prototypePage = hostPageDouble('file:///app/prototype.html')
  const { chromium } = hostBrowserDouble([[{ pages: () => [prototypePage] }]])
  const errors = []
  await attachHostWindow({ port: 1, said: () => '', errors, chromium })
  const message = (type, text) => ({ type: () => type, text: () => text })
  prototypePage.listeners.pageerror({ message: 'thrown' })
  prototypePage.listeners.console(message('error', 'logged'))
  prototypePage.listeners.console(message('error', 'Failed to load resource: net::ERR_FAILED'))
  prototypePage.listeners.console(message('log', 'fine'))
  assert.deepEqual(errors, ['thrown', 'logged'])
})

test('attachHostWindow collects failed requests only when asked to', async () => {
  const asked = hostPageDouble('file:///app/prototype.html')
  const errors = []
  await attachHostWindow({ port: 1, said: () => '', errors, failedRequests: true, chromium: hostBrowserDouble([[{ pages: () => [asked] }]]).chromium })
  asked.listeners.requestfailed({ url: () => 'http://127.0.0.1:1/x' })
  assert.deepEqual(errors, ['http://127.0.0.1:1/x failed'])
  const notAsked = hostPageDouble('file:///app/prototype.html')
  await attachHostWindow({ port: 1, said: () => '', errors: [], chromium: hostBrowserDouble([[{ pages: () => [notAsked] }]]).chromium })
  assert.equal('requestfailed' in notAsked.listeners, false)
})

test('the prototype drivers attach through attachHostWindow and keep no connection loop of their own', () => {
  for (const driver of ['drive-prototype.mjs', 'drive-prototype-phones.mjs']) {
    const source = readFileSync(join(dirname(fileURLToPath(import.meta.url)), driver), 'utf8')
    assert.match(source, /attachHostWindow\(/, driver)
    assert.doesNotMatch(source, /connectOverCDP/, driver)
  }
})

// A stand-in for `bravebot-rpc` that answers one JSON line per request: `echo` returns its params,
// `env` returns MARKER from its environment, `fail` answers with an error, `emit` writes its
// params as events and then answers, and `hold` is answered after the next request has been. It
// writes `exited` to the file named by WHERE when it leaves. By default it leaves 200 ms after
// SIGTERM and ignores the end of its input; with MODE=ignore-term it ignores SIGTERM and leaves
// 200 ms after its input ends, and writes `stuck` and leaves after 8 s if its input never ends.
const STAND_IN = [
  "const { createInterface } = require('node:readline')",
  "const { writeFileSync } = require('node:fs')",
  "const reply = (message) => process.stdout.write(JSON.stringify(message) + '\\n')",
  'let held = null',
  "const leave = () => setTimeout(() => { writeFileSync(process.env.WHERE, 'exited'); process.exit(0) }, 200)",
  "if (process.env.MODE === 'ignore-term') { process.on('SIGTERM', () => {}); process.stdin.on('end', leave); setTimeout(() => { writeFileSync(process.env.WHERE, 'stuck'); process.exit(1) }, 8000) }",
  "else { process.on('SIGTERM', leave); setInterval(() => {}, 1000) }",
  "createInterface({ input: process.stdin }).on('line', (line) => {",
  '  const { id, method, params } = JSON.parse(line)',
  "  if (method === 'hold') { held = id; return }",
  "  if (method === 'emit') for (const event of params) reply(event)",
  "  if (method === 'fail') reply({ id, error: { code: 'bad', message: 'nope' } })",
  "  else reply({ id, ok: method === 'env' ? process.env.MARKER : params })",
  "  if (held !== null) { reply({ id: held, ok: 'held' }); held = null }",
  '})',
].join('\n')

// One stand-in file for every test, in a directory removed when the tests end.
const standInDirectory = mkdtempSync(join(tmpdir(), 'drive-world-bridge-'))
const standInCommand = join(standInDirectory, 'bravebot-rpc')
writeFileSync(standInCommand, `#!${process.execPath}\n${STAND_IN}\n`)
chmodSync(standInCommand, 0o755)
after(() => rmSync(standInDirectory, { recursive: true, force: true }))

/** Runs `run` with a bridge on the stand-in, and closes the bridge again. */
async function withBridge(extraEnv, run) {
  const where = join(standInDirectory, `where-${randomUUID()}`)
  const rpc = bridge({ MARKER: 'the-given-env', WHERE: where, ...extraEnv }, standInCommand)
  try {
    return await run(rpc, where)
  } finally {
    await rpc.close()
  }
}

const standInOptions = { skip: process.platform === 'win32', timeout: 60000 }

test('bridge starts the command with exactly the env it is given', standInOptions, async () => {
  await withBridge({}, async (rpc) => {
    assert.equal(await rpc.call('env', {}), 'the-given-env')
  })
})

test('bridge hands each reply to the call with its id when the replies arrive out of order', standInOptions, async () => {
  await withBridge({}, async (rpc) => {
    const first = rpc.call('hold', {})
    const second = rpc.call('echo', { which: 'second' })
    assert.deepEqual(await second, { which: 'second' })
    assert.equal(await first, 'held')
  })
})

test('bridge rejects a call whose reply is an error with the method, the code and the message', standInOptions, async () => {
  await withBridge({}, async (rpc) => {
    await assert.rejects(rpc.call('fail', {}), { message: 'fail: bad nope' })
    assert.deepEqual(await rpc.call('echo', { after: 'the error' }), { after: 'the error' }, 'a later call still resolves')
  })
})

test('bridge gives an event waiter the first queued event it accepts and leaves the others for later waiters', standInOptions, async () => {
  await withBridge({}, async (rpc) => {
    await rpc.call('emit', [{ event: 'a', n: 1 }, { event: 'b', n: 2 }, { event: 'b', n: 3 }])
    assert.deepEqual(await rpc.event((message) => message.event === 'b'), { event: 'b', n: 2 })
    assert.deepEqual(await rpc.event((message) => message.event === 'b'), { event: 'b', n: 3 })
    assert.deepEqual(await rpc.event((message) => message.event === 'a'), { event: 'a', n: 1 })
  })
})

test('bridge answers an event waiter that was waiting before its event arrived', standInOptions, async () => {
  await withBridge({}, async (rpc) => {
    const waiting = rpc.event((message) => message.event === 'late')
    await rpc.call('emit', [{ event: 'early' }, { event: 'late' }])
    assert.deepEqual(await waiting, { event: 'late' })
  })
})

test('bridge closes only after the command has exited', standInOptions, async () => {
  await withBridge({}, async (rpc, where) => {
    await rpc.call('echo', {})
    await rpc.close()
    assert.equal(readFileSync(where, 'utf8'), 'exited', 'the command had not exited when close resolved')
  })
})

test('bridge close ends the command input, which stops a command that ignores the kill', standInOptions, async () => {
  await withBridge({ MODE: 'ignore-term' }, async (rpc, where) => {
    await rpc.call('echo', {})
    await rpc.close()
    assert.equal(readFileSync(where, 'utf8'), 'exited')
  })
})
