// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

// The loader the Rust session client's generator writes, loaded once. It is the only place that
// names it, and nothing it exports reaches this package's public types, so a caller's own project
// does not need the types its declarations name.
import * as glue from '../../session-core/bravebot_session_wasm.js'

let loaded = false

/** Starts the module from a compiled `WebAssembly.Module`, once. A second call does nothing. */
export function load(module: object): void {
  if (loaded) return
  glue.initSync({ module: module as never })
  loaded = true
}

/** The loaded module. */
export function core(): typeof glue {
  if (!loaded) {
    throw new Error('the session client is not loaded: pass useSessionCore a compiled WebAssembly.Module of bravebot_session_wasm_bg.wasm first')
  }
  return glue
}
