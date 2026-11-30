// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

// The desktop as a client of `bravebot-host` with a paired phone watching its session (decision 18),
// through the real host listening on loopback, the real app, the command-line phone and a model
// service this script serves itself. Nothing is paid for and nothing leaves the machine.
//
// The phone is paired through what the person types on the host and joins the session the desktop
// opened. The desktop's trust question, and its question about a fetch, each show a box for the
// phone, unticked. The script ticks it and answers yes, and reads off the phone's side that the
// phone was not stopped. A second fetch answered yes with the box left unticked stops the phone,
// which is the control. The phone is then approved again on the host, ticked on a third fetch and
// revoked while that question waits, and its row stays, unticked and disabled. In a second session,
// a new phone ticked on a fetch is revoked and another is paired under its name: that one is
// unticked, and the yes stops it. Pictures of each question are kept in light and dark.
//
// Needs `bravebot-host` built (`pnpm run bridge`), the command-line phone built
// (`cargo build -p bravebot-listener --example phone --features testing`), the app built
// (`electron-vite build`) and the shared client built (`pnpm --dir ../packages/agent-client run build`).
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { createServer } from 'node:http'
import { existsSync, mkdirSync, realpathSync, writeFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { listening, makeWorld, startModelService } from './drive-world.mjs'
import { SHOTS_DIR } from './drive-support.mjs'

const here = dirname(fileURLToPath(import.meta.url))
const ui = join(here, '..')
const electronPath = createRequire(import.meta.url)('electron')
const hostBinary = process.env.BRAVEBOT_HOST ?? join(ui, '../target/debug/bravebot-host')
const phoneBinary = process.env.BRAVEBOT_PHONE ?? join(ui, '../target/debug/examples/phone')
for (const [what, path] of [['bravebot-host', hostBinary], ['the command-line phone', phoneBinary], ['the app', join(ui, 'out/main/index.js')]]) {
  assert.ok(existsSync(path), `${what} is not built at ${path}`)
}

const within = (promise, what, ms = 20_000) =>
  Promise.race([promise, new Promise((_, reject) => setTimeout(() => reject(new Error(`timed out after ${ms}ms waiting for ${what}`)), ms))])
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms))

// The page each fetch asks for, served here so nothing is fetched from the network.
const fetched = []
const site = createServer((request, response) => {
  fetched.push(request.url)
  response.writeHead(200, { 'Content-Type': 'text/plain' })
  response.end('a page\n')
})
await listening(site)
const pageUrl = `http://127.0.0.1:${site.address().port}/page`

// `plan:fetch` asks to fetch that page, which asks the person; anything else replies.
const { service } = await startModelService(async ({ messages }) => {
  const last = messages.at(-1)
  // The latest message of the person's that names a plan: the bridge adds notes of its own after the
  // prompt, such as where the session's scratch directory is, and earlier turns' prompts stay above.
  const asked = JSON.stringify(messages.filter((message) => message.role === 'user' && JSON.stringify(message.content).includes('plan:')).at(-1) ?? '')
  if (asked.includes('plan:fetch') && last?.role !== 'tool') {
    return { tool: { name: 'fetch_url', arguments: { url: pageUrl } } }
  }
  return { content: 'done' }
})

const world = makeWorld('bravebot-prototype-phones-', { service })
const project = realpathSync(world.project)
const debugPort = 9300 + Math.floor(Math.random() * 500)
const ci = process.env.CI ? ['--no-sandbox'] : []

