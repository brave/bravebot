// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! Who can answer a session's questions: a client leaving it, and a client joining it.

use super::*;
use crate::turn::{Pending, Question};
use crate::view::Acting;
use bravebot_agent::confirm::WriteDecision;
use std::sync::atomic::{AtomicBool, Ordering};

type Said = Arc<Mutex<Vec<Event>>>;

fn a_bridge() -> (Bridge, Said) {
    let said: Said = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&said);
    let bridge = Bridge::new(Box::new(move |event| sink.lock().unwrap().push(event)));
    (bridge, said)
}

fn names(said: &Said) -> Vec<&'static str> {
    said.lock()
        .unwrap()
        .iter()
        .map(|event| event.name)
        .collect()
}

fn open(
    bridge: &mut Bridge,
    project: &Path,
    answered_trust: bool,
    running: Option<Running>,
) -> String {
    bridge.mint(Open {
        running,
        ..Open::opened(
            project.to_path_buf(),
            State::fresh(TrustStore::new(project)),
            answered_trust,
            None,
            false,
        )
    })
}

/// A turn that has asked a write question and is waiting for the answer.
fn waiting_on_a_write(request: u64) -> (Running, mpsc::Receiver<Reply>) {
    let (answers, receiver) = mpsc::channel();
    let pending: Pending = Arc::new(Mutex::new(Some(Question {
        id: request,
        kind: Kind::Write,
        local_only: false,
    })));
    let running = Running {
        cancel: Cancel::new(),
        answers,
        pending,
        target: 7,
        finished: Arc::new(AtomicBool::new(false)),
        interjections: None,
        actors: Default::default(),
    };
    (running, receiver)
}

/// A client leaving that takes the waiting question's kind with it refuses the question, tells
/// nobody a turn was cancelled, and leaves the turn to go on: it is not stopped, because the person
/// who left may come back.
#[test]
fn narrowing_to_kinds_without_the_waiting_question_refuses_it_and_does_not_stop_the_turn() {
    let directory = tempfile::tempdir().unwrap();
    let (mut bridge, _) = a_bridge();
    let (running, receiver) = waiting_on_a_write(3);
    let cancel = running.cancel.clone();
    let pending = Arc::clone(&running.pending);
    let handle = open(&mut bridge, directory.path(), true, Some(running));
    bridge.emitter.start_view(&handle, true).unwrap();
    bridge
        .set_answerable(&handle, &[Kind::Write, Kind::Run])
        .expect("the session is open");

    bridge.narrow_answerable(&handle, &[Kind::Run]);

    let refusal = receiver.try_recv().expect("the question was refused");
    assert!(
        matches!(
            refusal,
            Reply::Write(WriteDecision {
                decision: Decision::Reject,
                ..
            })
        ),
        "{refusal:?}"
    );
    assert!(pending.lock().unwrap().is_none());
    assert!(!cancel.is_cancelled(), "the turn was stopped");
    let answerers = bridge.answerers_of(&handle);
    assert!(
        !answerers.can_answer(Kind::Write),
        "a question asked after the client left would be shown to nobody"
    );
    assert!(answerers.can_answer(Kind::Run));
}

/// An answer that arrives once the turn is being cancelled is refused. The worker throws such an
/// answer away, so it is neither credited to its client nor recorded as given.
#[test]
fn an_answer_after_a_cancel_is_refused_and_credits_nobody() {
    let directory = tempfile::tempdir().unwrap();
    let (mut bridge, said) = a_bridge();
    let (running, receiver) = waiting_on_a_write(3);
    let cancel = running.cancel.clone();
    let actors = running.actors.clone();
    let handle = open(&mut bridge, directory.path(), true, Some(running));
    bridge.emitter.start_view(&handle, true).unwrap();
    let before = names(&said).len();
    cancel.cancel();

    let line = json!({"id": 1, "method": "confirm.reply", "params": {
        "session": handle, "request": 3, "decision": "approve"}})
    .to_string();
    let refused = bridge
        .dispatch_as("phone", &Request::parse(&line).unwrap())
        .expect_err("the answer was taken");

    assert_eq!(refused.code, ErrorCode::NoSuchRequest);
    assert!(receiver.try_recv().is_err(), "the answer reached the turn");
    assert_eq!(names(&said).len(), before, "the view was changed");
    assert!(actors.take_for_test().is_empty(), "the answer was recorded");
}

