// The note a write, a run and a call card take with a plain yes or no (PROMPT-12), in the real
// renderer with a mocked bridge. Each card's field is opened and drawn in light and dark; Esc
// closes it and answers nothing; Enter refuses the write with the note, and "Run once" sends the
// yes to the run with its note. Each reply is read back with its params. A 500-character note is
// cut on the folded decided line and drawn whole in the opened card. Screenshots land in
// ANSWER_NOTE_OUTPUT (default: a temp folder).
//
//   pnpm run build && xvfb-run -a node scripts/drive-answer-note.mjs
import assert from 'node:assert/strict'
import { mkdirSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { launchMocked } from './drive-mock.mjs'
import { eventsFor, installBridge, makeProfile } from './acceptance-fixture.mjs'
import { APPROVE_BUTTON, COMPOSER_NAME } from './drive-support.mjs'

const output = process.env.ANSWER_NOTE_OUTPUT || join(tmpdir(), 'bravebot-answer-note')
mkdirSync(output, { recursive: true })
const { profile, directory, state } = makeProfile()
const { app, page, errors } = await launchMocked({ profile, x11: true, env: { BRAVEBOT_HOME: state }, viewport: { width: 1350, height: 900 }, timeout: 7000 })
const FIELD = '[data-test="answer-note-input"] input'

// Every card is drawn with the pointer off it, so no hover state differs between the shots; an
// open field is drawn with the focus in it.
const shoot = async (card, name) => {
  await card.scrollIntoViewIfNeeded()
  await page.mouse.move(1, 1)
  for (const theme of ['light', 'dark']) {
    await page.evaluate((t) => document.documentElement.setAttribute('data-theme', t), theme)
    await page.waitForTimeout(450)
    await card.screenshot({ path: join(output, `${name}-${theme}.png`) })
    console.log('VISUAL', `${name}-${theme}`)
  }
  await page.evaluate(() => document.documentElement.setAttribute('data-theme', 'light'))
}

const replyTo = async (method, request) => {
  for (let tries = 0; tries < 50; tries += 1) {
    const found = await app.evaluate((_, { method, request }) =>
      globalThis.ux.replies.find((r) => r.method === method && r.params.request === request), { method, request })
    if (found) return found.params
    await page.waitForTimeout(100)
  }
  assert.fail(`no ${method} for request ${request}`)
}

const sent = () => app.evaluate(() => globalThis.ux.replies.length)

// Opens a card's field and types into it, checking the toggle's open state is the same on every
// card: "Remove note" in the width "Add a note" had, expanded, and the line naming the card's no.
const typeNote = async (card, note, refusal) => {
  const toggle = card.locator('.answer-note-toggle')
  const width = (await toggle.boundingBox()).width
  await toggle.click()
  await card.locator('.answer-note-toggle[aria-expanded="true"]').waitFor()
  assert.equal(await toggle.innerText(), 'Remove note')
  assert.equal((await toggle.boundingBox()).width, width, 'the toggle keeps its width when it opens')
  assert.equal(await card.locator('.answer-note-hint').innerText(), `Enter sends it with “${refusal}”`)
  await card.locator(FIELD).fill(note)
  await card.locator(FIELD).focus()
}

try {
  await installBridge(app, { directory })
  const { emit } = eventsFor(app)
  await page.reload()
  await page.getByRole('button', { name: 'Open project', exact: true }).waitFor()
  await page.locator('.session').filter({ hasText: 'Review the sample project' }).click()
  const composer = page.getByRole('textbox', { name: COMPOSER_NAME })
  await composer.fill('Move the settings into a config file')
  await page.getByRole('button', { name: 'Send', exact: true }).click()

  // The write: open the field, draw it, and check Esc closes it with nothing sent.
  await emit('confirm.request', {
    request: 1, path: 'src/settings.ts', shownPath: 'src/settings.ts', intent: 'edit', untrusted: false, existing: true, added: 2, removed: 1, exact: true,
    changes: [{ kind: 'kept', text: 'export const settings = {' }, { kind: 'removed', text: '  port: 8080,' }, { kind: 'added', text: '  port: Number(process.env.PORT),' }, { kind: 'added', text: '  host: "0.0.0.0",' }, { kind: 'kept', text: '}' }],
  })
  const write = page.locator('.confirm').last()
  await typeNote(write, 'Put these in config.toml instead', 'Don’t write')
  await shoot(write, 'write-note')
  const before = await sent()
  await write.locator(FIELD).press('Escape')
  await write.locator(FIELD).waitFor({ state: 'detached', timeout: 5000 })
  // Waits for a confirm.reply that should never be sent: no event marks a reply that does not
  // come. The Enter step below shows the counter does count a reply.
  await page.waitForTimeout(200)
  assert.equal(await sent(), before, 'Esc answers nothing')

  // Enter refuses the write with the note.
  await write.locator('.answer-note-toggle').click()
  await write.locator(FIELD).fill('Put these in config.toml instead')
  await write.locator(FIELD).press('Enter')
  const refused = await replyTo('confirm.reply', 1)
  assert.deepEqual({ decision: refused.decision, remember: refused.remember, note: refused.note },
    { decision: 'reject', remember: false, note: 'Put these in config.toml instead' })
  const decided = page.locator('.confirm').filter({ hasText: 'with the note “Put these in config.toml instead”' })
  await decided.waitFor()
  assert.equal(await decided.locator('.decided-text').innerText(), 'You refused this write')
  assert.equal(await decided.locator('.decided-subject').innerText(), 'src/settings.ts')
  await shoot(decided, 'write-refused-with-note')

  // A 500-character note: the decided line cuts it with an ellipsis, keeps the path and Show
  // whole, and the tooltip and the opened card hold all of it.
  const long = 'Put these in config.toml instead, and keep the defaults beside them. '.repeat(8).slice(0, 500)
  await emit('confirm.request', {
    request: 4, path: 'src/server.ts', shownPath: 'src/server.ts', intent: 'edit', untrusted: false, existing: true, added: 1, removed: 1, exact: true,
    changes: [{ kind: 'removed', text: 'const port = 8080' }, { kind: 'added', text: 'const port = settings.port' }],
  })
  const longWrite = page.locator('.confirm').last()
  await longWrite.locator('.answer-note-toggle').click()
  await longWrite.locator(FIELD).fill(long)
  await longWrite.locator(FIELD).press('Enter')
  assert.equal((await replyTo('confirm.reply', 4)).note, long)
  const folded = page.locator('.confirm[data-folded]').filter({ hasText: 'src/server.ts' })
  await folded.waitFor()
  const note = folded.locator('.decided-note')
  assert.equal(await note.getAttribute('data-tooltip'), long)
  assert.ok(await note.evaluate((span) => span.scrollWidth > span.clientWidth), 'the note is cut on the line')
  assert.equal(await note.evaluate((span) => getComputedStyle(span).textOverflow), 'ellipsis')
  for (const pinned of ['.decided-subject', '.decided-toggle']) {
    assert.ok(await folded.locator(pinned).evaluate((element) => element.scrollWidth <= element.clientWidth + 1), `${pinned} is whole`)
  }
  await shoot(folded, 'write-refused-with-long-note')
  await folded.locator('.decided-toggle').click()
  const opened = page.locator('.confirm:not([data-folded])').filter({ hasText: long.slice(0, 40) }).last()
  await opened.locator('.decided-note[data-whole="true"]').waitFor()
  assert.ok(await opened.locator('.decided-note').evaluate((span) => span.scrollWidth <= span.clientWidth + 1), 'the opened card shows the whole note')
  await shoot(opened, 'write-refused-with-long-note-opened')

  // The run: a typed note shuts the standing answer, and "Run once" sends the yes with the note.
  await emit('run.request', {
    request: 2, line: 'npm test -- settings', plan: 'npm test -- settings',
    stages: [{ program: 'npm', resolved: '/usr/local/bin/npm', shownBinary: '/usr/local/bin/npm', args: ['test', '--', 'settings'], display: 'npm test -- settings' }],
    directory, shownDirectory: directory, releasesPrivate: false, ambient: [], canBeRemembered: true,
    vouches: [{ program: 'npm', args: ['test'], display: 'npm test' }], summary: 'Run the settings tests',
  })
  const run = page.locator('.confirm.run').last()
  await typeNote(run, 'Only the settings suite, please', 'Don’t run')
  const standing = run.locator(`${APPROVE_BUTTON}.always`)
  assert.equal(await standing.getAttribute('aria-disabled'), 'true', 'a standing answer is shut while a note is typed')
  await run.locator('.shown-left', { hasText: 'A note goes only with a plain yes or no' }).waitFor()
  const rowOf = async (selector) => (await run.locator(selector).boundingBox()).y
  assert.equal(await rowOf(`${APPROVE_BUTTON}:not(.always)`), await rowOf('.reject'), 'the line leaves the buttons on one row')
  await shoot(run, 'run-note')
  const once = run.locator(`${APPROVE_BUTTON}:not(.always)`)
  await page.waitForFunction((button) => !button.hasAttribute('disabled') && button.getAttribute('aria-disabled') !== 'true', await once.elementHandle())
  await once.click()
  const ran = await replyTo('run.reply', 2)
  assert.deepEqual({ decision: ran.decision, remember: ran.remember, note: ran.note },
    { decision: 'approve', remember: false, note: 'Only the settings suite, please' })

  // The call: the field is drawn on its card as well.
  await emit('mcp-call.request', {
    request: 3, alias: 'files', tool: 'read', name: 'files:read', description: 'Reads a file.', mayStand: true, askedForPrivateArguments: false,
    also: [], arguments: [{ name: 'path', value: JSON.stringify('config.toml') }],
  })
  const call = page.locator('.confirm.mcp-call').last()
  await typeNote(call, 'Read the example config instead', 'Don’t call')
  const callRow = async (selector) => (await call.locator(selector).boundingBox()).y
  assert.equal(await callRow(`${APPROVE_BUTTON}:not(.always)`), await callRow('.reject'), 'the line leaves the buttons on one row')
  await shoot(call, 'call-note')
  await call.locator('.reject').click()
  const called = await replyTo('mcp-call.reply', 3)
  assert.deepEqual({ decision: called.decision, note: called.note }, { decision: 'reject', note: 'Read the example config instead' })

  assert.deepEqual(errors, [])
} finally {
  await app.close()
  for (const path of [profile, directory, state]) rmSync(path, { recursive: true, force: true })
}
