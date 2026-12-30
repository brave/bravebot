// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! The client against bridges written as transports, including ones that answer from inside the
//! write, and its limits and deadlines.

#![expect(
    clippy::panic,
    clippy::expect_used,
    reason = "a test fails by panicking"
)]
#![expect(
    clippy::needless_pass_by_value,
    reason = "the helpers take a fresh JSON value each call"
)]

use std::future::Future;
use std::pin::pin;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::task::{Context, Poll, Waker};
use std::time::Duration;

use serde_json::{Value, json};

use crate::client::{Client, Deadlines, Options, Session, Timer, Transport, Workspace};
use crate::error::{ClientError, Outcome};
use crate::scenarios::{Recorder, contract_capability};
use crate::view::EndReason;

/// Poll a future the client settles as it reads, and say whether it is done.
fn now<F: Future>(future: F) -> Option<F::Output> {
    let mut future = pin!(future);
    match future
        .as_mut()
        .poll(&mut Context::from_waker(Waker::noop()))
    {
        Poll::Ready(value) => Some(value),
        Poll::Pending => None,
    }
}

fn work() -> Vec<Workspace> {
    vec![Workspace {
        id: "work".into(),
        name: "Work".into(),
        directory: "/work".into(),
    }]
}

fn line(value: Value) -> Vec<u8> {
    let mut text = value.to_string();
    text.push('\n');
    text.into_bytes()
}

/// A bridge for session `s1` that numbers rows and updates as the Rust view does, keeps its most
/// recent `retainedRows`, and answers `session.view.resync` with a snapshot of them from inside
/// the write. Updates with a sequence in `drop` are not sent, as a missed line would not be.
struct Bridge {
    client: Mutex<Weak<ClientCell>>,
    /// Panic on the next resync written, as a transport across a binding might.
    panic_on_resync: AtomicBool,
    drop: Vec<u64>,
    capability: Value,
    rows: Mutex<Vec<Value>>,
    sequence: AtomicUsize,
    sent: Mutex<Vec<String>>,
}

struct ClientCell(Client);

impl Bridge {
    fn new(capability: Value, drop: Vec<u64>) -> Arc<Self> {
        Arc::new(Self {
            client: Mutex::new(Weak::new()),
            panic_on_resync: AtomicBool::new(false),
            drop,
            capability,
            rows: Mutex::new(Vec::new()),
            sequence: AtomicUsize::new(0),
            sent: Mutex::new(Vec::new()),
        })
    }

    fn client(&self) -> Client {
        self.client
            .lock()
            .unwrap()
            .upgrade()
            .expect("the client")
            .0
            .clone()
    }

    fn state(&self, rows: Vec<Value>) -> Value {
        json!({"sequence": self.sequence.load(Ordering::SeqCst), "turn": 1, "target": 1, "status": "running", "pending": null, "rows": rows})
    }

    /// Add a row, or change row `changing`, and send the update unless it is a dropped one.
    fn emit(&self, changing: Option<usize>) {
        let sequence = self.sequence.fetch_add(1, Ordering::SeqCst) as u64 + 1;
        let row = {
            let mut rows = self.rows.lock().unwrap();
            match changing {
                None => {
                    let id = rows.len() + 1;
                    rows.push(json!({"id": id, "turn": 1, "kind": "narration", "event": null, "data": format!("row {id}"), "resolved": false}));
                    rows[id - 1].clone()
                }
                Some(at) => {
                    rows[at - 1]["data"] = json!(format!("changed {at}"));
                    rows[at - 1].clone()
                }
            }
        };
        if !self.drop.contains(&sequence) {
            self.client().receive(&line(json!({"event": "session.view.update", "session": "s1", "data": self.state(vec![row])})));
        }
    }
}

impl Transport for Bridge {
    /// A bridge written as a transport holds no connection to close.
    fn close(&self) {}

    fn write_line(&self, text: &str) -> Result<(), String> {
        let request: Value = serde_json::from_str(text).unwrap();
        let method = request["method"].as_str().unwrap().to_owned();
        self.sent.lock().unwrap().push(method.clone());
        if method == "session.view.resync" && self.panic_on_resync.swap(false, Ordering::SeqCst) {
            panic!("the transport failed");
        }
        let client = self.client();
        let mut ok = json!({});
        match method.as_str() {
            "agent.info" => ok = json!({"capabilities": {"sessionView": self.capability}}),
            "session.new" => ok = json!({"session": "s1"}),
            "session.view.start" => {
                let initial = json!({"sequence": 0, "turn": 0, "target": 0, "status": "idle", "pending": null, "rows": []});
                client.receive(&line(
                    json!({"event": "session.view.initial", "session": "s1", "data": initial}),
                ));
            }
            "session.view.resync" => {
                let retained =
                    usize::try_from(self.capability["retainedRows"].as_u64().unwrap()).unwrap();
                let rows = self.rows.lock().unwrap().clone();
                let kept = rows[rows.len().saturating_sub(retained)..].to_vec();
                let omitted = rows.len() - kept.len();
                let mut snapshot = self.state(kept);
                snapshot["omitted"] = json!(omitted);
                client.receive(&line(
                    json!({"event": "session.view.snapshot", "session": "s1", "data": snapshot}),
                ));
            }
            _ => {}
        }
        client.receive(&line(json!({"id": request["id"], "ok": ok})));
        Ok(())
    }
}

fn open(bridge: &Arc<Bridge>) -> (Arc<ClientCell>, Session) {
    let cell = Arc::new(ClientCell(Client::new(
        bridge.clone(),
        Options {
            workspaces: work(),
            ..Options::default()
        },
    )));
    *bridge.client.lock().unwrap() = Arc::downgrade(&cell);
    let session = now(cell.0.create_session("work"))
        .expect("the bridge answers from inside its write")
        .unwrap();
    (cell, session)
}

/// RPCVIEW-9: a client that applies the updates after a snapshot holds what a later snapshot
/// holds, and asks for one snapshot per missed update. The bridge answers from inside its write,
/// so the client reads the snapshot while it is still handling the update that found the gap.
#[test]
fn a_missed_update_is_recovered_and_the_updates_after_it_leave_what_a_later_snapshot_holds() {
    let bridge = Bridge::new(contract_capability(), vec![150]);
    let (_client, session) = open(&bridge);
    for n in 0..400 {
        let changing = (n % 3 == 2).then(|| bridge.rows.lock().unwrap().len() - 1);
        bridge.emit(changing);
    }
    let resyncs = bridge
        .sent
        .lock()
        .unwrap()
        .iter()
        .filter(|method| *method == "session.view.resync")
        .count();
    assert_eq!(resyncs, 1);
    let view = session.view().unwrap();
    assert_eq!(view.ended, None);
    let rows = bridge.rows.lock().unwrap();
    let retained =
        usize::try_from(contract_capability()["retainedRows"].as_u64().unwrap()).unwrap();
    let held: Vec<Value> = view
        .rows
        .iter()
        .map(|row| serde_json::to_value(&**row).unwrap())
        .collect();
    assert_eq!(held, rows[rows.len() - retained..].to_vec());
    assert_eq!(
        usize::try_from(view.omitted).unwrap(),
        rows.len() - retained
    );
    assert_eq!(view.sequence, 400);
}

/// A runtime from before snapshots offers none, so a gap ends the view and nothing is asked for.
#[test]
fn a_runtime_from_before_snapshots_ends_the_view_at_a_gap_without_asking_for_one() {
    let mut older = contract_capability();
    let fields = older.as_object_mut().unwrap();
    fields.remove("resync");
    fields.remove("retainedRows");
    fields.insert("reconnect".into(), json!(false));
    let bridge = Bridge::new(older, vec![2]);
    let (_client, session) = open(&bridge);
    for _ in 0..3 {
        bridge.emit(None);
    }
    assert_eq!(
        session.view().unwrap().ended.as_ref().map(|end| end.reason),
        Some(EndReason::SequenceGap)
    );
    assert!(
        !bridge
            .sent
            .lock()
            .unwrap()
            .iter()
            .any(|method| method == "session.view.resync")
    );
}

/// A listener is called with the client's state let go of, so it may read the view and act.
#[test]
fn a_listener_may_read_the_view_while_it_is_told_of_a_change() {
    let bridge = Bridge::new(contract_capability(), vec![]);
    let (_client, session) = open(&bridge);
    let seen = Arc::new(Mutex::new(Vec::new()));
    let (reader, record) = (session.clone(), seen.clone());
    session.subscribe(move |view| {
        let current = reader.view().map(|current| current.sequence);
        // Subscribing takes the client's own state, so this would never return if the listener
        // were called with that state held.
        let number = reader.subscribe(|_| {});
        reader.unsubscribe(number);
        record
            .lock()
            .unwrap()
            .push((view.sequence, current, reader.devices().len()));
    });
    bridge.emit(None);
    bridge.emit(None);
    assert_eq!(
        *seen.lock().unwrap(),
        vec![(1, Some(1), 0), (2, Some(2), 0)]
    );
}

fn recorded() -> (Arc<Recorder>, Client) {
    let recorder = Arc::new(Recorder::default());
    let client = Client::new(
        recorder.clone(),
        Options {
            workspaces: work(),
            ..Options::default()
        },
    );
    (recorder, client)
}

fn answer(client: &Client, recorder: &Recorder, at: usize, ok: Value) {
    let id = recorder.lines.lock().unwrap()[at]["id"].clone();
    client.receive(&line(json!({"id": id, "ok": ok})));
}