/// The last client that could answer a question leaves just after another cancelled the turn. The
/// cancel refuses the question, so the update that resolves it still names the client that cancelled.
#[test]
fn a_client_leaving_after_a_cancel_does_not_clear_the_name_of_the_canceller() {
    let directory = tempfile::tempdir().unwrap();
    let (mut bridge, said) = a_bridge();
    let (running, _receiver) = waiting_on_a_write(3);
    let handle = open(&mut bridge, directory.path(), true, Some(running));
    bridge.emitter.start_view(&handle, true).unwrap();
    bridge
        .set_answerable(&handle, &[Kind::Write, Kind::Run])
        .unwrap();
    bridge
        .emitter
        .view_started(&handle, 1, 7, json!({"text": "go"}), Acting::Client("a"));
    bridge.emitter.send(Event::new(
        "confirm.request",
        &handle,
        json!({"request": 3}),
    ));
    let line = json!({"id": 1, "method": "turn.cancel", "params": {
        "session": handle, "target": 7}})
    .to_string();
    bridge
        .dispatch_as("b", &Request::parse(&line).unwrap())
        .unwrap();

    bridge.narrow_answerable(&handle, &[Kind::Run]);

    let updates = said.lock().unwrap();
    let last = updates
        .iter()
        .rfind(|event| event.name == "session.view.update")
        .expect("the question was shown as resolved");
    assert!(last.data["pending"].is_null(), "{}", last.data);
    assert_eq!(last.data["actor"], "b", "{}", last.data);
}

/// A cancel of a running turn is recorded for the trail whether or not the session has a view, as
/// a send is.
#[test]
fn a_cancel_is_recorded_for_the_trail_in_a_session_with_no_view() {
    let directory = tempfile::tempdir().unwrap();
    let (mut bridge, _) = a_bridge();
    let (running, _receiver) = waiting_on_a_write(3);
    let actors = running.actors.clone();
    let handle = open(&mut bridge, directory.path(), true, Some(running));
    let line = json!({"id": 1, "method": "turn.cancel", "params": {
        "session": handle, "target": 7}})
    .to_string();

    bridge
        .dispatch_as("b", &Request::parse(&line).unwrap())
        .unwrap();

    assert_eq!(actors.take_for_test(), ["client b cancelled the turn"]);
}

/// A client leaving while another that can answer the waiting question stays leaves the question
/// waiting for it.
#[test]
fn narrowing_to_kinds_that_cover_the_waiting_question_leaves_it_waiting() {
    let directory = tempfile::tempdir().unwrap();
    let (mut bridge, said) = a_bridge();
    let (running, receiver) = waiting_on_a_write(3);
    let pending = Arc::clone(&running.pending);
    let handle = open(&mut bridge, directory.path(), true, Some(running));
    bridge.emitter.start_view(&handle, true).unwrap();
    bridge
        .set_answerable(&handle, &[Kind::Write, Kind::Run])
        .expect("the session is open");
    let before = names(&said).len();

    bridge.narrow_answerable(&handle, &[Kind::Write]);

    assert!(receiver.try_recv().is_err(), "the question was answered");
    assert_eq!(pending.lock().unwrap().map(|question| question.id), Some(3));
    assert_eq!(names(&said).len(), before, "the view was changed");
    let answerers = bridge.answerers_of(&handle);
    assert!(answerers.can_answer(Kind::Write));
    assert!(!answerers.can_answer(Kind::Run));
}

