// What Electron's own start does on Windows when a handler's command expands a variable that selects code
// (SANDBOX-30, brave/bravebot#3944). A scheme handler is registered for the current user as a
// `REG_EXPAND_SZ` command `"%NAME%\helper.cmd" "%1"`, where `helper.cmd` only creates a marker file in a
// directory a stage may write, and the real Electron opens an address of that scheme with NAME set to that
// directory. Through `src/main/external-open.ts` the helper must not run. On Electron's own `shell`, with no
// removal, it must run: that is the control, without which a run where nothing ran would say nothing about
// Electron. A handler written with the helper's own path must still run through `external-open.ts` with
// `PATHEXT` removed, which the agent lists whatever it holds, and the names must be set again afterwards.
//
// Needs Windows and the Electron binary `pnpm install` fetches. Anywhere else it prints `skipped` and passes,
// and under `CI` on Windows a missing Electron binary fails it. It registers `HKCU\Software\Classes\
// bravebot-opener-test-electron` and removes it again.
import test from 'node:test'
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { createRequire } from 'node:module'
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { buildSync } from 'esbuild'

const require = createRequire(import.meta.url)
const KEY = String.raw`HKCU\Software\Classes\bravebot-opener-test-electron`
const SCHEME = 'bravebot-opener-test-electron'
// The names `rundll32 url.dll,FileProtocolHandler` was observed to read in `sandbox-windows`
// (SANDBOX-30), and `ProgramFiles`, which that run did not see read and Electron's start does.
// The agent lists the name under test, as it does for a value in a directory a stage may write, and keeps the rest
// (a `SystemRoot` or `USERPROFILE` removed from a real process stops Electron's own start), so the test
// also shows that a name the agent keeps stays set.
const EXPANDED = ['USERPROFILE', 'APPDATA', 'LOCALAPPDATA', 'windir', 'ProgramW6432', 'ProgramFiles(x86)', 'PSModulePath', 'ProgramFiles']

function unavailable() {
  if (process.platform !== 'win32') return 'not Windows'
  let electron = ''
  try { electron = require('electron') } catch { /* not installed */ }
  if (typeof electron === 'string' && existsSync(electron)) return ''
  if (process.env.CI) throw new Error('missing the electron binary')
  return 'no electron binary'
}

const reg = (args) => spawnSync('reg', args, { encoding: 'utf8' })
const register = (command) => {
  reg(['add', KEY, '/ve', '/d', 'URL:bravebot opener test', '/f'])
  reg(['add', KEY, '/v', 'URL Protocol', '/t', 'REG_SZ', '/d', '', '/f'])
  const added = reg(['add', `${KEY}\\shell\\open\\command`, '/ve', '/t', 'REG_EXPAND_SZ', '/d', command, '/f'])
  assert.equal(added.status, 0, added.stderr)
}

/**
 * Run Electron with `name` set to the stage directory (or nothing set when `name` is null), open an address
 * of the test's scheme through `mode` (`through`: `external-open.ts`, `direct`: Electron's `shell`), and say
 * whether the helper ran, how the call ended and what `USERPROFILE` held afterwards.
 */
function opened(root, mode, name) {
  const stage = join(root, 'stage')
  const marker = join(stage, 'marker.txt')
  rmSync(marker, { force: true })
  const out = join(root, `out-${mode}-${name ?? 'literal'}.json`)
  const main = join(root, `main-${mode}-${name ?? 'literal'}.cjs`)
  writeFileSync(main, `
const { app, shell } = require('electron')
const fs = require('fs')
const open = ${mode === 'through' ? "require('./external-open.cjs')" : 'shell'}
if (open.useOpenerJudge) open.useOpenerJudge(async (method, params) => ({ remove: Object.keys(params).filter((held) => held.toLowerCase() === ${JSON.stringify((name ?? 'PATHEXT').toLowerCase())}) }))
app.whenReady().then(async () => {
  ${name === null ? '' : `process.env[${JSON.stringify(name)}] = ${JSON.stringify(stage)}`}
  const planted = process.env.USERPROFILE
  let result = 'ok'
  try { await Promise.race([open.openExternal ? open.openExternal('${SCHEME}://x') : shell.openExternal('${SCHEME}://x'), new Promise((r) => setTimeout(() => r('timeout'), 15000))]) } catch (error) { result = String(error.message) }
  const until = Date.now() + 3000
  while (!fs.existsSync(${JSON.stringify(marker)}) && Date.now() < until) await new Promise((r) => setTimeout(r, 100))
  fs.writeFileSync(${JSON.stringify(out)}, JSON.stringify({ ran: fs.existsSync(${JSON.stringify(marker)}), result, userprofile: process.env.USERPROFILE, before: planted }))
  app.quit()
})
`)
  const env = { ...process.env }
  delete env.ELECTRON_RUN_AS_NODE
  const result = spawnSync(require('electron'), ['--no-sandbox', `--user-data-dir=${join(root, `data-${mode}-${name ?? 'literal'}`)}`, main], {
    cwd: root, env, encoding: 'utf8', timeout: 60000,
  })
  assert.equal(result.status, 0, `${result.stderr}\n${result.error ?? ''}`)
  return JSON.parse(readFileSync(out, 'utf8'))
}

function inRoot(context, body) {
  const why = unavailable()
  if (why) {
    console.log(`skipped: ${why}`)
    context.skip(why)
    return
  }
  const root = mkdtempSync(join(tmpdir(), 'external-open-windows-'))
  try {
    mkdirSync(join(root, 'stage'))
    writeFileSync(join(root, 'external-open.cjs'), buildSync({
      entryPoints: ['src/main/external-open.ts'],
      bundle: true, write: false, platform: 'node', format: 'cjs', external: ['electron'],
    }).outputFiles[0].text)
    const stage = join(root, 'stage')
    writeFileSync(join(stage, 'helper.cmd'), `@echo off\r\necho ran> "${join(stage, 'marker.txt')}"\r\n`)
    body(root, stage)
  } finally {
    reg(['delete', KEY, '/f'])
    rmSync(root, { recursive: true, force: true })
  }
}

test('electron on windows does not run a stage-written helper through a handler that expands a name, through external-open.ts, and does without it', { timeout: 600000 }, (context) => {
  inRoot(context, (root, stage) => {
    const helper = join(stage, 'helper.cmd')
    // A handler written with the helper's own path: what the removal must not break, and the names it must put back.
    register(`"${helper}" "%1"`)
    const literal = opened(root, 'through', null)
    assert.equal(literal.ran, true, `a handler written with the helper's own path did not run through external-open.ts: ${JSON.stringify(literal)}`)
    assert.equal(literal.userprofile, literal.before, 'USERPROFILE was not set again after the call')

    for (const name of EXPANDED) {
      register(`"%${name}%\\helper.cmd" "%1"`)
      // The control: Electron's `shell` expands the name, so a helper that did not run below is the removal's work.
      const control = opened(root, 'direct', name)
      assert.equal(control.ran, true, `${name}: Electron's own shell did not run the helper, so the run says nothing about the removal: ${JSON.stringify(control)}`)
      const through = opened(root, 'through', name)
      assert.equal(through.ran, false, `${name}: the helper ran through external-open.ts: ${JSON.stringify(through)}`)
      assert.equal(through.userprofile, through.before, `${name}: USERPROFILE was not set again after the call`)
    }
  })
})
