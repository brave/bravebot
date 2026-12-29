//! This module decides where the app is installed, and does the steps of installing and removing it
//! that touch only files.
//!
//! The install root is `BraveSoftware\Brave Bot Desktop\Application`, in the user's local
//! application data or, with `--system-level`, in Program Files, and holds:
//!
//! | | |
//! | --- | --- |
//! | `Brave Bot.exe` | the launcher, which starts the active version, and which the Start menu entry runs |
//! | `bravebot-acp.exe` | the active version's server for editors, at a path an editor's settings can keep across updates |
//! | `active-version` | the active version, such as `0.26.0` |
//! | `icon.ico` | the icon of the Start menu entry and of a taskbar pin, from the active version |
//! | `<version>\` | the app of one version, as the release packaged it |
//! | `<version>\Installer\` | `setup.exe`, the setup program without its payload, which uninstalls, and `launcher.exe`, the launcher of that version |
//!
//! Installing a version unpacks it beside the others and only then makes it the active one, so an
//! older version can go on running while a newer one is installed, and an install that stops half
//! way leaves the active version as it was. The next launch starts the new version.
//!
//! A version that is not active is removed once nothing runs from it any more. The launcher starts
//! the app in its version's directory, and Windows refuses to rename a directory that is the
//! working directory of a running process. So a version is first renamed out of the way, which
//! fails while it runs, and only deleted when that succeeded. Removing what failed is tried again
//! by the next install.
//!
//! Other programs may keep a file of the app open for some seconds after the app ran. Security
//! software does this when it scans a program as it starts. Meanwhile Windows refuses to rename the
//! directory the file is in. So the renames that an install or an uninstall needs are retried for
//! up to `PATIENCE`.

use crate::Error;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process;
use std::thread;
use std::time::{Duration, Instant};

/// This setup program installs this version of the app. It is the version of the tree that built
/// both, since a release is built from one tag.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The Start menu entry and the Apps list entry show this name.
pub const DISPLAY_NAME: &str = "Brave Bot Desktop";

/// Windows groups the app's windows and its Start menu entry under this identity, which the app
/// sets for itself as well. It is the same as the bundle id on macOS.
pub const APP_USER_MODEL_ID: &str = "com.brave.bravebot";

/// The launcher in the install root and the app's executable in each version's directory both have
/// this name.
pub const EXECUTABLE: &str = "Brave Bot.exe";

/// The server an editor starts. It has this name in the install root and in each version's
/// `resources`, and it needs no file beside it, so the root holds a copy of the active version's.
const EDITOR_SERVER: &str = "bravebot-acp.exe";

const ACTIVE_VERSION: &str = "active-version";
const ICON: &str = "icon.ico";
const INSTALLER: &str = "Installer";
const SETUP: &str = "setup.exe";
const LAUNCHER: &str = "launcher.exe";

// An install names what it leaves in the root while it works, and what it renames out of the way,
// with these prefixes. Each starts with a dot, so none is ever taken for a version.
const STAGING: &str = ".staging-";
const RETIRED: &str = ".retired-";
const NEW: &str = ".new-";
const OLD_EXECUTABLE: &str = ".old-";

pub struct Layout {
    pub root: PathBuf,
}

impl Layout {
    pub fn launcher(&self) -> PathBuf {
        self.root.join(EXECUTABLE)
    }

    pub fn editor_server(&self) -> PathBuf {
        self.root.join(EDITOR_SERVER)
    }

    pub fn version(&self, version: &str) -> PathBuf {
        self.root.join(version)
    }

    pub fn executable(&self, version: &str) -> PathBuf {
        self.version(version).join(EXECUTABLE)
    }

    pub fn icon(&self) -> PathBuf {
        self.root.join(ICON)
    }

    pub fn setup(&self, version: &str) -> PathBuf {
        self.version(version).join(INSTALLER).join(SETUP)
    }

    /// Returns the version the launcher starts, which has to be one the root holds.
    pub fn active_version(&self) -> Result<String, Error> {
        let path = self.root.join(ACTIVE_VERSION);
        let result = fs::read_to_string(&path)
            .map_err(Error::at("read", &path))?
            .trim()
            .to_string();
        if !is_version(&result) || !self.executable(&result).is_file() {
            return Err(Error::new(format!(
                "{} names {result:?}, which is not an installed version",
                path.display()
            )));
        }
        Ok(result)
    }
}

