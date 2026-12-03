// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! UniFFI's generator: reads a built library and writes the Kotlin or Swift code that calls it.
//!
//! A build tool, run on a developer's machine or in CI, in a workspace of its own that no build of
//! the root workspace compiles. No app links it. What it adds beside UniFFI's runtime, the templates,
//! the binary parser and the command line, is in it alone.

#![forbid(unsafe_code)]

fn main() {
    uniffi::uniffi_bindgen_main();
}
