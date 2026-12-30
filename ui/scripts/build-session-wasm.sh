#!/usr/bin/env bash
# Copyright (c) 2026 The Brave Authors. All rights reserved.
# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this file,
# You can obtain one at https://mozilla.org/MPL/2.0/.

# Build the Rust session client for WebAssembly and write the module that loads it.
#
# The desktop's session client and the host test client call the Rust client through this
# module (crates/session-wasm). It is built from the root release profile for
# wasm32-unknown-unknown, and the generator under session-wasm-bindgen/, which has to be the
# release of wasm-bindgen the root lockfile holds, writes the JavaScript that loads it, its type
# declarations and the `.wasm` with its names and producers removed.
#
# The module goes to SESSION_WASM_OUT, which is dist/session-wasm under the repository root unless
# it is set. Nothing here reads a credential: the crate does not link the configuration.

set -euo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd -P)"
TARGET=wasm32-unknown-unknown
OUT="${SESSION_WASM_OUT:-$REPO/dist/session-wasm}"

cd "$REPO"
# A machine with no rustup has its own way to get the target, and the build says if it lacks it.
if command -v rustup >/dev/null 2>&1; then
  rustup target add "$TARGET"
fi
cargo build --release --locked -p bravebot-session-wasm --target "$TARGET"
cargo run --quiet --manifest-path session-wasm-bindgen/Cargo.toml --locked -- \
  "${CARGO_TARGET_DIR:-$REPO/target}/$TARGET/release/bravebot_session_wasm.wasm" "$OUT"
