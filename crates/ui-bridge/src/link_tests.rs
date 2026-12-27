// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a window's session keeps of the links a turn recorded with `set_link` (SETLINK-2).

use super::*;
use bravebot_agent::links::{LinkKind, LinkSet};
use bravebot_agent::turn::{CompletedTurn, Decisions};
use bravebot_session::sessions::Link;

const ISSUE: &str = "https://github.com/brave/bravebot/issues/1267";
const PULL: &str = "https://github.com/brave/bravebot/pull/1270";

fn a_turn_that_failed_after_setting(links: Vec<LinkSet>) -> CompletedTurn {
    CompletedTurn {
        outcome: Err(TurnError::Precommit("the request failed".to_string())),
        decisions: Decisions {
            trust: TrustStore::new("/work"),
            programs: bravebot_core::programs::TrustedPrograms::new(),
            asked_about: Default::default(),
            exposed: Default::default(),
            injected_facts: Default::default(),
            loaded_tools: Vec::new(),
            links,
            awaited_link: None,
        },
        work: Default::default(),
    }
}

fn a_point_before(turns: usize) -> bravebot_session::sessions::TurnSnapshot {
    bravebot_session::sessions::TurnSnapshot {
        conversation: bravebot_agent::Conversation::new().snapshot(),
        turns,
        tokens: 0,
        split: Default::default(),
        spend: Default::default(),
        timing: Default::default(),
        cached: None,
        cached_prompt_tokens: None,
        trust: TrustStore::new("/work"),
        programs: bravebot_core::programs::TrustedPrograms::new(),
        transcript_len: turns,
        title: "a session".to_string(),
        was_wrote: true,
        work: None,
        written: None,
    }
}

/// SETLINK-2, PANEL-12: the links a turn recorded reach the session's record when the turn ended in
/// an error, and the turn's rewind point is neither made nor given up by it. `run_turn` makes one
/// call to `keep_the_links_of` after the turn returns, so the function is tested directly.
///
/// The faults this rejects: keeping the links only from a turn that answered, so a turn that
/// failed after `set_link` loses the address, and a hand-off that opens or drops a rewind point.
#[test]
fn a_link_set_by_a_turn_that_failed_reaches_the_record_and_leaves_the_rewind_points() {
    if !crate::bridge::test_profile::in_isolated_profile() {
        return;
    }
    let directory = tempfile::tempdir().expect("a project directory");
    let project = directory.path().to_path_buf();
    let mut state = State::fresh(TrustStore::new(&project));
    state
        .rewind
        .open(a_point_before(0), "the failed turn".to_string());
    let points = state.rewind.points().len();
    let mut completed = a_turn_that_failed_after_setting(vec![
        LinkSet {
            kind: LinkKind::Issue,
            url: ISSUE.to_string(),
            inferred: false,
        },
        LinkSet {
            kind: LinkKind::PullRequest,
            url: PULL.to_string(),
            inferred: false,
        },
    ]);

    keep_the_links_of(&mut state, &project, &mut completed);

    let handle = state.handle.as_ref().expect("a record was opened for it");
    assert_eq!(handle.link(Link::Issue), Some(ISSUE), "the record lost it");
    assert_eq!(handle.link(Link::PullRequest), Some(PULL));
    assert!(
        completed.decisions.links.is_empty(),
        "the links were kept twice"
    );
    assert_eq!(
        state.rewind.points().len(),
        points,
        "setting a link made or gave up a rewind point"
    );
}

/// PANEL-18: the kind a turn ended waiting for is written to the session's record, a turn that ended
/// waiting for nothing clears it, and a session with no record that waits for nothing opens none.
/// The faults this rejects: never keeping it (the desktop window never links a pull request created
/// in an earlier turn), leaving the old kind when a turn took the link, and opening a record for a
/// session that waits for nothing.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn the_kind_a_turn_ended_waiting_for_is_kept_on_the_record_and_cleared_when_taken() {
    if !crate::bridge::test_profile::in_isolated_profile() {
        return;
    }
    let directory = tempfile::tempdir().expect("a project directory");
    let project = directory.path().to_path_buf();
    let mut state = State::fresh(TrustStore::new(&project));

    keep_the_awaited_link_of(&mut state, &project, None);
    assert!(state.handle.is_none(), "a record was opened for no wait");

    keep_the_awaited_link_of(&mut state, &project, Some(LinkKind::PullRequest));
    let handle = state.handle.as_ref().expect("a record was opened for it");
    assert_eq!(handle.awaited_link(), Some(LinkKind::PullRequest));

    keep_the_awaited_link_of(&mut state, &project, None);
    let handle = state.handle.as_ref().expect("the record is still there");
    assert_eq!(handle.awaited_link(), None, "the taken wait was kept");
}

/// A turn that set no link opens no record for one.
#[test]
fn a_turn_that_set_no_link_opens_no_record() {
    if !crate::bridge::test_profile::in_isolated_profile() {
        return;
    }
    let directory = tempfile::tempdir().expect("a project directory");
    let project = directory.path().to_path_buf();
    let mut state = State::fresh(TrustStore::new(&project));
    let mut completed = a_turn_that_failed_after_setting(Vec::new());

    keep_the_links_of(&mut state, &project, &mut completed);

    assert!(state.handle.is_none());
}

/// TOOL-8: the tools a session has loaded are written to its record after each turn. A turn that
/// ends with none loaded clears the names a record already holds, and one on a session with no
/// record opens none. The faults this rejects: leaving the old names when the list is empty, so a
/// tool the server stopped offering is offered again next turn, and opening a record for a session
/// that never loaded a tool.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn an_empty_list_of_loaded_tools_clears_a_record_that_holds_names_and_opens_none() {
    if !crate::bridge::test_profile::in_isolated_profile() {
        return;
    }
    let directory = tempfile::tempdir().expect("a project directory");
    let project = directory.path().to_path_buf();
    let mut state = State::fresh(TrustStore::new(&project));

    keep_the_loaded_tools_of(&mut state, &project, Vec::new());
    assert!(
        state.handle.is_none(),
        "a session with none opened a record"
    );

    keep_the_loaded_tools_of(&mut state, &project, vec!["repo_map".to_string()]);
    assert!(
        state
            .handle
            .as_ref()
            .is_some_and(|held| held.loaded_tools() == ["repo_map"]),
        "a load was not written to the record"
    );

    keep_the_loaded_tools_of(&mut state, &project, Vec::new());
    assert!(
        state
            .handle
            .as_ref()
            .is_some_and(|held| held.loaded_tools().is_empty()),
        "the names stayed in the record after a turn that ended with none"
    );
}