const host = spawn(hostBinary, [
  '--sessions-root', join(world.root, 'sessions'), '--workspace', project, '--listen', '127.0.0.1:0',
  '--client', 'desktop', '--answers', 'confirm,run,fetch,ask,trust', '--program', electronPath,
  '--arg', ui, '--arg', '--bravebot-host-client', '--arg', '--host-client-name', '--arg', 'desktop', '--arg', '--host-client-workspace', '--arg', project,
  '--arg', `--user-data-dir=${world.profile}`, '--arg', `--remote-debugging-port=${debugPort}`, ...ci.flatMap((flag) => ['--arg', flag]),
], { env: world.env, stdio: ['pipe', 'pipe', 'pipe'] })
let said = ''
const waiting = []
host.stderr.setEncoding('utf8')
host.stderr.on('data', (chunk) => {
  said += chunk
  for (const wake of waiting.splice(0)) wake()
})
const hostEnded = new Promise((resolve) => host.once('exit', resolve))
/** The first line the host or the phone has said that holds `text`, once it has. */
const heard = (source, text) => within(new Promise((resolve) => {
  const look = () => {
    const line = source().split('\n').find((each) => each.includes(text))
    if (line !== undefined) return resolve(line)
    waiting.push(look)
  }
  look()
}), `to hear ${text}`)
const hostSaid = () => said

// A no to the question about the folder, so the desktop's session asks about trust.
await heard(hostSaid, 'trust this directory? [y/N] ')
host.stdin.write('n\n')
await heard(hostSaid, 'listening on')

// A phone, paired as kitchen-phone through what the person types on the host.
const phones = []
const pairPhone = async () => {
  const mark = said.length
  host.stdin.write('pair kitchen-phone read\n')
  const offer = await heard(() => said.slice(mark), 'or type this link on the phone: ')
  const child = spawn(phoneBinary, [offer.split('or type this link on the phone: ')[1].trim()], { stdio: ['pipe', 'pipe', 'pipe'] })
  phones.push(child)
  let out = ''
  child.stdout.setEncoding('utf8')
  child.stdout.on('data', (chunk) => {
    out += chunk
    for (const wake of waiting.splice(0)) wake()
  })
  const from = () => out
  const code = /code: (\d{6})/.exec(await heard(from, 'code: '))[1]
  // The phone can show its code before the host has taken its request.
  await heard(() => said.slice(mark), 'is asking to pair as kitchen-phone')
  host.stdin.write(`confirm ${code}\n`)
  await heard(from, 'paired: ')
  return { phone: child, fromPhone: from }
}
const { phone, fromPhone } = await pairPhone()

