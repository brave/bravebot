// This checks that a Windows installer does what crates/windows-setup says, on a machine of the
// architecture it is for: it installs silently, per user and for the machine, the Start menu entry
// starts the app and the app starts its agent, the archive holds the session client the app loads, the ACP server for editors runs, the three ways into a fused Electron are shut, it
// updates an install while the app runs, uninstalling while the app runs changes nothing, and
// uninstalling leaves the app's data and the agent's where they are.
//
// It installs into the account and the machine running it and uninstalls again, so it is for a CI
// runner, whose account is an administrator, and it refuses one where the app is installed already.
// It reads what the Makefile leaves behind: the bundle from `make app-bundles-windows` and the
// installer from `make app-release-windows`.
//
// A fused app cannot be driven, because Playwright attaches through `--inspect`, so everything here
// is watched from outside. The sign that the app got as far as running its own code is its agent:
// the app spawns `bravebot-rpc` from the install's resources for the first thing its window asks.
//
// It uses only Node's own modules, so it runs without `pnpm install --frozen-lockfile`.
import { execFileSync, spawn, spawnSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { appendFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, renameSync, writeFileSync } from 'node:fs'
import { connect, createServer } from 'node:net'
import { homedir, tmpdir } from 'node:os'
import { dirname, join, relative } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'
import { asarEntrySize } from './asar-entry.mjs'

if (process.platform !== 'win32') {
  console.error(`RESULT: failed, because this installs the app, which needs Windows, and this is ${process.platform}`)
  process.exit(1)
}

// These are written out rather than read from crates/windows-setup, since the first release fixes
// them and a change there has to fail here as well.
const DISPLAY_NAME = 'Brave Bot Desktop'
const APP_ID = 'com.brave.bravebot'
const UNINSTALL = 'Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\BraveSoftware Brave Bot Desktop'
const PROGRAMS = join('Microsoft', 'Windows', 'Start Menu', 'Programs')
const SCOPES = {
  user: {
    root: join(process.env.LOCALAPPDATA, 'BraveSoftware', DISPLAY_NAME, 'Application'),
    shortcut: join(process.env.APPDATA, PROGRAMS, `${DISPLAY_NAME}.lnk`),
    entry: `HKCU:\\${UNINSTALL}`,
    args: ['--silent'],
  },
  machine: {
    root: join(process.env.ProgramFiles, 'BraveSoftware', DISPLAY_NAME, 'Application'),
    shortcut: join(process.env.ProgramData, PROGRAMS, `${DISPLAY_NAME}.lnk`),
    entry: `HKLM:\\${UNINSTALL}`,
    args: ['--silent', '--system-level'],
  },
}
// No release has this version. An install is made to look like one of it before it is updated.
const OLDER = '0.0.1'
// The setup program leaves these in a version's directory beside the bundle.
const INSTALLER_FILES = [join('Installer', 'setup.exe'), join('Installer', 'launcher.exe')]
// Each architecture maps to Electron's name for it, and to what Win32_Processor calls the machine.
const ARCHES = { amd64: { electron: 'x64', processor: 9 }, arm64: { electron: 'arm64', processor: 12 } }

const ROOT = fileURLToPath(new URL('../../', import.meta.url))
const { version } = JSON.parse(readFileSync(join(ROOT, 'ui', 'package.json'), 'utf8'))

// Electron's user data is named for `app.name`, which is the manifest's `name`.
const USER_DATA = join(process.env.APPDATA, 'bravebot-ui')
const AGENT_STATE = join(homedir(), '.bravebot')

const launcher = (scope) => join(SCOPES[scope].root, 'Brave Bot.exe')
const appOf = (scope, installed) => join(SCOPES[scope].root, installed, 'Brave Bot.exe')
const agentOf = (scope, installed) => join(SCOPES[scope].root, installed, 'resources', 'bravebot-rpc.exe')
// An editor's settings name this one, whose path stays the same across updates.
const editorServer = (scope) => join(SCOPES[scope].root, 'bravebot-acp.exe')
const editorOf = (scope, installed) => join(SCOPES[scope].root, installed, 'resources', 'bravebot-acp.exe')

const problems = []
function check(ok, what) {
  console.log(`${ok ? '  ok  ' : ' FAIL '} ${what}`)
  if (!ok) problems.push(what)
  return ok
}

class Fatal extends Error {}

// This asks Windows what Node cannot ask it itself. Paths reach the script through the environment,
// so none is ever quoted into it.
function powershell(script, env = {}) {
  return execFileSync('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command', script], {
    encoding: 'utf8',
    env: { ...process.env, ...env },
  })
}

