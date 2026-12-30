// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

import { readFileSync } from 'node:fs'
import { useSessionCore } from '../common/core.js'

// The common code is compiled without Node's or the browser's globals, and `WebAssembly` is one.
declare const WebAssembly: { Module: new (bytes: Uint8Array) => object }

// The session client's module sits in `session-core/` beside `src/` in the package, and beside
// `dist/src/` in a build. Both are two directories up from this file.
const wasm = new URL('../../session-core/bravebot_session_wasm_bg.wasm', import.meta.url)
useSessionCore(new WebAssembly.Module(readFileSync(wasm)))
