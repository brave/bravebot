// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

/**
 * Gives the shared client the compiled WebAssembly session client it calls the Rust client
 * through. The build puts the module beside the main process's code (`electron.vite.config.ts`),
 * inside the application's archive, where the main process reads it and compiles it. Nothing is
 * fetched, and no file elsewhere is read.
 */

import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { useSessionCore } from '../../../../packages/agent-client/src/common/index'

let loaded = false

/** Loads the module, once. Call before the first client is made. */
export function loadSessionCore(): void {
  if (loaded) return
  useSessionCore(new WebAssembly.Module(readFileSync(join(__dirname, 'bravebot_session_wasm_bg.wasm'))))
  loaded = true
}