function json(script, env) {
  return JSON.parse(powershell(`ConvertTo-Json -Compress -InputObject @(${script})`, env))
}

// This returns every process running from an install of either scope, however it was started.
function processes() {
  return json(
    String.raw`Get-CimInstance Win32_Process |
      Where-Object { $p = $_.ExecutablePath; $p -and ($p.StartsWith($env:USER_ROOT + '\', 'OrdinalIgnoreCase') -or $p.StartsWith($env:MACHINE_ROOT + '\', 'OrdinalIgnoreCase')) } |
      Select-Object ProcessId, ParentProcessId, ExecutablePath`,
    { USER_ROOT: SCOPES.user.root, MACHINE_ROOT: SCOPES.machine.root },
  )
}

const same = (a, b) => a.toLowerCase() === b.toLowerCase()

// This returns the agent of `installed`, which that version's app spawned, and `parent` if it is
// given.
function agent(scope, installed, parent) {
  const running = processes()
  const apps = new Set(running.filter((p) => same(p.ExecutablePath, appOf(scope, installed))).map((p) => p.ProcessId))
  return running.find(
    (p) => same(p.ExecutablePath, agentOf(scope, installed)) && apps.has(p.ParentProcessId) && (parent === undefined || p.ParentProcessId === parent),
  )
}

async function until(done, seconds) {
  for (const end = Date.now() + seconds * 1000; ; await sleep(500)) {
    if (done()) return true
    if (Date.now() > end) return false
  }
}

// This waits for the agent of the app `child` is, or of any app of `installed`. It also stops
// waiting when `child` exits, which is what an Electron that honours ELECTRON_RUN_AS_NODE does
// after running its script. The bound is generous because the first start of a new executable
// waits on Defender's scan of it.
async function waitForAgent(scope, installed, child) {
  let found
  const exited = () => child !== undefined && (child.exitCode !== null || child.signalCode !== null)
  await until(() => (found = agent(scope, installed, child?.pid)) !== undefined || exited(), 120)
  return { agent: found, exited: found === undefined && exited() ? (child.exitCode ?? child.signalCode) : undefined }
}

// This stops the app by force, because nothing outside a fused app can ask it to quit. On Windows
// every signal terminates.
async function stop() {
  for (const { ProcessId } of processes()) {
    try {
      process.kill(ProcessId)
    } catch (error) {
      if (error.code !== 'ESRCH') throw error
    }
  }
  if (!(await until(() => processes().length === 0, 60))) throw new Fatal('the app did not stop')
}

// This returns every Apps list entry with the app's name, per user and per machine, in both
// registry views, so that a second copy or an install of the other scope shows up as an entry that
// should not be there.
function entries() {
  return json(
    String.raw`foreach ($root in @(
        'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall',
        'HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall',
        'HKLM:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall')) {
      Get-ChildItem -Path $root -ErrorAction SilentlyContinue | ForEach-Object {
        $entry = Get-ItemProperty -Path $_.PSPath -ErrorAction SilentlyContinue
        if ($entry.DisplayName -eq $env:DISPLAY_NAME) {
          [pscustomobject]@{ Key = $root + '\' + $_.PSChildName; DisplayVersion = $entry.DisplayVersion; QuietUninstallString = $entry.QuietUninstallString }
        }
      }
    }`,
    { DISPLAY_NAME },
  )
}

const digest = (path) => createHash('sha256').update(readFileSync(path)).digest('hex')

function digests(dir) {
  const found = new Map()
  for (const entry of readdirSync(dir, { withFileTypes: true, recursive: true })) {
    if (!entry.isFile()) continue
    const path = join(entry.parentPath, entry.name)
    found.set(relative(dir, path), digest(path))
  }
  return found
}

