// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! `watch.command`: `/watch` typed in the window, answered from the watches a session holds
//! (FSWATCH-7, FSWATCH-8, FSWATCH-10, FSWATCH-13, CMD-8).

use super::*;
use bravebot_agent::repeat::{self, Running as Repeating};

/// A bridge with one open, trusted chat on a fresh project, and the project.
fn a_chat() -> (Bridge, String, tempfile::TempDir) {
    let project = tempfile::tempdir().unwrap();
    std::fs::write(project.path().join("notes.md"), "notes").unwrap();
    let mut bridge = Bridge::new(Box::new(|_| {}));
    let handle = bridge.mint(Open::opened(
        project.path().to_path_buf(),
        State::fresh(TrustStore::new(project.path())),
        true,
        None,
        false,
    ));
    (bridge, handle, project)
}

/// `/watch <argument>` typed in the chat `handle`.
fn typed(bridge: &mut Bridge, handle: &str, argument: &str) -> Result<Value, Failure> {
    let request = Request::parse(
        &json!({"id": 1, "method": "watch.command", "params": {
            "session": handle, "argument": argument
        }})
        .to_string(),
    )
    .unwrap();
    bridge.dispatch(&request)
}

/// The numbers of the chat's live watches.
fn live(bridge: &Bridge, handle: &str) -> Vec<usize> {
    bridge.open[handle]
        .watches
        .lock()
        .unwrap()
        .live()
        .iter()
        .map(bravebot_agent::watch::Watch::number)
        .collect()
}

/// The answer's lines joined, for asserting on what they say.
fn text(answer: &Value) -> String {
    answer["lines"]
        .as_array()
        .unwrap()
        .iter()
        .map(|line| line.as_str().unwrap())
        .collect::<Vec<_>>()
        .join("\n")
}

/// A turn in flight in the session, which nothing ends.
fn running_turn(bridge: &mut Bridge, handle: &str) {
    let (answers, _received) = std::sync::mpsc::channel();
    bridge.open.get_mut(handle).unwrap().running = Some(Running {
        cancel: Cancel::new(),
        answers,
        pending: Arc::new(Mutex::new(None)),
        target: 1,
        finished: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        interjections: None,
        actors: Default::default(),
    });
}

/// FSWATCH-13, FSWATCH-10. Rejects a typed path that arms nothing, a watch not marked as the
/// person's, or one the File watches dialog does not list.
#[test]
fn a_typed_path_arms_a_watch_by_the_person() {
    let (mut bridge, handle, _project) = a_chat();
    let answer = typed(&mut bridge, &handle, "notes.md").unwrap();
    assert_eq!(answer["refused"], false);
    assert_eq!(answer["number"], 1);
    assert!(text(&answer).contains("notes.md"), "{answer}");
    assert_eq!(live(&bridge, &handle), [1]);

    let request = Request::parse(
        &json!({"id": 1, "method": "watches.list", "params": {"session": handle}}).to_string(),
    )
    .unwrap();
    let listed = bridge.dispatch(&request).unwrap();
    assert_eq!(listed["watches"][0]["number"], 1);
    assert_eq!(listed["watches"][0]["path"], "notes.md");
    assert_eq!(listed["watches"][0]["armedBy"], 0);
}

/// FSWATCH-10. Rejects a bare `/watch` that leaves out a live watch or who armed it, or that
/// answers nothing where nothing is watched.
#[test]
fn the_bare_word_lists_the_watches_or_says_there_are_none() {
    let (mut bridge, handle, _project) = a_chat();
    let none = typed(&mut bridge, &handle, "").unwrap();
    assert_eq!(none["refused"], false);
    assert_eq!(
        text(&none),
        bravebot_i18n::t!(desktop_watch_none).to_string()
    );

    typed(&mut bridge, &handle, "notes.md").unwrap();
    let listed = typed(&mut bridge, &handle, "").unwrap();
    let lines = text(&listed);
    assert!(lines.contains("Watch 1: notes.md, added by you"), "{lines}");
    assert!(lines.contains("left"), "{lines}");
    assert_eq!(live(&bridge, &handle), [1]);
}

/// FSWATCH-9. Rejects a stop that leaves the watch live, or one that claims to end a watch that
/// is not there.
#[test]
fn stop_ends_the_numbered_watch_and_says_where_there_is_none() {
    let (mut bridge, handle, _project) = a_chat();
    typed(&mut bridge, &handle, "notes.md").unwrap();
    let stopped = typed(&mut bridge, &handle, "stop 1").unwrap();
    assert_eq!(stopped["refused"], false);
    assert!(live(&bridge, &handle).is_empty());

    let none = typed(&mut bridge, &handle, "stop 9").unwrap();
    assert_eq!(none["refused"], true);
    assert!(text(&none).contains('9'), "{none}");
}

/// FSWATCH-13. Rejects a second watch on a path already watched under another spelling.
#[test]
fn a_path_already_watched_arms_nothing_new() {
    let (mut bridge, handle, _project) = a_chat();
    typed(&mut bridge, &handle, "notes.md").unwrap();
    let again = typed(&mut bridge, &handle, "./notes.md").unwrap();
    assert_eq!(
        text(&again),
        bravebot_i18n::t!(desktop_watch_already, number = 1, path = "./notes.md")
    );
    assert_eq!(again["number"], Value::Null);
    assert_eq!(live(&bridge, &handle), [1]);
}

