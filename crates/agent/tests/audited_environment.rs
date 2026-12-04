//! CMDLINE-8 through a turn: an audited program that inherits a variable its entry names is put to
//! the person, and what it printed is not shown to the planner as text.
//!
//! # Why a binary of its own
//!
//! The variable is set in this process's environment, which a started program inherits and every
//! test sharing the binary would read. An integration test is its own process, and this file holds
//! one test, so nothing else sees the variable while it is set.
#![cfg(unix)]

use bravebot_agent::RunDecision;
use bravebot_agent::turn::ROUNDS_BEFORE_WRITING;

#[path = "../test-support/mock_model.rs"]
mod mock_model;
use mock_model::{
    Scratch, a_scripted_turn, a_turn_with_result_of, reply_with, tool_request, trust_of,
};

/// Whether a turn that asks for `line` once and then lists files for longer than
/// [`ROUNDS_BEFORE_WRITING`] rounds is told that nothing is written yet (TURN-3).
fn told_nothing_is_written(work: &std::path::Path, line: &str) -> bool {
    let mut replies = vec![tool_request(
        "run",
        &serde_json::json!({ "command": line }).to_string(),
    )];
    replies.extend(
        (0..ROUNDS_BEFORE_WRITING + 1).map(|_| tool_request("list_files", r#"{"directory":"."}"#)),
    );
    replies.push(reply_with("done"));
    a_scripted_turn(work, replies, RunDecision::reject(), |w| trust_of(w, false))
        .bodies
        .iter()
        .any(|body| body.contains("nothing written yet"))
}

/// `grep -rl planted .` over a workspace vouched for whole runs unasked and its answer reaches the
/// planner. With `GREP_OPTIONS` in the environment the same line is asked about, because BSD grep
/// puts the variable in front of its arguments and the audit is of the arguments alone: under
/// `GREP_OPTIONS=-S` the walk follows a link out of the tree the line names. A variable no entry
/// names is the control that keeps the proof. Approved, the line's output reaches the planner as a
/// reference to a quarantined slot and not as text. Rejects a proof read off the line without the
/// environment the program is started with, and a run that drops the proof from the prompt but
/// still labels the output trusted.
///
/// TURN-3 asks the same proof whether a `run` line is a write tried, so the line that reads only
/// leaves the turn told that nothing is written yet, and the same line under `GREP_OPTIONS` counts
/// as a write tried, declined or not, and the turn is not told. Rejects a classification that
/// reads the line without the environment, which would tell a turn that tried a line nothing
/// proves leaves every file alone.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn an_audited_line_inheriting_a_variable_its_entry_names_is_asked_about() {
    let scratch = Scratch::new("agent-audited-line-environment");
    let work = scratch.path.join("work");
    std::fs::create_dir_all(&work).expect("work");
    std::fs::write(work.join("notes.txt"), "planted\n").expect("notes");
    let line = "grep -rl planted .";

    // SAFETY: this binary holds one test, so no other thread reads the environment while it
    // changes.
    unsafe { std::env::set_var("BRAVEBOT_UNRELATED_SETTING", "1") };
    let (asked, result) =
        a_turn_with_result_of(&work, line, RunDecision::reject(), |w| trust_of(w, false));
    assert!(
        asked.is_empty(),
        "the control: a line inheriting a variable no entry names was asked about"
    );
    assert!(
        result.contains("notes.txt"),
        "the control: the planner was not shown what the line printed: {result}"
    );
    assert!(
        told_nothing_is_written(&work, line),
        "the control: a turn that only read through a proven line was not told to write"
    );

    // SAFETY: as above.
    unsafe { std::env::set_var("GREP_OPTIONS", "-S") };
    let (asked, result) =
        a_turn_with_result_of(&work, line, RunDecision::reject(), |w| trust_of(w, false));
    let (approved_asked, approved) =
        a_turn_with_result_of(&work, line, RunDecision::approve(), |w| trust_of(w, false));
    let told_under_the_variable = told_nothing_is_written(&work, line);
    // SAFETY: as above.
    unsafe { std::env::remove_var("GREP_OPTIONS") };
    assert!(
        !told_under_the_variable,
        "a turn that tried a line whose grep inherits GREP_OPTIONS was told nothing is written"
    );
    assert_eq!(
        asked.len(),
        1,
        "a line whose grep inherits GREP_OPTIONS ran unasked"
    );
    assert!(
        !result.contains("notes.txt"),
        "a refused line's output reached the planner: {result}"
    );

    // Approved, the line runs, and what it printed reaches the planner as a reference to a
    // quarantined slot rather than as text: the proof that would have labelled it from `.` is gone.
    assert_eq!(
        approved_asked.len(),
        1,
        "the approved line was not asked about"
    );
    assert!(
        approved.contains("[ref:"),
        "an approved line whose grep inherits GREP_OPTIONS was not quarantined: {approved}"
    );
    assert!(
        !approved.contains("notes.txt"),
        "an approved line whose grep inherits GREP_OPTIONS showed the planner its output: {approved}"
    );
}