async function install(scope, installer) {
  const run = spawnSync(installer, SCOPES[scope].args, { encoding: 'utf8', timeout: 300_000 })
  const how = `${installer} ${SCOPES[scope].args.join(' ')}`
  if (run.status !== 0) throw new Fatal(`${how} exited ${run.status ?? run.signal ?? run.error?.message}: ${run.stderr}`)
  if (!existsSync(launcher(scope)) || entries().length === 0) {
    const left = existsSync(SCOPES[scope].root) ? readdirSync(SCOPES[scope].root).join(', ') : 'nothing'
    throw new Fatal(`${how} exited 0, and left ${entries().length} Apps list entries and ${left} in ${SCOPES[scope].root}`)
  }
}

// This checks that a version's directory is the bundle, file for file and byte for byte, with the
// setup program's own two files beside it, which shows the files the release job signed are the
// files installed.
function checkVersion(scope, installed, bundle) {
  const directory = join(SCOPES[scope].root, installed)
  const want = digests(bundle)
  const have = existsSync(directory) ? digests(directory) : new Map()
  for (const file of INSTALLER_FILES) check(have.delete(file), `${join(directory, file)} is there`)
  const differ = [...new Set([...want.keys(), ...have.keys()])].filter((file) => want.get(file) !== have.get(file))
  check(differ.length === 0, `${directory} is the bundle, file for file and byte for byte (${differ.length} differ${differ.length ? `: ${differ.slice(0, 5).join(', ')}` : ''})`)
}

// This checks what an install of `scope` has to look like once nothing but this version is left
// in it.
function checkInstalled(scope, bundle) {
  const { root, shortcut, entry, args } = SCOPES[scope]
  const found = entries()
  check(found.length === 1 && found[0].Key === entry, `one Apps list entry named "${DISPLAY_NAME}", at ${entry} (${found.map((e) => e.Key).join(', ') || 'none'})`)
  check(found[0]?.DisplayVersion === version, `and it is version ${version} (${found[0]?.DisplayVersion})`)
  const quiet = found[0]?.QuietUninstallString ?? ''
  check(args.every((arg) => quiet.includes(arg)), `with an uninstall command that has ${args.join(' ')} (${quiet})`)

  const names = existsSync(root) ? readdirSync(root).sort() : []
  const expected = [version, 'Brave Bot.exe', 'active-version', 'bravebot-acp.exe', 'icon.ico']
  check(names.join(', ') === expected.join(', '), `${root} holds ${expected.join(', ')} (${names.join(', ')})`)
  const active = existsSync(join(root, 'active-version')) ? readFileSync(join(root, 'active-version'), 'utf8') : undefined
  check(active === version, `the active version is ${version} (${active})`)
  checkVersion(scope, version, bundle)
  const carried = join(root, version, 'Installer', 'launcher.exe')
  check(existsSync(launcher(scope)) && existsSync(carried) && digest(launcher(scope)) === digest(carried), `the launcher is the one ${version} carries`)
  const icon = join(root, 'icon.ico')
  const bundled = join(bundle, 'resources', 'icon.ico')
  check(existsSync(icon) && existsSync(bundled) && digest(icon) === digest(bundled), `${icon} is the icon the bundle carries`)
  const icons = iconCounts([launcher(scope), join(root, version, 'Installer', 'setup.exe')])
  check(icons.length === 2 && icons.every((count) => count > 0), `Explorer finds an icon in the launcher and in the setup program (${icons.join(', ')})`)

  const [link] = existsSync(shortcut)
    ? json(
        String.raw`$link = (New-Object -ComObject WScript.Shell).CreateShortcut($env:SHORTCUT)
          $item = (New-Object -ComObject Shell.Application).NameSpace((Split-Path $env:SHORTCUT)).ParseName((Split-Path $env:SHORTCUT -Leaf))
          [pscustomobject]@{ Target = $link.TargetPath; Icon = $link.IconLocation; AppId = $item.ExtendedProperty('System.AppUserModel.ID') }`,
        { SHORTCUT: shortcut },
      )
    : []
  check(link !== undefined && same(link.Target, launcher(scope)), `the Start menu entry runs ${launcher(scope)} (${link?.Target ?? `no ${shortcut}`})`)
  check(link !== undefined && same(link.Icon, `${icon},0`), `and takes its icon from ${icon}, which outlives the version (${link?.Icon})`)
  check(link?.AppId === APP_ID, `and carries the AppUserModelID ${APP_ID} (${link?.AppId})`)
  check(processes().length === 0, 'installing silently started nothing')
}