/// The session is not given a state it did not have, and a session that is not open is not
/// given one at all.
#[test]
fn a_set_of_answerers_is_only_made_for_a_session_that_is_open() {
    let directory = tempfile::tempdir().unwrap();
    let (mut bridge, _) = a_bridge();
    let handle = open(&mut bridge, directory.path(), true, None);
    assert!(
        bridge
            .set_answerable("never-opened", &[Kind::Write])
            .is_err()
    );
    assert!(!bridge.answerers.contains_key("never-opened"));
    bridge.set_answerable(&handle, &[]).unwrap();
    bridge.close(&handle).unwrap();
    assert!(
        !bridge.answerers.contains_key(&handle),
        "a closed session kept its set"
    );
}

/// The joining client is attached before it is sent anything of the session and after the update
/// before it was sent, is told where the session stands with the rows so far, and can answer from
/// then on and not before.
#[test]
fn joining_a_session_attaches_between_the_last_update_and_the_snapshot() {
    let directory = tempfile::tempdir().unwrap();
    let (mut bridge, said) = a_bridge();
    let handle = open(&mut bridge, directory.path(), true, None);
    bridge.emitter.start_view(&handle, true).unwrap();
    bridge
        .emitter
        .view_started(&handle, 1, 9, json!({"text": "go"}), Acting::Nobody);
    bridge.set_answerable(&handle, &[]).unwrap();
    let marks: Arc<Mutex<Vec<usize>>> = Arc::default();
    let (watched, seen) = (Arc::clone(&said), Arc::clone(&marks));

    let attached = bridge
        .attach_view(&handle, &[Kind::Write, Kind::Ask], &[], || {
            seen.lock().unwrap().push(watched.lock().unwrap().len());
            Ok(())
        })
        .expect("a session with a view");

    let events = said.lock().unwrap();
    assert_eq!(
        marks.lock().unwrap().as_slice(),
        [events.len() - 1],
        "the hand-over was not immediately before the snapshot"
    );
    let snapshot = events.last().unwrap();
    assert_eq!(snapshot.name, "session.view.snapshot");
    assert_eq!(snapshot.session.as_deref(), Some(handle.as_str()));
    assert_eq!(snapshot.data["status"], "running");
    assert_eq!(snapshot.data["turn"], 1);
    assert_eq!(snapshot.data["target"], 9);
    assert_eq!(snapshot.data["rows"].as_array().map(Vec::len), Some(1));
    assert_eq!(snapshot.data["rows"][0]["kind"], "prompt");
    assert_eq!(snapshot.data["rows"][0]["data"], json!({"text": "go"}));
    assert_eq!(snapshot.data["omitted"], 0);
    assert_eq!(attached["sequence"], snapshot.data["sequence"]);
    assert_eq!(attached["omitted"], 0);
    drop(events);
    let answerers = bridge.answerers_of(&handle);
    assert!(answerers.can_answer(Kind::Write) && answerers.can_answer(Kind::Ask));
    assert!(!answerers.can_answer(Kind::Run));
}

/// A session whose startup question is unanswered puts it to the client that joins it, and one
/// that is answered does not.
#[test]
fn the_startup_question_is_asked_again_only_while_it_is_unanswered() {
    for answered in [false, true] {
        let directory = tempfile::tempdir().unwrap();
        let (mut bridge, said) = a_bridge();
        let handle = open(&mut bridge, directory.path(), answered, None);
        bridge.emitter.start_view(&handle, answered).unwrap();

        bridge.attach_view(&handle, &[], &[], || Ok(())).unwrap();

        let asked = names(&said).contains(&"trust.request");
        assert_eq!(asked, !answered, "answered: {answered}");
        let events = said.lock().unwrap();
        let snapshot = events
            .iter()
            .find(|event| event.name == "session.view.snapshot")
            .unwrap();
        assert_eq!(
            snapshot.data["status"],
            if answered { "idle" } else { "awaiting_trust" }
        );
        if !answered {
            let order: Vec<_> = events.iter().map(|event| event.name).collect();
            let at = |name| order.iter().position(|n| *n == name).unwrap();
            assert!(at("session.view.snapshot") < at("trust.request"));
        }
    }
}