#[test]
fn responses_are_matched_by_id_not_by_the_order_requests_were_made() {
    let (recorder, client) = recorded();
    let mut first = Box::pin(client.raw("first", json!({})));
    let mut second = Box::pin(client.raw("second", json!({})));
    assert!(now(first.as_mut()).is_none() && now(second.as_mut()).is_none());
    answer(&client, &recorder, 1, json!("for second"));
    answer(&client, &recorder, 0, json!("for first"));
    assert_eq!(now(first).unwrap().unwrap(), json!("for first"));
    assert_eq!(now(second).unwrap().unwrap(), json!("for second"));
}

#[test]
fn unreadable_lines_and_unmatched_responses_are_reported_without_their_text_and_do_not_disturb_later_ones()
 {
    let recorder = Arc::new(Recorder::default());
    let reports = Arc::new(Mutex::new(Vec::<String>::new()));
    let hook = reports.clone();
    let options = Options {
        on_diagnostic: Some(Arc::new(move |message| {
            hook.lock().unwrap().push(message.to_owned())
        })),
        ..Options::default()
    };
    let client = Client::new(recorder.clone(), options);
    let mut pending = Box::pin(client.raw("agent.info", json!({})));
    assert!(now(pending.as_mut()).is_none());
    client.receive(b"secret prompt text\n{\"id\": 999, \"ok\": 1}\n\xff\xfe\n");
    answer(&client, &recorder, 0, json!("fine"));
    assert_eq!(now(pending).unwrap().unwrap(), json!("fine"));
    let reports = reports.lock().unwrap();
    assert_eq!(reports.len(), 3, "{reports:?}");
    assert!(
        reports.iter().all(|report| !report.contains("secret")),
        "a report echoed the line: {reports:?}"
    );
}

#[test]
fn ending_the_connection_fails_every_request_in_flight_and_refuses_new_ones() {
    let recorder = Arc::new(Recorder::default());
    let closed = Arc::new(Mutex::new(Vec::<String>::new()));
    let hook = closed.clone();
    let client = Client::new(
        recorder,
        Options {
            on_closed: Some(Arc::new(move |detail| {
                hook.lock().unwrap().push(detail.to_owned())
            })),
            ..Options::default()
        },
    );
    let mut one = Box::pin(client.raw("a", json!({})));
    assert!(now(one.as_mut()).is_none());
    client.transport_closed("eof");
    assert!(matches!(
        now(one),
        Some(Err(ClientError::ConnectionLost { .. }))
    ));
    assert!(matches!(
        now(client.raw("c", json!({}))),
        Some(Err(ClientError::ConnectionLost { .. }))
    ));
    client.transport_closed("again");
    assert_eq!(*closed.lock().unwrap(), vec!["eof".to_owned()]);
}

struct Broken;

impl Transport for Broken {
    /// A bridge written as a transport holds no connection to close.
    fn close(&self) {}

    fn write_line(&self, _: &str) -> Result<(), String> {
        Err("broken pipe".into())
    }
}

#[test]
fn a_failed_write_fails_that_request_alone_with_an_unknown_outcome() {
    let client = Client::new(Arc::new(Broken), Options::default());
    let Some(Err(ClientError::Rpc { code, outcome, .. })) = now(client.raw("a", json!({}))) else {
        panic!("a failed write did not fail its request");
    };
    assert_eq!((code.as_str(), outcome), ("write_failed", Outcome::Unknown));
    assert!(!client.closed());
}

#[test]
fn an_unterminated_flood_ends_the_connection() {
    let (_recorder, client) = recorded();
    let mut pending = Box::pin(client.raw("a", json!({})));
    assert!(now(pending.as_mut()).is_none());
    client.receive(&vec![b'x'; 17 * 1024 * 1024]);
    assert!(matches!(
        now(pending),
        Some(Err(ClientError::ConnectionLost { .. }))
    ));
}

#[test]
fn a_request_past_the_size_limit_or_the_waiting_limit_is_refused_without_sending() {
    let (recorder, client) = recorded();
    let long = "x".repeat(crate::client::MAX_REQUEST);
    let Some(Err(ClientError::Rpc { code, outcome, .. })) =
        now(client.raw("a", json!({ "text": long })))
    else {
        panic!("an oversized request was sent");
    };
    assert_eq!((code.as_str(), outcome), ("frame_limit", Outcome::Rejected));
    let mut held: Vec<_> = (0..crate::client::MAX_PENDING)
        .map(|_| Box::pin(client.raw("wait", json!({}))))
        .collect();
    for pending in &mut held {
        assert!(now(pending.as_mut()).is_none());
    }
    let Some(Err(ClientError::Rpc { code, .. })) = now(client.raw("one more", json!({}))) else {
        panic!("a request past the waiting limit was sent");
    };
    assert_eq!(code, "request_limit");
    // With both limits passed, the size is the one reported, as the TypeScript client reports it.
    let long = "x".repeat(crate::client::MAX_REQUEST);
    let Some(Err(ClientError::Rpc { code, .. })) = now(client.raw("long", json!({ "text": long })))
    else {
        panic!("an oversized request past the waiting limit was sent");
    };
    assert_eq!(code, "frame_limit");
    assert_eq!(
        recorder.lines.lock().unwrap().len(),
        crate::client::MAX_PENDING
    );
}

/// A timer whose deadlines fire when the test says, with the ones still set counted.
type Fire = Box<dyn FnOnce() + Send>;

#[derive(Default)]
struct Clock {
    set: Mutex<Vec<(usize, Fire)>>,
    next: AtomicUsize,
}

impl Clock {
    fn fire_all(&self) {
        let set = std::mem::take(&mut *self.set.lock().unwrap());
        for (_, fire) in set {
            fire();
        }
    }
}

impl Timer for Arc<Clock> {
    fn schedule(&self, _: Duration, fire: Box<dyn FnOnce() + Send>) -> Box<dyn FnOnce() + Send> {
        let number = self.next.fetch_add(1, Ordering::SeqCst);
        self.set.lock().unwrap().push((number, fire));
        let clock = self.clone();
        Box::new(move || {
            clock
                .set
                .lock()
                .unwrap()
                .retain(|(held, _)| *held != number)
        })
    }
}

/// Options whose deadlines `clock` runs.
fn client_options(clock: &Arc<Clock>) -> Options {
    let deadlines = Deadlines {
        after: Duration::from_secs(30),
        timer: Arc::new(clock.clone()),
    };
    Options {
        deadlines: Some(deadlines),
        ..Options::default()
    }
}

fn timed(transport: Arc<dyn Transport>) -> (Arc<Clock>, Client) {
    let clock = Arc::new(Clock::default());
    let deadlines = Deadlines {
        after: Duration::from_secs(30),
        timer: Arc::new(clock.clone()),
    };
    (
        clock.clone(),
        Client::new(
            transport,
            Options {
                deadlines: Some(deadlines),
                ..Options::default()
            },
        ),
    )
}

/// A transport that answers each request from inside the write, as a transport across a binding
/// can.
#[derive(Default)]
struct AnswersInTheWrite(Mutex<Weak<ClientCell>>);

impl Transport for AnswersInTheWrite {
    fn close(&self) {}

    fn write_line(&self, text: &str) -> Result<(), String> {
        let request: Value = serde_json::from_str(text).map_err(|error| error.to_string())?;
        let client = self.0.lock().unwrap().upgrade().map(|cell| cell.0.clone());
        if let Some(client) = client {
            client.receive(&line(json!({"id": request["id"], "ok": {}})));
        }
        Ok(())
    }
}

/// Every deadline a request sets is run or taken back by the time the request ends, however it
/// ends, so a platform that keeps a timer per deadline has none left over.
///
/// Rejects a client that leaves a deadline scheduled after an answer read inside the write, or
/// after the connection ended: each would keep a timer, and the memory behind it, for as long as
/// the deadline's period.
#[test]
fn a_deadline_is_run_or_taken_back_when_its_request_ends_however_it_ends() {
    let answering = Arc::new(AnswersInTheWrite::default());
    let (clock, client) = timed(answering.clone());
    let cell = Arc::new(ClientCell(client.clone()));
    *answering.0.lock().unwrap() = Arc::downgrade(&cell);
    assert!(matches!(
        now(client.raw("answered", json!({}))),
        Some(Ok(_))
    ));
    assert!(
        clock.set.lock().unwrap().is_empty(),
        "an answer read inside the write left its deadline"
    );

    let recorder = Arc::new(Recorder::default());
    let (clock, client) = timed(recorder.clone());
    let mut waiting = Box::pin(client.raw("ended", json!({})));
    assert!(now(waiting.as_mut()).is_none());
    assert_eq!(clock.set.lock().unwrap().len(), 1);
    // `disconnect` only asks the transport to close, and the end reaches the client as any end does.
    client.disconnect();
    client.transport_closed("the host went");
    assert!(matches!(
        now(waiting),
        Some(Err(ClientError::ConnectionLost { .. }))
    ));
    assert!(
        clock.set.lock().unwrap().is_empty(),
        "the end of the connection left a deadline"
    );
}

