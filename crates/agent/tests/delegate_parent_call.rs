//! ACP-23: the call a delegate is reported as started by is the id its `spawn_agent` call was
//! reported with, through whole turns.

#[path = "../test-support/mock_model.rs"]
mod mock_model;

use bravebot_agent::Workspace;
use bravebot_agent::report::RecordingReporter;
use bravebot_agent::turn::{self, Task};
use bravebot_core::cancel::Cancel;
use bravebot_core::delegate::Kind;
use bravebot_core::event::RecordingSink;
use bravebot_core::programs::TrustedPrograms;
use mock_model::{Scratch, config_for, reply_with, serve_by_marker, tool_request, trust_of};

/// A turn whose planner starts a worker, which starts a checker, and the reporter that heard it.
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_turn_that_nests_two_delegates(name: &str) -> RecordingReporter {
    let scratch = Scratch::new(name);
    let workspace = Workspace::new(&scratch.path).expect("a workspace");
    let (endpoint, _received) = serve_by_marker(vec![
        (
            "NEST-PLANNER-TASK",
            vec![
                tool_request("spawn_agent", r#"{"kind":"worker","task":"NEST-MIDDLE"}"#),
                reply_with("waiting"),
                reply_with("delegates finished"),
            ],
        ),
        (
            "NEST-MIDDLE",
            vec![
                tool_request("spawn_agent", r#"{"kind":"checker","task":"NEST-INNER"}"#),
                reply_with("waiting"),
                reply_with("relayed"),
            ],
        ),
        ("NEST-INNER", vec![reply_with("inner done")]),
    ]);
    let config = config_for(&endpoint);
    let mut reporter = RecordingReporter::default();
    let ended = turn::resume(
        &config,
        &bravebot_net::Egress::new(),
        &workspace,
        &Task::new("NEST-PLANNER-TASK"),
        &mut bravebot_agent::Conversation::new(),
        &mut bravebot_agent::confirm::ApproveWrites,
        &mut reporter,
        &mut RecordingSink::new(),
        trust_of(&workspace, false),
        TrustedPrograms::new(),
        None,
        &Cancel::new(),
    )
    .outcome;
    assert!(ended.is_ok(), "the turn did not run: {ended:?}");
    reporter
}

/// ACP-23: each delegate is reported with the id its own `spawn_agent` call was reported with, and
/// the kind its definition resolved to, for a delegate the turn's planner started and for one
/// that delegate started. Rejects: dispatch giving `spawn_agent` no call id (every delegate then
/// has no parent), the same id for every delegate, and a nested delegate named for the turn's
/// call, which the editor would draw under the wrong call.
#[test]
fn a_delegate_is_reported_with_the_id_of_the_spawn_call_that_started_it_at_each_depth() {
    let reporter = a_turn_that_nests_two_delegates("delegate-parent-call-nested");

    let spawns: Vec<_> = reporter
        .started
        .iter()
        .filter(|activity| activity.tool == "spawn_agent")
        .map(|activity| activity.call)
        .collect();
    assert_eq!(spawns.len(), 2, "both spawn calls are reported as started");
    assert!(
        spawns.iter().all(Option::is_some),
        "a spawn call was reported with no id: {spawns:?}"
    );
    assert_ne!(spawns[0], spawns[1], "the two calls share one id");

    let seen: Vec<_> = reporter
        .delegated
        .iter()
        .map(|delegation| (delegation.spawned_by, delegation.holds))
        .collect();
    assert_eq!(
        seen,
        vec![(spawns[0], Kind::Worker), (spawns[1], Kind::Checker)],
        "each delegate names the spawn call that started it"
    );
}