/// PROMPT-1: the startup question carries the directory and the record a yes is kept in spelled
/// for a person beside the ones held, so a client that draws them does not draw one that ends in a
/// space, or holds a byte that is not text, as another. A path that needs no spelling is sent as it
/// is, and the held values keep the bytes they had.
#[test]
fn the_startup_question_carries_the_directory_and_the_record_spelled_for_a_person() {
    let made = tempfile::tempdir().unwrap();
    let identity = trusted::Identity::of(made.path()).expect("a directory");
    let asked = |project: &Path, home: &Path| {
        let (mut bridge, said) = a_bridge();
        let handle = bridge.mint(Open::opened(
            project.to_path_buf(),
            State::fresh(TrustStore::new(project)),
            false,
            Some((trusted::Store::new(home, project), identity)),
            false,
        ));
        bridge.ask_about_trust(&handle);
        let events = said.lock().unwrap();
        let [event] = events.as_slice() else {
            panic!("one event was expected: {:?}", names(&said));
        };
        assert_eq!(event.name, "trust.request");
        event.data.clone()
    };
    let plain = asked(Path::new("/work/proj"), Path::new("/home/me/state"));
    assert_eq!(plain["shownDirectory"], plain["directory"]);
    assert_eq!(plain["shownDirectory"], json!("/work/proj"));
    assert_eq!(plain["shownKeeping"], plain["keeping"]);

    let odd = asked(
        Path::new("/work/proj "),
        Path::new("/home/me/state\u{202e}"),
    );
    assert_eq!(odd["directory"], json!("/work/proj "));
    assert_eq!(odd["shownDirectory"], json!("\"/work/proj\u{2423}\""));
    let held = odd["keeping"].as_str().expect("a record");
    let shown = odd["shownKeeping"].as_str().expect("a spelled record");
    assert!(
        held.starts_with("/home/me/state\u{202e}/trusted/"),
        "{held}"
    );
    assert!(
        shown.starts_with("\"/home/me/state\\u{202e}/trusted/") && shown.ends_with(".jsonl\""),
        "{shown}"
    );

    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let bytes = asked(
            Path::new(std::ffi::OsStr::from_bytes(b"/work/pr\xffoj")),
            Path::new("/home/me/state"),
        );
        assert_eq!(bytes["directory"], json!("/work/pr\u{fffd}oj"));
        assert_eq!(bytes["shownDirectory"], json!("\"/work/pr\\xffoj\""));
        // The name its replacement-character rendering spells holds the same `directory`, so the
        // spelled field is what tells the two apart (PATH-003).
        let lookalike = asked(Path::new("/work/pr\u{fffd}oj"), Path::new("/home/me/state"));
        assert_eq!(lookalike["directory"], bytes["directory"]);
        assert_eq!(lookalike["shownDirectory"], json!("/work/pr\u{fffd}oj"));
        assert_ne!(lookalike["shownDirectory"], bytes["shownDirectory"]);
    }
}

/// PROMPT-1: the bridge sends a directory whose name holds a zero-width space and a right-to-left
/// override spelled in `shownDirectory`, equal to `shown_path`. `directory` stays as held, which is
/// what mobile and the editor key on, and differs from the spelled field. This pins the bridge's
/// field only; the spelling was already sent before the window's yes was gated, and that the window
/// draws the field is pinned in ui/scripts/shown-name.test.mjs.
#[test]
fn the_startup_question_spells_a_directory_that_holds_invisible_characters() {
    let (mut bridge, said) = a_bridge();
    let project = Path::new("/work/pro\u{200b}j\u{202e}ect");
    let identity = trusted::Identity::of(tempfile::tempdir().unwrap().path()).expect("a directory");
    let handle = bridge.mint(Open::opened(
        project.to_path_buf(),
        State::fresh(TrustStore::new(project)),
        false,
        Some((
            trusted::Store::new(Path::new("/home/me/state"), project),
            identity,
        )),
        false,
    ));
    bridge.ask_about_trust(&handle);
    let events = said.lock().unwrap();
    let [event] = events.as_slice() else {
        panic!("one event was expected: {:?}", names(&said));
    };
    assert_eq!(event.name, "trust.request");
    let shown = event.data["shownDirectory"]
        .as_str()
        .expect("a spelled directory");
    assert_eq!(shown, bravebot_agent::confirm::shown_path(project));
    assert!(
        shown.contains("\\u{200b}") && shown.contains("\\u{202e}"),
        "{shown}"
    );
    assert!(
        !shown.contains('\u{200b}') && !shown.contains('\u{202e}'),
        "{shown}"
    );
    assert_eq!(
        event.data["directory"],
        json!("/work/pro\u{200b}j\u{202e}ect")
    );
    assert_ne!(event.data["directory"], event.data["shownDirectory"]);
}