#[test]
fn a_request_with_no_answer_within_its_deadline_ends_the_connection_and_an_answered_one_leaves_none()
 {
    let recorder = Arc::new(Recorder::default());
    let (clock, client) = timed(recorder.clone());
    assert!(now(client.raw("answered", json!({}))).is_none());
    answer(&client, &recorder, 0, json!({}));
    assert!(
        clock.set.lock().unwrap().is_empty(),
        "an answered request kept its deadline"
    );
    let mut silent = Box::pin(client.raw("silent", json!({})));
    assert!(now(silent.as_mut()).is_none());
    clock.fire_all();
    let Some(Err(ClientError::ConnectionLost { detail })) = now(silent) else {
        panic!("a request past its deadline was not failed");
    };
    assert!(detail.contains("silent had no answer"), "{detail}");
    assert!(client.closed());
}

struct Flaky(AtomicBool);

impl Transport for Flaky {
    /// A bridge written as a transport holds no connection to close.
    fn close(&self) {}

    fn write_line(&self, _: &str) -> Result<(), String> {
        if self.0.swap(false, Ordering::SeqCst) {
            Err("broken pipe".into())
        } else {
            Ok(())
        }
    }
}

#[test]
fn a_request_whose_write_failed_leaves_no_deadline_behind_to_close_the_connection_later() {
    let (clock, client) = timed(Arc::new(Flaky(AtomicBool::new(true))));
    assert!(matches!(
        now(client.raw("a", json!({}))),
        Some(Err(ClientError::Rpc { .. }))
    ));
    assert!(now(client.raw("b", json!({}))).is_none());
    assert_eq!(
        clock.set.lock().unwrap().len(),
        1,
        "only the live request has a deadline"
    );
    assert!(!client.closed());
}

/// Unparks the thread that waits on it, and counts how often it is woken.
struct Unpark(std::thread::Thread, AtomicUsize);

impl std::task::Wake for Unpark {
    fn wake(self: Arc<Self>) {
        self.1.fetch_add(1, Ordering::SeqCst);
        self.0.unpark();
    }
}

/// The futures the client returns can move to another thread, which a platform's executor needs,
/// and one settles there when the answer is read on this one.
#[test]
fn the_operations_are_futures_another_thread_can_run() {
    fn sendable<T: Send>(_: &T) {}
    let (recorder, client) = recorded();
    sendable(&client.describe());
    sendable(&client.create_session("work"));
    sendable(&client.attach("s7"));
    sendable(&client.instance());
    let session = opened(&recorder, &client);
    sendable(&session.send("x"));
    sendable(&session.resend("m", "x"));
    sendable(&session.message_status("m"));
    sendable(&session.answer_trust(true, &[]));
    sendable(&session.decide(1, crate::client::Decision::Approve, &[]));
    sendable(&session.answer(1, &[]));
    sendable(&session.cancel(None));
    sendable(&session.close());

    let sending = session.clone();
    let (waiting, pending) = std::sync::mpsc::channel();
    let runner = std::thread::spawn(move || {
        let wakes = Arc::new(Unpark(std::thread::current(), AtomicUsize::new(0)));
        let waker = Waker::from(wakes.clone());
        let mut context = Context::from_waker(&waker);
        let mut send = pin!(sending.send("from another thread"));
        // The task is polled again only when it is woken, as an executor polls it, so an answer
        // that settles without waking it leaves this thread waiting until the test fails.
        if let Poll::Ready(result) = send.as_mut().poll(&mut context) {
            return (result, 0);
        }
        waiting.send(()).unwrap();
        while wakes.1.load(Ordering::SeqCst) == 0 {
            std::thread::park_timeout(Duration::from_secs(5));
            assert!(
                wakes.1.load(Ordering::SeqCst) > 0,
                "the answer was read and the task was never woken"
            );
        }
        match send.as_mut().poll(&mut context) {
            Poll::Ready(result) => (result, wakes.1.load(Ordering::SeqCst)),
            Poll::Pending => panic!("the task was woken before its answer was set"),
        }
    });
    // Answered once the task is waiting, so the answer has to wake it.
    pending
        .recv_timeout(Duration::from_secs(5))
        .expect("the send to be waiting for its answer");
    answer(&client, &recorder, 0, json!({"turn": 2, "target": 4}));
    let (sent, wakes) = runner.join().unwrap();
    let sent = sent.unwrap();
    assert_eq!(wakes, 1);
    assert_eq!((sent.turn, sent.target), (2, 4));
}

/// A listener that panics is reported, and what was queued with it goes ahead: here the resync
/// request written after the listener is told the view is waiting for a snapshot.
#[test]
fn a_listener_that_panics_is_reported_and_the_resync_queued_with_it_is_still_written() {
    let bridge = Bridge::new(contract_capability(), vec![2]);
    let reports = Arc::new(Mutex::new(Vec::<String>::new()));
    let hook = reports.clone();
    let options = Options {
        workspaces: work(),
        on_diagnostic: Some(Arc::new(move |message| {
            hook.lock().unwrap().push(message.to_owned())
        })),
        ..Options::default()
    };
    let cell = Arc::new(ClientCell(Client::new(bridge.clone(), options)));
    *bridge.client.lock().unwrap() = Arc::downgrade(&cell);
    let session = now(cell.0.create_session("work")).unwrap().unwrap();
    session.subscribe(|view| assert!(!view.resyncing, "a listener that fails on a resync"));
    for _ in 0..4 {
        bridge.emit(None);
    }
    assert!(
        bridge
            .sent
            .lock()
            .unwrap()
            .iter()
            .any(|method| method == "session.view.resync")
    );
    let view = session.view().unwrap();
    assert_eq!((view.sequence, view.ended.clone()), (4, None));
    assert!(
        reports
            .lock()
            .unwrap()
            .iter()
            .any(|report| report == "a view listener panicked")
    );
}

/// An open session against a recorder, with its view started, answered by hand.
fn opened(recorder: &Arc<Recorder>, client: &Client) -> Session {
    let mut creating = Box::pin(client.create_session("work"));
    assert!(now(creating.as_mut()).is_none());
    let targets = json!({"version": 1, "questionIds": "session", "cancel": "expected_target", "trust": "once"});
    let capabilities = json!({"sessionView": contract_capability(), "actionTargets": targets});
    answer(client, recorder, 0, json!({ "capabilities": capabilities }));
    assert!(now(creating.as_mut()).is_none());
    answer(client, recorder, 1, json!({"session": "s1"}));
    let initial = json!({"sequence": 0, "turn": 1, "target": 3, "status": "running", "pending": null, "rows": []});
    client.receive(&line(
        json!({"event": "session.view.initial", "session": "s1", "data": initial}),
    ));
    answer(client, recorder, 2, json!({"version": 1}));
    let session = now(creating).unwrap().unwrap();
    recorder.lines.lock().unwrap().clear();
    session
}

/// A caller can always stop work: a cancel and a close go out with every waiting place taken.
#[test]
fn a_cancel_and_a_close_are_sent_while_the_waiting_limit_is_reached() {
    let (recorder, client) = recorded();
    let session = opened(&recorder, &client);
    let mut held: Vec<_> = (0..crate::client::MAX_PENDING)
        .map(|_| Box::pin(client.raw("wait", json!({}))))
        .collect();
    for pending in &mut held {
        assert!(now(pending.as_mut()).is_none());
    }
    let refused = now(session.send("one more"));
    assert!(
        matches!(refused, Some(Err(ClientError::Rpc { ref code, .. })) if code == "request_limit"),
        "{refused:?}"
    );
    assert!(now(session.cancel(None)).is_none());
    assert!(now(session.close()).is_none());
    let lines = recorder.lines.lock().unwrap();
    let methods: Vec<&str> = lines[crate::client::MAX_PENDING..]
        .iter()
        .filter_map(|line| line["method"].as_str())
        .collect();
    assert_eq!(methods, ["turn.cancel", "session.close"]);
}

/// A caller that stops waiting for a join leaves nothing behind once the host refuses it, so a
/// later join is sent rather than refused as held.
#[test]
fn a_join_whose_caller_stopped_waiting_is_dropped_when_the_host_refuses_it() {
    let (recorder, client) = recorded();
    let _session = opened(&recorder, &client);
    let mut joining = Box::pin(client.attach("s7"));
    assert!(now(joining.as_mut()).is_none());
    drop(joining);
    let id = recorder.lines.lock().unwrap()[0]["id"].clone();
    client.receive(&line(
        json!({"id": id, "error": {"code": "not_allowed", "message": "no"}}),
    ));
    assert!(
        now(client.attach("s7")).is_none(),
        "the second join was refused as held"
    );
    assert_eq!(
        recorder.lines.lock().unwrap()[1]["method"],
        "session.attach"
    );
}

/// A caller that stops waiting for a new session still has its view started, and a session whose
/// view does not start is closed, so none is left open on the bridge.
#[test]
fn a_new_session_whose_caller_stopped_waiting_is_started_or_closed() {
    let (recorder, client) = recorded();
    let _session = opened(&recorder, &client);
    let mut creating = Box::pin(client.create_session("work"));
    assert!(now(creating.as_mut()).is_none());
    drop(creating);
    answer(&client, &recorder, 0, json!({"session": "s2"}));
    assert_eq!(
        recorder.lines.lock().unwrap()[1]["method"],
        "session.view.start"
    );
    answer(&client, &recorder, 1, json!({"version": 1}));
    let lines = recorder.lines.lock().unwrap();
    assert_eq!(lines[2]["method"], "session.close");
    assert_eq!(lines[2]["params"], json!({"session": "s2"}));
}