/// FSWATCH-2, FSWATCH-13. Rejects a watch armed on a directory.
#[test]
fn a_directory_is_refused() {
    let (mut bridge, handle, project) = a_chat();
    std::fs::create_dir(project.path().join("docs")).unwrap();
    let answer = typed(&mut bridge, &handle, "docs").unwrap();
    assert_eq!(answer["refused"], true);
    assert!(text(&answer).contains("directory"), "{answer}");
    assert!(live(&bridge, &handle).is_empty());
}

/// FSWATCH-7, FSWATCH-13. Rejects a watch on a path outside the working directory when the mode
/// is not bypass: the first look is the gate a read goes through.
#[test]
fn a_path_out_of_reach_is_refused() {
    let (mut bridge, handle, _project) = a_chat();
    let answer = typed(&mut bridge, &handle, "../escape.md").unwrap();
    assert_eq!(answer["refused"], true);
    assert!(text(&answer).contains("cannot reach"), "{answer}");
    assert!(live(&bridge, &handle).is_empty());
}

/// FSWATCH-8. Rejects a ninth live watch.
#[test]
fn a_ninth_watch_is_refused_as_full() {
    let (mut bridge, handle, _project) = a_chat();
    for each in 1..=bravebot_agent::watch::MAX_LIVE {
        let answer = typed(&mut bridge, &handle, &format!("file{each}.md")).unwrap();
        assert_eq!(answer["number"], each);
    }
    let full = typed(&mut bridge, &handle, "one-more.md").unwrap();
    assert_eq!(full["refused"], true);
    assert_eq!(
        text(&full),
        bravebot_i18n::t!(desktop_watch_full, count = bravebot_agent::watch::MAX_LIVE)
    );
    assert_eq!(
        live(&bridge, &handle).len(),
        bravebot_agent::watch::MAX_LIVE
    );
}

/// FSWATCH-13. Rejects a watch armed under a loop, or a refusal that does not say how to end the
/// loop.
#[test]
fn under_a_loop_arming_is_refused_and_names_loop_stop() {
    let (mut bridge, handle, _project) = a_chat();
    let repeat::Asked::Start(request) = repeat::parse("5m check the deploy") else {
        unreachable!("a loop with an interval and a line");
    };
    bridge.open[&handle]
        .loops
        .lock()
        .unwrap()
        .start(Repeating::begin(request));
    let answer = typed(&mut bridge, &handle, "notes.md").unwrap();
    assert_eq!(answer["refused"], true);
    assert!(text(&answer).contains("/loop stop"), "{answer}");
    assert!(live(&bridge, &handle).is_empty());
}

/// FSWATCH-13. Rejects a watch armed under a goal, or a refusal that does not say how to end the
/// goal.
#[test]
fn under_a_goal_arming_is_refused_and_names_goal_clear() {
    let (mut bridge, handle, _project) = a_chat();
    let request = Request::parse(
        &json!({"id": 1, "method": "session.goal", "params": {
            "session": handle, "argument": "cargo test exits 0"
        }})
        .to_string(),
    )
    .unwrap();
    bridge.dispatch(&request).unwrap();
    let answer = typed(&mut bridge, &handle, "notes.md").unwrap();
    assert_eq!(answer["refused"], true);
    assert!(text(&answer).contains("/goal clear"), "{answer}");
    assert!(live(&bridge, &handle).is_empty());
}

/// FSWATCH-13, CMD-8. Rejects an arm carried out while a turn runs, which would take the first
/// look while the turn holds the trust map; and a list or a stop held back then.
#[test]
fn arming_waits_for_the_turn_in_flight_while_list_and_stop_answer() {
    let (mut bridge, handle, _project) = a_chat();
    typed(&mut bridge, &handle, "notes.md").unwrap();
    running_turn(&mut bridge, &handle);

    let failure = typed(&mut bridge, &handle, "other.md").unwrap_err();
    assert_eq!(failure.code, ErrorCode::TurnInFlight);
    assert_eq!(live(&bridge, &handle), [1]);

    assert_eq!(typed(&mut bridge, &handle, "").unwrap()["refused"], false);
    assert_eq!(
        typed(&mut bridge, &handle, "stop 1").unwrap()["refused"],
        false
    );
    assert!(live(&bridge, &handle).is_empty());
}

/// Rejects a watch armed before the person has answered whether the project is trusted.
#[test]
fn arming_waits_for_the_trust_question() {
    let (mut bridge, handle, _project) = a_chat();
    bridge.open.get_mut(&handle).unwrap().answered_trust = false;
    let failure = typed(&mut bridge, &handle, "notes.md").unwrap_err();
    assert_ne!(failure.code, ErrorCode::TurnInFlight);
    assert!(live(&bridge, &handle).is_empty());
    assert_eq!(typed(&mut bridge, &handle, "").unwrap()["refused"], false);
}

/// Rejects an unreadable argument guessed at instead of answered with what the command takes.
#[test]
fn an_unreadable_argument_says_what_the_command_takes() {
    let (mut bridge, handle, _project) = a_chat();
    let answer = typed(&mut bridge, &handle, "3").unwrap();
    assert_eq!(answer["refused"], true);
    assert_eq!(
        text(&answer),
        bravebot_i18n::t!(desktop_watch_command_takes).to_string()
    );
    assert!(live(&bridge, &handle).is_empty());
}