/// A session with no view cannot be joined, and neither can a session that is not open. Neither
/// runs the hand-over or changes who can answer.
#[test]
fn a_session_that_cannot_be_joined_attaches_nobody() {
    let directory = tempfile::tempdir().unwrap();
    let (mut bridge, said) = a_bridge();
    let handle = open(&mut bridge, directory.path(), true, None);
    bridge.set_answerable(&handle, &[]).unwrap();
    let ran = Arc::new(AtomicBool::new(false));
    let marker = Arc::clone(&ran);

    let without_a_view = bridge
        .attach_view(&handle, &[Kind::Write], &[], || {
            marker.store(true, Ordering::SeqCst);
            Ok(())
        })
        .expect_err("no view");
    assert_eq!(without_a_view.code, ErrorCode::BadRequest);
    assert!(!ran.load(Ordering::SeqCst), "the hand-over ran");
    assert!(!bridge.answerers_of(&handle).can_answer(Kind::Write));

    let marker = Arc::clone(&ran);
    let unknown = bridge
        .attach_view("never-opened", &[Kind::Write], &[], || {
            marker.store(true, Ordering::SeqCst);
            Ok(())
        })
        .expect_err("not open");
    assert_eq!(unknown.code, ErrorCode::NoSuchSession);
    assert!(!ran.load(Ordering::SeqCst), "the hand-over ran");
    assert!(
        names(&said).is_empty(),
        "something was sent: {:?}",
        names(&said)
    );
}

/// Updates keep arriving from a turn while a client joins the session. The snapshot says where the
/// session stood at the hand-over, so every update before it is at or under its
/// sequence and every one after it is the next, with none missing and none twice.
#[test]
fn updates_during_a_join_fall_on_one_side_of_the_snapshot() {
    for _ in 0..20 {
        let directory = tempfile::tempdir().unwrap();
        let (mut bridge, said) = a_bridge();
        let handle = open(&mut bridge, directory.path(), true, None);
        bridge.emitter.start_view(&handle, true).unwrap();
        bridge
            .emitter
            .view_started(&handle, 1, 1, json!({"text": "go"}), Acting::Nobody);
        let emitter = bridge.emitter.clone();
        let session = handle.clone();
        let (go, started) = mpsc::channel::<()>();
        let worker = std::thread::spawn(move || {
            started.recv().unwrap();
            for at in 0..200 {
                emitter.send(Event::new("narration", &session, json!({"text": at})));
            }
        });
        go.send(()).unwrap();
        bridge.attach_view(&handle, &[], &[], || Ok(())).unwrap();
        worker.join().unwrap();

        let events = said.lock().unwrap();
        let at = events
            .iter()
            .position(|event| event.name == "session.view.snapshot")
            .unwrap();
        let snapshot = events[at].data["sequence"].as_u64().unwrap();
        let sequences: Vec<u64> = events
            .iter()
            .filter(|event| event.name == "session.view.update")
            .map(|event| event.data["sequence"].as_u64().unwrap())
            .collect();
        let before = events[..at]
            .iter()
            .filter(|event| event.name == "session.view.update")
            .count();
        assert_eq!(
            sequences,
            (1..=sequences.len() as u64).collect::<Vec<_>>(),
            "an update was missed or repeated"
        );
        assert_eq!(
            snapshot, before as u64,
            "the snapshot is not where it was taken"
        );
    }
}