/// A join or a new session that succeeds after its caller stopped waiting is still held, and the
/// caller finds it among the client's sessions.
#[test]
fn a_session_whose_caller_stopped_waiting_and_that_opened_is_among_the_clients_sessions() {
    let (recorder, client) = recorded();
    let _session = opened(&recorder, &client);
    let mut joining = Box::pin(client.attach("s7"));
    assert!(now(joining.as_mut()).is_none());
    drop(joining);
    let listed: Vec<String> = client
        .sessions()
        .iter()
        .map(|session| session.id().to_owned())
        .collect();
    assert_eq!(listed, ["s1"], "a join waiting for its snapshot was listed");
    let snapshot = json!({"sequence": 4, "turn": 2, "target": 8, "status": "completed", "pending": null, "rows": [], "omitted": 3});
    client.receive(&line(
        json!({"event": "session.view.snapshot", "session": "s7", "data": snapshot}),
    ));
    answer(
        &client,
        &recorder,
        0,
        json!({"version": 1, "sequence": 4, "omitted": 3}),
    );
    let mut creating = Box::pin(client.create_session("work"));
    assert!(now(creating.as_mut()).is_none());
    drop(creating);
    answer(&client, &recorder, 1, json!({"session": "s2"}));
    let initial = json!({"sequence": 0, "turn": 0, "target": 0, "status": "idle", "pending": null, "rows": []});
    client.receive(&line(
        json!({"event": "session.view.initial", "session": "s2", "data": initial}),
    ));
    answer(&client, &recorder, 2, json!({"version": 1}));
    let mut held: Vec<(String, u64)> = client
        .sessions()
        .iter()
        .map(|session| (session.id().to_owned(), session.view().unwrap().sequence))
        .collect();
    held.sort();
    assert_eq!(
        held,
        [
            ("s1".to_owned(), 0),
            ("s2".to_owned(), 0),
            ("s7".to_owned(), 4)
        ]
    );
}

/// A resync refused before it is written ends the view, and the listener is told of that after it
/// is told the view is waiting, so the last view it holds is the one the client holds.
#[test]
fn a_resync_refused_before_it_is_written_is_the_last_view_a_listener_is_told_of() {
    let (recorder, client) = recorded();
    let _session = opened(&recorder, &client);
    // The attach line fits the request limit; the resync line, five bytes longer, does not.
    let attach_line = |id: &str| {
        json!({"id": 2, "method": "session.attach", "params": {"session": id}})
            .to_string()
            .len()
            + 1
    };
    let id = "s".repeat(crate::client::MAX_REQUEST - attach_line(""));
    assert_eq!(attach_line(&id), crate::client::MAX_REQUEST);
    let mut joining = Box::pin(client.attach(&id));
    assert!(now(joining.as_mut()).is_none());
    let snapshot = json!({"sequence": 1, "turn": 1, "target": 1, "status": "running", "pending": null, "rows": [], "omitted": 0});
    client.receive(&line(
        json!({"event": "session.view.snapshot", "session": id, "data": snapshot}),
    ));
    answer(
        &client,
        &recorder,
        0,
        json!({"version": 1, "sequence": 1, "omitted": 0}),
    );
    let session = now(joining).unwrap().unwrap();
    let told = Arc::new(Mutex::new(Vec::new()));
    let record = told.clone();
    session.subscribe(move |view| {
        record
            .lock()
            .unwrap()
            .push((view.resyncing, view.ended.as_ref().map(|end| end.reason)))
    });
    let gap = json!({"sequence": 3, "turn": 1, "target": 1, "status": "running", "pending": null, "rows": [], "omitted": 0});
    client.receive(&line(
        json!({"event": "session.view.update", "session": id, "data": gap}),
    ));
    assert_eq!(
        session.view().unwrap().ended.as_ref().map(|end| end.reason),
        Some(EndReason::SequenceGap)
    );
    assert_eq!(
        told.lock().unwrap().last(),
        Some(&(true, Some(EndReason::SequenceGap)))
    );
    assert_eq!(told.lock().unwrap().first(), Some(&(true, None)));
}

/// A listener is not told of a view that was replaced before its turn came, so a listener that
/// ends the connection while the first is told leaves the second holding the ended view.
#[test]
fn a_view_replaced_before_a_listener_is_told_of_it_is_not_told() {
    let bridge = Bridge::new(contract_capability(), vec![]);
    let (cell, session) = open(&bridge);
    let closer = cell.0.clone();
    session.subscribe(move |view| {
        if view.ended.is_none() {
            closer.transport_closed("the first listener ended it");
        }
    });
    let told = Arc::new(Mutex::new(Vec::new()));
    let record = told.clone();
    session.subscribe(move |view| {
        record
            .lock()
            .unwrap()
            .push(view.ended.as_ref().map(|end| end.reason))
    });
    bridge.emit(None);
    assert_eq!(*told.lock().unwrap(), vec![Some(EndReason::ConnectionLost)]);
}

/// A session's listeners are told of its views in the order they were set, one at a time: a view
/// another thread sets while a listener is busy is told after it, not beside it.
#[test]
fn a_view_another_thread_sets_while_a_listener_is_busy_is_told_after_it() {
    let bridge = Bridge::new(contract_capability(), vec![]);
    let (cell, session) = open(&bridge);
    let (busy, started) = std::sync::mpsc::channel();
    let (release, go) = std::sync::mpsc::channel::<()>();
    let go = Mutex::new(go);
    let told = Arc::new(Mutex::new(Vec::new()));
    let record = told.clone();
    session.subscribe(move |view| {
        if view.ended.is_none() {
            busy.send(()).unwrap();
            go.lock()
                .unwrap()
                .recv_timeout(Duration::from_secs(5))
                .unwrap();
        }
        record
            .lock()
            .unwrap()
            .push(view.ended.as_ref().map(|end| end.reason));
    });
    let reader = {
        let bridge = bridge.clone();
        std::thread::spawn(move || bridge.emit(None))
    };
    started.recv_timeout(Duration::from_secs(5)).unwrap();
    // The listener is busy with the live view on the reader's thread; this thread ends the
    // connection and returns without telling the listener itself.
    cell.0.transport_closed("ended on another thread");
    assert!(
        told.lock().unwrap().is_empty(),
        "a listener was told of a view while it was busy with another"
    );
    release.send(()).unwrap();
    reader.join().unwrap();
    assert_eq!(
        *told.lock().unwrap(),
        vec![None, Some(EndReason::ConnectionLost)]
    );
}

/// A request the connection's end failed before its line went out is not written.
#[test]
fn a_request_failed_by_the_connections_end_before_it_is_written_is_not_written() {
    let bridge = Bridge::new(contract_capability(), vec![2]);
    let (cell, session) = open(&bridge);
    let closer = cell.0.clone();
    session.subscribe(move |view| {
        if view.resyncing {
            closer.transport_closed("ended while the resync was queued");
        }
    });
    for _ in 0..3 {
        bridge.emit(None);
    }
    assert!(
        !bridge
            .sent
            .lock()
            .unwrap()
            .iter()
            .any(|method| method == "session.view.resync")
    );
    assert_eq!(
        session.view().unwrap().ended.as_ref().map(|end| end.reason),
        Some(EndReason::ConnectionLost)
    );
}

/// A timer that runs a deadline as it is set ends the connection before the line goes out.
struct AtOnce;

impl Timer for AtOnce {
    fn schedule(&self, _: Duration, fire: Box<dyn FnOnce() + Send>) -> Box<dyn FnOnce() + Send> {
        fire();
        Box::new(|| {})
    }
}

/// A request failed while its deadline was being set is not written.
#[test]
fn a_request_failed_while_its_deadline_is_set_is_not_written() {
    let recorder = Arc::new(Recorder::default());
    let deadlines = Deadlines {
        after: Duration::ZERO,
        timer: Arc::new(AtOnce),
    };
    let client = Client::new(
        recorder.clone(),
        Options {
            deadlines: Some(deadlines),
            ..Options::default()
        },
    );
    assert!(matches!(
        now(client.raw("a", json!({}))),
        Some(Err(ClientError::ConnectionLost { .. }))
    ));
    assert!(
        recorder.lines.lock().unwrap().is_empty(),
        "a request the connection's end failed was written"
    );
}

/// A transport that panics while lines are applied stops that read, and the lines read after it
/// are still applied.
#[test]
fn a_panic_while_lines_are_applied_leaves_later_reads_applied() {
    let bridge = Bridge::new(contract_capability(), vec![2]);
    let (_cell, session) = open(&bridge);
    bridge.emit(None);
    bridge.emit(None);
    bridge.panic_on_resync.store(true, Ordering::SeqCst);
    let unwound = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| bridge.emit(None)));
    assert!(unwound.is_err(), "the transport did not panic");
    assert!(session.view().unwrap().resyncing);
    // The next update finds the view waiting and leaves it; the read after it is applied.
    bridge.emit(None);
    let client = bridge.client();
    let snapshot = json!({"sequence": 4, "turn": 1, "target": 1, "status": "running", "pending": null, "rows": [], "omitted": 0});
    client.receive(&line(
        json!({"event": "session.view.snapshot", "session": "s1", "data": snapshot}),
    ));
    let view = session.view().unwrap();
    assert_eq!((view.sequence, view.resyncing), (4, false));
}

