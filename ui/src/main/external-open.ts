/**
 * Every address, file and folder the main process hands to the system goes through here.
 *
 * On Linux Electron starts `xdg-open` (or `xdg-mime`) with this process's own environment. Those
 * scripts read the handler that opens an address or a file from the `XDG_` directories, and in
 * their generic path (no desktop environment detected, or the desktop tool missing) run the
 * commands in `BROWSER`. Under a GNOME session with `gio` installed they run `gio open`, which
 * does not read `BROWSER` and executes the wrapper `GIO_LAUNCH_DESKTOP` names with the handler's
 * command line. Under KDE they run `kde-open`. GLib loads modules from `GIO_EXTRA_MODULES` and
 * `GIO_MODULE_DIR`, GVfs's `gvfsd` reads `.mount` files and runs their `Exec` lines from
 * `GVFS_MOUNTABLE_DIR`, and Qt loads plug-ins from the `QT_` names and the service cache from
 * `KDESYCOCA` or, when that is not set, the `XDG_CACHE_HOME` directory. A program the person
 * approved with `run` may have written the file any of these name, and the opener then runs it
 * outside the sandbox (SANDBOX-30). The same names are checked for the terminal client's opener in
 * `crates/tui/src/opener.rs`, which also judges `HOME`, `XDG_RUNTIME_DIR` and
 * `DBUS_SESSION_BUS_ADDRESS` and removes them from the opener's own start.
 * `HOME` is not deleted here: this process and the agent it starts read it, and without `HOME`,
 * `gio` reads the account's passwd home, which is the same directory whenever the real home is a
 * place the sandbox let a program write (SANDBOX-30 gives the reasons and the cost;
 * brave/bravebot#3904 is the issue for `HOME`).
 *
 * `XDG_RUNTIME_DIR` and `DBUS_SESSION_BUS_ADDRESS` are where `gio open` finds the session bus, and
 * a service a stage runs on a socket it can create answers as the bus. Electron also finds the
 * session bus through them, and the agent this process starts puts its proxy socket under
 * `XDG_RUNTIME_DIR`, so they are not deleted whatever they hold. The directories a session may
 * write are recorded in the agent's process and not in this one, so before each call this asks the
 * agent (`opener.judge`) which of the two it holds lead to a socket a stage may write, and deletes
 * those. The agent applies the check of the terminal client's opener to them. When the agent cannot
 * be asked, or does not answer within `JUDGE_TIMEOUT_MS`, both are deleted, since nothing says they
 * are safe.
 *
 * On Windows Electron's own start (`ShellExecute`) reads the command of the handler a person
 * registered for the address or the file type and expands each `%name%` in it from this process's
 * environment. A handler written with `%USERPROFILE%` or `%APPDATA%` then runs whatever those
 * variables name. The eleven names of the `rundll32 url.dll,FileProtocolHandler` start in
 * `opener.rs` (the last eleven of `CODE_SELECTORS`, `WINDOWS_SELECTORS` here) are judged by the
 * agent with the two above. Each one it lists
 * (a value that leads to a place a stage may write, and `PATHEXT` whatever it holds) is removed
 * from `process.env` from before the call until its promise settles, and then put back, because
 * this process and the agent it starts need them (`SystemRoot` removed makes Electron's own start
 * fail) and a value outside every directory a stage may write is what the handlers a person
 * registered rely on. Electron reads the names after `shell.openExternal` and `shell.openPath` have
 * returned their promises (observed on Windows: a name put back as soon as the call returned was
 * not read, and one put back after the promise settled was), so the names stay off until the promise
 * settles or `HOLD_MS` passes. The removal is the one `opener.rs` makes for its own start. Only one
 * call holds names off at a time. `agentEnvironment` gives a process this one starts the names
 * that are off for a call, so the agent and the file helper do not start without them. A process
 * Chromium starts while a call is waiting still inherits the environment as it is. The names match
 * whatever their case, as the system compares them.
 * `shell.showItemInFolder` returns no promise, so no moment is known at which a name could be put
 * back. The Windows names are not removed for it, and what it reads was not observed.
 *
 * The Linux names are deleted from `process.env`, which Node writes through to the process's real
 * environment, immediately before each call, so the first call and every later one is covered
 * wherever in start-up it happens. A value the person set is deleted whether or not it is safe: the
 * system then uses its default handlers. `bridge.ts` copies the environment for the agent with
 * `agentEnvironment`, so it is the environment after the deletion the agent starts with. The agent
 * applies its own check to what it starts.
 */

