//! This module does the setup program's work: it installs the version it carries, or uninstalls.

use crate::Error;
use crate::install::{self, APP_USER_MODEL_ID, DISPLAY_NAME, Layout, VERSION};
use crate::options::Options;
use crate::payload;
use crate::windows::{self, OneAtATime, Scope, Value};
use std::env;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::Path;
use std::process::{self, Command};

pub fn run(options: &Options) -> Result<(), Error> {
    windows::load_libraries_from_system32()?;
    if options.system_level && !windows::is_administrator() {
        return run_as_administrator(options);
    }
    let scope = if options.system_level {
        Scope::Machine
    } else {
        Scope::User
    };
    let _one = OneAtATime::acquire(scope)?;
    let layout = Layout {
        root: windows::install_root(scope)?,
    };
    if options.uninstall {
        uninstall(scope, &layout)
    } else {
        install(scope, &layout, options)
    }
}

fn install(scope: Scope, layout: &Layout, options: &Options) -> Result<(), Error> {
    let executable = env::current_exe()?;
    let mut file = File::open(&executable).map_err(Error::at("open", &executable))?;
    install::install(layout, VERSION, |staging| {
        payload::read(&mut file, &windows::payload_hash(), |name, contents| {
            unpack(staging, name, contents)
        })
    })?;
    register(scope, layout, options.system_level)?;
    install::remove_inactive(layout, VERSION);
    // An install for the machine runs as an administrator, and the app it started would too.
    if !options.silent && !options.system_level {
        start(&layout.launcher(), &[])?;
    }
    Ok(())
}

/// Uninstalls as Chromium's setup program does. The installed setup program runs from the install
/// root, and Windows does not let it remove a directory its own executable is in, but does let it
/// rename that executable. So it first moves itself to a temporary directory, and works from there.
/// Nothing is ever started from that directory, so whatever else can write it cannot change what
/// runs. If uninstalling fails, the setup program moves itself back, so that the Apps list entry
/// still works.
fn uninstall(scope: Scope, layout: &Layout) -> Result<(), Error> {
    let executable = env::current_exe()?;
    let temporary = windows::temporary_directory();
    env::set_current_dir(&temporary).map_err(Error::at("enter", &temporary))?;
    if !is_inside(&executable, &layout.root) {
        return remove(scope, layout);
    }
    let moved = temporary.join(format!("bravebot-desktop-uninstall-{}.exe", process::id()));
    fs::rename(&executable, &moved).map_err(Error::at("move", &executable))?;
    let result = remove(scope, layout);
    if result.is_err() {
        let _ = fs::rename(&moved, &executable);
    } else {
        windows::delete_at_reboot(&moved);
    }
    result
}

/// Removes the install root, the Start menu entry and the Apps list entry, in that order, so that
/// an install the app still runs from keeps both entries.
fn remove(scope: Scope, layout: &Layout) -> Result<(), Error> {
    install::remove_root(layout)?;
    let shortcut = windows::shortcut(scope)?;
    match fs::remove_file(&shortcut) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => {
            return Err(Error::at("remove", &shortcut)(error));
        }
        _ => {}
    }
    windows::unregister(scope)?;
    Ok(())
}

/// Changing the machine's install needs an administrator, and the Apps list runs the uninstall
/// command line as the person who clicked it. So this runs the same command line again as an
/// administrator, as Chromium's setup program does, and exits as that one does: it reports its own
/// errors. One that was started this way and is still not an administrator stops, rather than ask
/// again.
fn run_as_administrator(options: &Options) -> Result<(), Error> {
    if options.run_as_admin {
        return Err(Error::new(format!(
            "Changing {DISPLAY_NAME} for every user of this computer needs an administrator."
        )));
    }
    let executable = env::current_exe()?;
    let code = windows::run_as_administrator(&executable, &options.elevated())?;
    process::exit(i32::from_ne_bytes(code.to_ne_bytes()));
}

fn unpack(staging: &Path, name: &str, contents: &mut dyn Read) -> Result<(), Error> {
    let relative = install::destination(name).ok_or_else(|| {
        Error::new(format!(
            "the payload holds {name}, which has no place in the app"
        ))
    })?;
    let path = staging.join(relative);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(Error::at("create", parent))?;
    }
    let mut file = File::create_new(&path).map_err(Error::at("create", &path))?;
    io::copy(contents, &mut file).map_err(Error::at("write", &path))?;
    Ok(())
}

/// Writes the Apps list entry, whose uninstall command lines run the setup program the version
/// installed, and the Start menu entry.
fn register(scope: Scope, layout: &Layout, system_level: bool) -> Result<(), Error> {
    let setup = layout.setup(VERSION);
    let command = |silent| {
        let mut parts = vec![format!("\"{}\"", setup.display())];
        parts.extend(Options::uninstall(system_level, silent));
        parts.join(" ")
    };
    let size = u32::try_from(install::size_kib(layout, VERSION)).unwrap_or(u32::MAX);
    let text = |value: &str| Value::Text(value.to_string());
    windows::register(
        scope,
        &[
            ("DisplayName", text(DISPLAY_NAME)),
            ("DisplayVersion", text(VERSION)),
            ("Publisher", text("Brave Software, Inc.")),
            (
                "DisplayIcon",
                Value::Text(layout.icon().display().to_string()),
            ),
            (
                "InstallLocation",
                Value::Text(layout.root.display().to_string()),
            ),
            ("UninstallString", Value::Text(command(false))),
            ("QuietUninstallString", Value::Text(command(true))),
            ("NoModify", Value::Number(1)),
            ("NoRepair", Value::Number(1)),
            ("EstimatedSize", Value::Number(size)),
        ],
    )?;
    let shortcut = windows::shortcut(scope)?;
    if let Some(parent) = shortcut.parent() {
        fs::create_dir_all(parent).map_err(Error::at("create", parent))?;
    }
    windows::write_shortcut(
        &shortcut,
        &layout.launcher(),
        &layout.icon(),
        APP_USER_MODEL_ID,
    )
}

/// Returns whether `path` is inside `directory`, comparing names as Windows does: without regard to
/// case, and after resolving short names and links, which canonicalising both does.
fn is_inside(path: &Path, directory: &Path) -> bool {
    let (Ok(path), Ok(directory)) = (fs::canonicalize(path), fs::canonicalize(directory)) else {
        return false;
    };
    let lower = |path: &Path| path.to_string_lossy().to_lowercase();
    Path::new(&lower(&path)).starts_with(lower(&directory))
}

#[allow(
    clippy::disallowed_methods,
    reason = "starts the launcher this program installed"
)]
fn start(program: &Path, arguments: &[String]) -> Result<(), Error> {
    Command::new(program)
        .args(arguments)
        .spawn()
        .map_err(Error::at("start", program))?;
    Ok(())
}