/// A read that arrives from another thread while lines are applied leaves its lines to that call,
/// which applies them after the ones before them.
#[test]
fn a_read_from_another_thread_while_lines_are_applied_is_applied_after_them() {
    let bridge = Bridge::new(contract_capability(), vec![]);
    let (cell, session) = open(&bridge);
    let (busy, started) = std::sync::mpsc::channel();
    let (release, go) = std::sync::mpsc::channel::<()>();
    let go = Mutex::new(go);
    let told = Arc::new(Mutex::new(Vec::new()));
    let record = told.clone();
    session.subscribe(move |view| {
        if view.sequence == 1 {
            busy.send(()).unwrap();
            go.lock()
                .unwrap()
                .recv_timeout(Duration::from_secs(5))
                .unwrap();
        }
        record.lock().unwrap().push(view.sequence);
    });
    let reader = {
        let bridge = bridge.clone();
        std::thread::spawn(move || bridge.emit(None))
    };
    started.recv_timeout(Duration::from_secs(5)).unwrap();
    let update = json!({"sequence": 2, "turn": 1, "target": 1, "status": "running", "pending": null, "rows": []});
    cell.0.receive(&line(
        json!({"event": "session.view.update", "session": "s1", "data": update}),
    ));
    assert_eq!(
        session.view().unwrap().sequence,
        1,
        "a read was applied beside the call applying lines"
    );
    release.send(()).unwrap();
    reader.join().unwrap();
    assert_eq!(session.view().unwrap().sequence, 2);
    assert_eq!(*told.lock().unwrap(), vec![1, 2]);
}

/// The end of the connection read on one thread while another applies lines waits behind the
/// lines read before it, so an answer read just before the end still settles its request.
#[test]
fn an_end_read_while_another_thread_applies_lines_waits_behind_the_lines_before_it() {
    let (recorder, client) = recorded();
    let session = opened(&recorder, &client);
    let (busy, started) = std::sync::mpsc::channel();
    let (release, go) = std::sync::mpsc::channel::<()>();
    let go = Mutex::new(go);
    session.subscribe(move |view| {
        if view.sequence == 1 && view.ended.is_none() {
            busy.send(()).unwrap();
            go.lock()
                .unwrap()
                .recv_timeout(Duration::from_secs(5))
                .unwrap();
        }
    });
    let mut sending = Box::pin(session.send("last words"));
    assert!(now(sending.as_mut()).is_none());
    let reader = {
        let client = client.clone();
        std::thread::spawn(move || {
            let update = json!({"sequence": 1, "turn": 1, "target": 3, "status": "running", "pending": null, "rows": []});
            client.receive(&line(
                json!({"event": "session.view.update", "session": "s1", "data": update}),
            ));
        })
    };
    started.recv_timeout(Duration::from_secs(5)).unwrap();
    answer(&client, &recorder, 0, json!({"turn": 2, "target": 4}));
    client.transport_closed("eof");
    release.send(()).unwrap();
    reader.join().unwrap();
    let sent = now(sending)
        .expect("the send settled")
        .expect("the send's answer was applied before the end");
    assert_eq!((sent.turn, sent.target), (2, 4));
    assert_eq!(
        session.view().unwrap().ended.as_ref().map(|end| end.reason),
        Some(EndReason::ConnectionLost)
    );
}

/// A transport that answers `session.view.start` inside the write and then reports the host hung up.
struct HangsUpAfterStart(Mutex<Weak<ClientCell>>, Mutex<Vec<String>>);

impl Transport for HangsUpAfterStart {
    /// A bridge written as a transport holds no connection to close.
    fn close(&self) {}

    fn write_line(&self, text: &str) -> Result<(), String> {
        let request: Value = serde_json::from_str(text).unwrap();
        self.1
            .lock()
            .unwrap()
            .push(request["method"].as_str().unwrap().to_owned());
        if request["method"] == "session.view.start" {
            let client = self.0.lock().unwrap().upgrade().unwrap().0.clone();
            let initial = json!({"sequence": 0, "turn": 0, "target": 0, "status": "idle", "pending": null, "rows": []});
            client.receive(&line(
                json!({"event": "session.view.initial", "session": "s1", "data": initial}),
            ));
            client.receive(&line(json!({"id": request["id"], "ok": {"version": 1}})));
            client.transport_closed("the host hung up");
        }
        Ok(())
    }
}

/// An end reported inside a write on the thread applying lines waits behind the lines that write
/// read, so the new session whose answer and view came before the end still starts.
#[test]
fn an_end_reported_inside_a_write_on_the_applying_thread_waits_behind_the_lines_it_read() {
    let transport = Arc::new(HangsUpAfterStart(
        Mutex::new(Weak::new()),
        Mutex::new(Vec::new()),
    ));
    let cell = Arc::new(ClientCell(Client::new(
        transport.clone(),
        Options {
            workspaces: work(),
            ..Options::default()
        },
    )));
    *transport.0.lock().unwrap() = Arc::downgrade(&cell);
    let client = cell.0.clone();
    let mut creating = Box::pin(client.create_session("work"));
    assert!(now(creating.as_mut()).is_none());
    client.receive(&line(
        json!({"id": 1, "ok": {"capabilities": {"sessionView": contract_capability()}}}),
    ));
    assert!(now(creating.as_mut()).is_none());
    // Read on this thread, so the view start is written while this thread applies lines.
    client.receive(&line(json!({"id": 2, "ok": {"session": "s1"}})));
    let session = now(creating)
        .expect("the creation settled")
        .expect("the answer and view read before the end were applied");
    let view = session.view().unwrap();
    assert_eq!(
        view.ended.as_ref().map(|end| end.reason),
        Some(EndReason::ConnectionLost)
    );
    assert!(client.closed());
}

/// A deadline that passes while its request's answer waits behind lines another thread applies
/// waits behind it too, and the answer settles the request.
#[test]
fn a_deadline_passed_while_its_answer_waits_to_be_applied_ends_nothing() {
    let recorder = Arc::new(Recorder::default());
    let clock = Arc::new(Clock::default());
    let client = Client::new(
        recorder.clone(),
        Options {
            workspaces: work(),
            ..client_options(&clock)
        },
    );
    let session = opened(&recorder, &client);
    let (busy, started) = std::sync::mpsc::channel();
    let (release, go) = std::sync::mpsc::channel::<()>();
    let go = Mutex::new(go);
    session.subscribe(move |view| {
        if view.sequence == 1 && view.ended.is_none() {
            busy.send(()).unwrap();
            go.lock()
                .unwrap()
                .recv_timeout(Duration::from_secs(5))
                .unwrap();
        }
    });
    let mut probing = Box::pin(client.raw("probe", json!({})));
    assert!(now(probing.as_mut()).is_none());
    let reader = {
        let client = client.clone();
        std::thread::spawn(move || {
            let update = json!({"sequence": 1, "turn": 1, "target": 3, "status": "running", "pending": null, "rows": []});
            client.receive(&line(
                json!({"event": "session.view.update", "session": "s1", "data": update}),
            ));
        })
    };
    started.recv_timeout(Duration::from_secs(5)).unwrap();
    answer(&client, &recorder, 0, json!("in time"));
    clock.fire_all();
    release.send(()).unwrap();
    reader.join().unwrap();
    assert_eq!(
        now(probing)
            .expect("the probe settled")
            .expect("the probe's answer was applied"),
        json!("in time")
    );
    assert!(
        !client.closed(),
        "a deadline whose answer had been read ended the connection"
    );
}

/// A deadline that passes with no line waiting ends the connection at once, even while the thread
/// applying lines is stuck in a listener.
#[test]
fn a_deadline_passed_with_no_line_waiting_ends_the_connection_while_the_applier_is_stuck() {
    let recorder = Arc::new(Recorder::default());
    let clock = Arc::new(Clock::default());
    let client = Client::new(
        recorder.clone(),
        Options {
            workspaces: work(),
            ..client_options(&clock)
        },
    );
    let session = opened(&recorder, &client);
    let (busy, started) = std::sync::mpsc::channel();
    let (release, go) = std::sync::mpsc::channel::<()>();
    let go = Mutex::new(go);
    session.subscribe(move |view| {
        if view.sequence == 1 && view.ended.is_none() {
            busy.send(()).unwrap();
            go.lock()
                .unwrap()
                .recv_timeout(Duration::from_secs(5))
                .unwrap();
        }
    });
    let mut probing = Box::pin(client.raw("probe", json!({})));
    assert!(now(probing.as_mut()).is_none());
    let reader = {
        let client = client.clone();
        std::thread::spawn(move || {
            let update = json!({"sequence": 1, "turn": 1, "target": 3, "status": "running", "pending": null, "rows": []});
            client.receive(&line(
                json!({"event": "session.view.update", "session": "s1", "data": update}),
            ));
        })
    };
    started.recv_timeout(Duration::from_secs(5)).unwrap();
    clock.fire_all();
    let closed = client.closed();
    release.send(()).unwrap();
    reader.join().unwrap();
    assert!(
        closed,
        "a deadline waited for a thread stuck with nothing left to apply"
    );
    assert!(matches!(
        now(probing),
        Some(Err(ClientError::ConnectionLost { .. }))
    ));
}