// This checks that the ACP server at the path an editor's settings keep is the one `installed`
// carries, and that it runs. Nothing in the app starts it, so it is run here: `--version` answers
// before the server reads stdin or the store, and it exits, so it leaves nothing running for the
// checks after this one. The bound is generous for the same reason as in waitForAgent.
function checkEditor(scope, installed) {
  const editor = editorServer(scope)
  const carried = editorOf(scope, installed)
  if (!check(existsSync(editor), `the ACP server for editors is installed at ${editor}`)) return
  check(existsSync(carried) && digest(editor) === digest(carried), `and it is the one ${installed} carries`)
  const run = spawnSync(editor, ['--version'], { encoding: 'utf8', timeout: 120_000 })
  check(
    run.status === 0 && run.stdout.startsWith('bravebot-acp '),
    `and its --version exits 0 (${run.status ?? run.signal ?? run.error?.message}: ${(run.stdout ?? '').trim() || (run.stderr ?? '').trim()})`,
  )
}

// This returns how many icons Explorer finds in each of `files`, which is 0 for a program built
// without one.
function iconCounts(files) {
  return json(
    String.raw`Add-Type -Namespace Check -Name Shell -MemberDefinition '[DllImport("shell32.dll", CharSet = CharSet.Unicode)] public static extern uint ExtractIconExW(string file, int index, IntPtr large, IntPtr small, uint count);'
      $env:FILES -split [char]10 | ForEach-Object { [Check.Shell]::ExtractIconExW($_, -1, [IntPtr]::Zero, [IntPtr]::Zero, 0) }`,
    { FILES: files.join('\n') },
  )
}

// That the installed app carries the WebAssembly session client in its archive, where the main
// process loads it from. The app is not started as a host client here: on the Windows runners the
// installed app's standard output, which is the host's channel, did not reach the pipe of a probe,
// which saw no request in 90 seconds.
function checkSessionClient(scope, installed) {
  const archive = join(SCOPES[scope].root, installed, 'resources', 'app.asar')
  const size = asarEntrySize(archive, 'out/main/bravebot_session_wasm_bg.wasm')
  check(size !== null && size > 0, `the installed app's archive holds the WebAssembly session client (${size ?? 'missing'} bytes)`)
}

async function startFromStartMenu(scope, installed) {
  powershell('Start-Process -FilePath $env:SHORTCUT', { SHORTCUT: SCOPES[scope].shortcut })
  const { agent } = await waitForAgent(scope, installed)
  if (!check(agent !== undefined, `the Start menu entry starts the app of ${installed}, and the app starts its agent from ${agentOf(scope, installed)}`)) {
    throw new Fatal('the agent never started, and the checks after this one wait on it')
  }
  return agent
}

// Every launch starts from this environment, without the two variables two of the checks set.
const BASE = Object.fromEntries(Object.entries(process.env).filter(([name]) => !['ELECTRON_RUN_AS_NODE', 'NODE_OPTIONS'].includes(name.toUpperCase())))
const launch = (args, env = {}) => spawn(appOf('user', version), args, { env: { ...BASE, ...env }, stdio: 'ignore' })

function freePort() {
  return new Promise((resolve, reject) => {
    const server = createServer()
    server.once('error', reject).listen(0, '127.0.0.1', () => {
      const { port } = server.address()
      server.close(() => resolve(port))
    })
  })
}

function listening(port) {
  return new Promise((resolve) => {
    const socket = connect({ host: '127.0.0.1', port })
    socket.once('connect', () => {
      socket.destroy()
      resolve(true)
    })
    socket.once('error', () => resolve(false))
  })
}

