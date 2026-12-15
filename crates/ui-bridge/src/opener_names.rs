// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! `opener.judge`: which of the two session-bus names, and on Windows which of the eleven names that
//! `ShellExecute` expands in a handler's command, the desktop app's main process holds lead to a
//! socket or a place a stage may write ([SANDBOX-30](../../../docs/specs/sandboxing.md#SANDBOX-30)).
//!
//! The opener Electron starts on Linux (`xdg-open`, and `gio open` under GNOME) finds the session
//! bus from `DBUS_SESSION_BUS_ADDRESS` and otherwise from `XDG_RUNTIME_DIR/bus`. The main process
//! cannot judge them: the directories a stage may write are recorded in this process, where the
//! sessions run. The main process sends the value of each of the two names it holds, and this
//! answers which to delete before it hands an address, a file or a folder to the system. The check
//! is [`bravebot_sandbox::programs::may_be_run`], the one the terminal client's opener and the
//! AWS, gcloud and push-identity starts apply, so the desktop app does not keep a second copy of
//! it.
//!
//! On Windows Electron's own start reads the command of the handler a person registered and expands
//! each `%name%` in it from the main process's environment. The main process removes the names
//! listed here, for the length of one call, and puts the others back, so the name `SystemRoot`,
//! which Electron's start cannot do without, is removed only where its value leads to a place a
//! stage may write. [`WINDOWS_NAMES`] repeats the Windows names of `CODE_SELECTORS` in
//! `crates/tui/src/opener.rs` with the kind each has there, since this crate does not depend on
//! that one; `contrib/check-code-selectors.py` holds the two lists to each other.

use bravebot_sandbox::programs::{self, Names, selectors};
use serde_json::{Value, json};
use std::path::Path;

use crate::protocol::{Failure, Request};

/// The names the main process may ask about, with the kind each names.
pub const NAMES: [(&str, Names); 2] = [
    selectors::XDG_RUNTIME_DIR,
    selectors::DBUS_SESSION_BUS_ADDRESS,
];

/// The names `ShellExecute` expands in a handler's command, with the kind each names, as
/// `CODE_SELECTORS` in `crates/tui/src/opener.rs` has them for the `rundll32` start.
pub const WINDOWS_NAMES: [(&str, Names); 11] = [
    ("PATHEXT", Names::Options),
    ("COMSPEC", Names::File),
    ("SystemRoot", Names::Directory),
    ("windir", Names::Directory),
    ("ProgramFiles", Names::Directory),
    ("ProgramW6432", Names::Directory),
    ("ProgramFiles(x86)", Names::Directory),
    ("LOCALAPPDATA", Names::Home),
    ("APPDATA", Names::Home),
    ("USERPROFILE", Names::Home),
    ("PSModulePath", Names::Directories),
];

/// Which names the opener must not be handed, from the values the request carries.
///
/// A name the request does not carry or carries as `null` is not set, and is not in the answer. A
/// value that is not text is a `bad_request`.
pub fn judge(request: &Request) -> Result<Value, Failure> {
    judge_with(request, &programs::Judge::recorded())
}