import { shell } from 'electron'

/**
 * The two variables `gio open` finds the session bus from. They are judged by the agent and
 * deleted only when they lead to a socket a stage may write. Keep in step with `NAMES` in
 * `crates/ui-bridge/src/opener_names.rs`.
 */
export const SESSION_BUS_NAMES = ['XDG_RUNTIME_DIR', 'DBUS_SESSION_BUS_ADDRESS'] as const

/**
 * The variables the `rundll32` start of the terminal client's opener removes on Windows, which
 * `ShellExecute` expands in a handler's command. They are judged by the agent and removed only for
 * the duration of a call. Keep in step with the Windows names of `CODE_SELECTORS` in
 * `crates/tui/src/opener.rs` and with `WINDOWS_NAMES` in `crates/ui-bridge/src/opener_names.rs`.
 */
export const WINDOWS_SELECTORS = [
  'PATHEXT',
  'COMSPEC',
  'SystemRoot',
  'windir',
  'ProgramFiles',
  'ProgramW6432',
  'ProgramFiles(x86)',
  'LOCALAPPDATA',
  'APPDATA',
  'USERPROFILE',
  'PSModulePath',
] as const

/** Ask the agent a question by bridge method, as `Ask` in `bug-report.ts` does. */
export type Judge = (method: string, params: Record<string, unknown>) => Promise<unknown>

/**
 * The longest a call waits for the agent's answer, in milliseconds. A request to the agent has no
 * timeout of its own and each call here waits for the one before it, so a request that never
 * answers would otherwise stop every link and every show-in-folder.
 */
export const JUDGE_TIMEOUT_MS = 5000

/**
 * The longest the Windows names stay off for one call, in milliseconds. Electron reads them when it
 * starts the handler, within a few milliseconds of the call, and a call whose promise has not
 * settled by then (a handler that stops to show a message) must not keep this process and the
 * agent without them.
 */
export const HOLD_MS = 10000

let judge: Judge | null = null
let judgeTimeoutMs = JUDGE_TIMEOUT_MS
let platform: NodeJS.Platform = process.platform
let holdMs = HOLD_MS

/**
 * Give this module the way to reach the agent, and how long to wait for it. Until it is given one,
 * the names are deleted.
 */
export function useOpenerJudge(next: Judge | null, timeoutMs: number = JUDGE_TIMEOUT_MS): void {
  judge = next
  judgeTimeoutMs = timeoutMs
}

/**
 * Name the platform the calls are made on, and how long the Windows names stay off. `null` is this
 * process's own platform and `HOLD_MS`. The tests use it to run the Windows path on any host.
 */
export function useOpenerPlatform(next: NodeJS.Platform | null, hold: number = HOLD_MS): void {
  platform = next ?? process.platform
  holdMs = hold
}

/** Reject when `ms` pass, so a wait on the agent is bounded. */
function timeout(ms: number): { expired: Promise<never>; cancel: () => void } {
  let timer: ReturnType<typeof setTimeout> | undefined
  const expired = new Promise<never>((_, reject) => {
    timer = setTimeout(() => reject(new Error('the agent did not answer in time')), ms)
  })
  return { expired, cancel: () => clearTimeout(timer) }
}

/** Every key of `env` that is `name`, compared as Windows compares them: whatever the case. */
function keysOf(env: NodeJS.ProcessEnv, name: string): string[] {
  const lower = name.toLowerCase()
  return Object.keys(env).filter((key) => key.toLowerCase() === lower)
}

/** The names of `names` that `env` holds as text, with their values, in the spelling of `names`. */
function heldIn(env: NodeJS.ProcessEnv, names: readonly string[], anyCase: boolean): Record<string, string> {
  const held: Record<string, string> = {}
  for (const name of names) {
    const key = anyCase ? keysOf(env, name)[0] : name
    const value = key === undefined ? undefined : env[key]
    if (typeof value === 'string') held[name] = value
  }
  return held
}

