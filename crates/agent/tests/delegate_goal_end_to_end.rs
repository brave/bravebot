// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! A delegate started with a goal is judged through a whole turn, and the planner is told how the
//! goal ended (DELEGATE-70).
//!
//! The unit tests of the turn drive `turn::delegated` and the join separately. This one goes
//! through `delegate::run`, which is the only place the outcome's goal result is carried from the
//! delegate's run to the join, so a run that dropped it on the way would pass the others.

#![allow(
    clippy::unwrap_used,
    reason = "a test that unwraps fails at the line that did"
)]

#[path = "../test-support/mock_model.rs"]
mod mock_model;

#[expect(
    dead_code,
    reason = "turns.rs is shared by several test binaries, and this one uses only run_cancellable"
)]
#[path = "../test-support/turns.rs"]
mod turns;

use bravebot_agent::Workspace;
use bravebot_agent::turn::Task;
use bravebot_core::event::RecordingSink;
use mock_model::{Scratch, config_for, reply_with, serve_by_marker, tool_request, trust_of};

/// A planner that starts a reader with a goal, whose delegate answers and whose judge says the goal
/// holds, is told in the message that carries the delegate's report that its goal was met.
///
/// Rejects: a delegate run that drops the goal result of its turn (the planner is told nothing of a
/// goal that was judged), and one that never judges a delegate whose spawn call named a goal.
#[test]
fn a_delegate_with_a_goal_that_is_met_has_the_planner_told_so() {
    let scratch = Scratch::new("delegate-goal-end-to-end");
    let workspace = Workspace::new(&scratch.path).unwrap();

    let (endpoint, received) = serve_by_marker(vec![
        (
            "DELEGATE-THE-WORK",
            vec![
                tool_request(
                    "spawn_agent",
                    r#"{"kind":"reader","task":"DO-THE-WORK","goal":"the work is done"}"#,
                ),
                reply_with("waiting"),
                reply_with("finished"),
            ],
        ),
        (
            "DO-THE-WORK",
            vec![reply_with("THE-DELEGATE-REPORT"), reply_with("MET\\nit is")],
        ),
    ]);
    let config = config_for(&endpoint);
    let egress = bravebot_net::Egress::new();
    let mut sink = RecordingSink::new();
    let mut reporter = bravebot_agent::report::RecordingReporter::default();

    turns::run_cancellable(
        &config,
        &egress,
        &workspace,
        &Task::new("DELEGATE-THE-WORK"),
        &mut bravebot_agent::confirm::ApproveWrites,
        &mut reporter,
        &mut sink,
        trust_of(&workspace, false),
        &bravebot_core::cancel::Cancel::new(),
    )
    .unwrap();

    assert_eq!(
        reporter.delegated.len(),
        1,
        "no delegate ran, so this says nothing about its goal"
    );
    let bodies: Vec<String> = received.try_iter().collect();
    assert!(
        bodies.iter().any(|body| body.contains("the work is done")
            && body.contains("MET")
            && !body.contains("DELEGATE-THE-WORK")),
        "the delegate was never judged against its goal: {} requests",
        bodies.len()
    );
    assert!(
        bodies
            .iter()
            .any(|body| body.contains("DELEGATE-THE-WORK") && body.contains("Its goal was met")),
        "the planner was never told its delegate's goal was met"
    );
}
