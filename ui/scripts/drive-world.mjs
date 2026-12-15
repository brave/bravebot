// The world a stub-service driver runs in: a model service this script serves, a disposable HOME
// and profile, and a launch against that profile.
//
// `launchWorld` passes `--user-data-dir` and the env it is given. `makeWorld` builds both inside
// a temporary root, so a driver that takes them from it never reaches the real profile.
// `drive-support.mjs` is the module that launches against the real one, and `ui/docs/testing.md`
// lists which drivers use which.
//
// `bridge` starts `bravebot-rpc` on a world's env, for a driver that has to seed the store through
// the real bridge before the app starts.
//
// `attachHostWindow` connects to the window a host started for the prototype drivers, over the
// debugging port the host passed it.
//
// `launchThemed` and `startProject` launch in the window size and colour scheme the screenshot
// drivers use, and the second also opens the project.
//
// `playwright-core` is loaded when a launch happens, so the helpers that only take a page or an
// app can be tested without a browser driver installed.
import { spawn } from 'node:child_process'
import { createServer } from 'node:http'
import { mkdtempSync, mkdirSync, writeFileSync, realpathSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { createInterface } from 'node:readline'
import { approveTrust, trustQuestion } from './drive-support.mjs'

const INHERITED = ['PATH', 'DISPLAY', 'XAUTHORITY', 'WAYLAND_DISPLAY', 'XDG_RUNTIME_DIR', 'DBUS_SESSION_BUS_ADDRESS', 'LANG']

export const listening = (server) => new Promise((resolve) => server.listen(0, '127.0.0.1', resolve))

/** The variables an app needs from the environment it was started in, where they are set. */
export const inheritedEnv = () =>
  Object.fromEntries(INHERITED.filter((key) => process.env[key]).map((key) => [key, process.env[key]]))

/**
 * The person's latest message that names a plan, as JSON text, or `""` when none does. The bridge adds
 * notes of its own after the prompt, such as where the session's scratch directory is, and earlier
 * turns' prompts stay above, so the latest user message is not always the one that names the plan.
 */
export function askedPlan(messages) {
  return JSON.stringify(messages.filter((message) => message.role === 'user' && JSON.stringify(message.content).includes('plan:')).at(-1) ?? '')
}

/**
 * A model service on an ephemeral port. `reply({ body, messages, round })` decides each POST and
 * returns `{ content }` or `{ tool: { name, arguments } }`, where `arguments` is an object and
 * `round` counts the POSTs so far, this one included. A GET lists one model.
 */
export async function startModelService(reply) {
  const rounds = []
  const service = createServer(async (request, response) => {
    let body = ''
    request.setEncoding('utf8')
    for await (const chunk of request) body += chunk
    if (request.method !== 'POST') {
      response.writeHead(200, { 'Content-Type': 'application/json' })
      return response.end(JSON.stringify({ data: [{ id: 'test' }] }))
    }
    rounds.push(body)
    const round = rounds.length
    const { content, tool, status } = await reply({ body, messages: JSON.parse(body).messages ?? [], round })
    // A status makes the service refuse the request, for a driver that needs a turn to fail.
    if (status) {
      response.writeHead(status, { 'Content-Type': 'application/json' })
      return response.end(JSON.stringify({ error: { message: 'refused by the test service' } }))
    }
    const delta = tool
      ? { role: 'assistant', tool_calls: [{ index: 0, id: `call-${round}`, type: 'function', function: { name: tool.name, arguments: JSON.stringify(tool.arguments) } }] }
      : { role: 'assistant', content }
    const chunk = { id: 'c1', object: 'chat.completion.chunk', model: 'test', choices: [{ index: 0, delta, finish_reason: tool ? 'tool_calls' : 'stop' }], usage: { prompt_tokens: 10, completion_tokens: 1, total_tokens: 11 } }
    response.writeHead(200, { 'Content-Type': 'text/event-stream' })
    response.end(`data: ${JSON.stringify(chunk)}\n\ndata: [DONE]\n\n`)
  })
  await listening(service)
  return { service, rounds }
}

/**
 * A temporary root holding `home`, `profile` and, unless `project` is false, `project`, with the
 * `local/test` provider written into `home/.bravebot/settings.json` and merged with `settings`.
 * `dirs` are further directories to create, relative to the root. `apiKey`, when given, is written
 * beside the provider's `baseURL`, for a driver whose service checks the bearer token. `env` is a
 * plain object for the driver to change before it launches.
 */
export function makeWorld(prefix, { service, baseURL, apiKey, realpath = true, project = true, dirs = [], settings = {} } = {}) {
  if (!service && !baseURL) throw new Error('makeWorld needs a service or a baseURL for the provider')
  const created = mkdtempSync(join(tmpdir(), prefix))
  const root = realpath ? realpathSync(created) : created
  const home = join(root, 'home')
  const profile = join(root, 'profile')
  const projectDir = project ? join(root, 'project') : undefined
  const directories = [join(home, '.bravebot'), profile, ...(project ? [projectDir] : []), ...dirs.map((dir) => join(root, dir))]
  for (const path of directories) mkdirSync(path, { recursive: true })
  writeFileSync(join(home, '.bravebot/settings.json'), JSON.stringify({
    provider: { local: { options: { baseURL: baseURL ?? `http://127.0.0.1:${service.address().port}/v1`, ...(apiKey === undefined ? {} : { apiKey }) }, models: { test: {} } } },
    model: 'local/test',
    ...settings,
  }))
  const env = Object.assign(inheritedEnv(), { HOME: home, XDG_CONFIG_HOME: join(home, '.config'), NO_PROXY: '127.0.0.1,localhost', BRAVEBOT_LOCALE: 'en-US' })
  return { root, home, project: projectDir, profile, env }
}

/**
 * The bridge on a world's HOME, for seeding the store before the app starts. `env` is the world's
 * env. `command` is the built `bravebot-rpc`, found from `ui/`, where the drivers run. Returns
 * `call(method, params)`, which resolves with the reply's `ok` and rejects with `method: code
 * message` on an error reply or when none comes in 30 seconds, `event(wanted)`, which takes the
 * first queued event `wanted` accepts and leaves the rest, and `close()`, which ends the bridge's
 * input, kills it and resolves once it has exited.
 */
export function bridge(env, command = resolve('../target/debug/bravebot-rpc')) {
  const child = spawn(command, [], { env, stdio: ['pipe', 'pipe', 'ignore'] })
  const pending = new Map()
  const events = []
  const waiters = []
  let asked = 0
  createInterface({ input: child.stdout }).on('line', (line) => {
    const message = JSON.parse(line)
    if (message.id !== undefined) pending.get(message.id)?.(message)
    else {
      events.push(message)
      for (const waiter of [...waiters]) waiter()
    }
  })
  const call = (method, params) => new Promise((done, failed) => {
    const id = ++asked
    const timer = setTimeout(() => failed(new Error(`${method} was never answered`)), 30000)
    pending.set(id, (message) => {
      clearTimeout(timer)
      if (message.error) failed(new Error(`${method}: ${message.error.code} ${message.error.message}`))
      else done(message.ok)
    })
    child.stdin.write(`${JSON.stringify({ id, method, params })}\n`)
  })
  const event = (wanted) => new Promise((done, failed) => {
    const timer = setTimeout(() => failed(new Error('the turn never ended')), 30000)
    const look = () => {
      const at = events.findIndex(wanted)
      if (at < 0) return
      waiters.splice(waiters.indexOf(look), 1)
      clearTimeout(timer)
      done(events.splice(at, 1)[0])
    }
    waiters.push(look)
    look()
  })
  const ended = new Promise((done) => child.once('exit', done))
  return { call, event, close: async () => { child.stdin.end(); child.kill(); await ended } }
}

export function launchArgs({ profile, linuxArgs = [], ci = process.env.CI, platform = process.platform }) {
  return ['.', ...(ci ? ['--no-sandbox'] : []), ...(platform === 'linux' ? ['--ozone-platform=x11', ...linuxArgs] : []), `--user-data-dir=${profile}`]
}

/**
 * Launch the app on `profile` with `env`, and return it with its first window and the messages of
 * the page errors the window raises. `timeout` is the window's default wait. The app is closed
 * again if the window never comes up.
 */
export async function launchWorld({ profile, env, linuxArgs = [], timeout = 30000, viewport }, start = launchElectron) {
  if (!profile || !env) throw new Error('launchWorld needs a profile and an env, or the app would run on the real ones')
  const app = await start({ args: launchArgs({ profile, linuxArgs }), env, timeout: 40000 })
  try {
    const page = await app.firstWindow()
    page.setDefaultTimeout(timeout)
    if (viewport) await page.setViewportSize(viewport)
    const errors = []
    page.on('pageerror', (error) => errors.push(error.message))
    return { app, page, errors }
  } catch (error) {
    await app.close().catch(() => undefined)
    throw error
  }
}

export async function launchElectron(options) {
  const { _electron: electron } = await import('playwright-core')
  return electron.launch(options)
}

/**
 * Connect over the debugging `port` of a window the host started, and return `{ browser, page }`
 * for the page whose URL holds `prototype.html`, looked for in every context every `pollMs` until
 * `deadlineMs` has passed. It then sets the page's default wait to 20 seconds and pushes the page's
 * errors onto `errors`: its `pageerror` messages, the text of its console errors other than a
 * failed resource load, and with `failedRequests` the URL of each failed request. When no page
 * comes up it closes the connection it made and rejects with the output `said()` returns by then.
 * `chromium`, `now` and `sleep` are for a test; the driver closes `browser` when it is done.
 */
export async function attachHostWindow({
  port,
  said,
  errors,
  failedRequests = false,
  deadlineMs = 40_000,
  pollMs = 300,
  chromium,
  now = Date.now,
  sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms)),
}) {
  const driver = chromium ?? (await import('playwright-core')).chromium
  const started = now()
  let browser
  let page
  while (!page) {
    if (now() - started > deadlineMs) {
      await browser?.close().catch(() => undefined)
      throw new Error(`the window never came up. The host said:\n${said()}`)
    }
    try {
      browser ??= await driver.connectOverCDP(`http://127.0.0.1:${port}`)
      page = browser.contexts().flatMap((context) => context.pages()).find((candidate) => candidate.url().includes('prototype.html'))
    } catch {
      browser = undefined
    }
    if (!page) await sleep(pollMs)
  }
  page.setDefaultTimeout(20_000)
  page.on('pageerror', (error) => errors.push(error.message))
  if (failedRequests) page.on('requestfailed', (request) => errors.push(`${request.url()} failed`))
  page.on('console', (message) => message.type() === 'error' && !/Failed to load resource/.test(message.text()) && errors.push(message.text()))
  return { browser, page }
}

