// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

// That the packaged app runs its client of the host: the WebAssembly session client is in the
// package, the main process loads it, and the client asks a host and reads what it answers
// (`host-client-probe.mjs` says how it is watched). Run `pnpm run package` first, or name the
// app with `--executable=<path>`. The bundle `pnpm run package` writes is the one the app's own
// build left in `out/`, so a module the build did not copy in is missing here as it is in a release.
//
// Nothing is sent to a model, and no session is made.
import { existsSync } from 'node:fs'
import { join } from 'node:path'
import { probeHostClient } from './host-client-probe.mjs'

const arch = process.arch === 'arm64' ? 'arm64' : 'x64'
const BUNDLES = {
  darwin: join('dist', `Brave Bot-darwin-${arch}`, 'Brave Bot.app', 'Contents', 'MacOS', 'Brave Bot'),
  linux: join('dist', `Brave Bot-linux-${arch}`, 'Brave Bot'),
  win32: join('dist', `Brave Bot-win32-${arch}`, 'Brave Bot.exe'),
}

const named = process.argv.slice(2).find((arg) => arg.startsWith('--executable='))?.slice('--executable='.length)
const executable = named ?? BUNDLES[process.platform]
if (executable === undefined || !existsSync(executable)) {
  console.log(`RESULT: failed, because there is no app at ${executable}; run \`pnpm run package\``)
  process.exit(1)
}

const { ok, detail } = await probeHostClient(executable)
console.log(`${ok ? '  ok  ' : ' FAIL '} the packaged app runs its client of the host: ${detail}`)
console.log(ok ? '\nRESULT: ok' : '\nRESULT: 1 failed')
process.exit(ok ? 0 : 1)