/// The devices watching a session are kept as the host last said, and a listener is told when
/// they change, with the view as it stands.
#[test]
fn a_listener_is_told_when_the_devices_watching_change() {
    let bridge = Bridge::new(contract_capability(), vec![]);
    let (cell, session) = open(&bridge);
    let told = Arc::new(Mutex::new(Vec::new()));
    let (record, reader) = (told.clone(), session.clone());
    session.subscribe(move |view| {
        record
            .lock()
            .unwrap()
            .push((view.sequence, reader.devices()))
    });
    let devices = json!({"event": "session.devices", "session": "s1", "data": {"devices": ["kitchen-phone", "tablet"]}});
    cell.0.receive(&line(devices));
    let names = vec!["kitchen-phone".to_owned(), "tablet".to_owned()];
    assert_eq!(session.devices(), names);
    assert_eq!(*told.lock().unwrap(), vec![(0, names)]);
}

/// A join the host refuses for a session the phone is stopped for, or one a grant for one turn
/// holds in, is told apart by the reason the host gives and not by its message, and nothing is
/// retried; a refusal with no reason a client reads stays the host's own error.
#[test]
fn a_refused_join_says_which_of_the_two_reasons_holds() {
    use crate::error::JoinRefusal;
    for (reason, expected) in [
        (
            Some("past_ceiling"),
            Some(JoinRefusal::StoppedUntilApproved),
        ),
        (
            Some("one_turn_grant"),
            Some(JoinRefusal::ClosedWhileAGrantHolds),
        ),
        (Some("something_new"), None),
        (None, None),
    ] {
        let (recorder, client) = recorded();
        let _session = opened(&recorder, &client);
        let mut joining = Box::pin(client.attach("s7"));
        assert!(now(joining.as_mut()).is_none());
        let mut error = json!({"code": "not_allowed", "message": "a message for a person"});
        if let Some(reason) = reason {
            error["reason"] = json!(reason);
        }
        let id = recorder.lines.lock().unwrap()[0]["id"].clone();
        client.receive(&line(json!({"id": id, "error": error})));
        let Some(Err(refused)) = now(joining) else {
            panic!("a refused join was joined");
        };
        match expected {
            Some(expected) => assert_eq!(
                refused,
                ClientError::JoinRefused {
                    reason: expected,
                    message: "a message for a person".into()
                }
            ),
            None => assert!(
                matches!(refused, ClientError::Rpc { ref code, .. } if code == "not_allowed"),
                "{refused:?}"
            ),
        }
        assert_eq!(
            recorder.lines.lock().unwrap().len(),
            1,
            "a refused join was tried again"
        );
    }
}

/// A stop the host tells is kept in the session's view, in the host's words for what went past, and
/// a listener is told. The host's view sent again, which it does when the person approves the
/// phone, ends the stop. A stop told before the view starts is kept for it, and one whose names
/// cannot be read still stops the phone and names nothing.
#[test]
fn a_stop_the_host_tells_is_kept_in_the_view_until_the_view_is_sent_again() {
    let bridge = Bridge::new(contract_capability(), vec![]);
    let (cell, session) = open(&bridge);
    let told = Arc::new(Mutex::new(Vec::new()));
    let record = told.clone();
    session.subscribe(move |view| record.lock().unwrap().push(view.stopped.clone()));
    assert_eq!(session.view().unwrap().stopped, None);
    let stop = |widened: Value| {
        line(json!({"event": "session.suspended", "session": "s1", "data": {"widened": widened}}))
    };
    cell.0
        .receive(&stop(json!(["the trusted paths", "the sandbox mode"])));
    let names = vec![
        "the trusted paths".to_owned(),
        "the sandbox mode".to_owned(),
    ];
    assert_eq!(session.view().unwrap().stopped, Some(names.clone()));
    assert_eq!(*told.lock().unwrap(), vec![Some(names.clone())]);

    let snapshot = json!({"sequence": 0, "turn": 0, "target": 0, "status": "idle", "pending": null, "rows": [], "omitted": 0});
    cell.0.receive(&line(
        json!({"event": "session.view.snapshot", "session": "s1", "data": snapshot}),
    ));
    assert_eq!(session.view().unwrap().stopped, None);
    assert_eq!(told.lock().unwrap().last(), Some(&None));

    cell.0.receive(&stop(json!("not a list")));
    assert_eq!(session.view().unwrap().stopped, Some(Vec::new()));
    cell.0.receive(&stop(json!(["a", 7, "b"])));
    assert_eq!(
        session.view().unwrap().stopped,
        Some(vec!["a".to_owned(), "b".to_owned()])
    );
}

/// A stop the host tells before the session's view has started is kept for the view, which starts
/// stopped.
#[test]
fn a_stop_told_before_the_view_starts_is_in_the_view_that_starts() {
    let (recorder, client) = recorded();
    let mut creating = Box::pin(client.create_session("work"));
    assert!(now(creating.as_mut()).is_none());
    let targets = json!({"version": 1, "questionIds": "session", "cancel": "expected_target", "trust": "once"});
    let capabilities = json!({"sessionView": contract_capability(), "actionTargets": targets});
    answer(
        &client,
        &recorder,
        0,
        json!({ "capabilities": capabilities }),
    );
    assert!(now(creating.as_mut()).is_none());
    answer(&client, &recorder, 1, json!({"session": "s1"}));
    client.receive(&line(
        json!({"event": "session.suspended", "session": "s1", "data": {"widened": ["the trusted paths"]}}),
    ));
    let initial = json!({"sequence": 0, "turn": 1, "target": 3, "status": "idle", "pending": null, "rows": []});
    client.receive(&line(
        json!({"event": "session.view.initial", "session": "s1", "data": initial}),
    ));
    answer(&client, &recorder, 2, json!({"version": 1}));
    let session = now(creating).unwrap().unwrap();
    assert_eq!(
        session.view().unwrap().stopped,
        Some(vec!["the trusted paths".to_owned()])
    );
}

/// A stop the host tells between the start of a join and its snapshot is in the view the snapshot
/// starts.
#[test]
fn a_stop_told_before_a_joins_snapshot_is_in_the_view_it_starts() {
    let (recorder, client) = recorded();
    let _session = opened(&recorder, &client);
    let mut joining = Box::pin(client.attach("s7"));
    assert!(now(joining.as_mut()).is_none());
    client.receive(&line(
        json!({"event": "session.suspended", "session": "s7", "data": {"widened": ["the trusted paths"]}}),
    ));
    let snapshot = json!({"sequence": 3, "turn": 1, "target": 1, "status": "idle", "pending": null, "rows": [], "omitted": 0});
    client.receive(&line(
        json!({"event": "session.view.snapshot", "session": "s7", "data": snapshot}),
    ));
    answer(&client, &recorder, 0, json!({"version": 1}));
    let Some(Ok(joined)) = now(joining) else {
        unreachable!("the join did not finish");
    };
    assert_eq!(
        joined.view().unwrap().stopped,
        Some(vec!["the trusted paths".to_owned()])
    );
}

/// A stop told while the view waits for a snapshot does not end the view when the host refuses the
/// resync, as it refuses every request of a stopped connection. The snapshot the host sends when the
/// person approves the phone replaces the view and ends the stop.
#[test]
fn a_stop_while_a_snapshot_is_awaited_is_not_ended_by_the_refused_resync() {
    let (recorder, client) = recorded();
    let session = opened(&recorder, &client);
    let skipped = json!({"sequence": 5, "turn": 1, "target": 3, "status": "running", "pending": null, "rows": []});
    client.receive(&line(
        json!({"event": "session.view.update", "session": "s1", "data": skipped}),
    ));
    assert!(session.view().unwrap().resyncing);
    assert_eq!(
        recorder.lines.lock().unwrap()[0]["method"],
        "session.view.resync"
    );
    client.receive(&line(
        json!({"event": "session.suspended", "session": "s1", "data": {"widened": ["the trusted paths"]}}),
    ));
    let id = recorder.lines.lock().unwrap()[0]["id"].clone();
    client.receive(&line(
        json!({"id": id, "error": {"code": "not_allowed", "message": "no", "reason": "past_ceiling"}}),
    ));
    let view = session.view().unwrap();
    assert!(
        view.ended.is_none(),
        "the refused resync ended a stopped view"
    );
    assert_eq!(view.stopped, Some(vec!["the trusted paths".to_owned()]));
    let snapshot = json!({"sequence": 5, "turn": 1, "target": 3, "status": "idle", "pending": null, "rows": [], "omitted": 0});
    client.receive(&line(
        json!({"event": "session.view.snapshot", "session": "s1", "data": snapshot}),
    ));
    let view = session.view().unwrap();
    assert!(view.stopped.is_none() && !view.resyncing && view.ended.is_none());
}

/// A refusal that gives a reason is told apart by it whichever request it answers, and a reason
/// the client does not read, or one on another code, is none.
#[test]
fn a_refusal_outside_a_join_says_why_by_its_reason() {
    use crate::error::RefusalReason;
    let refusal = |code: &str, reason: Option<&str>| ClientError::Rpc {
        code: code.to_owned(),
        message: "a message for a person".to_owned(),
        outcome: Outcome::Rejected,
        reason: reason.map(str::to_owned),
    };
    assert_eq!(
        refusal("not_allowed", Some("past_ceiling")).refusal_reason(),
        Some(RefusalReason::PastCeiling)
    );
    assert_eq!(
        refusal("not_allowed", Some("one_turn_grant")).refusal_reason(),
        Some(RefusalReason::OneTurnGrant)
    );
    assert_eq!(refusal("not_allowed", Some("new")).refusal_reason(), None);
    assert_eq!(refusal("not_allowed", None).refusal_reason(), None);
    assert_eq!(
        refusal("bad_request", Some("past_ceiling")).refusal_reason(),
        None
    );
    let join = |reason| ClientError::JoinRefused {
        reason,
        message: String::new(),
    };
    assert_eq!(
        join(crate::error::JoinRefusal::StoppedUntilApproved).refusal_reason(),
        Some(RefusalReason::PastCeiling)
    );
    assert_eq!(
        join(crate::error::JoinRefusal::ClosedWhileAGrantHolds).refusal_reason(),
        Some(RefusalReason::OneTurnGrant)
    );
}