/** Answer the native folder picker with `project`, press Open project and answer the trust question. */
export async function openProject(page, app, project, { trust = true } = {}) {
  await app.evaluate(({ dialog }, path) => {
    dialog.showOpenDialog = async () => ({ canceled: false, filePaths: [path] })
  }, project)
  await page.getByRole('button', { name: 'Open project', exact: true }).click()
  const question = trustQuestion(page)
  if (trust) await approveTrust(question)
  else await question.getByRole('button', { name: "Don't trust", exact: true }).click()
  await question.waitFor({ state: 'hidden' })
}

const THEMED_VIEWPORT = { width: 1200, height: 800 }

/**
 * `launchWorld` in a 1200 by 800 window (or `viewport`) that prefers the `theme` colour scheme, `dark`
 * or otherwise light, for the screenshots a driver takes in the theme it was asked for. A driver that
 * has to do something between the launch and opening a project, or that starts the app again on the
 * same profile, takes this and calls `openProject` itself. The app is closed again if the colour
 * scheme cannot be set.
 */
export async function launchThemed({ theme, viewport = THEMED_VIEWPORT, ...launch }, start) {
  const launched = await launchWorld({ ...launch, viewport }, start)
  try {
    await launched.page.emulateMedia({ colorScheme: theme === 'dark' ? 'dark' : 'light' })
  } catch (error) {
    await launched.app.close().catch(() => undefined)
    throw error
  }
  return launched
}

/**
 * `launchThemed` and then `openProject` for `project`, answering its trust question as `trust` says.
 * Returns what `launchWorld` does. The app is closed again if either step fails, since the caller
 * is given no app to close.
 */
export async function startProject({ project, trust, ...launch }, start) {
  const launched = await launchThemed(launch, start)
  try {
    await openProject(launched.page, launched.app, project, { trust })
  } catch (error) {
    await launched.app.close().catch(() => undefined)
    throw error
  }
  return launched
}
