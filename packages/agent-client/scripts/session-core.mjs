// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

// Copy the built WebAssembly session client (`make session-wasm`, or `ui/scripts/build-session-wasm.sh`)
// into this package, where the common code imports its loader from. With `--into dist` the copy goes
// beside the compiled code instead, which resolves the same relative import.
//
// The source is `SESSION_WASM_OUT`, or `dist/session-wasm` under the repository root.

import { copyFileSync, existsSync, mkdirSync } from 'node:fs'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const files = [
  'bravebot_session_wasm.js',
  'bravebot_session_wasm.d.ts',
  'bravebot_session_wasm_bg.wasm',
  'bravebot_session_wasm_bg.wasm.d.ts',
]
const here = dirname(fileURLToPath(import.meta.url))
const packageRoot = resolve(here, '..')
// A relative SESSION_WASM_OUT is from the repository root, as the build script reads it.
const repoRoot = resolve(packageRoot, '../..')
const source = resolve(repoRoot, process.env.SESSION_WASM_OUT ?? 'dist/session-wasm')
const into = process.argv[2] === '--into' ? resolve(packageRoot, process.argv[3] ?? '') : packageRoot
const target = join(into, 'session-core')

for (const file of files) {
  if (!existsSync(join(source, file))) {
    console.error(`${join(source, file)} is missing: run \`make session-wasm\` first`)
    process.exit(1)
  }
}
mkdirSync(target, { recursive: true })
for (const file of files) copyFileSync(join(source, file), join(target, file))
