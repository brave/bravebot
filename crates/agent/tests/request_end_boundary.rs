// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! CLI-24: the end of a request's interval is the moment the backend returned, so the gap the next
//! request reports starts there and not after the work the turn does between the backend's return
//! and the request's report.
//!
//! # Why a binary of its own
//!
//! The work the test puts between those two moments is a notice that a renewed sign-in could not be
//! saved. What the file holds of the renewals is recorded for the process, so a test that sets it
//! would have every other turn in its binary say what it set. An integration test is its own
//! process, and this binary holds one test.

use bravebot_agent::Workspace;
use bravebot_agent::confirm::ApproveWrites;
use bravebot_agent::report::{Reporter, Request};
use bravebot_core::cancel::Cancel;
use bravebot_core::event::RecordingSink;
use std::time::{Duration, Instant};

#[path = "../test-support/mock_model.rs"]
mod mock_model;
#[expect(
    dead_code,
    reason = "`turns.rs` is shared by several test binaries, and this one calls only its `run_cancellable`"
)]
#[path = "../test-support/turns.rs"]
mod turns;

use mock_model::{Scratch, config_for, reply_with, serve_sequence};

/// How long the turn is held in the work it does after the backend returns. Far above the
/// resolution of the clock, so a later end cannot equal an earlier one.
const POST_REQUEST_WORK: Duration = Duration::from_millis(200);

/// The interval a request was reported with, and the moment the turn began the work it does after
/// the backend returns, which this reporter makes take [`POST_REQUEST_WORK`].
#[derive(Default)]
struct Told {
    post_request_work_began: Option<Instant>,
    intervals: Vec<Option<bravebot_agent::timing::Interval>>,
}

impl Reporter for Told {
    fn todos(&mut self, _rows: Vec<bravebot_core::todo::Row>) {}

    /// Said by the turn after the backend returns and before the request's own report, for a
    /// renewal the file could not take (CHATGPT-7).
    fn notice(&mut self, _text: String) {
        self.post_request_work_began = Some(Instant::now());
        std::thread::sleep(POST_REQUEST_WORK);
    }

    fn request_spent(&mut self, request: Request, _spent: bravebot_agent::Spent) {
        self.intervals.push(request.interval);
    }
}

/// The interval a request is reported with ends where the backend returned, before the work the turn
/// does after that and before it reports. The regression it rejects: forwarding the interval taken
/// after that work, which still holds a valid start, a valid end and a numeric gap for the next
/// request, so a test that checks only that the gap is present or small passes on it.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_requests_interval_ends_where_the_backend_returned_and_not_after_the_work_that_follows() {
    // The notice the turn says after the request, which is the work this test holds the turn in.
    bravebot_agent::chatgpt::note_a_renewal_the_file_could_not_take(true);

    let scratch = Scratch::new("agent-request-end-boundary");
    let workspace = Workspace::new(&scratch.path).expect("workspace");
    let (endpoint, _received) = serve_sequence(vec![reply_with("done")]);
    let config = config_for(&endpoint);
    let mut told = Told::default();
    turns::run_cancellable(
        &config,
        &bravebot_net::Egress::new(),
        &workspace,
        &bravebot_agent::turn::Task::new("hello"),
        &mut ApproveWrites,
        &mut told,
        &mut RecordingSink::new(),
        bravebot_agent::workspace::trust_store(workspace.root()),
        &Cancel::new(),
    )
    .expect("the turn runs");

    let began = told
        .post_request_work_began
        .expect("the turn did not do the work after the request that the test holds it in");
    assert_eq!(told.intervals.len(), 1, "{:?}", told.intervals.len());
    let interval = told.intervals[0].expect("the request was reported with no interval");
    assert!(
        interval.end <= began,
        "the interval ended {:?} after the turn began the work that follows the backend's return",
        interval.end.duration_since(began)
    );
    assert!(
        interval.start <= interval.end,
        "the interval ended before it began"
    );
}