/// Returns where in a version's directory the payload's file `name` goes. The app's files, which
/// the payload holds under `app/`, keep their paths, and the setup program and the launcher go in
/// `Installer`.
pub fn destination(name: &str) -> Option<PathBuf> {
    let result = match name {
        SETUP | LAUNCHER => Path::new(INSTALLER).join(name),
        _ => name.strip_prefix("app/")?.split('/').collect(),
    };
    Some(result)
}

/// Install `version` into `layout` and make it the active version. `unpack` writes the version's
/// files into the directory it is handed, which is renamed to the version's own only when it
/// succeeded.
#[expect(
    clippy::let_underscore_must_use,
    reason = "the staging directory is removed on a best-effort basis, and the error returned is the one that is reported"
)]
pub fn install<U>(layout: &Layout, version: &str, unpack: U) -> Result<(), Error>
where
    U: FnOnce(&Path) -> Result<(), Error>,
{
    fs::create_dir_all(&layout.root).map_err(Error::at("create", &layout.root))?;
    let staging = unused(&layout.root, STAGING);
    fs::create_dir(&staging).map_err(Error::at("create", &staging))?;
    if let Err(error) = unpack(&staging).and_then(|()| commit(layout, version, &staging)) {
        let _ = fs::remove_dir_all(&staging);
        return Err(error);
    }
    let directory = layout.version(version);
    replace_executable(
        layout,
        &directory.join(INSTALLER).join(LAUNCHER),
        &layout.launcher(),
    )?;
    replace_executable(
        layout,
        &directory.join("resources").join(EDITOR_SERVER),
        &layout.editor_server(),
    )?;
    if let Err(error) = replace_icon(layout, version)
        && !layout.icon().is_file()
    {
        return Err(error);
    }
    replace_file(&layout.root.join(ACTIVE_VERSION), version.as_bytes())?;
    Ok(())
}

/// Remove every version but `active`, every one that is not running, with whatever an install that
/// stopped half way left behind. Nothing here is an error: what cannot go now goes next time.
#[expect(
    clippy::let_underscore_must_use,
    reason = "what cannot be removed now is removed by the next install"
)]
pub fn remove_inactive(layout: &Layout, active: &str) {
    let Ok(entries) = fs::read_dir(&layout.root) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = entry.path();
        let is_directory = entry.file_type().is_ok_and(|kind| kind.is_dir());
        if is_directory && ((is_version(&name) && name != active) || name.starts_with(STAGING)) {
            let _ = retire(layout, &path);
        } else if is_directory && name.starts_with(RETIRED) {
            let _ = fs::remove_dir_all(&path);
        } else if !is_directory && (name.starts_with(OLD_EXECUTABLE) || name.starts_with(NEW)) {
            let _ = fs::remove_file(&path);
        }
    }
}

/// Remove the install root, unless the app runs from it, and then the directories it was in if
/// that left them empty.
///
/// Once the root has its retired name, the app is uninstalled, whether or not every file in it can
/// be deleted. A file that cannot stays behind in the retired directory. Failing then would leave
/// the Apps list entry pointing at a setup program that is no longer where it says.
pub fn remove_root(layout: &Layout) -> Result<(), Error> {
    remove_root_with(layout, |retired| {
        retry_while_held(PATIENCE, || fs::remove_dir_all(retired))
    })
}

/// Does what `remove_root` says, and deletes the retired root with `delete`.
#[expect(
    clippy::let_underscore_must_use,
    reason = "a file of the retired root that cannot be deleted stays behind"
)]
fn remove_root_with(
    layout: &Layout,
    delete: impl FnOnce(&Path) -> io::Result<()>,
) -> Result<(), Error> {
    let Some(parent) = layout.root.parent() else {
        return Err(Error::new(format!(
            "{} has no parent",
            layout.root.display()
        )));
    };
    if !layout.root.exists() {
        return Ok(());
    }
    let retired = unused(parent, RETIRED);
    rename_patiently(&layout.root, &retired).map_err(|error| {
        Error::new(format!(
            "cannot remove {}: {error}. If {DISPLAY_NAME} is running, close it and try again.",
            layout.root.display()
        ))
    })?;
    let _ = delete(&retired);
    for directory in parent.ancestors().take(2) {
        if fs::remove_dir(directory).is_err() {
            break;
        }
    }
    Ok(())
}

