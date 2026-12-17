// That the Connectors page shows a connector's OpenShell sandbox and its image, the arguments a
// plan's row may fill and the tools that run on the plan's approval, on its own page and on the
// review before Connect (docs/specs/mcp-servers.md SERVERS-3, SERVERS-23, SERVERS-26).
//
// The real app and the real bridge, against a home of this script's own, in light and in dark.
// Nothing is connected and nothing is started.
//
// Needs `bravebot-rpc` built (`pnpm run bridge`) and the app built (`electron-vite build`), which
// `pnpm run drive:connectors-openshell` does first.
import assert from 'node:assert/strict'
import { mkdirSync, readFileSync, writeFileSync, rmSync } from 'node:fs'
import { join } from 'node:path'
import { launchThemed, makeWorld } from './drive-world.mjs'
import { SHOTS_DIR } from './drive-support.mjs'

const IMAGE = 'ghcr.io/example/notes@sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef'
const output = process.env.BRAVEBOT_DRIVE_OUTPUT ?? SHOTS_DIR
mkdirSync(output, { recursive: true })

for (const theme of ['light', 'dark']) {
  const { root, home, profile, env } = makeWorld('bravebot-connectors-openshell-', { baseURL: 'http://127.0.0.1:9/v1', project: false })
  delete env.NO_PROXY
  const declared = JSON.stringify({ servers: { notes: {
    transport: 'stdio', argv: ['notes-server'], backend: 'openshell', image: IMAGE,
    apply_arguments: { write: { path: 'entry' } }, covered_tools: ['write'],
  } } })
  writeFileSync(join(home, '.bravebot/mcp.json'), declared)
  let app, page, errors
  try {
    ;({ app, page, errors } = await launchThemed({ theme, profile, env, viewport: { width: 1400, height: 1000 } }))
    await page.locator('[data-test="agent-settings"]').click()
    await page.locator('[data-test="settings-page-connectors"]').click()
    const dialog = page.locator('.connectors')
    await dialog.locator('[data-test="connector-notes"]').click()

    // Its own page, before Connect.
    const own = dialog.locator('[data-test="connector-page"] [data-test="connector-declaration"]')
    await own.waitFor()
    const drawn = await own.innerText()
    assert.match(drawn, /Runs in\s+An OpenShell sandbox made from/)
    assert.ok(drawn.includes(IMAGE), drawn)
    assert.match(drawn, /offered to plan runs only/)
    assert.match(drawn, /Rows may fill\s+write: path \(entry\)/)
    assert.match(drawn, /Runs on the plan's approval\s+write/)
    await page.screenshot({ path: join(output, `connectors-openshell-page-${theme}.png`) })

    // The review the person approves, which is the declaration as it is.
    await dialog.locator('[data-test="connector-review"]').click()
    const review = dialog.locator('[data-test="connector-review-page"]')
    await review.waitFor()
    const reviewed = await review.innerText()
    assert.ok(reviewed.includes(IMAGE), reviewed)
    assert.match(reviewed, /Rows may fill/)
    assert.match(reviewed, /Runs on the plan's approval/)
    assert.equal(readFileSync(join(home, '.bravebot/mcp.json'), 'utf8'), declared, 'reviewing wrote nothing')
    await page.screenshot({ path: join(output, `connectors-openshell-review-${theme}.png`) })

    assert.deepEqual(errors, [])
  } catch (error) {
    if (page) await page.screenshot({ path: join(output, `connectors-openshell-failure-${theme}.png`) }).catch(() => undefined)
    throw error
  } finally {
    await app?.close()
    rmSync(root, { recursive: true, force: true })
  }
}
console.log(`PASS: the Connectors page shows an OpenShell connector's image, the arguments its rows may fill and its plan-covered tools before Connect. Screenshots in ${output}/connectors-openshell-*.png`)