/// Rows as a client holds them after applying `update`: each listed row replaces the row with its
/// id where it is, and a row with a new id goes last.
fn apply(rows: &mut Vec<Value>, update: &Value) {
    for row in update["rows"].as_array().unwrap() {
        match rows.iter_mut().find(|held| held["id"] == row["id"]) {
            Some(held) => *held = row.clone(),
            None => rows.push(row.clone()),
        }
    }
}

/// A turn that reports calls starting and finishing, with labelled narration between, while a
/// client joins the session and then asks for a snapshot again. Starting from either snapshot
/// and applying each update after it, the client holds the rows a snapshot taken at the end holds:
/// none missing, none twice, each finished call on its own row, and every payload whole with its
/// label. The turn reports more rows than a snapshot keeps, so the end's snapshot says how many it
/// leaves out, and the client's own rows from before it are kept by the client.
#[test]
fn a_client_that_applies_the_updates_after_a_snapshot_holds_what_a_later_snapshot_holds() {
    let calls = crate::view::RETAINED_ROWS as u64;
    for take_over in [true, false] {
        let directory = tempfile::tempdir().unwrap();
        let (mut bridge, said) = a_bridge();
        let handle = open(&mut bridge, directory.path(), true, None);
        bridge.emitter.start_view(&handle, true).unwrap();
        bridge
            .emitter
            .view_started(&handle, 1, 1, json!({"text": "go"}), Acting::Nobody);
        let emitter = bridge.emitter.clone();
        let session = handle.clone();
        let (go, started) = mpsc::channel::<()>();
        let worker = std::thread::spawn(move || {
            started.recv().unwrap();
            for call in 1..=calls {
                let says = |name, note| {
                    Event::new(
                        name,
                        &session,
                        json!({"call": call, "verb": "read", "target": "a.rs", "note": note}),
                    )
                };
                emitter.send(says("tool.started", Value::Null));
                emitter.send(Event::new(
                    "narration",
                    &session,
                    json!({"text": call, "label": "(U,priv)"}),
                ));
                emitter.send(says("tool.finished", json!(call)));
            }
        });
        go.send(()).unwrap();
        let first = if take_over {
            bridge.attach_view(&handle, &[], &[], || Ok(())).unwrap()
        } else {
            let resync = Request {
                id: 1,
                method: "session.view.resync".into(),
                params: json!({"session": handle}),
            };
            bridge.dispatch(&resync).unwrap()
        };
        worker.join().unwrap();
        let last = bridge.attach_view(&handle, &[], &[], || Ok(())).unwrap();

        let events = said.lock().unwrap();
        let snapshots: Vec<usize> = events
            .iter()
            .enumerate()
            .filter(|(_, event)| event.name == "session.view.snapshot")
            .map(|(at, _)| at)
            .collect();
        let [from, to] = snapshots[..] else {
            panic!("two snapshots were expected, not {}", snapshots.len());
        };
        assert_eq!(events[from].data["sequence"], first["sequence"]);
        let mut rows = events[from].data["rows"].as_array().unwrap().clone();
        let mut sequence = events[from].data["sequence"].as_u64().unwrap();
        for event in &events[from + 1..to] {
            if event.name == "session.view.update" {
                sequence += 1;
                assert_eq!(
                    event.data["sequence"], sequence,
                    "an update was missed or repeated"
                );
                apply(&mut rows, &event.data);
            }
        }
        let end = &events[to].data;
        assert_eq!(end["sequence"], sequence);
        assert_eq!(last["sequence"], sequence);
        let kept = end["rows"].as_array().unwrap();
        assert_eq!(kept.len(), crate::view::RETAINED_ROWS);
        // The prompt and one row for each call and each narration.
        let total = 1 + 2 * calls;
        assert_eq!(end["omitted"], total - kept.len() as u64);
        assert_eq!(last["omitted"], end["omitted"]);
        assert!(rows.len() >= kept.len(), "the client lost rows it was sent");
        assert_eq!(
            &rows[rows.len() - kept.len()..],
            kept.as_slice(),
            "the client's rows differ from the snapshot's"
        );
        let ids: Vec<u64> = kept.iter().map(|row| row["id"].as_u64().unwrap()).collect();
        assert_eq!(
            ids,
            ((total - ids.len() as u64 + 1)..=total).collect::<Vec<_>>()
        );
        for row in kept {
            match row["event"].as_str() {
                Some("narration") => assert_eq!(row["data"]["label"], "(U,priv)", "{row}"),
                Some("tool.finished") => assert_eq!(row["data"]["note"], row["data"]["call"]),
                other => panic!("a call left unfinished, or another row: {other:?} {row}"),
            }
        }
    }
}

