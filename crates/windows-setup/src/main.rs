//! This is the setup program of the desktop application on Windows. options.rs says what it takes,
//! and install.rs says what it does.
//!
//! It is a Windows program rather than a console one, so that a person who runs it sees no console.
//! Errors go to the standard error, for a caller that captures it, and to a message box unless
//! `--silent` asks for nothing to be shown.
#![cfg_attr(windows, windows_subsystem = "windows")]
#![forbid(unsafe_code)]

use std::process::ExitCode;

#[cfg(windows)]
fn main() -> ExitCode {
    use bravebot_windows_setup::options::Options;
    use bravebot_windows_setup::{setup, windows};
    use std::env;

    let silent = env::args_os()
        .skip(1)
        .any(|argument| argument == "--silent");
    match Options::parse(env::args_os().skip(1)).and_then(|options| setup::run(&options)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("bravebot-desktop-setup: {error}");
            if !silent {
                windows::show_error(&error.to_string());
            }
            ExitCode::FAILURE
        }
    }
}

#[cfg(not(windows))]
fn main() -> ExitCode {
    eprintln!(
        "bravebot-desktop-setup installs the desktop application on Windows, and this is not Windows"
    );
    ExitCode::FAILURE
}