/**
 * Which of the names `env` holds that the agent judges are to be deleted, from the agent's answer.
 * The session bus names are asked about on every platform and the Windows names on Windows.
 *
 * A name the agent does not list is kept. Where the agent cannot be asked, does not answer within
 * `JUDGE_TIMEOUT_MS`, or its answer is not a list of names that were asked about, every name held
 * is deleted, since nothing then says it is safe.
 */
async function judged(env: NodeJS.ProcessEnv, windows: boolean): Promise<string[]> {
  const held = {
    ...heldIn(env, SESSION_BUS_NAMES, false),
    ...(windows ? heldIn(env, WINDOWS_SELECTORS, true) : {}),
  }
  if (Object.keys(held).length === 0) return []
  const wait = timeout(judgeTimeoutMs)
  try {
    if (!judge) throw new Error('no agent to ask')
    const answer = (await Promise.race([judge('opener.judge', held), wait.expired])) as { remove?: unknown } | null
    const remove = answer?.remove
    if (!Array.isArray(remove) || !remove.every((name) => typeof name === 'string' && Object.prototype.hasOwnProperty.call(held, name))) {
      throw new Error('unreadable answer')
    }
    return remove as string[]
  } catch {
    return Object.keys(held)
  } finally {
    wait.cancel()
  }
}

/**
 * Delete each opener selector, and each session bus name the agent says leads to a socket a stage
 * may write, from `env`, and return the Windows names the agent lists, which the caller holds off
 * for the call. The judgment is asked first and the deletion follows it with nothing awaited in
 * between. The caller awaits this function before it calls Electron, so the names are deleted when
 * Electron is called.
 */
async function removeForOpening(env: NodeJS.ProcessEnv = process.env, windows: boolean = false): Promise<string[]> {
  const unsafe = await judged(env, windows)
  removeOpenerSelectors(env)
  const off: string[] = []
  for (const name of unsafe) {
    if ((WINDOWS_SELECTORS as readonly string[]).includes(name)) off.push(name)
    else delete env[name]
  }
  return off
}

/** The variables the opener scripts read to choose a program. Keep in step with `CODE_SELECTORS` in `crates/tui/src/opener.rs`. */
export const OPENER_SELECTORS = [
  'BROWSER',
  'GIO_LAUNCH_DESKTOP',
  'XDG_DATA_HOME',
  'XDG_DATA_DIRS',
  'XDG_CONFIG_HOME',
  'XDG_CONFIG_DIRS',
  'XDG_CACHE_HOME',
  'GIO_EXTRA_MODULES',
  'GIO_MODULE_DIR',
  'GVFS_MOUNTABLE_DIR',
  'QT_PLUGIN_PATH',
  'QT_QPA_PLATFORM_PLUGIN_PATH',
  'QT_QPA_PLATFORMTHEME',
  'QT_QPA_GENERIC_PLUGINS',
  'QT_QPA_PLATFORM',
  'QT_STYLE_OVERRIDE',
  'KDESYCOCA',
  'DBUS_SYSTEM_BUS_ADDRESS',
] as const

/**
 * Variables `xdg-mime` joins to a file name without checking it (`<desktop>-mimeapps.list`,
 * `<prefix>defaults.list`, `<prefix>mimeinfo.cache`), so a value with a `/` in it reads a file
 * outside the directories above. They are deleted only then, as in `FILE_NAME_PREFIXES` in
 * `crates/tui/src/opener.rs`: `XDG_CURRENT_DESKTOP` also tells `xdg-open` which desktop it is on,
 * and a value without a `/` stays inside the directory it is joined to.
 */
export const FILE_NAME_PREFIXES = ['XDG_CURRENT_DESKTOP', 'XDG_MENU_PREFIX'] as const

/**
 * Delete each opener selector from `env`, and each file-name prefix whose value contains a `/`, and
 * return the names that were set.
 */