/// Returns the size of what `version` installed in KiB, which the Apps list shows.
pub fn size_kib(layout: &Layout, version: &str) -> u64 {
    fn size(path: &Path) -> u64 {
        let Ok(entries) = fs::read_dir(path) else {
            return 0;
        };
        entries
            .flatten()
            .map(|entry| match entry.file_type() {
                Ok(kind) if kind.is_dir() => size(&entry.path()),
                _ => entry.metadata().map_or(0, |metadata| metadata.len()),
            })
            .sum()
    }
    size(&layout.version(version)).div_ceil(1024)
}

pub fn is_version(name: &str) -> bool {
    let parts: Vec<&str> = name.split('.').collect();
    parts.len() == 3
        && parts.iter().all(|part| {
            !part.is_empty() && part.len() <= 9 && part.bytes().all(|byte| byte.is_ascii_digit())
        })
}

/// Give the unpacked `staging` the version's own directory. A directory the version already has is
/// replaced when nothing runs from it. When something does, it is the same version, so it stays.
/// The directory it has is moved aside first, and deleted only once `staging` has taken its place,
/// so that a failure leaves the version installed as it was.
#[expect(
    clippy::let_underscore_must_use,
    reason = "the error of the move is the one to report, and an old directory left aside is \
              removed by the next install"
)]
fn commit(layout: &Layout, version: &str, staging: &Path) -> Result<(), Error> {
    let target = layout.version(version);
    let aside = unused(&layout.root, RETIRED);
    let replacing = target.exists();
    if replacing && fs::rename(&target, &aside).is_err() {
        fs::remove_dir_all(staging).map_err(Error::at("remove", staging))?;
        return Ok(());
    }
    if let Err(error) = rename_patiently(staging, &target) {
        if replacing {
            let _ = rename_patiently(&aside, &target);
        }
        return Err(Error::at("rename", staging)(error));
    }
    if replacing {
        let _ = fs::remove_dir_all(&aside);
    }
    Ok(())
}

/// Copies `source` to `target`, an executable in the root. Windows renames a running executable but
/// does not replace one, so a running `target` is renamed out of the way first, and removed by a
/// later install.
fn replace_executable(layout: &Layout, source: &Path, target: &Path) -> Result<(), Error> {
    let new = unused(&layout.root, NEW);
    fs::copy(source, &new).map_err(Error::at("copy", source))?;
    if fs::rename(&new, target).is_err() {
        let old = unused(&layout.root, OLD_EXECUTABLE);
        fs::rename(target, &old).map_err(Error::at("rename", target))?;
        fs::rename(&new, target).map_err(Error::at("rename", &new))?;
    }
    Ok(())
}

/// Copies the icon of `version` to the root. A taskbar pin keeps its own copy of the Start menu
/// entry, which names this icon, so the icon has to outlive the version that brought it. If
/// something holds the icon open, the root keeps the older version's icon, which is better than
/// failing the install.
fn replace_icon(layout: &Layout, version: &str) -> Result<(), Error> {
    let source = layout.version(version).join("resources").join(ICON);
    let contents = fs::read(&source).map_err(Error::at("read", &source))?;
    replace_file(&layout.icon(), &contents)
}

/// Write `contents` to `path` whole or not at all, so the launcher never reads half a version.
fn replace_file(path: &Path, contents: &[u8]) -> Result<(), Error> {
    let Some(directory) = path.parent() else {
        return Err(Error::new(format!("{} has no parent", path.display())));
    };
    let new = unused(directory, NEW);
    fs::write(&new, contents).map_err(Error::at("write", &new))?;
    fs::rename(&new, path).map_err(Error::at("rename", &new))?;
    Ok(())
}

#[expect(
    clippy::let_underscore_must_use,
    reason = "a retired directory that cannot be removed now is removed by the next install"
)]
fn retire(layout: &Layout, path: &Path) -> io::Result<()> {
    let retired = unused(&layout.root, RETIRED);
    fs::rename(path, &retired)?;
    let _ = fs::remove_dir_all(&retired);
    Ok(())
}