// Each launch waits for the agent before looking, since an app that has spawned it is past the
// point where each of these would have run code or opened a port.
async function checkFuses() {
  const scratch = mkdtempSync(join(tmpdir(), 'check-windows-install-'))
  const script = join(scratch, 'marker.js')
  writeFileSync(script, "require('node:fs').writeFileSync(process.env.CHECK_MARKER, 'ran')\n")
  const seen = (child) => waitForAgent('user', version, child)

  // An Electron that honours it is a Node interpreter: it runs the script it is handed and exits.
  {
    const marker = join(scratch, 'run-as-node')
    const { agent, exited } = await seen(launch([script], { ELECTRON_RUN_AS_NODE: '1', CHECK_MARKER: marker }))
    const ran = existsSync(marker)
    check(
      agent !== undefined && !ran,
      `ELECTRON_RUN_AS_NODE=1 is ignored: ${ran ? 'the app ran the script as Node' : agent ? 'the app started its agent and ran no script' : `the app ${exited === undefined ? 'never started its agent' : `exited ${exited} without starting its agent`}`}`,
    )
    await stop()
  }

  // A packaged Electron drops `--require` from NODE_OPTIONS whatever the fuse says, so a script
  // that does not run shows nothing about the fuse. What does is Electron's log, which says which
  // of the two dropped it.
  {
    const marker = join(scratch, 'node-options')
    const log = join(scratch, 'node-options.log')
    const { agent } = await seen(launch(['--enable-logging=file', `--log-file=${log}`], { NODE_OPTIONS: `--require=${script}`, CHECK_MARKER: marker }))
    const ran = existsSync(marker)
    const logged = existsSync(log) ? readFileSync(log, 'utf8') : ''
    const fused = logged.includes('NODE_OPTIONS ignored due to disabled nodeOptions fuse')
    const read = logged.includes('NODE_OPTIONs are not supported in packaged apps')
    check(
      agent !== undefined && !ran && fused,
      `NODE_OPTIONS is ignored: ${ran ? 'the app ran the --require script' : fused ? 'Electron logged that the fuse dropped it' : read ? 'Electron read it, and dropped --require only because the app is packaged' : agent ? 'Electron logged nothing about it' : 'the app never started its agent'}`,
    )
    await stop()
  }

  {
    const port = await freePort()
    const { agent } = await seen(launch([`--inspect=127.0.0.1:${port}`]))
    const open = await listening(port)
    check(
      agent !== undefined && !open,
      `--inspect is ignored: ${open ? `a debugger can attach on port ${port}` : agent ? `the app started its agent and nothing listens on port ${port}` : 'the app never started its agent'}`,
    )
    await stop()
  }
}

// Electron makes its user data directory as the app starts, so finding it after the app has run
// is what shows USER_DATA is the app's, and a check of a directory the app never used would pass
// whatever uninstalling did. The agent's is made here if it is not there yet, since it is the
// agent's own path either way.
function plantData() {
  check(existsSync(USER_DATA), `the app made its data directory, ${USER_DATA}`)
  mkdirSync(AGENT_STATE, { recursive: true })
  for (const dir of [USER_DATA, AGENT_STATE]) {
    if (existsSync(dir)) writeFileSync(join(dir, 'check-windows-install'), 'kept\n')
  }
}

function checkDataKept(after) {
  for (const dir of [USER_DATA, AGENT_STATE]) {
    check(existsSync(join(dir, 'check-windows-install')), `${after} leaves ${dir} where it was`)
  }
}

async function uninstall(scope) {
  const { root, shortcut } = SCOPES[scope]
  const run = runUninstall()
  if (run.status !== 0) throw new Fatal(`uninstalling exited ${run.status ?? run.signal ?? run.error?.message}: ${run.stderr}`)
  check(entries().length === 0, 'uninstalling removes the Apps list entry')
  check(!existsSync(dirname(root)), `and ${dirname(root)}`)
  check(!existsSync(shortcut), 'and the Start menu entry')
}

// The app runs from its version's directory, which Windows does not let the uninstall remove, so
// uninstalling has to stop before it removes anything, and put back the setup program it moved out.
function uninstallWhileRunning(scope, running, bundle) {
  const run = runUninstall()
  check(run.status !== 0 && run.stderr.includes('close it'), `uninstalling while the app runs fails and says to close it (${run.status}: ${run.stderr.trim()})`)
  const found = entries()
  check(found.length === 1 && found[0].Key === SCOPES[scope].entry, `uninstalling while the app runs leaves the Apps list entry (${found.length})`)
  check(existsSync(launcher(scope)) && existsSync(SCOPES[scope].shortcut), 'and the launcher and the Start menu entry')
  check(processes().some((p) => p.ProcessId === running.ProcessId), 'and the app running')
  checkVersion(scope, version, bundle)
}

// This runs the Apps list entry's silent uninstall command, which does all its work before it
// exits.
function runUninstall() {
  const [entry] = entries()
  const [, program, args] = /^"([^"]+)"\s*(.*)$/.exec(entry?.QuietUninstallString ?? '') ?? []
  if (program === undefined) throw new Fatal(`no silent uninstall command to run (${entry?.QuietUninstallString})`)
  return spawnSync(program, args.split(/\s+/).filter(Boolean), { encoding: 'utf8', timeout: 300_000 })
}