export function removeOpenerSelectors(env: NodeJS.ProcessEnv = process.env): string[] {
  const removed: string[] = []
  for (const name of OPENER_SELECTORS) {
    if (Object.prototype.hasOwnProperty.call(env, name)) {
      delete env[name]
      removed.push(name)
    }
  }
  for (const name of FILE_NAME_PREFIXES) {
    if (env[name]?.includes('/')) {
      delete env[name]
      removed.push(name)
    }
  }
  return removed
}

/** The variables that are off for the call in progress, as `[key, value]`, for `agentEnvironment`. */
let off: Array<[string, string]> = []

/**
 * A copy of `env` with the names that are off for a call in progress put back. A process this one
 * starts takes its environment from here and not from `process.env`, so it starts with the
 * variables it needs wherever its start falls in the time a call is waiting.
 */
export function agentEnvironment(env: NodeJS.ProcessEnv = process.env): NodeJS.ProcessEnv {
  const copy = { ...env }
  for (const [key, value] of off) copy[key] = value
  return copy
}

/** Resolve when `promise` settles or `ms` pass, whichever is first, and never reject. */
function settledWithin(promise: Promise<unknown>, ms: number): Promise<void> {
  return new Promise((resolve) => {
    const timer = setTimeout(resolve, ms)
    const done = (): void => {
      clearTimeout(timer)
      resolve()
    }
    promise.then(done, done)
  })
}

/**
 * Run `call` with `names` removed from `env`, and put them back, with the value and the spelling
 * they had, when its promise has settled or `ms` have passed, and when `call` throws. It resolves
 * to the promise `call` returned, which it does not wait on after `ms`, so a call that never settles
 * does not stop the calls behind it, and a rejection reaches whoever awaits that promise.
 *
 * Every key that is a name whatever its case is removed, since the system compares them that way.
 */
export async function heldOff<T>(
  env: NodeJS.ProcessEnv,
  names: readonly string[],
  call: () => Promise<T>,
  ms: number = holdMs,
): Promise<{ started: Promise<T> }> {
  const taken: Array<[string, string]> = []
  for (const name of names) {
    for (const key of keysOf(env, name)) {
      const value = env[key]
      if (value !== undefined) taken.push([key, value])
      delete env[key]
    }
  }
  off = taken
  if (taken.length === 0) return { started: Promise.resolve(call()) }
  let started: Promise<T>
  try {
    started = Promise.resolve(call())
    await settledWithin(started, ms)
  } finally {
    for (const [key, value] of taken) env[key] = value
    off = []
  }
  return { started }
}

/** The call that is holding names off, so the next one starts when this one has put them back. */
let turn: Promise<unknown> = Promise.resolve()

/** Run `work` after every earlier call to this function has finished. */
function inTurn<T>(work: () => Promise<T>): Promise<T> {
  const result = turn.then(work)
  turn = result.then(
    () => undefined,
    () => undefined,
  )
  return result
}

/**
 * Make a call to Electron's opening functions after the deletions. On Windows the names the agent
 * lists are off from before the call until its promise settles, one call at a time: a second call
 * that started while the first held a name off would find it missing from `process.env`, not
 * judge it, and then see it put back before Electron read it.
 */
async function opening<T>(call: () => Promise<T>): Promise<T> {
  if (platform !== 'win32') {
    await removeForOpening()
    return call()
  }
  const { started } = await inTurn(async () => {
    const names = await removeForOpening(process.env, true)
    return heldOff(process.env, names, call)
  })
  return started
}

/** Open an address in the system's browser. */
export async function openExternal(url: string): Promise<void> {
  return opening(() => shell.openExternal(url))
}

/** Hand a file to the app the system assigns its type. Resolves to an empty string when it worked. */
export async function openPath(path: string): Promise<string> {
  return opening(() => shell.openPath(path))
}

/**
 * Reveal a file in the system's file manager. On Linux Electron asks the file manager over D-Bus
 * and, when that fails, starts `xdg-open` on the folder, so the deletion applies here as it does to
 * `openPath`. `scripts/external-open-electron.test.mjs` records that start. The Windows names are
 * not removed here, since the call returns no promise to hold them for: see the top of this file.
 */
export async function showItemInFolder(path: string): Promise<void> {
  await removeForOpening()
  shell.showItemInFolder(path)
}
