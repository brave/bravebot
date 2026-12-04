//! Tests for stopping a hook on Windows, against real processes in a real directory.
//!
//! The Unix counterparts are in `hooks.rs`, which is Unix only because it writes shell scripts.

#![cfg(windows)]

use bravebot_agent::hooks::{self, Trouble};
use bravebot_config::hooks::{Hooks, Moment};
use std::path::PathBuf;
use std::time::{Duration, Instant};

struct Scratch {
    path: PathBuf,
}

impl Scratch {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "bravebot-hooks-windows-{}-{name}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("create scratch");
        Self { path }
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/// HOOK-7: a hook stopped at its bound ends the programs it started as well, not only the one the
/// person named. The hook is a batch file that starts a `ping` of its own with its output written to
/// `held.txt`, and then waits on another. A process that has a file open for writing without
/// sharing deletion keeps it from being deleted, so `held.txt` can be deleted once the program that
/// holds it has ended and not before.
///
/// Rejects: a stop that ends the hook's own process alone, which leaves the `ping` that holds
/// `held.txt` running for another minute.
#[test]
fn a_stopped_hook_ends_the_programs_it_started() {
    let scratch = Scratch::new("stops-children");
    let program = scratch.path.join("hook.cmd");
    std::fs::write(
        &program,
        "@echo off\r\nstart \"\" /b ping -n 60 127.0.0.1 > held.txt\r\nping -n 60 127.0.0.1 > nul\r\n",
    )
    .expect("write the hook");
    let hooks = Hooks::parse(&format!(
        r#"{{"hooks": [{{"on": "turn-finished", "run": [{:?}]}}]}}"#,
        program.to_string_lossy()
    ));

    let began = Instant::now();
    let fired = hooks::fire_within(
        &hooks,
        Moment::TurnFinished,
        None,
        &scratch.path,
        Duration::from_secs(3),
    );

    assert_eq!(
        fired[0].trouble,
        Some(Trouble::Stopped(Duration::from_secs(3)))
    );
    assert!(
        began.elapsed() < Duration::from_secs(30),
        "the bound was not applied"
    );
    let held = scratch.path.join("held.txt");
    assert!(held.exists(), "the hook never started the program");
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut removed = std::fs::remove_file(&held);
    while removed.is_err() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(100));
        removed = std::fs::remove_file(&held);
    }
    assert!(
        removed.is_ok(),
        "the program the hook started outlived the hook: {removed:?}"
    );
}
