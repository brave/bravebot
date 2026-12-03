// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! A mode the turn changes, as approving a plan does, is told to the window as `session.mode`
//! (MODE-14).

use super::*;
use crate::emit::Emitter;
use bravebot_agent::{LiveMode, ModeCause, PermissionMode};

/// A reporter watching `live`, and what it sends, as each event's name and data.
#[expect(
    clippy::let_underscore_must_use,
    reason = "the test reads what was sent, and a send after it stops listening is not a fault"
)]
fn watching(live: &LiveMode) -> (BridgeReporter, Receiver<(&'static str, Value)>) {
    let (sender, heard) = std::sync::mpsc::channel();
    let emitter = Emitter::new(Box::new(move |event| {
        let _ = sender.send((event.name, event.data));
    }));
    let reporter = BridgeReporter::new(emitter, "s1").watching_mode(live.clone());
    (reporter, heard)
}

fn finished() -> Activity {
    Activity::running("Plan", "proposed").done("approved")
}

/// One `session.mode` per real change, sent after the call that changed it finished, and none for a
/// mode that did not change. The regression it rejects is a window left showing plan mode after
/// the plan was approved, or one sent the mode again after every call.
#[test]
fn a_changed_mode_is_sent_once_after_the_call_that_changed_it() {
    let live = LiveMode::new(PermissionMode::Plan);
    let (mut reporter, heard) = watching(&live);

    reporter.tool_finished(finished());
    let unchanged: Vec<_> = heard.try_iter().map(|(name, _)| name).collect();
    assert_eq!(unchanged, ["tool.finished"]);

    live.set_by(PermissionMode::AcceptEdits, ModeCause::PlanApproval);
    reporter.tool_finished(finished());
    let changed: Vec<_> = heard.try_iter().collect();
    assert_eq!(
        changed.iter().map(|(name, _)| *name).collect::<Vec<_>>(),
        ["tool.finished", "session.mode"]
    );
    assert_eq!(
        changed[1].1,
        json!({ "permissionMode": wire::permission_mode_name(PermissionMode::AcceptEdits) })
    );
    assert_eq!(changed[1].1, json!({ "permissionMode": "acceptEdits" }));

    reporter.tool_finished(finished());
    reporter.phase(Phase::Thinking);
    reporter.turn_ended();
    let after: Vec<_> = heard.try_iter().map(|(name, _)| name).collect();
    assert!(!after.contains(&"session.mode"), "sent again: {after:?}");
}

/// A change no call finished after is sent when the turn ends, so the window has the mode before
/// it hears `turn.done` or `turn.error`.
#[test]
fn a_change_is_sent_when_the_turn_ends() {
    let live = LiveMode::new(PermissionMode::Plan);
    let (mut reporter, heard) = watching(&live);

    live.set_by(PermissionMode::Ask, ModeCause::PlanApproval);
    reporter.turn_ended();
    let sent: Vec<_> = heard.try_iter().collect();
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0].0, "session.mode");
    assert_eq!(
        sent[0].1,
        json!({ "permissionMode": wire::permission_mode_name(PermissionMode::Ask) })
    );
}

/// A change between calls is sent before the next round's phase.
#[test]
fn a_change_is_sent_before_the_next_phase() {
    let live = LiveMode::new(PermissionMode::Plan);
    let (mut reporter, heard) = watching(&live);

    live.set_by(PermissionMode::AcceptEdits, ModeCause::PlanApproval);
    reporter.phase(Phase::Thinking);
    let names: Vec<_> = heard.try_iter().map(|(name, _)| name).collect();
    assert_eq!(names, ["session.mode", "phase"]);
}

/// A reporter that watches no mode sends no `session.mode`.
#[expect(
    clippy::let_underscore_must_use,
    reason = "the test reads what was sent, and a send after it stops listening is not a fault"
)]
#[test]
fn a_reporter_watching_no_mode_sends_none() {
    let (sender, heard) = std::sync::mpsc::channel();
    let emitter = Emitter::new(Box::new(move |event| {
        let _ = sender.send(event.name);
    }));
    let mut reporter = BridgeReporter::new(emitter, "s1");
    reporter.tool_finished(finished());
    reporter.turn_ended();
    assert!(heard.try_iter().all(|name| name != "session.mode"));
}
