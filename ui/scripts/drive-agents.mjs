// VIEW-36 and GROUND-3: the Agents list, with a finished agent's note from the driver under its
// task and none under a working one's, in light and in dark.
//
// Real Electron renderer, isolated profile, and the acceptance fixture's mocked bridge: no agent
// and no model service. The screenshots land in SHOTS_DIR, and the run fails if a row is drawn
// wrong or the renderer throws.
//
//   pnpm run build && xvfb-run -a node scripts/drive-agents.mjs
import { mkdirSync } from 'node:fs'
import { join } from 'node:path'
import { eventsFor, installBridge, makeProfile } from './acceptance-fixture.mjs'
import { launchMocked } from './drive-mock.mjs'
import { COMPOSER_NAME, SHOTS_DIR } from './drive-support.mjs'

mkdirSync(SHOTS_DIR, { recursive: true })
const NOTE = 'd1 finished: it ran 2 commands and made 1 write in the project and 1 in the session directory'

const { profile, directory, state } = makeProfile()
const { app, page, errors } = await launchMocked({ profile, env: { BRAVEBOT_HOME: state }, x11: true, timeout: 8000, viewport: { width: 1280, height: 820 } })
try {
  await installBridge(app, { directory })
  const { emit } = eventsFor(app)
  await page.reload()
  await page.locator('.session').filter({ hasText: 'Review the sample project' }).first().click()
  await page.getByRole('textbox', { name: COMPOSER_NAME }).waitFor()
  await emit('agents', { started: 3, working: 1, agents: [
    { id: 'd1', kind: 'worker', task: 'Fix the lock in Cache.open and run the tests', state: 'finished', note: NOTE },
    { id: 'd2', kind: 'explore', task: 'Find every caller of Cache.open', state: 'failed', note: null },
    { id: 'd3', kind: 'review', task: 'Check the migration against the old schema', state: 'working', note: null },
  ] })
  await page.locator('[data-test="agents-open"]').click()
  const rows = page.locator('.agent-list li')
  await rows.first().waitFor()

  const notes = await rows.evaluateAll((all) => all.map((row) => row.querySelector('[data-test="agent-note"]')?.textContent ?? null))
  if (notes[0] !== NOTE) throw new Error(`the finished row shows ${JSON.stringify(notes[0])}`)
  if (notes[2] !== null) throw new Error(`the working row shows a note: ${notes[2]}`)

  await page.waitForTimeout(400)
  await page.screenshot({ path: join(SHOTS_DIR, 'agents-note-light.png') })
  await page.evaluate(() => document.documentElement.setAttribute('data-theme', 'dark'))
  await page.waitForTimeout(400)
  await page.screenshot({ path: join(SHOTS_DIR, 'agents-note-dark.png') })
  if (errors.length) throw new Error(`the renderer threw: ${errors.join('; ')}`)
  console.log('AGENTS OK', SHOTS_DIR)
} finally {
  await app.close()
}
