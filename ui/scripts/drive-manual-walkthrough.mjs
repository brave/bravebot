// The manual 0.9 walkthrough through real Electron IPC, Rust bridge and files.
// Only the model server and the OS file-picker result are substituted.
import assert from 'node:assert/strict'
import { createServer } from 'node:http'
import { mkdtempSync, mkdirSync, writeFileSync, readFileSync, existsSync, realpathSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as delay } from 'node:timers/promises'
import { inheritedEnv, launchWorld, listening } from './drive-world.mjs'
import { COMPOSER_NAME, APPROVE_BUTTON, trustQuestion } from './drive-support.mjs'

const { version } = JSON.parse(readFileSync(new URL('../package.json', import.meta.url), 'utf8'))
const root = mkdtempSync(join(tmpdir(), 'bravebot-walkthrough-'))
const home = join(root, 'home'), project = join(root, 'project'), profile = join(root, 'profile')
for (const path of [join(home, '.bravebot'), project, profile]) mkdirSync(path, { recursive: true })
const original = 'The release colour is blue.\n', changed = 'The release colour is green.\n'
writeFileSync(join(project, 'notes.txt'), original)
writeFileSync(join(project, 'watched.txt'), 'Waiting for changes.\n')
const override = join(root, 'override.json'), malformed = join(root, 'invalid.json')
writeFileSync(override, '{}\n'); writeFileSync(malformed, '{broken')
const hookLog = join(root, 'hook-ran'), hookScript = join(root, 'hook.cjs')
writeFileSync(hookScript, 'require("node:fs").appendFileSync(process.argv[2], "finished\\n")')
const fixtureToken = 'walkthrough-only-fake-token'
const requests = [], failures = [], steps = []
let app, page, toolId = 0
const content = text => ({ content: text })
const tool = (name, args) => ({ tool_calls: [{ index: 0, id: `call_${++toolId}`, type: 'function', function: { name, arguments: JSON.stringify(args) } }] })
const lastTool = body => body.messages.filter(m => m.role === 'tool').at(-1)?.content ?? ''
const reference = body => {
  const ref = lastTool(body).match(/ref:\d+/)?.[0]
  assert(ref, `Expected quarantined reference: ${lastTool(body)}`)
  return ref
}
const server = createServer(async (req, res) => {
  try {
    let raw = ''; for await (const chunk of req) raw += chunk
    const body = JSON.parse(raw); requests.push(body)
    assert.equal(req.headers.authorization, `Bearer ${fixtureToken}`)
    const next = steps.shift()
    assert(next, `Unexpected model request: ${JSON.stringify(body.messages.slice(-2))}`)
    const delta = await next(body)
    if (delta === null) { res.writeHead(200, { 'Content-Type': 'text/event-stream' }); res.flushHeaders(); return }
    res.writeHead(200, { 'Content-Type': 'text/event-stream' })
    res.end(`data: ${JSON.stringify({ model: 'test', choices: [{ index: 0, delta, finish_reason: delta.tool_calls ? 'tool_calls' : 'stop' }], usage: { prompt_tokens: 12, completion_tokens: 9, total_tokens: 21 } })}\n\ndata: [DONE]\n\n`)
  } catch (error) { failures.push(String(error)); res.writeHead(500); res.end('Fixture assertion failed') }
})
await listening(server)
function writeFixtureSettings(model) {
  writeFileSync(join(home, '.bravebot/settings.json'), JSON.stringify({ provider: { local: { options: { baseURL: `http://127.0.0.1:${server.address().port}/v1`, apiKey: fixtureToken }, models: { test: {} } } }, model }))
}
writeFixtureSettings('local/test')
// The usage ping off, so its notice does not take the composer height the narrow approval steps are measured at.
const env = Object.assign(inheritedEnv(), { HOME: home, XDG_CONFIG_HOME: join(home, '.config'), NO_PROXY: '127.0.0.1,localhost', BRAVEBOT_USAGE_PING: '0', BRAVEBOT_DEFAULT_MODEL: 'claude-3-haiku' })
async function until(predicate, label) {
  const deadline = Date.now() + 20000
  while (!await predicate()) { assert(Date.now() < deadline, `${label} timed out; fixture errors: ${failures}`); await delay(50) }
}
try {
  // Under xvfb the GPU process's GL start can hold the hidden window's first paint past a click's timeout on a fresh runner.
  const world = await launchWorld({ profile, env, linuxArgs: ['--disable-gpu'], timeout: 15000, viewport: { width: 1350, height: 900 } })
  app = world.app; page = world.page
  const uiErrors = world.errors
  await app.evaluate(({ dialog }, project) => {
    globalThis.walkthroughPicker = { path: project, calls: [] }
    dialog.showOpenDialog = async (_window, options) => {
      globalThis.walkthroughPicker.calls.push(options)
      return { canceled: false, filePaths: [globalThis.walkthroughPicker.path] }
    }
  }, project)
  await page.evaluate(() => {
    window.walkthroughEvents = []
    window.bravebot.onEvent(event => window.walkthroughEvents.push(event))
  })
  const events = () => page.evaluate(() => window.walkthroughEvents)
  const completed = async () => (await events()).filter(e => e.event === 'turn.done' || e.event === 'turn.error').length
  const send = async prompt => {
    const before = await completed()
    await trustQuestion(page).waitFor({ state: 'hidden' })
    await page.getByRole('textbox', { name: COMPOSER_NAME }).fill(prompt)
    await page.getByRole('button', { name: 'Send', exact: true }).click()
    return before
  }
  const done = async before => {
    await until(async () => await completed() > before, 'turn completion')
    assert.deepEqual(failures, []); assert.equal(steps.length, 0, 'all scripted responses consumed')
    const terminal = (await events()).filter(e => e.event === 'turn.done' || e.event === 'turn.error').at(-1)
    assert.equal(terminal.event, 'turn.done', JSON.stringify(terminal))
    return terminal
  }
  // Settings take the window rather than opening a dialog; the agent's configuration is its own page.
  const settings = page.locator('[data-test="settings-view"]')
  const openSettings = async () => {
    await page.getByRole('button', { name: 'Settings', exact: true }).click()
    await settings.locator('[data-test="settings-page-agent"]').click()
  }
  const closeSettings = async () => { await page.keyboard.press('Escape'); await settings.waitFor({ state: 'detached' }) }
  // The chat view stays mounted under the settings, and must be out of reach of Tab while it is.
  const inertBehind = async () => assert.equal(await page.locator('.app-main').evaluate(el => el.inert), true, 'the chat view is inert under the settings')
  const fits = async locator => assert(await locator.evaluate(el => el.scrollWidth <= el.clientWidth + 1), 'content fits its width')
  // A card's approval stays shut until the rows it rests on have been on screen at this width, so read it top to bottom first.
  const readThrough = async card => {
    await card.evaluate(async card => {
      const entries = card.closest('.entries')
      const frames = () => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)))
      const top = card.getBoundingClientRect().top - entries.getBoundingClientRect().top + entries.scrollTop
      const furthest = () => entries.scrollHeight - entries.clientHeight
      for (let at = Math.max(0, top - 24); ; at += 120) {
        // The transcript follows a new entry with a smooth scroll, which on a slow host is still running
        // here and carries the first step past the card's head, so a step is sent again until it holds.
        const target = Math.min(at, furthest()), until = performance.now() + 5000
        do { entries.scrollTo({ top: target, behavior: 'instant' }); await frames() } while (Math.abs(entries.scrollTop - target) > 1 && performance.now() < until)
        if (at >= furthest() - 1) break
      }
    })
    await card.locator(`${APPROVE_BUTTON}:not([aria-disabled="true"])`).waitFor()
  }
  const hasFocus = (locator) => locator.evaluate(el => {
    if (el === document.activeElement) return true
    const root = el.getRootNode()
    return root instanceof ShadowRoot && root.host === document.activeElement && root.activeElement === el
  })
  const fillField = async (scope, name, value) => {
    const field = scope.getByRole('textbox', { name, exact: true })
    // One call: a gap after fill lets the controlled field render the old value
    // before `input` commits it.
    await field.evaluate((el, next) => {
      el.value = next
      el.dispatchEvent(new InputEvent('input', { bubbles: true, composed: true, data: next, inputType: 'insertText' }))
      el.dispatchEvent(new Event('change', { bubbles: true }))
    }, value)
  }
  const tabCycle = async dialog => {
    const buttons = dialog.locator('button:visible:enabled')
    await buttons.last().focus(); await page.keyboard.press('Tab')
    assert(await hasFocus(buttons.first()), 'Tab wraps inside dialog')
    await page.keyboard.press('Shift+Tab')
    assert(await hasFocus(buttons.last()), 'Shift+Tab wraps inside dialog')
  }

  // Sidebar children retain their open width during folding; button margins must fit too.
  const sidebar = page.locator('#sessions-column')
  const settingsButton = sidebar.getByRole('button', { name: 'Settings', exact: true })
  await settingsButton.waitFor()
  const divider = page.locator('.gutter').first()
  for (const [key, presses, expectedWidth] of [['Home', 1, 260], ['Shift+ArrowLeft', 2, 220], ['Shift+ArrowRight', 7, 400]]) {
    await divider.focus()
    for (let i = 0; i < presses; i++) await page.keyboard.press(key)
    await until(async () => Math.abs((await sidebar.boundingBox()).width - expectedWidth) < 1, 'sidebar resized')
    for (const tab of ['Chats', 'Bots']) {
      await sidebar.getByRole('button', { name: tab, exact: true }).click()
      const panel = await sidebar.boundingBox(), button = await settingsButton.boundingBox()
      assert(button.x >= panel.x && button.x + button.width <= panel.x + panel.width,
        `Settings stays inside ${tab} sidebar at ${expectedWidth}px: ${JSON.stringify({ panel, button })}`)
      assert(await settingsButton.evaluate(el => el.scrollWidth <= el.clientWidth), 'settings label fits')
    }
  }
  await sidebar.getByRole('button', { name: 'Chats', exact: true }).click()
  await divider.focus(); await page.keyboard.press('Home')
  console.log('PASS: Settings button fits both sidebar tabs at default/minimum/maximum widths')

  // 1–2: diagnostics, keyboard navigation, real override validation and clearing.
  await openSettings()
  // The model service and its build are the Providers page; diagnostics stay on Agent settings.
  await settings.locator('[data-test="settings-page-providers"]').click()
  await settings.getByText('Model service configured', { exact: true }).waitFor()
  assert.match(await settings.innerText(), new RegExp(version.replaceAll('.', '\\.')))
  await settings.locator('[data-test="settings-page-agent"]').click()
  await settings.getByRole('button', { name: 'Refresh diagnostics' }).click()
  // One page of stacked sections rather than tabs.
  for (const name of ['Connection', 'Hooks', 'Run settings']) await settings.getByRole('heading', { name, exact: true, level: 2 }).waitFor()
  // Log detail against the real agent (DIAG-11): the level it reports is shown, and a level chosen
  // is set in the running agent, whose settings report then states it.
  const levelControl = settings.locator('[data-test="settings-log-level"]')
  const levelShown = () => levelControl.evaluate(el => el.value)
  await until(async () => await levelShown() === 'error', 'the agent reports error')
  for (const [option, level, note] of [['Everything (debug)', 'debug', 'Logs are written here as the agent works.'], ['Errors only', 'error', 'Logs are written here when something fails. It may be empty until then.']]) {
    await levelControl.click()
    await page.getByRole('option', { name: option, exact: true }).click()
    await settings.getByText(note, { exact: true }).waitFor()
    await until(async () => await levelShown() === level, `the agent reports ${level}`)
    assert.equal((await page.evaluate(() => window.bravebot.request('settings.inspect', {}))).ok.logs.level, level, 'the running agent states the level chosen')
  }
  console.log('PASS: Log detail sets the level of the running agent')
  await app.evaluate((_, path) => { globalThis.walkthroughPicker.path = path }, override)
  await settings.getByRole('button', { name: 'Choose settings file…' }).click()
  await settings.getByText('Run override selected. Future turns and model discovery use it.', { exact: true }).waitFor()
  assert((await settings.innerText()).includes(override))
  await app.evaluate((_, path) => { globalThis.walkthroughPicker.path = path }, malformed)
  await settings.getByRole('button', { name: 'Choose settings file…' }).click()
  await settings.getByRole('alert').waitFor()
  assert((await settings.innerText()).includes(override), 'invalid selection preserves previous override')
  await settings.getByRole('button', { name: 'Clear override' }).click()
  await settings.getByText('No override selected', { exact: true }).waitFor()
  await inertBehind()
  await closeSettings()
  // Focus goes back on the next animation frame, after the panel has detached.
  await until(() => hasFocus(page.getByRole('button', { name: 'Settings', exact: true })), 'focus back on Settings')
  console.log('PASS: real diagnostics, override selection/validation/clearing, stacked sections and focus')

  // Simulate a gateway settings file without a model selection: it retains the Brave default.
  writeFixtureSettings(undefined)
  await app.evaluate((_, path) => { globalThis.walkthroughPicker.path = path }, project)
  await page.getByRole('button', { name: 'Open project', exact: true }).click()
  await page.getByRole('button', { name: "Don't trust", exact: true }).click()
  await page.getByText('Context not yet measured', { exact: true }).waitFor()
  const failedSetup = await send('Reply with manual check ready. Do not use tools.')
  await until(async () => await completed() > failedSetup, 'unconfigured selected model')
  await page.getByText('Choose a model from your configured service', { exact: true }).waitFor()
  assert.equal(requests.length, 0, 'wrong backend must not receive the gateway token')
  await page.getByRole('button', { name: /^Choose model:/ }).click()
  await page.locator('leo-option[value="local/test"]').click()
  // Set the default for later fresh-session scenarios; the active session is fixed by the UI selection.
  writeFixtureSettings('local/test')
  steps.push(() => content('manual check ready'))
  await done(await send('Reply with manual check ready. Do not use tools.'))
  await page.getByText('12 context tokens at last request', { exact: false }).waitFor()
  steps.push(() => null)
  const beforeCancel = await send('Wait while I test Stop.')
  await until(() => steps.length === 0, 'held model request')
  await page.getByRole('button', { name: 'Stop', exact: true }).click()
  await until(async () => await completed() > beforeCancel, 'cancelled turn')
  await page.getByText('Task stopped', { exact: true }).waitFor()
  console.log('PASS: file API key, wrong-backend diagnosis and model-picker recovery, context and cancellation')

  // 4: edit hooks in the UI, execute the saved hook, then remove and prove it stays removed.
  await openSettings()
  await settings.getByRole('button', { name: 'Add hook', exact: true }).click()
  await settings.locator('[data-test="hook-when-0"]').click()
  await page.getByRole('option', { name: 'Turn ends', exact: true }).click()
  await fillField(settings, 'Program', process.execPath)
  for (const [i, arg] of [hookScript, hookLog].entries()) {
    await settings.getByRole('button', { name: 'Add argument', exact: true }).click()
    await fillField(settings, `Argument ${i + 1}`, arg)
  }
  await settings.getByRole('button', { name: 'Save hooks', exact: true }).click()
  await settings.getByText('Hooks saved. They apply when the next turn starts.').waitFor()
  assert.deepEqual(JSON.parse(readFileSync(join(home, '.bravebot/hooks.json'), 'utf8')).hooks[0].run, [process.execPath, hookScript, hookLog])
  await closeSettings()
  steps.push(() => content('Hook verification finished.'))
  await done(await send('Run the hook verification.'))
  assert.equal(readFileSync(hookLog, 'utf8'), 'finished\n')
  await openSettings()
  await settings.getByRole('button', { name: 'Remove hook', exact: true }).click()
  await settings.getByRole('button', { name: 'Save hooks', exact: true }).click()
  await settings.getByText('Hooks saved. They apply when the next turn starts.').waitFor(); await closeSettings()
  steps.push(() => content('Hook removed.'))
  await done(await send('Check the next turn after removing the hook.'))
  assert.equal(readFileSync(hookLog, 'utf8'), 'finished\n')
  console.log('PASS: UI-saved hook executes; removed hook no longer executes')

  // 5: actual poller (not a synthetic watch event), a path outside the project, per-watch stop and stop-all.
  await page.setViewportSize({ width: 560, height: 780 })
  await page.getByRole('button', { name: 'More', exact: true }).click(); await page.getByRole('menuitem', { name: 'File watches…', exact: true }).click()
  const watches = page.getByRole('dialog', { name: 'File watches', exact: true })
  await fillField(watches, 'Project file', '../outside.txt')
  await watches.getByRole('button', { name: 'Watch file', exact: true }).click()
  await watches.getByRole('alert').waitFor()
  await fillField(watches, 'Project file', 'watched.txt')
  await watches.getByRole('button', { name: 'Watch file', exact: true }).click()
  await watches.getByRole('button', { name: 'Stop watching watched.txt', exact: true }).waitFor()
  assert.match(await watches.innerText(), /Watching · Expires in/)
  await fits(watches); await tabCycle(watches)
  await page.keyboard.press('Escape')
  const beforeWatch = await completed()
  steps.push(body => { assert(JSON.stringify(body).includes('watched.txt')); assert(!JSON.stringify(body).includes('PRIVATE_WATCH_CONTENT')); return content('File watch observed.') })
  writeFileSync(join(project, 'watched.txt'), 'PRIVATE_WATCH_CONTENT changed')
  await done(beforeWatch)
  await page.getByText(/File watch \d+: watched.txt/).waitFor()
  await page.getByRole('button', { name: 'More', exact: true }).click(); await page.getByRole('menuitem', { name: 'File watches…', exact: true }).click()
  await watches.getByRole('button', { name: 'Stop watching watched.txt', exact: true }).click()
  await watches.getByText('No files watched.', { exact: false }).waitFor()
  const requestCount = requests.length
  writeFileSync(join(project, 'watched.txt'), 'Another PRIVATE_WATCH_CONTENT change')
  await delay(6500)
  assert.equal(requests.length, requestCount, 'stopped watch cannot start a turn')
  for (const path of ['notes.txt', 'watched.txt']) {
    await fillField(watches, 'Project file', path)
    await watches.getByRole('button', { name: 'Watch file', exact: true }).click()
    await watches.getByRole('button', { name: `Stop watching ${path}`, exact: true }).waitFor()
  }
  await watches.getByRole('button', { name: 'Stop all watches', exact: true }).click()
  await watches.getByText('No files watched.', { exact: false }).waitFor()
  await page.keyboard.press('Escape'); await page.setViewportSize({ width: 1350, height: 900 })
  console.log('PASS: real file watch, outside-the-project error, narrow dialog, stop and stop-all')

  // 6: real quarantined read -> checker -> decision -> planner, across fresh sessions.
  const checker = () => content('{"verdict":"safe","reason":"Plain release notes."}')
  const leaveConfined = async () => { await page.locator('.confirm.vouch').getByRole('button', { name: 'Leave it confined', exact: true }).evaluate(el => el.click()) }
  const vetSteps = accepted => [
    () => tool('read_file', { path: 'notes.txt' }),
    checker,
    body => { assert(!lastTool(body).includes(original.trim())); return tool('vet_content', { ref: reference(body), expects: 'Release notes, to identify the release colour.' }) },
    body => { assert(JSON.stringify(body).includes(original.trim()), 'checker receives content'); return content('{"verdict":"safe","reason":"Plain release notes."}') },
    body => { assert.equal(lastTool(body).includes(original.trim()), accepted, 'only an approved read reaches planner'); return content(accepted ? 'The release colour is blue.' : 'I respected the refusal.') },
  ]
  for (const [caseIndex, accepted] of [false, true, false].entries()) {
    // A new chat in the project used last, which is the one this walkthrough opened.
    await page.getByRole('button', { name: 'New chat', exact: true }).click()
    await page.getByRole('button', { name: "Don't trust", exact: true }).click()
    steps.push(...vetSteps(accepted))
    const before = await send(`Read notes.txt using vet_content. Verification ${caseIndex}: ${accepted ? 'approve' : 'reject'}.`)
    await leaveConfined()
    const card = page.locator('.vetted-read')
    await card.getByText('No instructions detected', { exact: true }).waitFor()
    assert((await card.innerText()).includes(original.trim()))
    assert((await card.innerText()).includes('Release notes, to identify the release colour.'))
    assert((await card.innerText()).includes('Plain release notes.'))
    await page.setViewportSize({ width: 560, height: 780 }); await fits(card)
    if (accepted) await readThrough(card)
    const action = card.getByRole('button', { name: accepted ? 'Let the planner read once' : 'Keep it out', exact: true })
    await action.click()
    const terminal = await done(before)
    assert.deepEqual(terminal.data.trust.rules, [], 'one-time approval does not create standing trust')
    await page.setViewportSize({ width: 1350, height: 900 })
  }
  console.log('PASS: vetted rejection/approval, no standing trust in fresh sessions, narrow approval actions')

  // Pending approvals stay with their session, and a real Stop invalidates the request.
  steps.push(...vetSteps(true).slice(0, 4))
  const beforePending = await send('Pending approval routing check for notes.txt.')
  await leaveConfined()
  await page.locator('.vetted-read').getByRole('button', { name: 'Let the planner read once', exact: true }).waitFor()
  const pendingSession = (await events()).filter(e => e.event === 'vet.request').at(-1).session
  await page.locator('.session').filter({ hasText: 'Reply with manual check ready.' }).click()
  assert.equal(await page.locator('.vetted-read').count(), 0, 'another session must not show pending evidence')
  // The active conversation was the last fresh session; find its sidebar row by its handle's persisted id.
  const sessionRows = await page.evaluate(async () => (await window.bravebot.request('session.list')).ok.sessions)
  const pendingDone = (await events()).filter(e => e.event === 'turn.done' && e.session === pendingSession).at(-1)
  const pendingRow = sessionRows.find(row => row.id === pendingDone.data.id)
  assert(pendingRow, 'originating session is persisted')
  await page.locator('.session').filter({ hasText: pendingRow.title }).last().click()
  await page.locator('.vetted-read').getByRole('button', { name: 'Let the planner read once', exact: true }).waitFor()
  await page.getByRole('button', { name: 'Stop', exact: true }).click()
  await until(async () => await completed() > beforePending, 'pending approval cancellation')
  await until(async () => await page.getByRole('button', { name: 'Let the planner read once', exact: true }).count() === 0, 'approval invalidated')
  assert.deepEqual(failures, [])
  console.log('PASS: real background approval isolation and cancellation')

  // 7: real isolated processor -> write review -> decision, with filesystem assertions.
  for (const accepted of [false, true]) {
    steps.push(
      () => tool('read_file', { path: 'notes.txt' }),
      checker,
      body => tool('spawn_processor', { reads: [reference(body)], instruction: 'Change blue to green; return the complete document.' }),
      body => { assert(JSON.stringify(body).includes(original.trim())); return content(`Changed blue to green.\n===== the document starts here =====\n${changed}`) },
      body => tool('write_file', { path: 'notes.txt', contents_ref: reference(body) }),
      () => content(accepted ? 'Approved write finished.' : 'Rejected write finished.'),
    )
    const before = await send('Use an isolated processor to change blue to green in notes.txt and propose the write.')
    await leaveConfined()
    const card = page.locator('.confirm.untrusted').last()
    await card.getByText('Processor’s remark · untrusted', { exact: true }).waitFor()
    await card.getByText('Changed blue to green.', { exact: true }).waitFor()
    assert.equal(readFileSync(join(project, 'notes.txt'), 'utf8'), original, 'no write before approval')
    await page.setViewportSize({ width: 560, height: 780 }); await fits(card)
    if (accepted) await readThrough(card)
    await card.getByRole('button', { name: accepted ? 'Apply this change' : 'Don’t write', exact: true }).evaluate(el => el.click())
    await done(before)
    assert.equal(readFileSync(join(project, 'notes.txt'), 'utf8'), accepted ? changed : original)
    await page.setViewportSize({ width: 1350, height: 900 })
  }
  console.log('PASS: processor remarks and real rejected/approved file writes')

  // 7b: Open in default app asks about a file the system may run, through the real IPC handler. The
  // dialog and the shell are replaced first, since an unanswered question or a launched app would
  // land on the screen of whoever runs this.
  writeFileSync(join(project, 'tool.command'), '#!/bin/sh\ntouch ran\n')
  await app.evaluate(({ dialog, shell }) => {
    const probe = globalThis.openProbe = { asked: [], opened: [], shown: [], answer: 'Cancel' }
    probe.dialog = dialog.showMessageBox = async (...args) => {
      const options = args.at(-1)
      probe.asked.push({ parented: args.length === 2 && typeof args[0]?.id === 'number', buttons: options.buttons, detail: options.detail })
      return { response: options.buttons.indexOf(probe.answer), checkboxChecked: false }
    }
    probe.openPath = shell.openPath = async path => { probe.opened.push(path); return '' }
    probe.showItemInFolder = shell.showItemInFolder = path => { probe.shown.push(path) }
  })
  assert(await app.evaluate(({ dialog, shell }) => dialog.showMessageBox === globalThis.openProbe.dialog && shell.openPath === globalThis.openProbe.openPath && shell.showItemInFolder === globalThis.openProbe.showItemInFolder), 'the dialog and the shell are replaced')
  if (await page.locator('.fold-toggle.right').getAttribute('aria-expanded') === 'false') await page.locator('.fold-toggle.right').click()
  await page.getByRole('tab', { name: 'Files', exact: true }).click()
  await page.getByRole('button', { name: 'Read the folder again' }).click()
  const openFromFiles = async (name, answer, settled) => {
    await app.evaluate((_, answer) => { globalThis.openProbe.answer = answer }, answer)
    await page.locator('.tree-list[role="tree"] > li > .tree-row').filter({ has: page.getByText(name, { exact: true }) }).dblclick()
    const preview = page.getByRole('dialog', { name: `Preview ${name}` })
    await preview.getByRole('button', { name: 'Open in default app' }).click()
    await until(async () => settled(await app.evaluate(() => globalThis.openProbe)), `Open in default app on ${name}`)
    await preview.getByRole('button', { name: 'Done', exact: true }).click()
    await preview.waitFor({ state: 'hidden' })
    return app.evaluate(() => globalThis.openProbe)
  }
  const target = name => realpathSync(join(project, name))
  let probe = await openFromFiles('tool.command', 'Cancel', p => p.asked.length === 1)
  assert.equal(probe.asked[0].parented, true)
  assert.deepEqual(probe.asked[0].buttons, ['Open', 'Show in folder', 'Cancel'])
  assert.match(probe.asked[0].detail, /^"tool\.command" .* outside the sandbox\./)
  probe = await openFromFiles('tool.command', 'Open', p => p.opened.length === 1)
  assert.equal(probe.asked.length, 2)
  probe = await openFromFiles('notes.txt', 'Cancel', p => p.opened.length === 2)
  // Cancel is silent in the window, so what it reached is read once the later answers have run: a
  // Cancel that opened or showed the file would have left a third entry.
  assert.equal(probe.asked.length, 2, 'a text file is not asked about')
  assert.deepEqual([probe.opened, probe.shown], [[target('tool.command'), target('notes.txt')], []])
  console.log('PASS: Open in default app asks about a program, and opens a document without asking')

  // 7c: the planner's questions are put one at a time with their position, a skip moves on to the
  // next question, and the planner gets one result with a paragraph per question (ASK-6).
  await page.setViewportSize({ width: 1350, height: 900 })
  await page.getByRole('button', { name: 'New chat', exact: true }).click()
  await page.getByRole('button', { name: "Don't trust", exact: true }).click()
  const questions = [
    { header: 'Colour', question: 'Which colour is the release?', options: [{ label: 'Blue' }, { label: 'Green', detail: 'The newer one' }] },
    { header: 'Name', question: 'What is the release called?' },
    { header: 'Platforms', question: 'Which platforms does it ship for?', multiple: true, options: [{ label: 'Linux' }, { label: 'macOS' }] },
  ]
  steps.push(
    () => tool('ask_user', { questions }),
    body => {
      const result = lastTool(body)
      const paragraphs = result.split('\n\n').slice(1)
      assert(result.startsWith('Result of ask_user:'), result)
      assert.equal(paragraphs.length, 3, `one paragraph per question: ${result}`)
      assert.deepEqual(paragraphs[0].split('\n'), [questions[0].question, 'The user chose: Green'])
      assert.equal(paragraphs[1].split('\n')[0], questions[1].question)
      assert.match(paragraphs[1], /The user declined to answer\./, 'the skipped question reads as a decline')
      assert.deepEqual(paragraphs[2].split('\n'), [questions[2].question, 'The user chose:', '- Linux', '- macOS'])
      return content('The release is green for both platforms.')
    },
  )
  const beforeAsk = await send('Ask me about the release before you write anything.')
  const series = page.locator('.confirm.ask')
  const position = series.locator('.confirm-head .path')
  const next = series.getByRole('button', { name: 'Next', exact: true })
  const lastly = series.getByRole('button', { name: 'Answer', exact: true })
  // Only the question being put is on screen, and the others wait their turn.
  const onlyAsking = async (at, text) => {
    await position.getByText(`the agent is asking (${at} of 3)`, { exact: true }).waitFor()
    assert.equal(await series.locator('.ask-question').count(), 1, 'one question at a time')
    assert.equal(await series.locator('.ask-question .question').innerText(), text)
    for (const other of questions.filter(one => one.question !== text)) assert.equal(await series.getByText(other.question, { exact: true }).count(), 0, `${other.question} is not drawn yet`)
  }
  // The pressed button is shut once the next question is drawn, so focus has to be put in the card.
  const focusInCard = () => page.evaluate(() => Boolean(document.activeElement?.closest('.confirm.ask')))
  await onlyAsking(1, questions[0].question)
  assert.equal(await next.isDisabled(), true, 'nothing picked is not an answer')
  await series.locator('.choice').filter({ hasText: 'Green' }).click()
  assert.equal(await next.isDisabled(), false)
  await next.click()
  await onlyAsking(2, questions[1].question)
  assert.equal(await focusInCard(), true, 'focus left the card when the next question was drawn')
  assert.equal(await series.locator('.choice.picked').count(), 0, 'a pick does not carry to the next question')
  assert.equal(await next.isDisabled(), true)
  await series.getByRole('button', { name: 'Skip', exact: true }).click()
  await onlyAsking(3, questions[2].question)
  assert.equal(await focusInCard(), true, 'focus left the card when a skip drew the next question')
  assert.equal(await lastly.isDisabled(), true)
  await series.locator('.choice').filter({ hasText: 'Linux' }).click()
  // Another conversation and back draws the card again, at the question it was on with its pick.
  await page.locator('.session').filter({ hasText: 'Reply with manual check ready.' }).click()
  assert.equal(await page.locator('.confirm.ask').count(), 0, 'another conversation does not show the series')
  await page.locator('.session').filter({ hasText: 'Waiting for your answer' }).click()
  await onlyAsking(3, questions[2].question)
  assert.equal(await series.locator('.choice.picked').innerText(), 'Linux', 'the pick was lost')
  await series.locator('.choice').filter({ hasText: 'macOS' }).click()
  await lastly.click()
  await done(beforeAsk)
  assert.deepEqual(await series.locator('.asked-answer .given').allInnerTexts(), ['Green', 'Declined', 'Linux, macOS'])
  assert.equal(await series.locator('.choice').count(), 0, 'an answered series offers nothing')
  console.log('PASS: questions are put one at a time with their position, a skip moves on, and the planner reads each answer')

  // 8: settings narrow layout and cleanup assertions.
  await page.setViewportSize({ width: 560, height: 780 })
  if (await page.locator('.app.left-folded').count()) await page.getByRole('button', { name: 'Chat list', exact: true }).click()
  await openSettings(); await settings.getByRole('heading', { name: 'Run settings', exact: true, level: 2 }).waitFor()
  await fits(settings.locator('.settings-main')); await inertBehind(); await closeSettings()
  assert.deepEqual(JSON.parse(readFileSync(join(home, '.bravebot/hooks.json'), 'utf8')).hooks, [])
  assert(existsSync(hookLog)); assert.deepEqual(uiErrors, []); assert.deepEqual(failures, [])
  const picks = await app.evaluate(() => globalThis.walkthroughPicker.calls)
  assert(picks.some(p => p.title === 'Choose run settings' && p.properties.includes('openFile')))
  assert(picks.some(p => p.properties.includes('openDirectory')))
  console.log('PASS: manual walkthrough against real application/backend; no paid model requests')
} catch (error) {
  console.error('Fixture failures:', failures)
  if (page) { await page.screenshot({ path: join(tmpdir(), 'bravebot-walkthrough-failure.png') }).catch(() => {}); console.error((await page.locator('body').innerText()).slice(-7000)) }
  throw error
} finally {
  if (app) await app.close()
  server.closeAllConnections()
  await new Promise(resolve => server.close(resolve))
  rmSync(root, { recursive: true, force: true })
}
