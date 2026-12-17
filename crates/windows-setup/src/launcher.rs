//! This is the program the Start menu entry runs. It starts the app of the active version, with the
//! arguments it was given, and exits.
//!
//! It is at a path that stays the same from one version to the next, so that the Start menu entry,
//! a taskbar pin and anything else that starts the app need not change when it is updated. The app
//! runs in its version's directory, which keeps that directory from being removed while it runs.
#![cfg_attr(windows, windows_subsystem = "windows")]
#![forbid(unsafe_code)]

use std::process::ExitCode;

#[cfg(windows)]
fn main() -> ExitCode {
    use bravebot_windows_setup::install::DISPLAY_NAME;
    use bravebot_windows_setup::windows::show_error;

    match start() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            show_error(&format!(
                "{error}\n\nInstall {DISPLAY_NAME} again to repair it."
            ));
            ExitCode::FAILURE
        }
    }
}

#[cfg(windows)]
#[allow(
    clippy::disallowed_methods,
    reason = "starts the app of the version the setup program made active, in the directory this program is in"
)]
fn start() -> Result<(), bravebot_windows_setup::Error> {
    use bravebot_windows_setup::Error;
    use bravebot_windows_setup::install::Layout;
    use std::env;
    use std::process::Command;

    let executable = env::current_exe()?;
    let root = executable
        .parent()
        .ok_or_else(|| Error::new("the launcher is in no directory"))?;
    let layout = Layout {
        root: root.to_path_buf(),
    };
    let version = layout.active_version()?;
    let app = layout.executable(&version);
    Command::new(&app)
        .args(env::args_os().skip(1))
        .current_dir(layout.version(&version))
        .spawn()
        .map_err(Error::at("start", &app))?;
    Ok(())
}

#[cfg(not(windows))]
fn main() -> ExitCode {
    eprintln!(
        "bravebot-desktop-launcher starts the desktop application on Windows, and this is not Windows"
    );
    ExitCode::FAILURE
}