/// A rename that an install or an uninstall needs waits this long for other programs to close the
/// files they hold under the directory. A scanner on a slow machine held the app's executable for
/// 12 seconds after the app exited.
const PATIENCE: Duration = Duration::from_secs(30);
const RETRY_INTERVAL: Duration = Duration::from_millis(250);

fn rename_patiently(from: &Path, to: &Path) -> io::Result<()> {
    retry_while_held(PATIENCE, || fs::rename(from, to))
}

/// Calls `attempt` until it succeeds, fails for another reason than a file another program holds,
/// or `patience` has passed.
fn retry_while_held(
    patience: Duration,
    mut attempt: impl FnMut() -> io::Result<()>,
) -> io::Result<()> {
    let start = Instant::now();
    loop {
        match attempt() {
            Err(error) if is_held(&error) && start.elapsed() < patience => {
                thread::sleep(RETRY_INTERVAL);
            }
            result => return result,
        }
    }
}

/// Windows reports a file that another program holds with one of these two errors.
fn is_held(error: &io::Error) -> bool {
    const ERROR_SHARING_VIOLATION: i32 = 32;
    error.kind() == io::ErrorKind::PermissionDenied
        || (cfg!(windows) && error.raw_os_error() == Some(ERROR_SHARING_VIOLATION))
}

