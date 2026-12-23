//! An incognito swarm run starts its delegates and writes no swarm record, and does not make the
//! directory for records (INCOG-3, DELEGATE-64).
//!
//! A binary of its own: engaging incognito lasts for the process, and so do the variables set.

#[path = "../test-support/mock_model.rs"]
mod mock_model;

use bravebot_agent::turn::{self, Task};
use bravebot_agent::{Conversation, RunDecision, Workspace};
use bravebot_core::cancel::Cancel;
use bravebot_core::event::RecordingSink;
use bravebot_core::programs::TrustedPrograms;
use mock_model::{Scratch, answers, config_for, reply_with, serve_by_marker, tool_request};

const PLANNER: &str = "COORDINATE-THE-INCOGNITO-TEAM";
const FIRST: &str = "INCOGNITO-FIRST-MARKER";
const SECOND: &str = "INCOGNITO-SECOND-MARKER";

/// An incognito session that runs a swarm starts both delegates and gets their answers, and the
/// state directory it reads holds no `swarm-runs` directory afterwards.
///
/// Rejects: a record made through the reading answer of the state directory, which an incognito
/// session may read from and must not write to, and a run that stops because it has no record.
#[expect(
    clippy::expect_used,
    clippy::multiple_unsafe_ops_per_block,
    reason = "a test fails by panicking, and the variables are set together before any thread starts"
)]
#[test]
fn an_incognito_swarm_run_writes_no_record() {
    let scratch = Scratch::new("swarm-record-incognito");
    let state = scratch.path.join("state");
    std::fs::create_dir_all(&state).expect("a state directory");
    // SAFETY: the only test of this binary, and nothing starts a thread before it.
    unsafe {
        std::env::set_var(bravebot_agent::home::STATE_VARIABLE, &state);
        std::env::remove_var(bravebot_agent::home::REPLAY_VARIABLE);
    }
    bravebot_core::incognito::engage();
    assert!(
        bravebot_agent::home::directory().is_some(),
        "the control: the state directory is readable, so a record could be made in it"
    );
    assert!(bravebot_agent::home::writable().is_none());

    let workspace = Workspace::new(&scratch.path).expect("workspace");
    let board = serde_json::json!({"tasks": [
        {"id": "first", "title": "first", "instruction": FIRST, "kind": "reader"},
        {"id": "second", "title": "second", "instruction": SECOND, "kind": "reader"},
    ]})
    .to_string();
    let (endpoint, received) = serve_by_marker(vec![
        (
            PLANNER,
            vec![
                tool_request("team_board", &board),
                reply_with("waiting"),
                reply_with("waiting"),
                reply_with("waiting"),
                reply_with("the team is done"),
            ],
        ),
        (FIRST, vec![reply_with("first report")]),
        (SECOND, vec![reply_with("second report")]),
    ]);
    let mut config = config_for(&endpoint);
    config.swarm = true;
    let mut asked = answers::Answers::new(RunDecision::reject());
    let mut conversation = Conversation::new();
    let completed = turn::resume(
        &config,
        &bravebot_net::Egress::new(),
        &workspace,
        &Task::new(PLANNER).offering_every_tool_in_full(),
        &mut conversation,
        &mut asked,
        &mut bravebot_agent::report::RecordingReporter::default(),
        &mut RecordingSink::new(),
        bravebot_agent::workspace::trust_store(workspace.root()),
        TrustedPrograms::new(),
        None,
        &Cancel::new(),
    );
    completed.outcome.expect("the turn runs");

    let delegate_requests = received
        .try_iter()
        .filter(|body| !body.contains(PLANNER))
        .count();
    assert_eq!(
        delegate_requests, 2,
        "the delegates did not run, so the test shows nothing"
    );
    let beside: Vec<_> = std::fs::read_dir(&state)
        .expect("the state directory")
        .map(|entry| entry.expect("an entry").file_name())
        .collect();
    assert!(
        !beside.iter().any(|name| name == "swarm-runs"),
        "an incognito run made the directory for records: {beside:?}"
    );
}