/// [`judge`] against a given judgment of which files are outside the directories a stage may write.
fn judge_with(
    request: &Request,
    outside_stage_writable: &impl bravebot_sandbox::programs::StageWritable,
) -> Result<Value, Failure> {
    let mut remove = Vec::new();
    for (name, names) in NAMES.into_iter().chain(WINDOWS_NAMES) {
        match request.param(name) {
            Value::Null => {}
            Value::String(value) => {
                // A Node process reads an environment value that is not UTF-8 with each bad byte
                // replaced by U+FFFD, so a value holding one may be a rendering of other bytes and
                // is not judged as the path it spells (PATH-001).
                if value.contains('\u{FFFD}')
                    || !programs::may_be_run(names, Path::new(value), outside_stage_writable)
                {
                    remove.push(name);
                }
            }
            _ => {
                return Err(Failure::bad_request(format!(
                    "`{name}` must be a string or null"
                )));
            }
        }
    }
    Ok(json!({ "remove": remove }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(params: Value) -> Request {
        Request {
            id: 1,
            method: "opener.judge".to_string(),
            params,
        }
    }

    /// Which names are to be deleted, with only a path under `/safe` outside the directories a
    /// stage may write.
    fn removed(params: Value) -> Vec<String> {
        let answer = judge_with(&asked(params), &|path: &Path| path.starts_with("/safe")).unwrap();
        serde_json::from_value(answer["remove"].clone()).unwrap()
    }

    /// The regressions it rejects: neither name judged (a start that keeps both whatever they
    /// hold), both removed whatever they hold, which takes the person's own bus from Electron, and
    /// the address judged as a path, which no address is.
    #[test]
    fn a_runtime_directory_or_bus_address_that_leads_to_a_socket_a_stage_may_write_is_to_be_deleted()
     {
        assert_eq!(
            removed(json!({
                "XDG_RUNTIME_DIR": "/stage/run",
                "DBUS_SESSION_BUS_ADDRESS": "unix:path=/stage/run/bus",
            })),
            ["XDG_RUNTIME_DIR", "DBUS_SESSION_BUS_ADDRESS"]
        );
        assert_eq!(
            removed(json!({
                "XDG_RUNTIME_DIR": "/safe/run",
                "DBUS_SESSION_BUS_ADDRESS": "unix:path=/safe/run/bus;unix:path=/stage/run/bus",
            })),
            ["DBUS_SESSION_BUS_ADDRESS"]
        );
        assert_eq!(
            removed(json!({
                "XDG_RUNTIME_DIR": "run",
                "DBUS_SESSION_BUS_ADDRESS": "unix:abstract=/tmp/dbus-x",
            })),
            ["XDG_RUNTIME_DIR", "DBUS_SESSION_BUS_ADDRESS"]
        );
    }

    /// The regression it rejects: a value outside every directory a stage may write deleted, which
    /// takes the session bus from Electron's own portal and file manager calls for a person whose
    /// session was never opened near it.
    #[test]
    fn a_runtime_directory_and_bus_address_outside_every_directory_a_stage_may_write_are_kept() {
        assert!(
            removed(json!({
                "XDG_RUNTIME_DIR": "/safe/run",
                "DBUS_SESSION_BUS_ADDRESS": "unix:path=/safe/run/bus",
            }))
            .is_empty()
        );
        assert!(removed(json!({ "DBUS_SESSION_BUS_ADDRESS": "unix:runtime=yes" })).is_empty());
        assert!(removed(json!({})).is_empty());
        assert!(removed(json!({ "XDG_RUNTIME_DIR": null })).is_empty());
    }

    /// The regression it rejects: a value Node rendered lossily judged as the path it spells, so
    /// `/safe/run\xff` arrives as `/safe/run\u{FFFD}` and is kept as a directory under `/safe`.
    #[test]
    fn a_value_holding_a_replacement_character_is_deleted_whatever_it_spells() {
        assert_eq!(
            removed(json!({
                "XDG_RUNTIME_DIR": "/safe/run\u{FFFD}",
                "DBUS_SESSION_BUS_ADDRESS": "unix:path=/safe/run/bus\u{FFFD}",
            })),
            ["XDG_RUNTIME_DIR", "DBUS_SESSION_BUS_ADDRESS"]
        );
    }

    /// A directory outside the ones a stage may write: the judgment in these tests is that only
    /// paths under it are outside.
    fn safe_directory() -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).to_path_buf()
    }

    /// Which names are to be deleted when only paths under [`safe_directory`] are outside the
    /// directories a stage may write.
    fn removed_under_the_safe_directory(params: Value) -> Vec<String> {
        let safe = safe_directory();
        let answer = judge_with(&asked(params), &|path: &Path| path.starts_with(&safe)).unwrap();
        serde_json::from_value(answer["remove"].clone()).unwrap()
    }

    /// The regression it rejects: a Windows name left out of the list the agent judges, so the
    /// application keeps a variable that `ShellExecute` expands in a handler's command, a name judged
    /// as the wrong kind (`PATHEXT` kept because it looks like a path, `PSModulePath` judged as one
    /// directory so a list with one entry a stage may write is kept), and a name removed whatever it
    /// holds, which takes `SystemRoot` from a process that cannot start a handler without it.
    #[test]
    fn a_windows_name_is_deleted_when_it_leads_to_a_place_a_stage_may_write_and_kept_otherwise() {
        let safe = safe_directory();
        let safe_file = safe.join("Cargo.toml");
        let stage = std::env::temp_dir().join(format!(
            "bravebot-opener-names-stage-{}",
            std::process::id()
        ));
        let list = |entries: &[&Path]| {
            std::env::join_paths(entries)
                .unwrap()
                .into_string()
                .unwrap()
        };
        for (name, _) in WINDOWS_NAMES {
            let (kept, written) = match name {
                "PATHEXT" => continue,
                "COMSPEC" => (safe_file.clone(), stage.join("cmd.exe")),
                _ => (safe.clone(), stage.clone()),
            };
            assert!(
                removed_under_the_safe_directory(json!({ (name): kept.to_str().unwrap() }))
                    .is_empty(),
                "{name} outside every directory a stage may write was deleted"
            );
            assert_eq!(
                removed_under_the_safe_directory(json!({ (name): written.to_str().unwrap() })),
                [name],
                "{name} in a directory a stage may write was kept"
            );
            assert_eq!(
                removed_under_the_safe_directory(json!({ (name): "relative" })),
                [name],
                "{name} holding a relative path was kept"
            );
        }
        // A list is kept only when every entry is, and an empty entry is the current directory.
        assert!(
            removed_under_the_safe_directory(
                json!({ "PSModulePath": list(&[&safe, &safe.join("src")]) })
            )
            .is_empty()
        );
        for entries in [list(&[&safe, &stage]), list(&[&stage, &safe])] {
            assert_eq!(
                removed_under_the_safe_directory(json!({ "PSModulePath": entries })),
                ["PSModulePath"]
            );
        }
        // `PATHEXT` is a list of extensions, removed whatever it holds.
        assert_eq!(
            removed_under_the_safe_directory(json!({ "PATHEXT": ".COM;.EXE;.BAT;.CMD" })),
            ["PATHEXT"]
        );
        // Only the names the request carries are answered about.
        assert!(removed_under_the_safe_directory(json!({ "USERPROFILE": null })).is_empty());
        assert_eq!(
            removed_under_the_safe_directory(json!({ "EDITOR": "vim", "USERPROFILE": "relative" })),
            ["USERPROFILE"]
        );
    }

    /// The regression it rejects: a Windows name added to or dropped from the list this crate
    /// repeats without the same change to the opener's, which `contrib/check-code-selectors.py` also
    /// compares. The opener's `CODE_SELECTORS` is in a crate this one does not depend on.
    #[test]
    fn the_windows_names_are_the_eleven_the_terminal_opener_removes() {
        let names: Vec<&str> = WINDOWS_NAMES.iter().map(|(name, _)| *name).collect();
        assert_eq!(
            names,
            [
                "PATHEXT",
                "COMSPEC",
                "SystemRoot",
                "windir",
                "ProgramFiles",
                "ProgramW6432",
                "ProgramFiles(x86)",
                "LOCALAPPDATA",
                "APPDATA",
                "USERPROFILE",
                "PSModulePath",
            ]
        );
    }

    #[test]
    fn a_value_that_is_not_text_is_refused() {
        for bad in [json!(7), json!(["/safe/run"]), json!(true)] {
            let failure = judge_with(&asked(json!({ "XDG_RUNTIME_DIR": bad })), &|_: &Path| true)
                .unwrap_err();
            assert_eq!(failure.code, crate::protocol::ErrorCode::BadRequest);
        }
    }

    /// The regression it rejects: a judgment of this process's own that does not see the directories
    /// the sessions here may write, such as one made against an empty set, so a runtime directory a
    /// session was opened on is kept, and one that treats every directory as writable, so a runtime
    /// directory no session was opened near is deleted. The session directory is one this test
    /// records with `keep_out`. The other is a system directory that no session of this test binary
    /// is opened in or under: a directory under the repository or the temporary directory is one a
    /// stage may write whenever another test of the same process opened a session on the
    /// repository, since the record of such directories is only added to.
    #[test]
    fn the_directories_a_session_here_may_write_are_the_ones_judged() {
        let scratch = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/test-scratch/opener-names");
        let _ = std::fs::remove_dir_all(&scratch);
        let session = scratch.join("session");
        std::fs::create_dir_all(&session).unwrap();
        let session_path = session.canonicalize().unwrap();
        programs::keep_out(&session_path);
        let elsewhere_path = if cfg!(windows) {
            std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap_or("C:\\Windows".into()))
        } else {
            std::path::PathBuf::from("/usr")
        };
        assert!(elsewhere_path.is_dir(), "{elsewhere_path:?}");

        let answer = judge(&asked(json!({
            "XDG_RUNTIME_DIR": session_path.to_str().unwrap(),
        })))
        .unwrap();
        assert_eq!(answer, json!({ "remove": ["XDG_RUNTIME_DIR"] }));
        // A runtime directory that is the parent of the session directory holds a directory a
        // stage may write, and is deleted though it is not inside one.
        let answer = judge(&asked(json!({
            "XDG_RUNTIME_DIR": scratch.canonicalize().unwrap().to_str().unwrap(),
        })))
        .unwrap();
        assert_eq!(answer, json!({ "remove": ["XDG_RUNTIME_DIR"] }));
        let answer = judge(&asked(json!({
            "XDG_RUNTIME_DIR": elsewhere_path.to_str().unwrap(),
        })))
        .unwrap();
        assert_eq!(answer, json!({ "remove": [] }));
    }
}