/// Returns a name in `directory` that nothing has yet, starting with `prefix`.
fn unused(directory: &Path, prefix: &str) -> PathBuf {
    let mut counter = 0u32;
    loop {
        let result = directory.join(format!("{prefix}{}-{counter}", process::id()));
        if !result.exists() {
            return result;
        }
        counter += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retries_while_another_program_holds_a_file() {
        let mut calls = 0;
        let result = retry_while_held(Duration::from_secs(5), || {
            calls += 1;
            if calls < 3 {
                Err(io::Error::from(io::ErrorKind::PermissionDenied))
            } else {
                Ok(())
            }
        });
        assert!(result.is_ok());
        assert_eq!(3, calls);
    }

    #[test]
    fn does_not_retry_another_error() {
        let mut calls = 0;
        let result = retry_while_held(Duration::from_secs(5), || {
            calls += 1;
            Err(io::Error::from(io::ErrorKind::NotFound))
        });
        assert_eq!(io::ErrorKind::NotFound, result.unwrap_err().kind());
        assert_eq!(1, calls);
    }

    #[test]
    fn gives_up_once_its_patience_has_passed() {
        let mut calls = 0;
        let result = retry_while_held(Duration::ZERO, || {
            calls += 1;
            Err(io::Error::from(io::ErrorKind::PermissionDenied))
        });
        assert_eq!(io::ErrorKind::PermissionDenied, result.unwrap_err().kind());
        assert_eq!(1, calls);
    }

    #[test]
    fn maps_the_payload_into_a_version_directory() {
        assert_eq!(
            Some(PathBuf::from("Brave Bot.exe")),
            destination("app/Brave Bot.exe")
        );
        assert_eq!(
            Some(["resources", "app.asar"].iter().collect::<PathBuf>()),
            destination("app/resources/app.asar")
        );
        assert_eq!(
            Some(Path::new("Installer").join("setup.exe")),
            destination("setup.exe")
        );
        assert_eq!(
            Some(Path::new("Installer").join("launcher.exe")),
            destination("launcher.exe")
        );
        assert_eq!(None, destination("other.exe"));
    }

    #[test]
    fn installs_a_version_and_makes_it_active() {
        let (_home, layout) = layout();
        install(&layout, "1.2.3", |staging| {
            unpack(staging, "app one", "launcher one")
        })
        .unwrap();
        assert_eq!("1.2.3", layout.active_version().unwrap());
        assert_eq!(
            "app one",
            fs::read_to_string(layout.executable("1.2.3")).unwrap()
        );
        assert_eq!(
            "launcher one",
            fs::read_to_string(layout.launcher()).unwrap()
        );
        assert!(layout.setup("1.2.3").is_file());
        assert_eq!(
            "icon of launcher one",
            fs::read_to_string(layout.icon()).unwrap()
        );
        assert_eq!(
            "editor server of launcher one",
            fs::read_to_string(layout.editor_server()).unwrap()
        );
    }

    #[test]
    fn an_update_keeps_the_old_version_until_the_inactive_ones_are_removed() {
        let (_home, layout) = layout();
        install(&layout, "1.2.3", |staging| {
            unpack(staging, "app one", "launcher one")
        })
        .unwrap();
        install(&layout, "1.10.0", |staging| {
            unpack(staging, "app two", "launcher two")
        })
        .unwrap();
        assert_eq!("1.10.0", layout.active_version().unwrap());
        assert_eq!(
            "launcher two",
            fs::read_to_string(layout.launcher()).unwrap()
        );
        assert_eq!(
            "icon of launcher two",
            fs::read_to_string(layout.icon()).unwrap()
        );
        assert_eq!(
            "editor server of launcher two",
            fs::read_to_string(layout.editor_server()).unwrap()
        );
        assert!(layout.version("1.2.3").is_dir());
        remove_inactive(&layout, "1.10.0");
        assert!(!layout.version("1.2.3").exists());
        assert_eq!(
            vec!["1.10.0", EXECUTABLE, ACTIVE_VERSION, EDITOR_SERVER, ICON],
            names(&layout.root)
        );
    }

    #[test]
    fn reinstalling_a_version_replaces_its_files() {
        let (_home, layout) = layout();
        install(&layout, "1.2.3", |staging| {
            unpack(staging, "damaged", "launcher")
        })
        .unwrap();
        install(&layout, "1.2.3", |staging| {
            unpack(staging, "app", "launcher")
        })
        .unwrap();
        remove_inactive(&layout, "1.2.3");
        assert_eq!(
            "app",
            fs::read_to_string(layout.executable("1.2.3")).unwrap()
        );
        assert_eq!(
            vec!["1.2.3", EXECUTABLE, ACTIVE_VERSION, EDITOR_SERVER, ICON],
            names(&layout.root)
        );
    }

    #[test]
    fn a_reinstall_whose_files_cannot_move_in_keeps_the_installed_ones() {
        let (_home, layout) = layout();
        install(&layout, "1.2.3", |staging| {
            unpack(staging, "app", "launcher")
        })
        .unwrap();
        let missing = layout.root.join("a staging directory that is not there");
        assert!(commit(&layout, "1.2.3", &missing).is_err());
        assert_eq!(
            "app",
            fs::read_to_string(layout.executable("1.2.3")).unwrap()
        );
        assert_eq!(
            vec!["1.2.3", EXECUTABLE, ACTIVE_VERSION, EDITOR_SERVER, ICON],
            names(&layout.root)
        );
    }

    #[test]
    fn an_install_that_fails_leaves_the_active_version_as_it_was() {
        let (_home, layout) = layout();
        install(&layout, "1.2.3", |staging| {
            unpack(staging, "app one", "launcher one")
        })
        .unwrap();
        let error = install(&layout, "2.0.0", |staging| {
            unpack(staging, "app two", "launcher two")?;
            Err(Error::new("the download may be damaged"))
        })
        .unwrap_err();
        assert!(error.to_string().contains("damaged"));
        assert_eq!("1.2.3", layout.active_version().unwrap());
        assert_eq!(
            "launcher one",
            fs::read_to_string(layout.launcher()).unwrap()
        );
        assert_eq!(
            vec!["1.2.3", EXECUTABLE, ACTIVE_VERSION, EDITOR_SERVER, ICON],
            names(&layout.root)
        );
    }

    #[test]
    fn leftovers_of_an_install_are_removed_with_the_inactive_versions() {
        let (_home, layout) = layout();
        install(&layout, "1.2.3", |staging| {
            unpack(staging, "app", "launcher")
        })
        .unwrap();
        fs::create_dir(layout.root.join(".staging-1-0")).unwrap();
        fs::create_dir(layout.root.join(".retired-1-0")).unwrap();
        fs::write(layout.root.join(".old-1-0"), "").unwrap();
        fs::write(layout.root.join(".new-1-0"), "").unwrap();
        fs::create_dir(layout.root.join("not a version")).unwrap();
        remove_inactive(&layout, "1.2.3");
        assert_eq!(
            vec![
                "1.2.3",
                EXECUTABLE,
                ACTIVE_VERSION,
                EDITOR_SERVER,
                ICON,
                "not a version"
            ],
            names(&layout.root)
        );
    }

    #[test]
    fn refuses_an_active_version_that_is_not_installed() {
        let (_home, layout) = layout();
        install(&layout, "1.2.3", |staging| {
            unpack(staging, "app", "launcher")
        })
        .unwrap();
        for active in ["9.9.9", "..\\x", "1.2", ""] {
            fs::write(layout.root.join(ACTIVE_VERSION), active).unwrap();
            assert!(layout.active_version().is_err(), "{active:?} was accepted");
        }
    }

    #[test]
    fn removes_the_root_and_the_directories_it_leaves_empty() {
        let (home, layout) = layout();
        install(&layout, "1.2.3", |staging| {
            unpack(staging, "app", "launcher")
        })
        .unwrap();
        remove_root(&layout).unwrap();
        assert!(!home.path().join("BraveSoftware").exists());
        assert!(home.path().exists());
    }

    #[test]
    fn uninstalls_even_if_the_retired_root_cannot_be_deleted() {
        let (_home, layout) = layout();
        install(&layout, "1.2.3", |staging| {
            unpack(staging, "app", "launcher")
        })
        .unwrap();
        remove_root_with(&layout, |_| {
            Err(io::Error::from(io::ErrorKind::PermissionDenied))
        })
        .unwrap();
        assert!(!layout.root.exists());
        let parent = layout.root.parent().unwrap();
        let left = names(parent);
        assert!(left.len() == 1 && left[0].starts_with(RETIRED), "{left:?}");
    }

    #[test]
    fn keeps_a_parent_that_holds_something_else() {
        let (home, layout) = layout();
        install(&layout, "1.2.3", |staging| {
            unpack(staging, "app", "launcher")
        })
        .unwrap();
        fs::create_dir(home.path().join("BraveSoftware").join("Brave-Browser")).unwrap();
        remove_root(&layout).unwrap();
        assert_eq!(
            vec!["Brave-Browser"],
            names(&home.path().join("BraveSoftware"))
        );
    }

    #[test]
    fn tells_versions_from_other_names() {
        for name in ["0.25.0", "1.10.100", "999999999.0.0"] {
            assert!(is_version(name), "{name}");
        }
        for name in [
            "",
            "1.2",
            "1.2.3.4",
            "1..3",
            "v1.2.3",
            "1.2.3-beta",
            "1000000000.0.0",
            ".staging-1-0",
        ] {
            assert!(!is_version(name), "{name}");
        }
    }

    #[test]
    fn measures_a_version_in_kib() {
        let (_home, layout) = layout();
        install(&layout, "1.2.3", |staging| {
            unpack(staging, &"x".repeat(3000), "launcher")
        })
        .unwrap();
        assert_eq!(3, size_kib(&layout, "1.2.3"));
    }

    fn layout() -> (tempfile::TempDir, Layout) {
        let home = tempfile::tempdir().unwrap();
        let root = home
            .path()
            .join("BraveSoftware")
            .join(DISPLAY_NAME)
            .join("Application");
        (home, Layout { root })
    }

    fn unpack(staging: &Path, app: &str, launcher: &str) -> Result<(), Error> {
        fs::write(staging.join(EXECUTABLE), app)?;
        fs::create_dir(staging.join(INSTALLER))?;
        fs::write(staging.join(INSTALLER).join(SETUP), "setup")?;
        fs::write(staging.join(INSTALLER).join(LAUNCHER), launcher)?;
        fs::create_dir(staging.join("resources"))?;
        fs::write(
            staging.join("resources").join(ICON),
            format!("icon of {launcher}"),
        )?;
        fs::write(
            staging.join("resources").join(EDITOR_SERVER),
            format!("editor server of {launcher}"),
        )?;
        Ok(())
    }

    fn names(directory: &Path) -> Vec<String> {
        let mut result: Vec<String> = fs::read_dir(directory)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        result.sort();
        result
    }
}
