// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! Writes the phone's messages as Android string resources, for the Android build to read.
//!
//! `write_phone_resources res DIRECTORY` writes `values/phone_messages.xml` and one file for each
//! translation under DIRECTORY, which is a resource directory of the app's build, and removes the
//! phone's file from any other directory under it. `write_phone_resources kotlin DIRECTORY`
//! writes `PhoneMessages.kt` there, which names the resource of each message so the app looks one
//! up by the id the presenter gives and the build fails where a string is missing. Both read the
//! catalogs in `locales/` and refuse what Android would read differently from what the catalog
//! says, with the reason. Nothing they write is committed.

// The build script's own modules, which write more than the phone's messages: what this does not
// call is the rest of what they do.
#![forbid(unsafe_code)]
#![allow(
    dead_code,
    clippy::expect_used,
    clippy::panic,
    clippy::string_slice,
    clippy::wildcard_imports,
    reason = "these modules are the library's and the build script's own, counted and held to the lints there; this build includes them again to call one function"
)]

#[path = "../android.rs"]
mod android;
#[path = "../catalog.rs"]
mod catalog;
#[path = "../generate.rs"]
mod generate;
#[path = "../plural.rs"]
mod plural;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// The catalog every other is checked against and falls back to.
const REFERENCE: &str = "en-US";

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    let (Some(what), Some(directory), None) = (args.next(), args.next(), args.next()) else {
        eprintln!("usage: write_phone_resources (res|kotlin) DIRECTORY");
        return ExitCode::from(2);
    };
    let result = match what.to_str() {
        Some("res") => run(&PathBuf::from(directory), true),
        Some("kotlin") => run(&PathBuf::from(directory), false),
        _ => {
            eprintln!("usage: write_phone_resources (res|kotlin) DIRECTORY");
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(problem) => {
            eprintln!("write_phone_resources: {problem}");
            ExitCode::FAILURE
        }
    }
}

fn run(directory: &Path, resources: bool) -> Result<(), String> {
    let locales = Path::new(env!("CARGO_MANIFEST_DIR")).join("locales");
    let catalogs = generate::load(&locales, REFERENCE);
    let Some(reference) = catalogs.first() else {
        return Err(format!("{} holds no catalog", locales.display()));
    };
    if resources {
        android::write(&android::android(&catalogs, reference)?, directory)
    } else {
        android::write_kotlin(&android::kotlin(reference), directory)
    }
}