#[cfg(feature = "link")]
/// A pairing and sends kept in memory, which can be told to fail.
#[derive(Default)]
pub(crate) struct Kept {
    pub(crate) record: Mutex<Option<crate::pairing::PairingRecord>>,
    pub(crate) sends: Mutex<Vec<crate::pairing::KeptSend>>,
    pub(crate) failing: AtomicBool,
    /// Panic on the next send kept, as a platform's storage across a binding might.
    pub(crate) panicking: AtomicBool,
    /// Panic when the kept sends are listed.
    pub(crate) panic_listing: AtomicBool,
}

#[cfg(feature = "link")]
impl crate::pairing::Storage for Kept {
    fn keep_pairing(&self, record: &crate::pairing::PairingRecord) -> Result<(), String> {
        if self.failing.load(Ordering::SeqCst) {
            return Err("the keychain is locked".into());
        }
        *self.record.lock().unwrap() = Some(record.clone());
        Ok(())
    }
    fn pairing(&self) -> Result<Option<crate::pairing::PairingRecord>, String> {
        Ok(self.record.lock().unwrap().clone())
    }
    fn keep_send(&self, send: &crate::pairing::KeptSend) -> Result<(), String> {
        if self.panicking.swap(false, Ordering::SeqCst) {
            panic!("the platform threw");
        }
        if self.failing.load(Ordering::SeqCst) {
            return Err("the keychain is locked".into());
        }
        let mut sends = self.sends.lock().unwrap();
        sends.retain(|kept| kept.message_id != send.message_id);
        sends.push(send.clone());
        Ok(())
    }
    fn forget_send(&self, message_id: &str) -> Result<(), String> {
        self.sends
            .lock()
            .unwrap()
            .retain(|kept| kept.message_id != message_id);
        Ok(())
    }
    fn kept_sends(&self) -> Result<Vec<crate::pairing::KeptSend>, String> {
        if self.panic_listing.load(Ordering::SeqCst) {
            panic!("the platform threw");
        }
        Ok(self.sends.lock().unwrap().clone())
    }
}

#[cfg(feature = "link")]
/// A phone's identity, made once for the tests that pair.
fn a_phone() -> &'static bravebot_listener::identity::Identity {
    static PHONE: std::sync::OnceLock<bravebot_listener::identity::Identity> =
        std::sync::OnceLock::new();
    PHONE.get_or_init(|| bravebot_listener::identity::Identity::generate("a-phone").unwrap())
}

#[cfg(feature = "link")]
/// A host's identity, made once for the tests that pair.
fn a_host() -> &'static bravebot_listener::identity::Identity {
    static HOST: std::sync::OnceLock<bravebot_listener::identity::Identity> =
        std::sync::OnceLock::new();
    HOST.get_or_init(|| bravebot_listener::identity::Identity::generate("bravebot-host").unwrap())
}

#[cfg(feature = "link")]
fn an_invitation() -> (crate::pairing::Invitation, std::net::SocketAddr) {
    let address: std::net::SocketAddr = "192.0.2.7:4711".parse().unwrap();
    let link = bravebot_listener::invitation::link(&a_host().key_hash(), &[address], &[6; 32]);
    (crate::pairing::read_invitation(&link).unwrap(), address)
}

#[cfg(feature = "link")]
fn a_request<'a>(
    invitation: &'a crate::pairing::Invitation,
    address: std::net::SocketAddr,
) -> crate::pairing::PairingRequest<'a> {
    crate::pairing::PairingRequest {
        invitation,
        address,
        exporter: [1; 32],
        phone_certificate: a_phone().certificate(),
        host_certificate: a_host().certificate(),
        label: Some("kitchen"),
        key_alias: "alias-1",
    }
}

#[cfg(feature = "link")]
/// Pairing is the connection's first line, `pair.begin` with the host's proof; the phone shows
/// the host's code at once, and keeps the record only once the host answers that it is paired.
#[test]
fn pairing_sends_the_proof_first_shows_the_code_and_keeps_the_record_once_paired() {
    use crate::pairing::Storage as _;
    let (recorder, client) = recorded();
    let kept = Arc::new(Kept::default());
    let (invitation, address) = an_invitation();
    let pairing = client
        .begin_pairing(&a_request(&invitation, address), kept.clone())
        .unwrap();
    assert_eq!(
        pairing.code(),
        bravebot_listener::pairing::confirmation_code(&[6; 32], &[1; 32], &a_phone().key_hash())
    );
    let sent = recorder.lines.lock().unwrap()[0].clone();
    assert_eq!(
        (sent["id"].clone(), sent["method"].clone()),
        (json!(1), json!("pair.begin"))
    );
    let proof =
        bravebot_listener::identity::unhex(sent["params"]["proof"].as_str().unwrap()).unwrap();
    assert!(bravebot_listener::pairing::proof_is_right(
        &[6; 32],
        &[1; 32],
        &a_phone().key_hash(),
        &proof
    ));
    assert_eq!(sent["params"]["label"], "kitchen");
    let mut paired = Box::pin(pairing.paired());
    assert!(now(paired.as_mut()).is_none());
    assert!(
        kept.pairing().unwrap().is_none(),
        "the record was kept before the host paired the phone"
    );
    client.receive(&line(json!({"id": 1, "ok": {"paired": true}})));
    let record = now(paired).unwrap().unwrap();
    assert_eq!(record.pin, a_host().key_hash());
    assert_eq!(kept.pairing().unwrap(), Some(record));
}

#[cfg(feature = "link")]
/// A pairing that is not the connection's first line is refused without sending, and one the host
/// ends, or answers in another shape, or whose record cannot be kept, keeps nothing.
#[test]
fn a_pairing_the_host_does_not_confirm_or_that_cannot_be_kept_keeps_nothing() {
    use crate::pairing::Storage as _;
    let (invitation, address) = an_invitation();
    let (recorder, client) = recorded();
    let kept = Arc::new(Kept::default());
    assert!(now(client.raw("agent.info", json!({}))).is_none());
    assert!(matches!(
        client.begin_pairing(&a_request(&invitation, address), kept.clone()),
        Err(ClientError::Unsupported(_))
    ));
    assert_eq!(recorder.lines.lock().unwrap().len(), 1);

    for answer in [
        None,
        Some(json!({"id": 1, "ok": {"paired": false}})),
        Some(json!({"id": 1, "ok": {"paired": true}})),
    ] {
        let (_recorder, client) = recorded();
        let kept = Arc::new(Kept::default());
        let storing = answer
            .as_ref()
            .is_some_and(|answer| answer["ok"]["paired"] == true);
        kept.failing.store(storing, Ordering::SeqCst);
        let pairing = client
            .begin_pairing(&a_request(&invitation, address), kept.clone())
            .unwrap();
        let mut paired = Box::pin(pairing.paired());
        assert!(now(paired.as_mut()).is_none());
        match answer {
            Some(answer) => client.receive(&line(answer)),
            None => client.transport_closed("the window ended"),
        }
        let failed = now(paired).unwrap().unwrap_err();
        assert!(
            kept.pairing().unwrap().is_none(),
            "{failed:?} kept a record"
        );
        if storing {
            assert!(matches!(failed, ClientError::Storage(_)), "{failed:?}");
        }
    }
}

/// The host's heartbeat is answered with a blank line, which reaches no service.
#[test]
fn a_heartbeat_is_answered_with_a_blank_line() {
    let (recorder, client) = recorded();
    client.receive(&line(json!({"event": "heartbeat", "data": {}})));
    assert_eq!(*recorder.lines.lock().unwrap(), vec![json!("")]);
}

/// Once the client has sent a request, it writes a blank line at every tick of its own timer,
/// whatever else it wrote, so the longest the host goes without a line from it is one tick, and it
/// stops once the connection ends. Before its first request it writes none, since the host reads a
/// connection's first line as a request to pair.
#[test]
fn the_phone_writes_a_blank_line_at_every_tick_once_it_has_sent_a_request() {
    let recorder = Arc::new(Recorder::default());
    let clock = Arc::new(Clock::default());
    let keepalive = crate::client::Keepalive {
        every: Duration::from_secs(10),
        timer: Arc::new(clock.clone()),
    };
    let client = Client::new(
        recorder.clone(),
        Options {
            keepalive: Some(keepalive),
            ..Options::default()
        },
    );
    clock.fire_all();
    assert!(
        recorder.lines.lock().unwrap().is_empty(),
        "a blank line went out before the first request"
    );
    assert!(now(client.raw("agent.info", json!({}))).is_none());
    for tick in 1..=3 {
        clock.fire_all();
        assert_eq!(
            recorder.lines.lock().unwrap().len(),
            1 + tick,
            "tick {tick} wrote no blank line"
        );
    }
    assert_eq!(recorder.lines.lock().unwrap()[3], json!(""));
    client.transport_closed("eof");
    clock.fire_all();
    assert_eq!(
        recorder.lines.lock().unwrap().len(),
        4,
        "a blank line was written after the end"
    );
    assert!(
        clock.set.lock().unwrap().is_empty(),
        "the timer was set again after the end"
    );
}