/// A host's bridge answers no question of a session until it is told who can. A session it never
/// said anything about, whether it was opened or asked about first, is not answerable, and the
/// stdio bridge's sessions are answerable by anyone as before.
#[test]
fn a_bridge_that_refuses_until_set_starts_every_session_unanswerable() {
    let directory = tempfile::tempdir().unwrap();
    let (mut host, _) = a_bridge();
    host = host.refusing_questions_until_set();
    let (mut stdio, _) = a_bridge();
    let held = open(&mut host, directory.path(), true, None);
    let free = open(&mut stdio, directory.path(), true, None);

    for kind in [Kind::Write, Kind::Run, Kind::Output] {
        assert!(!host.answerers_of(&held).can_answer(kind), "{kind:?}");
        assert!(stdio.answerers_of(&free).can_answer(kind), "{kind:?}");
    }
    host.set_answerable(&held, &[Kind::Write]).unwrap();
    assert!(host.answerers_of(&held).can_answer(Kind::Write));
    assert!(!host.answerers_of(&held).can_answer(Kind::Run));
}

/// A hand-over that fails writes nothing and leaves the kinds the clients already there can answer,
/// without those of the client that was not added.
#[test]
fn a_hand_over_that_fails_sends_nothing_and_leaves_who_can_answer_as_it_was() {
    let directory = tempfile::tempdir().unwrap();
    let (mut bridge, said) = a_bridge();
    let handle = open(&mut bridge, directory.path(), true, None);
    bridge.emitter.start_view(&handle, true).unwrap();
    bridge.set_answerable(&handle, &[Kind::Run]).unwrap();
    let before = names(&said).len();

    let failed = bridge
        .attach_view(&handle, &[Kind::Write, Kind::Run], &[Kind::Run], || {
            Err(Failure::bad_request("the owners cannot be written"))
        })
        .expect_err("the hand-over failed");

    assert_eq!(failed.code, ErrorCode::BadRequest);
    assert_eq!(names(&said).len(), before, "something was sent");
    let answerers = bridge.answerers_of(&handle);
    assert!(!answerers.can_answer(Kind::Write));
    assert!(
        answerers.can_answer(Kind::Run),
        "the clients already there lost their answers"
    );
}

/// A question asked while a join was widening who can answer, of a kind only the joining client
/// could answer, is refused when the join fails, and is not left waiting for a client that is not
/// there.
#[test]
fn a_hand_over_that_fails_refuses_a_question_only_the_joining_client_could_answer() {
    let directory = tempfile::tempdir().unwrap();
    let (mut bridge, _) = a_bridge();
    let (running, receiver) = waiting_on_a_write(3);
    let pending = Arc::clone(&running.pending);
    *pending.lock().unwrap() = None;
    let handle = open(&mut bridge, directory.path(), true, Some(running));
    bridge.emitter.start_view(&handle, true).unwrap();
    bridge.set_answerable(&handle, &[Kind::Run]).unwrap();

    let asked = Arc::clone(&pending);
    bridge
        .attach_view(
            &handle,
            &[Kind::Write, Kind::Run],
            &[Kind::Run],
            move || {
                *asked.lock().unwrap() = Some(Question {
                    id: 3,
                    kind: Kind::Write,
                    local_only: false,
                });
                Err(Failure::bad_request("the owners cannot be written"))
            },
        )
        .expect_err("the hand-over failed");

    let refusal = receiver.try_recv().expect("the question was refused");
    assert!(
        matches!(
            refusal,
            Reply::Write(WriteDecision {
                decision: Decision::Reject,
                ..
            })
        ),
        "{refusal:?}"
    );
    assert!(pending.lock().unwrap().is_none());
}