let browser
let page
const errors = []
mkdirSync(SHOTS_DIR, { recursive: true })
try {
  const { chromium } = await import('playwright-core')
  const started = Date.now()
  while (!page) {
    if (Date.now() - started > 40_000) throw new Error(`the window never came up. The host said:\n${said}`)
    try {
      browser ??= await chromium.connectOverCDP(`http://127.0.0.1:${debugPort}`)
      page = browser.contexts().flatMap((context) => context.pages()).find((candidate) => candidate.url().includes('prototype.html'))
    } catch {
      browser = undefined
    }
    if (!page) await sleep(300)
  }
  page.setDefaultTimeout(20_000)
  page.on('pageerror', (error) => errors.push(error.message))
  page.on('console', (message) => message.type() === 'error' && !/Failed to load resource/.test(message.text()) && errors.push(message.text()))
  /** A picture of the window in light and in dark. */
  const shots = async (name) => {
    await page.evaluate(() => document.documentElement.removeAttribute('data-theme'))
    await page.screenshot({ path: `${SHOTS_DIR}/prototype-phones-${name}-light.png` })
    await page.evaluate(() => document.documentElement.setAttribute('data-theme', 'dark'))
    await page.screenshot({ path: `${SHOTS_DIR}/prototype-phones-${name}-dark.png` })
    await page.evaluate(() => document.documentElement.removeAttribute('data-theme'))
  }
  const phoneLines = () => fromPhone().split('\n').filter((line) => line.startsWith('host: '))

  // 1. The desktop opens a session, whose trust question waits, and the phone joins it. The question
  // then shows a box for the phone, unticked.
  await page.locator('[data-test="prototype"]').waitFor()
  await page.locator('[data-test="prototype-new"]').click()
  const dialog = page.getByRole('dialog', { name: 'Project trust', exact: true })
  await dialog.waitFor()
  const handle = await page.locator('[data-test="prototype-held"] .prototype-id').first().innerText()
  phone.stdin.write(`${JSON.stringify({ id: 5, method: 'session.attach', params: { session: handle } })}\n`)
  await heard(fromPhone, '"id":5')
  const box = dialog.locator('[data-test="device-let-through"][data-device="kitchen-phone"]')
  await box.waitFor()
  assert.equal(await box.evaluate((element) => element.checked === true), false, 'the phone was ticked for the person')
  await shots('1-trust-question')

  // 2. Ticked and answered yes, the phone is not stopped, and goes on being sent the session: a
  // stopped phone is sent nothing of it after the notice, so the update that says the question was
  // answered reaching it shows it was not.
  await box.click()
  await page.locator('[data-test="trust-approve"]:not([aria-disabled="true"])').click()
  await page.locator('[data-test="prototype-status"]').filter({ hasText: 'Ready' }).waitFor()
  await heard(fromPhone, '"status":"idle"')
  assert.ok(!phoneLines().some((line) => line.includes('session.suspended')), 'the phone the person ticked was stopped')

  // 3. A fetch asks the person, under a card with the phone's box, unticked. Ticked and approved,
  // the phone is not stopped.
  await page.locator('.prototype-input').fill('plan:fetch')
  await page.locator('[data-test="prototype-send"]').click()
  const fetchBox = page.locator('[data-test="device-choice"] [data-test="device-let-through"][data-device="kitchen-phone"]')
  await fetchBox.waitFor()
  assert.equal(await fetchBox.evaluate((element) => element.checked === true), false, 'the phone was ticked for the person')
  await shots('2-fetch-question')
  await fetchBox.click()
  await page.locator('.confirm-actions .approve:not([aria-disabled="true"])').click()
  await page.locator('[data-test="prototype-status"]').filter({ hasText: /Done|Stopped/ }).waitFor()
  await heard(fromPhone, '"status":"completed"')
  assert.ok(!phoneLines().some((line) => line.includes('session.suspended')), 'the phone the person ticked was stopped by the fetch')

  // 4. The same question answered yes with the box left unticked stops the phone, which is told why.
  await page.locator('.prototype-input').fill('plan:fetch again')
  await page.locator('[data-test="prototype-send"]').click()
  await page.locator('[data-test="device-choice"] [data-test="device-let-through"][data-device="kitchen-phone"]').waitFor()
  await page.locator('.confirm-actions .approve:not([aria-disabled="true"])').click()
  const stopped = await heard(fromPhone, 'session.suspended')
  assert.match(stopped, /a fetch of a web host approved for this turn/, stopped)
  writeFileSync(`${SHOTS_DIR}/prototype-phones-the-phone.txt`, `${phoneLines().join('\n')}\n`)
  await page.locator('[data-test="prototype-status"]').filter({ hasText: /Done|Stopped/ }).waitFor()

  // 5. Approved again on the host, the phone is offered with the next fetch. Ticked, then revoked
  // while the question waits, its row stays, unticked and disabled, and the yes goes through.
  host.stdin.write(`approve kitchen-phone ${handle}\n`)
  await heard(hostSaid, 'approved kitchen-phone for')
  await page.locator('.prototype-input').fill('plan:fetch once more')
  await page.locator('[data-test="prototype-send"]').click()
  const lastBox = page.locator('[data-test="device-choice"] [data-test="device-let-through"][data-device="kitchen-phone"]')
  // Read from the element: a Leo box keeps the data attributes it was first drawn with.
  const boxIs = (checked, disabled) => lastBox.evaluate((element, [checked, disabled]) => new Promise((resolve) => {
    const look = () => (element.checked === checked && element.isDisabled === disabled ? resolve() : setTimeout(look, 50))
    look()
  }), [checked, disabled])
  await lastBox.waitFor()
  await within(boxIs(false, false), 'the phone offered again, unticked')
  await lastBox.click()
  await within(boxIs(true, false), 'the box ticked')
  host.stdin.write('revoke kitchen-phone\n')
  await lastBox.filter({ hasText: 'kitchen-phone is no longer watching' }).waitFor()
  await within(boxIs(false, true), 'the row of the phone that left, unticked and disabled')
  await shots('3-phone-left')

  await page.locator('.confirm-actions .approve:not([aria-disabled="true"])').click()
  await page.locator('[data-test="prototype-status"]').filter({ hasText: /Done|Stopped/ }).waitFor()

  // 6. A fetch waits in a second session (the folder is trusted now, so it does not ask again). A
  // new phone joins it and is ticked, then revoked,
  // and another phone paired under the same name joins while the question still waits. Its box is
  // unticked, and the yes stops it: the tick was for the phone that left. (A new device cannot join
  // the first session, where a fetch has been approved.)
  await page.locator('[data-test="prototype-new"]').click()
  await page.locator('[data-test="prototype-held"] .prototype-id').nth(1).waitFor()
  await page.locator('.prototype-input').fill('plan:fetch in another session')
  await page.locator('[data-test="prototype-send"]').click()
  await page.locator('.confirm-actions .approve').waitFor()
  const handles = await page.locator('[data-test="prototype-held"] .prototype-id').allInnerTexts()
  const other = handles.find((each) => each !== handle)
  assert.ok(other, `no second session among ${handles}`)
  const attach = async (joining, id) => {
    joining.phone.stdin.write(`${JSON.stringify({ id, method: 'session.attach', params: { session: other } })}\n`)
    assert.doesNotMatch(await heard(joining.fromPhone, `"id":${id}`), /"error"/, 'the phone could not join the second session')
  }
  const otherBox = page.locator('[data-test="device-choice"] [data-test="device-let-through"][data-device="kitchen-phone"]')
  const otherBoxIs = (checked, disabled) => otherBox.evaluate((element, [checked, disabled]) => new Promise((resolve) => {
    const look = () => (element.checked === checked && element.isDisabled === disabled ? resolve() : setTimeout(look, 50))
    look()
  }), [checked, disabled])
  await attach(await pairPhone(), 8)
  await otherBox.filter({ hasText: 'Let kitchen-phone keep watching' }).waitFor()
  await otherBox.click()
  await within(otherBoxIs(true, false), 'the box ticked')
  host.stdin.write('revoke kitchen-phone\n')
  await otherBox.filter({ hasText: 'kitchen-phone is no longer watching' }).waitFor()
  const replacement = await pairPhone()
  await attach(replacement, 9)
  await otherBox.filter({ hasText: 'Let kitchen-phone keep watching' }).waitFor()
  await within(otherBoxIs(false, false), 'the phone paired under the name, unticked')
  await page.locator('.confirm-actions .approve:not([aria-disabled="true"])').click()
  await heard(replacement.fromPhone, 'session.suspended')
  // The phone is stopped when the yes is taken, before the fetch is made, so wait for the turn.
  await page.locator('[data-test="prototype-status"]').filter({ hasText: /Done|Stopped/ }).waitFor()
  assert.deepEqual(fetched, ['/page', '/page', '/page', '/page'], 'the four approved fetches did not each reach the page served here')
  assert.deepEqual(errors, [], 'the window raised errors')
  console.log(`A phone watching ${handle} was offered unticked with the trust question and the fetch; ticked, it kept watching through both, and left unticked on a second fetch, it was stopped. Approved again and ticked, it was revoked while a third fetch waited, and its row stayed, unticked and disabled; in a second session, a phone ticked and revoked while a fetch waited left no tick for a phone paired under its name, which the yes stopped.`)
} catch (error) {
  console.error(`The host said:\n${said.split('\n').slice(-40).join('\n')}`)
  console.error(`The phone said:\n${fromPhone().split('\n').slice(-20).join('\n')}`)
  await page?.screenshot({ path: `${SHOTS_DIR}/prototype-phones-failure.png` }).catch(() => undefined)
  console.error(`The window raised: ${JSON.stringify(errors)}`)
  throw error
} finally {
  await browser?.close().catch(() => undefined)
  for (const each of phones) {
    each.stdin.end()
    each.kill()
  }
  host.stdin.end('quit\n')
  await Promise.race([hostEnded, sleep(15_000).then(() => host.kill('SIGKILL'))])
  service.closeAllConnections?.()
  service.close()
  site.closeAllConnections?.()
  site.close()
}