#[cfg(feature = "link")]
/// Pairing is refused once anything, a blank line included, has gone out on the connection, and
/// a client with a keepalive that waited past a tick before it paired still pairs.
#[test]
fn pairing_is_refused_after_any_line_and_a_keepalive_does_not_get_in_first() {
    let (invitation, address) = an_invitation();
    let (recorder, client) = recorded();
    client.receive(&line(json!({"event": "heartbeat", "data": {}})));
    assert_eq!(recorder.lines.lock().unwrap().len(), 1);
    let refused = client.begin_pairing(&a_request(&invitation, address), Arc::new(Kept::default()));
    assert!(
        matches!(refused, Err(ClientError::Unsupported(_))),
        "a pairing went out after a blank line"
    );
    let (_recorder, ended) = recorded();
    ended.transport_closed("eof");
    let lost = ended.begin_pairing(&a_request(&invitation, address), Arc::new(Kept::default()));
    assert!(
        matches!(lost, Err(ClientError::ConnectionLost { .. })),
        "{:?}",
        lost.err()
    );

    let recorder = Arc::new(Recorder::default());
    let clock = Arc::new(Clock::default());
    let keepalive = crate::client::Keepalive {
        every: Duration::from_secs(10),
        timer: Arc::new(clock.clone()),
    };
    let client = Client::new(
        recorder.clone(),
        Options {
            keepalive: Some(keepalive),
            ..Options::default()
        },
    );
    clock.fire_all();
    clock.fire_all();
    assert!(
        client
            .begin_pairing(&a_request(&invitation, address), Arc::new(Kept::default()))
            .is_ok()
    );
    assert_eq!(recorder.lines.lock().unwrap()[0]["method"], "pair.begin");
}

#[cfg(feature = "link")]
/// A storage that panics fails the pairing rather than leaving it waiting.
#[test]
fn a_storage_that_panics_fails_the_pairing() {
    struct Panics;
    impl crate::pairing::Storage for Panics {
        fn keep_pairing(&self, _: &crate::pairing::PairingRecord) -> Result<(), String> {
            panic!("the platform threw");
        }
        fn pairing(&self) -> Result<Option<crate::pairing::PairingRecord>, String> {
            Ok(None)
        }
        fn keep_send(&self, _: &crate::pairing::KeptSend) -> Result<(), String> {
            Ok(())
        }
        fn forget_send(&self, _: &str) -> Result<(), String> {
            Ok(())
        }
        fn kept_sends(&self) -> Result<Vec<crate::pairing::KeptSend>, String> {
            Ok(Vec::new())
        }
    }
    let (invitation, address) = an_invitation();
    let (_recorder, client) = recorded();
    let pairing = client
        .begin_pairing(&a_request(&invitation, address), Arc::new(Panics))
        .unwrap();
    let mut paired = Box::pin(pairing.paired());
    assert!(now(paired.as_mut()).is_none());
    client.receive(&line(json!({"id": 1, "ok": {"paired": true}})));
    assert!(matches!(now(paired), Some(Err(ClientError::Storage(_)))));
}

#[cfg(feature = "link")]
/// A new pairing drops the sends kept for the host before it, which it cannot settle.
#[test]
fn a_new_pairing_drops_the_sends_kept_for_the_host_before_it() {
    let (invitation, address) = an_invitation();
    let (_recorder, client) = recorded();
    let storage = Arc::new(Kept::default());
    storage
        .sends
        .lock()
        .unwrap()
        .push(crate::pairing::KeptSend {
            message_id: "m-1".into(),
            text: "hello".into(),
            instance: "run-1".into(),
            session: "s1".into(),
        });
    let pairing = client
        .begin_pairing(&a_request(&invitation, address), storage.clone())
        .unwrap();
    let paired = pairing.paired();
    let mut paired = pin!(paired);
    client.receive(&line(json!({"id": 1, "ok": {"paired": true}})));
    assert!(matches!(now(paired.as_mut()), Some(Ok(_))));
    assert!(storage.record.lock().unwrap().is_some());
    assert!(
        storage.sends.lock().unwrap().is_empty(),
        "a kept send survived a new pairing"
    );
}

#[cfg(feature = "link")]
/// A storage that panics while it drops the kept sends does not fail a pairing it kept.
#[test]
fn a_storage_that_panics_while_dropping_kept_sends_does_not_fail_the_pairing() {
    let (invitation, address) = an_invitation();
    let (_recorder, client) = recorded();
    let storage = Arc::new(Kept::default());
    storage.panic_listing.store(true, Ordering::SeqCst);
    let pairing = client
        .begin_pairing(&a_request(&invitation, address), storage.clone())
        .unwrap();
    let paired = pairing.paired();
    let mut paired = pin!(paired);
    client.receive(&line(json!({"id": 1, "ok": {"paired": true}})));
    assert!(matches!(now(paired.as_mut()), Some(Ok(_))));
    assert!(storage.record.lock().unwrap().is_some());
}

#[cfg(feature = "link")]
/// A transport that runs the keepalive's tick while it writes a line, as a tick on the reading
/// thread can come while another thread is writing the first line.
struct TicksWhileWriting {
    recorder: Recorder,
    clock: Arc<Clock>,
}

#[cfg(feature = "link")]
impl Transport for TicksWhileWriting {
    /// A bridge written as a transport holds no connection to close.
    fn close(&self) {}

    fn write_line(&self, line: &str) -> Result<(), String> {
        self.clock.fire_all();
        self.recorder.write_line(line)
    }
}

#[cfg(feature = "link")]
/// A tick that comes while the pairing line is being written writes no blank line ahead of it:
/// the keepalive starts only once a request's line has gone out.
#[test]
fn a_tick_while_the_pairing_line_is_written_writes_nothing_ahead_of_it() {
    let clock = Arc::new(Clock::default());
    let transport = Arc::new(TicksWhileWriting {
        recorder: Recorder::default(),
        clock: clock.clone(),
    });
    let keepalive = crate::client::Keepalive {
        every: Duration::from_secs(10),
        timer: Arc::new(clock.clone()),
    };
    let client = Client::new(
        transport.clone(),
        Options {
            keepalive: Some(keepalive),
            ..Options::default()
        },
    );
    let (invitation, address) = an_invitation();
    client
        .begin_pairing(&a_request(&invitation, address), Arc::new(Kept::default()))
        .unwrap();
    let lines = transport.recorder.lines.lock().unwrap().clone();
    assert_eq!(
        lines.first().map(|line| line["method"].clone()),
        Some(json!("pair.begin")),
        "{lines:?}"
    );
}

#[cfg(feature = "link")]
/// While a pairing waits for the host's answer, every other request is refused without sending,
/// since the host reads nothing but the pairing on a connection until it pairs it; once paired,
/// requests go out.
#[test]
fn a_request_made_while_a_pairing_waits_is_refused_without_sending() {
    let (recorder, client) = recorded();
    let (invitation, address) = an_invitation();
    let pairing = client
        .begin_pairing(&a_request(&invitation, address), Arc::new(Kept::default()))
        .unwrap();
    let refused = now(client.raw("instance.info", json!({})));
    assert!(
        matches!(refused, Some(Err(ClientError::Unsupported(_)))),
        "{refused:?}"
    );
    assert_eq!(
        recorder.lines.lock().unwrap().len(),
        1,
        "a request went out beside the pairing"
    );
    client.receive(&line(json!({"id": 1, "ok": {"paired": true}})));
    assert!(now(pairing.paired()).unwrap().is_ok());
    assert!(now(client.raw("instance.info", json!({}))).is_none());
    assert_eq!(recorder.lines.lock().unwrap()[1]["method"], "instance.info");
}

#[cfg(feature = "link")]
/// A timer that records the waits it is asked for and runs nothing.
#[derive(Default)]
struct Waits(Mutex<Vec<Duration>>);

#[cfg(feature = "link")]
impl Timer for Arc<Waits> {
    fn schedule(&self, after: Duration, _: Box<dyn FnOnce() + Send>) -> Box<dyn FnOnce() + Send> {
        self.0.lock().unwrap().push(after);
        Box::new(|| {})
    }
}

#[cfg(feature = "link")]
/// A keepalive asked for an interval too short to be meant, such as zero from a setting nobody
/// filled in, ticks at the floor rather than as fast as the timer runs.
#[test]
fn a_keepalive_interval_below_the_floor_is_raised_to_it() {
    for (asked, given) in [
        (Duration::ZERO, crate::client::KEEPALIVE_FLOOR),
        (Duration::from_secs(10), Duration::from_secs(10)),
    ] {
        let waits = Arc::new(Waits::default());
        let keepalive = crate::client::Keepalive {
            every: asked,
            timer: Arc::new(waits.clone()),
        };
        let _client = Client::new(
            Arc::new(Recorder::default()),
            Options {
                keepalive: Some(keepalive),
                ..Options::default()
            },
        );
        assert_eq!(*waits.0.lock().unwrap(), vec![given]);
    }
}