/// A device's reply to a question a device is not offered is refused with `not_allowed` by the
/// bridge itself, whatever the host has recorded, and the question stays waiting for an answer
/// from the computer, which applies. A device's reply to a question any connection may answer
/// applies.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_devices_reply_to_a_question_it_is_not_offered_is_refused_by_the_bridge() {
    for local_only in [true, false] {
        let directory = tempfile::tempdir().unwrap();
        let (mut bridge, _) = a_bridge();
        let (running, receiver) = waiting_on_a_write(3);
        if let Some(question) = running.pending.lock().unwrap().as_mut() {
            question.local_only = local_only;
        }
        let pending = Arc::clone(&running.pending);
        let handle = open(&mut bridge, directory.path(), true, Some(running));
        bridge.emitter.start_view(&handle, true).unwrap();
        let line = json!({"id": 1, "method": "confirm.reply", "params": {
            "session": handle, "request": 3, "decision": "approve"}})
        .to_string();
        let reply = Request::parse(&line).unwrap();

        let from_device = bridge.dispatch_as_device("phone", &reply);

        if local_only {
            let refused = from_device.expect_err("the device answered");
            assert_eq!(refused.code, ErrorCode::NotAllowed);
            assert!(receiver.try_recv().is_err(), "the answer reached the turn");
            assert!(
                pending.lock().unwrap().is_some(),
                "the question was consumed"
            );
            bridge
                .dispatch_as("window", &reply)
                .expect("the computer's answer");
        } else {
            from_device.expect("the device's answer");
        }
        assert!(matches!(
            receiver.try_recv(),
            Ok(Reply::Write(WriteDecision {
                decision: Decision::Approve,
                ..
            }))
        ));
    }
}

/// Decision 17: a device's yes to the startup question trusts its session alone and is never kept,
/// though the question offered to keep it, while the same yes from a client that is not a device is
/// kept where it was offered. The fault it rejects is a device's yes written to the record a later
/// session honours.
#[test]
fn a_devices_trust_yes_is_not_kept_where_a_clients_is() {
    for from_a_device in [true, false] {
        let made = tempfile::tempdir().unwrap();
        let project = made.path().join("project");
        let home = made.path().join("home");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::create_dir_all(&home).unwrap();
        let identity = trusted::Identity::of(&project).unwrap();
        let store = trusted::Store::new(&home, &project);
        let record = store.path().to_path_buf();
        let (mut bridge, _) = a_bridge();
        let handle = bridge.mint(Open::opened(
            project.clone(),
            State::fresh(TrustStore::new(&project)),
            false,
            Some((store, identity)),
            false,
        ));
        let line = json!({"id": 1, "method": "trust.reply", "params": {
            "session": handle, "trusted": true}})
        .to_string();
        let reply = Request::parse(&line).unwrap();
        let answered = if from_a_device {
            bridge.dispatch_as_device("phone", &reply)
        } else {
            bridge.dispatch_as("window", &reply)
        }
        .unwrap();

        assert_eq!(answered["trusted"], true);
        if from_a_device {
            assert!(answered["kept"].is_null(), "{answered}");
            assert!(!record.exists(), "a device's yes was written");
        } else {
            assert_eq!(answered["kept"], true, "{answered}");
            assert!(record.exists(), "a client's yes was not written");
        }
    }
}
