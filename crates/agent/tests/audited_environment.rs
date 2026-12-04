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

#[path = "../test-support/mock_model.rs"]
mod mock_model;
use mock_model::{Scratch, a_turn_with_result_of, trust_of};

/// `grep -rl planted .` over a workspace vouched for whole runs unasked and its answer reaches the
/// planner. With `GREP_OPTIONS` in the environment the same line is asked about, because BSD grep
/// puts the variable in front of its arguments and the audit is of the arguments alone: under
/// `GREP_OPTIONS=-S` the walk follows a link out of the tree the line names. A variable no entry
/// names is the control that keeps the proof. Approved, the line's output reaches the planner as a
/// reference to a quarantined slot and not as text. Rejects a proof read off the line without the
/// environment the program is started with, and a run that drops the proof from the prompt but
/// still labels the output trusted.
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

    // SAFETY: as above.
    unsafe { std::env::set_var("GREP_OPTIONS", "-S") };
    let (asked, result) =
        a_turn_with_result_of(&work, line, RunDecision::reject(), |w| trust_of(w, false));
    let (approved_asked, approved) =
        a_turn_with_result_of(&work, line, RunDecision::approve(), |w| trust_of(w, false));
    // SAFETY: as above.
    unsafe { std::env::remove_var("GREP_OPTIONS") };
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
