//! DELEGATE-72 with DELEGATE-35: in a run whose `--tools` list holds `job_output` and leaves out
//! `need_input`, a delegate whose definition names `need_input` and inherits the turn's list is
//! not offered `need_input`, and is not told it may call it.
//!
//! # Why a binary of its own
//!
//! The limit is read once for the process ([`bravebot_core::tool_set::settle`]), so a test that
//! settles it cannot share a binary with tests that need it unset. This file holds one test, which
//! runs a turn before the limit is settled as its control and a second after.

#![expect(clippy::expect_used, reason = "a test fails by panicking")]

use bravebot_agent::Workspace;
use bravebot_agent::turn::Task;
use bravebot_core::event::RecordingSink;

#[path = "../test-support/mock_model.rs"]
mod mock_model;
use mock_model::{Scratch, config_for, reply_with, serve_by_marker, tool_request};

#[path = "../test-support/turns.rs"]
mod turns;

/// The requests the delegate of one turn sent, where the planner starts an `asker` delegate.
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn the_delegates_requests(workspace: &Workspace, home: &Scratch) -> Vec<String> {
    let (endpoint, received) = serve_by_marker(vec![
        (
            "PROMPT-OF-THE-TURN",
            vec![
                tool_request(
                    "spawn_agent",
                    r#"{"kind":"asker","task":"TASK-OF-THE-ASKER"}"#,
                ),
                reply_with("waiting"),
                reply_with("done"),
                reply_with("done"),
            ],
        ),
        ("TASK-OF-THE-ASKER", vec![reply_with("asker done")]),
    ]);
    turns::run(
        &config_for(&endpoint),
        &bravebot_net::Egress::new(),
        workspace,
        &Task::new("PROMPT-OF-THE-TURN").with_home(Some(home.path.clone())),
        &mut bravebot_agent::confirm::ApproveWrites,
        &mut RecordingSink::new(),
    )
    .expect("the turn runs");
    received
        .try_iter()
        .filter(|body| body.contains("TASK-OF-THE-ASKER") && !body.contains("PROMPT-OF-THE-TURN"))
        .collect()
}

/// The regression it rejects: the inherited-list path offering `need_input` from the delegate's
/// definition and the parent's `job_output` alone, without asking the command line's limit, so
/// the delegate is briefed to call a tool dispatch answers as unknown.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_delegate_is_not_offered_need_input_where_the_command_line_left_it_out() {
    let scratch = Scratch::new("need-input-tools-limit");
    let home = Scratch::new("need-input-tools-limit-home");
    let workspace = Workspace::new(&scratch.path).expect("workspace");
    std::fs::create_dir_all(home.path.join("agents")).expect("create the definitions directory");
    std::fs::write(
        home.path.join("agents").join("asker.md"),
        "---\nname: asker\ndescription: Asks.\nkind: worker\ntools: read_file, need_input\n---\n\nASKER\n",
    )
    .expect("write the definition");

    let control = the_delegates_requests(&workspace, &home);
    assert!(
        !control.is_empty()
            && control
                .iter()
                .all(|body| body.contains(r#""name":"need_input""#)),
        "the control run did not offer need_input, so the limited run proves nothing: {control:#?}"
    );

    bravebot_core::tool_set::settle(bravebot_core::tool_set::Limit {
        only: Some(vec![
            "spawn_agent".into(),
            "job_output".into(),
            "read_file".into(),
        ]),
        no_shell: false,
    });
    let limited = the_delegates_requests(&workspace, &home);
    assert!(
        !limited.is_empty(),
        "the delegate of the limited run made no request"
    );
    for body in &limited {
        assert!(
            !body.contains(r#""name":"need_input""#),
            "a delegate was offered need_input that --tools left out: {body}"
        );
        assert!(
            !body.contains("call need_input with one question"),
            "a delegate was told it may call need_input that --tools left out: {body}"
        );
    }
}
