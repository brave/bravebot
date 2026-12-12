// The window's requests cross on one channel, and the preload and the main process each have to name
// it. These tests run the production preload's `api.request` against the production main process's
// registered handler, so a rename on one side only leaves a request with nobody to answer it, which
// the type checker does not see. Electron, the agent's bridge and the user-data folder are fakes.
import test, { after, before } from 'node:test'
import assert from 'node:assert/strict'
import { createRequire } from 'node:module'
import { mkdtempSync, readFileSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { build } from 'esbuild'

const require = createRequire(import.meta.url)

async function bundle(entry, plugins = []) {
  const result = await build({
    entryPoints: [entry], bundle: true, write: false, platform: 'node', format: 'cjs', external: ['electron'], plugins, logLevel: 'silent',
  })
  return result.outputFiles[0].text
}

// `./bridge` is the one module that starts the agent. It is replaced by a module the test provides.
const fakeBridge = {
  name: 'fake-bridge',
  setup(b) {
    b.onResolve({ filter: /^\.\/bridge$/ }, () => ({ path: 'fake-bridge', external: true }))
  },
}

function run(source, modules, globals = {}) {
  const module = { exports: {} }
  const names = Object.keys(globals)
  new Function('require', 'module', 'exports', '__dirname', ...names, source)(
    (id) => (id in modules ? modules[id] : require(id)),
    module, module.exports, process.cwd(), ...names.map((name) => globals[name]),
  )
  return module.exports
}

const calls = []
const answers = {
  'bot.list': { bots: [], dropped: [], unreadable: null, oldRowsWaiting: false },
  'session.list': { sessions: [{ directory: '/work/offered' }] },
}

class BridgeError extends Error {
  constructor(code, message) {
    super(message)
    this.code = code
  }
}

class Bridge {
  request(method, params) {
    calls.push({ method, params })
    return Promise.resolve(answers[method] ?? {})
  }
  dispose() {}
}

const handlers = new Map()
const invoked = []
let api
let REQUEST_CHANNEL
let userData

const frame = { isDestroyed: () => false, detached: false, send() {} }

class BrowserWindow {
  static getAllWindows() { return [] }
  webContents = { setWindowOpenHandler() {}, on() {}, isDestroyed: () => false, mainFrame: frame }
  once() {}
  on() {}
  show() {}
  loadFile() { return Promise.resolve() }
  loadURL() { return Promise.resolve() }
}

before(async () => {
  userData = mkdtempSync(join(tmpdir(), 'bravebot-request-channel-'))
  const mainElectron = {
    app: {
      isPackaged: true,
      requestSingleInstanceLock: () => true,
      quit() {},
      on() {},
      isReady: () => true,
      whenReady: () => Promise.resolve(),
      getPath: () => userData,
      getPreferredSystemLanguages: () => ['en'],
    },
    BrowserWindow,
    ipcMain: { handle: (channel, handler) => handlers.set(channel, handler), on() {} },
    dialog: {},
    powerSaveBlocker: { start: () => 1, stop() {}, isStarted: () => false },
    Menu: { setApplicationMenu() {}, buildFromTemplate: () => ({}), getApplicationMenu: () => null },
    nativeTheme: {},
    clipboard: {},
    nativeImage: {},
    shell: {},
  }
  // The clock that polls the agent is not started, so no request arrives that the test did not send.
  run(await bundle('src/main/index.ts', [fakeBridge]), { electron: mainElectron, 'fake-bridge': { Bridge, BridgeError } }, {
    setInterval: () => ({ unref() {} }),
    clearInterval() {},
  })

  const preloadElectron = {
    contextBridge: { exposeInMainWorld: (_name, exposed) => { api = exposed } },
    ipcRenderer: {
      invoke(channel, ...args) {
        invoked.push(channel)
        const handler = handlers.get(channel)
        if (!handler) return Promise.reject(new Error(`No handler registered for '${channel}'`))
        return handler({ senderFrame: frame }, ...args)
      },
      send() {},
      on() {},
      off() {},
    },
    webUtils: {},
  }
  run(await bundle('src/preload/index.ts'), { electron: preloadElectron }, { window: { addEventListener() {} } })
  REQUEST_CHANNEL = run(await bundle('src/shared/channels.ts'), {}).REQUEST_CHANNEL

  // Let the first read of the bots finish, then forget what the start-up asked the agent.
  await new Promise((resolve) => setImmediate(resolve))
  await new Promise((resolve) => setImmediate(resolve))
  calls.length = 0
})

after(() => rmSync(userData, { recursive: true, force: true }))

test('the preload and the main process use the one shared channel name', () => {
  assert.equal(REQUEST_CHANNEL, 'bravebot:request', 'the name the drivers under scripts/ replace by name')
  assert.ok(handlers.has(REQUEST_CHANNEL), 'main registers a handler under the shared name')
  for (const file of ['src/main/index.ts', 'src/preload/index.ts']) {
    assert.doesNotMatch(readFileSync(file, 'utf8'), /['"]bravebot:request['"]/, `${file} imports the name and does not spell it`)
  }
})

test('a permitted method crosses from the preload to the bridge', async () => {
  calls.length = 0
  invoked.length = 0
  const answer = await api.request('agent.info')
  assert.deepEqual(invoked, [REQUEST_CHANNEL], 'the preload invoked the shared channel')
  assert.deepEqual(answer, { ok: {} })
  assert.deepEqual(calls.map((call) => call.method), ['agent.info'])
})

test('a method that is not permitted is refused without reaching the bridge', async () => {
  calls.length = 0
  for (const method of ['turn.nope', 'loops.poll']) {
    const answer = await api.request(method)
    assert.equal(answer.error?.code, 'bad_request', method)
    assert.equal(answer.error.message, `not a permitted method: ${method}`)
  }
  assert.deepEqual(calls, [])
})

test('a session in a folder that was never offered is refused without reaching the bridge', async () => {
  calls.length = 0
  for (const method of ['session.open', 'session.new']) {
    const answer = await api.request(method, { directory: '/never/offered' })
    assert.equal(answer.error?.code, 'bad_request', method)
    assert.equal(answer.error.message, 'that is not a folder this app offered')
  }
  assert.deepEqual(calls, [])
})

test('a session in a folder the agent listed is forwarded', async () => {
  await api.request('session.list')
  calls.length = 0
  const answer = await api.request('session.open', { directory: '/work/offered' })
  assert.deepEqual(answer, { ok: {} })
  assert.ok(calls.some((call) => call.method === 'session.open'), 'the request reached the bridge')
})