async function main() {
  const arch = process.argv.slice(2).find((arg) => arg.startsWith('--arch='))?.slice('--arch='.length)
  if (!Object.hasOwn(ARCHES, arch)) throw new Fatal(`usage: node ui/scripts/check-windows-install.mjs --arch=<${Object.keys(ARCHES).join('|')}>`)

  // An x64 app runs on an arm64 machine under emulation, so the arm64 check on the wrong runner
  // would pass having run nothing native.
  const processor = JSON.parse(powershell('ConvertTo-Json -InputObject ((Get-CimInstance Win32_Processor | Select-Object -First 1).Architecture)'))
  if (processor !== ARCHES[arch].processor) throw new Fatal(`this is the ${arch} check, and this machine's processor architecture is ${processor}`)

  const asset = `bravebot-app-windows-${arch}-setup.exe`
  const installer = join(ROOT, 'dist', asset)
  const bundle = join(ROOT, 'ui', 'dist', `Brave Bot-win32-${ARCHES[arch].electron}`)
  for (const path of [installer, bundle]) {
    if (!existsSync(path)) throw new Fatal(`no ${path}: see the Windows installers job in .github/workflows/ci.yml`)
  }
  if (Object.values(SCOPES).some(({ root }) => existsSync(root)) || entries().length > 0) {
    throw new Fatal('the app is installed here already, and this would uninstall it')
  }

  console.log(`\n${asset} ${version}, installed fresh for the user:`)
  await install('user', installer)
  checkInstalled('user', bundle)
  checkEditor('user', version)
  checkSessionClient('user', version)
  const started = await startFromStartMenu('user', version)
  uninstallWhileRunning('user', started, bundle)
  await stop()
  await checkFuses()
  plantData()
  await uninstall('user')
  checkDataKept('uninstalling')

  // No release has an installer yet to update from, so an install of this one is made to look like
  // what one of an older version leaves: its version's directory, and that version active. The
  // older version runs from its directory while the newer one is installed beside it, and the
  // directory stays until nothing runs from it: the install after the app has stopped removes it.
  console.log(`\n${asset} ${version}, over an older version that is running:`)
  await install('user', installer)
  renameSync(join(SCOPES.user.root, version), join(SCOPES.user.root, OLDER))
  writeFileSync(join(SCOPES.user.root, 'active-version'), OLDER)
  const running = await startFromStartMenu('user', OLDER)
  // An editor has the older version's ACP server open as well, which waits on its stdin. A byte
  // after the end of the program tells its file from the one the install has to put in its place.
  appendFileSync(editorServer('user'), '\0')
  const server = spawn(editorServer('user'), [], { env: BASE, stdio: ['pipe', 'ignore', 'ignore'] })
  const serving = () => processes().some((p) => p.ProcessId === server.pid)
  check(await until(serving, 60), 'the ACP server runs while an editor holds its stdin open')
  await install('user', installer)
  const active = readFileSync(join(SCOPES.user.root, 'active-version'), 'utf8')
  check(active === version, `updating makes ${version} the active version (${active})`)
  check(processes().some((p) => p.ProcessId === running.ProcessId), `and leaves the app of ${OLDER} running`)
  check(serving(), 'and the ACP server an editor has open')
  checkVersion('user', OLDER, bundle)
  checkEditor('user', version)
  await stop()
  await install('user', installer)
  checkInstalled('user', bundle)
  checkEditor('user', version)
  checkDataKept('updating')
  await startFromStartMenu('user', version)
  await stop()
  await uninstall('user')

  console.log(`\n${asset} ${version}, installed for the machine:`)
  await install('machine', installer)
  checkInstalled('machine', bundle)
  checkEditor('machine', version)
  await startFromStartMenu('machine', version)
  await stop()
  await uninstall('machine')
}

try {
  await main()
} catch (error) {
  if (!(error instanceof Fatal)) throw error
  console.log(`\nRESULT: failed, because ${error.message}`)
  process.exit(1)
}
if (problems.length > 0) {
  console.log(`\nRESULT: ${problems.length} failed`)
  process.exit(1)
}
console.log('\nRESULT: ok')
