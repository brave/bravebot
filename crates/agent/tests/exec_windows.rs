//! Tests for ending an unconfined stage on Windows, against real processes in a real directory.
//!
//! The Unix counterparts are in `exec.rs`, which is Unix only because it writes shell scripts.
//! The stage is a batch file that starts a `ping` of its own with its output written to
//! `held.txt`, and then waits on another or exits. A process that has a file open for writing
//! without sharing deletion keeps it from being deleted, so `held.txt` can be deleted once the
//! program that holds it has ended and not before.

#![cfg(windows)]
#![allow(clippy::disallowed_methods, reason = "the test names its program")]

use bravebot_agent::exec::{self, ExecError};
use bravebot_core::cancel::Cancel;
use bravebot_core::{Pipeline, Stage};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

#[path = "../test-support/pipelines.rs"]
#[allow(dead_code, reason = "this file uses part of the helpers")]
mod pipelines;

struct Scratch {
    path: PathBuf,
}

impl Scratch {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "bravebot-exec-windows-{}-{name}",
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

/// A batch file in `at` that starts a `ping` holding `held.txt`, then runs `after`.
fn parent(at: &Path, after: &str) -> (Pipeline, Vec<PathBuf>) {
    let program = at.join("parent.cmd");
    std::fs::write(
        &program,
        format!("@echo off\r\nstart \"\" /b ping -n 60 127.0.0.1 > held.txt\r\n{after}\r\n"),
    )
    .expect("write the parent");
    let name = program.to_string_lossy().into_owned();
    let resolved = bravebot_agent::programs::resolve(&name, at).expect("the parent resolves");
    (
        Pipeline::new(vec![Stage::new(&name, Vec::new())]),
        vec![resolved],
    )
}

/// Whether `held.txt` holds output, which the `ping` it redirects to has written once it runs.
fn held_has_output(held: &Path) -> bool {
    std::fs::metadata(held).is_ok_and(|metadata| metadata.len() > 0)
}

/// Whether `held.txt` can be deleted within ten seconds, which it can once the program that holds
/// it has ended.
fn the_holder_ended(at: &Path) -> Result<(), std::io::Error> {
    let held = at.join("held.txt");
    assert!(held.exists(), "the parent never started the program");
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut removed = std::fs::remove_file(&held);
    while removed.is_err() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(100));
        removed = std::fs::remove_file(&held);
    }
    removed
}

/// RUN-11: cancelling a run that is not confined ends the programs its stage started as well, not
/// only the stage.
///
/// Rejects: a stop that ends the stage's own process alone, which leaves the `ping` that holds
/// `held.txt` running for another minute.
#[test]
fn a_cancelled_stage_ends_the_programs_it_started() {
    let scratch = Scratch::new("cancelled");
    let (pipeline, resolved) = parent(&scratch.path, "ping -n 60 127.0.0.1 > nul");
    let cancel = Cancel::new();
    let canceller = {
        let (cancel, held) = (cancel.clone(), scratch.path.join("held.txt"));
        std::thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(30);
            // The `ping` is started after the file it writes to is created, and writes its first
            // line to it once it runs, so the file holds bytes only when the job has a process.
            while !held_has_output(&held) && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(50));
            }
            let started = held_has_output(&held);
            cancel.cancel();
            started
        })
    };

    let ran = pipelines::run(&pipeline, &resolved, &scratch.path, &cancel, None);
    let started = canceller.join().expect("the canceller ran");

    assert!(
        started,
        "the ping the stage started wrote nothing to held.txt within 30 seconds"
    );
    assert!(
        matches!(ran, Err(ExecError::Cancelled)),
        "the run was not cancelled: {ran:?}"
    );
    let ended = the_holder_ended(&scratch.path);
    assert!(
        ended.is_ok(),
        "the program the stage started outlived the cancellation: {ended:?}"
    );
}

/// RUN-11: a run that is not confined and reaches its limit ends the programs its stage started as
/// well, not only the stage.
///
/// Rejects: a stop that ends the stage's own process alone.
#[test]
fn a_stage_stopped_at_the_limit_ends_the_programs_it_started() {
    let scratch = Scratch::new("limit");
    let (pipeline, resolved) = parent(&scratch.path, "ping -n 60 127.0.0.1 > nul");

    let began = Instant::now();
    let ran = pipelines::run_within(
        &pipeline,
        &resolved,
        &scratch.path,
        &Cancel::new(),
        Duration::from_secs(3),
        None,
    )
    .expect("the line runs");

    assert!(ran.stopped.is_some(), "the stop was not reported");
    assert!(
        began.elapsed() < Duration::from_secs(30),
        "the limit was not applied"
    );
    let ended = the_holder_ended(&scratch.path);
    assert!(
        ended.is_ok(),
        "the program the stage started outlived the stop: {ended:?}"
    );
}

/// RUN-11: a stage that exits by itself while a program it started runs on has that program ended
/// when the stage is collected, so a finished line leaves nothing running.
///
/// Rejects: a start with no job, or a job that is not ended when the stage is collected, which
/// leaves the `ping` that holds `held.txt` running for another minute.
#[test]
fn a_stage_that_exits_ends_the_programs_it_left_running() {
    let scratch = Scratch::new("exits");
    let (pipeline, resolved) = parent(&scratch.path, "echo done");

    let ran = pipelines::run_within(
        &pipeline,
        &resolved,
        &scratch.path,
        &Cancel::new(),
        Duration::from_secs(120),
        None,
    )
    .expect("the line runs");

    assert!(ran.stopped.is_none(), "the stage ended by itself");
    assert!(ran.succeeded(), "{ran:?}");
    let ended = the_holder_ended(&scratch.path);
    assert!(
        ended.is_ok(),
        "the program the stage left running outlived the line: {ended:?}"
    );
}

/// RUN-11 holds the job to the lifecycle of the stage: it adds no profile and changes no access.
/// A stage started with no confinement reads and writes a directory that is not the session's
/// (SANDBOX-22). The `confine` tests hold the confined path,
/// `a_confined_program_cannot_read_a_file_outside_the_session` among them.
///
/// Rejects: a job that carries a limit or a restriction on the stage, which makes the read or the
/// write outside the session fail.
#[test]
fn a_stage_in_the_job_still_reads_and_writes_outside_the_session() {
    let session = Scratch::new("access-session");
    let outside = Scratch::new("access-outside");
    std::fs::write(outside.path.join("in.txt"), "read-from-outside").expect("write the input");
    let program = session.path.join("access.cmd");
    std::fs::write(
        &program,
        format!(
            "@echo off\r\ntype \"{outside}\\in.txt\"\r\necho written> \"{outside}\\out.txt\"\r\n",
            outside = outside.path.display()
        ),
    )
    .expect("write the program");
    let name = program.to_string_lossy().into_owned();
    let resolved = bravebot_agent::programs::resolve(&name, &session.path).expect("it resolves");
    let pipeline = Pipeline::new(vec![Stage::new(&name, Vec::new())]);

    let ran: exec::Ran =
        pipelines::run(&pipeline, &[resolved], &session.path, &Cancel::new(), None)
            .expect("the line runs");

    assert!(ran.succeeded(), "{ran:?}");
    assert!(
        ran.stdout.contains("read-from-outside"),
        "the stage could not read outside the session: {ran:?}"
    );
    assert!(
        outside.path.join("out.txt").exists(),
        "the stage could not write outside the session"
    );
}
