// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

import { load } from './glue.js'

/**
 * Give the package the compiled session client it calls the Rust client through, once, before a
 * client is made. The caller reads `bravebot_session_wasm_bg.wasm` from where it keeps it and
 * compiles it, so this code reads no file and uses no Node global: `@brave/agent-client/node` does
 * it for Node, and the desktop's main process does it from beside its own code.
 *
 * @param module a `WebAssembly.Module` compiled from `bravebot_session_wasm_bg.wasm`
 */
export function useSessionCore(module: object): void {
  load(module)
}
