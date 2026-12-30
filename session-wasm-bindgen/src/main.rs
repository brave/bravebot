// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! The generator for the desktop's session client: reads the `.wasm` the binding crate builds and
//! writes the JavaScript module that loads it, with its type declarations, beside a copy of the
//! `.wasm` that has the function names and the compiler's version stripped.
//!
//! A build tool, run on a developer's machine, in CI and in the release's container, in a
//! workspace of its own that no build of the root workspace compiles. No app links it.
//!
//! Usage: `bravebot-session-wasm-bindgen INPUT.wasm OUT_DIR`

#![forbid(unsafe_code)]

use std::path::Path;
use std::process::ExitCode;

use wasm_bindgen_cli_support::Bindgen;

type Failure = Box<dyn std::error::Error + Send + Sync>;

fn main() -> ExitCode {
    // Paths stay as the OS gave them, so one that is not Unicode is used and does not panic.
    let mut args = std::env::args_os().skip(1);
    let (Some(input), Some(out_dir), None) = (args.next(), args.next(), args.next()) else {
        eprintln!("usage: bravebot-session-wasm-bindgen INPUT.wasm OUT_DIR");
        return ExitCode::from(2);
    };
    match generate(input.as_ref(), out_dir.as_ref()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("bravebot-session-wasm-bindgen: {error:#}");
            ExitCode::FAILURE
        }
    }
}

/// Writes the module for a loader that is given the compiled module (`--target web`, so it reads
/// no file and uses no Node global), its declarations, and a `.wasm` without the name and
/// producers sections. The names say where in the Rust source each function came from and the
/// producers say which tool versions built it, so leaving them out makes the output the same on
/// every machine that builds the same code.
fn generate(input: &Path, out_dir: &Path) -> Result<(), Failure> {
    let mut bindgen = Bindgen::new();
    bindgen
        .input_path(input)
        .web(true)?
        .typescript(true)
        .remove_name_section(true)
        .remove_producers_section(true);
    bindgen.generate(out_dir)?;
    Ok(())
}
