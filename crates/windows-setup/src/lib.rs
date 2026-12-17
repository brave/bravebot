//! This crate is the Windows installer of the desktop application. It holds the setup program,
//! which installs, updates and uninstalls the app, and the launcher, which starts the active
//! version.
//!
//! The installer is a program of this tree rather than one an installer framework writes, so that
//! it can update the app while it runs, per user or for the machine, as Chromium's updater runs
//! installers: silently, with `--system-level` for the machine. Each version is installed beside
//! the others, and the launcher at a path that never changes starts the active one. install.rs
//! says how.
//!
//! The release builds both programs in the cross-build with the rest of the tree, and
//! contrib/sign-windows-app.py, on the machine that signs, appends the signed app to the setup
//! program as its payload. payload.rs says what that is.
#![deny(unsafe_code)]
#![cfg_attr(not(windows), forbid(unsafe_code))]

pub mod install;
pub mod options;
pub mod payload;
#[cfg(windows)]
pub mod setup;
#[cfg(windows)]
pub mod windows;

use std::fmt;
use std::io;
use std::path::Path;

/// This says why the setup program stopped, and main.rs reports it.
#[derive(Debug)]
pub struct Error(String);

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        Self(error.to_string())
    }
}

impl Error {
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }

    /// Returns a function that turns the failure of the file system call that did `action` on
    /// `path` into an error that names both.
    pub fn at(action: &str, path: &Path) -> impl FnOnce(io::Error) -> Self {
        let message = format!("cannot {action} {}", path.display());
        move |error| Self(format!("{message}: {error}"))
    }
}
