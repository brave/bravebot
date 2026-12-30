// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

// Whether a packaged desktop runs its client of the host. The client is the Rust session client
// built for WebAssembly, and a package that lacks the module, or whose main process cannot
// compile it, never asks the host anything.
//
// The app is started as the host would start it, as a client with its channel on standard input
// and output, and a host of this script's own answers it: `instance.info` with one session. The
// first request is the Rust client writing through the module. The answer is read by it, and the
// next request comes only if it was. Everything is watched from outside, so it works on a fused
// app, which ignores `--inspect`, and on an app that has been installed.
//
// It uses only Node's own modules.
import { spawn } from 'node:child_process'
import { mkdtempSync, realpathSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

/** What the main process asks the host, as the Rust client writes it. */
const METHOD = 'instance.info'
/** How many requests the app has to ask: the first, and the next after the answer to it was read. */
const REQUESTS = 2

/**
 * Starts `executable` as a host client and plays a host for it. Resolves with `{ ok, detail }`
 * and never rejects for an app that does not behave, so a check can say what it saw.
 *
 * @param {string} executable the packaged app
 * @param {{ env?: NodeJS.ProcessEnv, extra?: string[], seconds?: number }} [options] `extra` is added to the
 *   app's arguments, as a runner that cannot use Chromium's sandbox adds `--no-sandbox`
 */
export async function probeHostClient(executable, { env = process.env, extra = [], seconds = 90 } = {}) {
  const scratch = realpathSync(mkdtempSync(join(tmpdir(), 'host-client-probe-')))
  const requests = []
  let stderr = ''
  let ended = ''
  const child = spawn(
    executable,
    [
      '--bravebot-host-client', '--host-client-name', 'desk', '--host-client-workspace', scratch,
      `--user-data-dir=${join(scratch, 'profile')}`,
      ...(process.env.CI && process.platform === 'linux' ? ['--no-sandbox'] : []),
      ...extra,
    ],
    { env, stdio: ['pipe', 'pipe', 'pipe'], windowsHide: true },
  )
  const exited = new Promise((resolve) => {
    child.once('error', (error) => resolve(`could not start: ${error.message}`))
    // `close` comes after the standard streams have closed, so what the app wrote last has been read.
    child.once('close', (code, signal) => resolve(`exited ${signal ?? code}`))
  })
  child.stderr.setEncoding('utf8')
  child.stderr.on('data', (chunk) => {
    stderr = (stderr + chunk).slice(-4096)
  })
  child.stdin.on('error', () => undefined)

  let pending = ''
  let wake = () => undefined
  child.stdout.setEncoding('utf8')
  child.stdout.on('data', (chunk) => {
    pending += chunk
    let end
    while ((end = pending.indexOf('\n')) >= 0) {
      // Windows ends a line with a carriage return too, and a blank line is not a request.
      const line = pending.slice(0, end).trim()
      pending = pending.slice(end + 1)
      if (line === '') continue
      let request
      try {
        request = JSON.parse(line)
      } catch {
        ended = `the app wrote a line that is not JSON: ${line.slice(0, 80)}`
        continue
      }
      requests.push(request)
      if (request.method === METHOD) {
        child.stdin.write(`${JSON.stringify({
          id: request.id,
          ok: { instance: 'probe-1', inspection: 'refused', sessions: [{ session: 's1', state: 'open', working: false, attached: false }], answers: ['confirm'] },
        })}\n`)
      }
    }
    wake()
  })

  const deadline = Date.now() + seconds * 1000
  const asked = () => requests.filter((request) => request.method === METHOD)
  try {
    while (asked().length < REQUESTS && ended === '') {
      if (Date.now() > deadline) {
        ended = `the app asked ${asked().length} of ${REQUESTS} times within ${seconds} seconds`
        break
      }
      const gone = await Promise.race([
        exited,
        new Promise((resolve) => {
          wake = () => resolve(null)
          setTimeout(wake, 500)
        }),
      ])
      if (gone !== null) {
        ended = `the app ${gone} after asking ${asked().length} of ${REQUESTS} times`
        break
      }
    }
  } finally {
    child.kill()
    await Promise.race([exited, new Promise((resolve) => setTimeout(resolve, 10_000))])
    // A process that holds its files open on Windows cannot be removed at once.
    try {
      rmSync(scratch, { recursive: true, force: true, maxRetries: 5, retryDelay: 500 })
    } catch {
      // The directory is under the temporary one and is the runner's to clean.
    }
  }
  // Standard error is a pipe of its own, so a line the app wrote before its last request can be read
  // after it. The app is judged once it has stopped and both pipes have been read.
  const [first, second] = asked()
  if (ended === '' && second.id <= first.id) ended = `the second request has the id ${second.id}, which is not after ${first.id}`
  if (ended === '' && /did not answer/.test(stderr)) ended = `the app reported that the host did not answer: ${stderr.trim()}`
  return ended === ''
    ? { ok: true, detail: `the app asked ${asked().length} times and read the answer to the first` }
    : { ok: false, detail: `${ended}${stderr.trim() ? `; stderr: ${stderr.trim()}` : ''}` }
}
