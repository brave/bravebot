// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! The link against a connector and a host written as fakes, with a timer the test runs by hand:
//! when it connects, what it does with each way a connection ends, and the sends it keeps.

#![expect(clippy::expect_used, reason = "a test fails by panicking")]

use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::net::SocketAddr;
use std::pin::pin;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};
use std::time::Duration;

use bravebot_listener::identity::Identity;
use serde_json::{Value, json};

use crate::client::{
    Client, Deadlines, MessageStatus, Options, Session, Timer, Transport, WeakClient,
};
use crate::error::ClientError;
use crate::link::{
    Attempt, Backoff, Connector, KeptOutcome, Link, LinkEvent, LinkOptions, LinkState, NotAccepted,
    Unsettled,
};
use crate::pairing::{KeptSend, PairingRecord};
use crate::scenarios::contract_capability;
use crate::tests::Kept;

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

fn host_key() -> &'static Identity {
    static HOST: std::sync::OnceLock<Identity> = std::sync::OnceLock::new();
    HOST.get_or_init(|| Identity::generate("bravebot-host").unwrap())
}

fn another_key() -> &'static Identity {
    static OTHER: std::sync::OnceLock<Identity> = std::sync::OnceLock::new();
    OTHER.get_or_init(|| Identity::generate("bravebot-host").unwrap())
}

const ADDRESS: &str = "192.0.2.7:4711";

fn paired() -> Arc<Kept> {
    let kept = Kept::default();
    *kept.record.lock().unwrap() = Some(PairingRecord {
        address: ADDRESS.parse().unwrap(),
        pin: host_key().key_hash(),
        label: None,
        key_alias: "alias".into(),
    });
    Arc::new(kept)
}

/// A wait the link set: how long, what it runs unless it was run already, and whether it was
/// cancelled.
type Wait = (Duration, Option<Box<dyn FnOnce() + Send>>, Arc<AtomicBool>);

/// The waits the link set, run when the test says.
#[derive(Default)]
struct Clock {
    waits: Mutex<Vec<Wait>>,
}

impl Timer for Clock {
    fn schedule(
        &self,
        after: Duration,
        fire: Box<dyn FnOnce() + Send>,
    ) -> Box<dyn FnOnce() + Send> {
        let cancelled = Arc::new(AtomicBool::new(false));
        self.waits
            .lock()
            .unwrap()
            .push((after, Some(fire), cancelled.clone()));
        Box::new(move || cancelled.store(true, Ordering::SeqCst))
    }
}

impl Clock {
    /// The waits set and not yet run or cancelled.
    fn pending(&self) -> Vec<Duration> {
        self.waits
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, fire, cancelled)| fire.is_some() && !cancelled.load(Ordering::SeqCst))
            .map(|(after, ..)| *after)
            .collect()
    }

    /// Run the earliest wait that is set and not cancelled.
    fn run_next(&self) {
        let fire = {
            let mut waits = self.waits.lock().unwrap();
            waits
                .iter_mut()
                .filter(|(_, fire, cancelled)| fire.is_some() && !cancelled.load(Ordering::SeqCst))
                .find_map(|(_, fire, _)| fire.take())
        };
        fire.expect("a wait was set")();
    }

    /// Run the earliest wait that was cancelled, as a timer whose cancel came too late would.
    fn run_cancelled(&self) {
        let fire = {
            let mut waits = self.waits.lock().unwrap();
            waits
                .iter_mut()
                .filter(|(_, fire, cancelled)| fire.is_some() && cancelled.load(Ordering::SeqCst))
                .find_map(|(_, fire, _)| fire.take())
        };
        fire.expect("a cancelled wait")();
    }
}

/// A host the fake phone connects to: its run, the sessions it holds, the sends it took, and what
/// it does with each request.
struct Host {
    instance: Mutex<String>,
    sessions: Mutex<Vec<String>>,
    /// The message ids it took, with the turn each started.
    taken: Mutex<HashMap<String, u64>>,
    /// A send it takes and does not answer, as one whose answer the connection's end cut off.
    silent_sends: AtomicBool,
    refuse_attach: Mutex<Option<Value>>,
    /// Where the answers to joins are held, rather than sent, until the test sends them.
    withheld: Mutex<Option<Vec<Value>>>,
    /// How many of the next `instance.info` requests to answer with an error.
    refuse_instance: AtomicUsize,
    /// Leave `instance.info` unanswered.
    silent_instance: AtomicBool,
    /// Every request written to it, on any connection.
    written: Mutex<Vec<Value>>,
    /// What the storage held as each `turn.send` was written.
    kept_at_send: Mutex<Vec<Vec<KeptSend>>>,
    storage: Mutex<Option<Arc<Kept>>>,
}

impl Host {
    fn new(instance: &str, sessions: &[&str]) -> Arc<Self> {
        Arc::new(Self {
            instance: Mutex::new(instance.into()),
            sessions: Mutex::new(sessions.iter().map(|id| (*id).to_owned()).collect()),
            taken: Mutex::new(HashMap::new()),
            silent_sends: AtomicBool::new(false),
            refuse_attach: Mutex::new(None),
            withheld: Mutex::new(None),
            refuse_instance: AtomicUsize::new(0),
            silent_instance: AtomicBool::new(false),
            written: Mutex::new(Vec::new()),
            kept_at_send: Mutex::new(Vec::new()),
            storage: Mutex::new(None),
        })
    }

    fn methods(&self) -> Vec<String> {
        self.written
            .lock()
            .unwrap()
            .iter()
            .map(|line| line["method"].as_str().unwrap_or("").to_owned())
            .collect()
    }

    /// The answers to `request`, as the lines the host writes.
    fn answer(&self, request: &Value) -> Vec<Value> {
        let id = request["id"].clone();
        let params = &request["params"];
        let ok = |value: Value| json!({"id": id, "ok": value});
        match request["method"].as_str().unwrap_or("") {
            "agent.info" => vec![ok(
                json!({"capabilities": {"sessionView": contract_capability()}}),
            )],
            "instance.info" if self.silent_instance.load(Ordering::SeqCst) => Vec::new(),
            "instance.info"
                if self
                    .refuse_instance
                    .try_update(Ordering::SeqCst, Ordering::SeqCst, |left| {
                        left.checked_sub(1)
                    })
                    .is_ok() =>
            {
                vec![json!({"id": id, "error": {"code": "internal", "message": "no"}})]
            }
            "instance.info" => {
                let sessions: Vec<Value> = self
                    .sessions
                    .lock()
                    .unwrap()
                    .iter()
                    .map(|session| json!({"session": session, "state": "open", "working": false, "attached": false}))
                    .collect();
                vec![ok(json!({
                    "instance": *self.instance.lock().unwrap(),
                    "sessions": sessions,
                    "answers": ["confirm", "run", "fetch", "ask", "trust"],
                }))]
            }
            "session.attach" => {
                if let Some(error) = self.refuse_attach.lock().unwrap().clone() {
                    return vec![json!({"id": id, "error": error})];
                }
                let session = params["session"].clone();
                let snapshot = json!({"sequence": 3, "turn": 1, "target": 1, "status": "idle", "pending": null, "rows": [], "omitted": 0});
                let answer = vec![
                    json!({"event": "session.view.snapshot", "session": session, "data": snapshot}),
                    ok(json!({"version": 1, "sequence": 3, "omitted": 0})),
                ];
                if let Some(withheld) = self.withheld.lock().unwrap().as_mut() {
                    withheld.extend(answer);
                    return Vec::new();
                }
                answer
            }
            "turn.send" => {
                if let Some(storage) = self.storage.lock().unwrap().as_ref() {
                    self.kept_at_send
                        .lock()
                        .unwrap()
                        .push(storage.sends.lock().unwrap().clone());
                }
                let message_id = params["messageId"].as_str().unwrap().to_owned();
                let mut taken = self.taken.lock().unwrap();
                let turn = taken.len() as u64 + 2;
                taken.insert(message_id, turn);
                if self.silent_sends.load(Ordering::SeqCst) {
                    return Vec::new();
                }
                vec![ok(json!({"turn": turn, "target": turn}))]
            }
            "turn.lookup" => {
                let message_id = params["messageId"].as_str().unwrap();
                match self.taken.lock().unwrap().get(message_id) {
                    Some(turn) => vec![ok(
                        json!({"state": "accepted", "turn": turn, "target": turn}),
                    )],
                    None => vec![ok(json!({"state": "not_received"}))],
                }
            }
            _ => vec![json!({"id": id, "error": {"code": "unknown_method", "message": "no"}})],
        }
    }
}

/// One connection to the fake host. It answers inside the write, once it has the client to answer
/// to, and holds what comes before that.
struct Wire {
    host: Arc<Host>,
    client: Mutex<Option<WeakClient>>,
    held: Mutex<VecDeque<Value>>,
    closed: AtomicBool,
    /// Report a close the phone asked for only when the test says, as a platform whose close
    /// finishes on its read thread does.
    late_close: AtomicBool,
}

impl Wire {
    fn new(host: Arc<Host>) -> Arc<Self> {
        Arc::new(Self {
            host,
            client: Mutex::new(None),
            held: Mutex::new(VecDeque::new()),
            closed: AtomicBool::new(false),
            late_close: AtomicBool::new(false),
        })
    }

    fn client(&self) -> Option<Client> {
        self.client.lock().unwrap().as_ref()?.upgrade()
    }

    fn deliver(&self, lines: Vec<Value>) {
        self.held.lock().unwrap().extend(lines);
        let Some(client) = self.client() else { return };
        loop {
            let next = self.held.lock().unwrap().pop_front();
            let Some(next) = next else { break };
            let mut text = next.to_string();
            text.push('\n');
            client.receive(text.as_bytes());
        }
    }

    fn attach(&self, client: &Client) {
        *self.client.lock().unwrap() = Some(client.downgrade());
        self.deliver(Vec::new());
    }

    /// The host ends the connection.
    fn end(&self, detail: &str) {
        if let Some(client) = self.client() {
            client.transport_closed(detail);
        }
    }
}

impl Transport for Wire {
    fn write_line(&self, line: &str) -> Result<(), String> {
        if self.closed.load(Ordering::SeqCst) {
            return Err("closed".into());
        }
        if line.trim().is_empty() {
            return Ok(());
        }
        let request: Value = serde_json::from_str(line).unwrap();
        self.host.written.lock().unwrap().push(request.clone());
        let answers = self.host.answer(&request);
        self.deliver(answers);
        Ok(())
    }

    fn close(&self) {
        if !self.closed.swap(true, Ordering::SeqCst) && !self.late_close.load(Ordering::SeqCst) {
            self.end("the phone closed the connection");
        }
    }
}

/// What the fake platform does with the next attempt.
#[derive(Clone, Copy, Debug)]
enum Plan {
    /// Refused before the handshake, as the host's limits or a host with no device paired refuse.
    Refuse,
    /// The host shows another key.
    WrongKey,
    /// Served: the host sends `agent.ready`.
    Serve,
    /// Closed after the handshake before `agent.ready`, as a revoked device is.
    CloseBeforeReady,
    /// Served, with `agent.ready` left for the test to send.
    ServeUnready,
    /// Kept by the test, which ends it itself.
    Hold,
}

struct Platform {
    host: Arc<Host>,
    plans: Mutex<VecDeque<Plan>>,
    attempts: Mutex<Vec<SocketAddr>>,
    held: Mutex<Vec<Attempt>>,
    wires: Mutex<Vec<Arc<Wire>>>,
}

impl Platform {
    fn new(host: Arc<Host>, plans: &[Plan]) -> Arc<Self> {
        Arc::new(Self {
            host,
            plans: Mutex::new(plans.iter().copied().collect()),
            attempts: Mutex::new(Vec::new()),
            held: Mutex::new(Vec::new()),
            wires: Mutex::new(Vec::new()),
        })
    }

    fn attempts(&self) -> usize {
        self.attempts.lock().unwrap().len()
    }

    fn wire(&self) -> Arc<Wire> {
        self.wires
            .lock()
            .unwrap()
            .last()
            .expect("a connection")
            .clone()
    }

    /// Serve `attempt`: the handshake completes with the pinned key, and the host sends
    /// `agent.ready` once the platform reads.
    fn serve(&self, attempt: Attempt, ready: bool) -> Option<Arc<Wire>> {
        assert!(attempt.check_host(host_key().certificate()));
        let wire = Wire::new(self.host.clone());
        self.wires.lock().unwrap().push(wire.clone());
        let client = attempt.connected(wire.clone())?;
        wire.attach(&client);
        if ready {
            wire.deliver(vec![json!({"event": "agent.ready", "data": {}})]);
        }
        Some(wire)
    }
}

impl Connector for Platform {
    fn connect(&self, address: SocketAddr, attempt: Attempt) {
        self.attempts.lock().unwrap().push(address);
        let plan = self
            .plans
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or(Plan::Serve);
        match plan {
            Plan::Refuse => attempt.failed("connection refused"),
            Plan::WrongKey => {
                assert!(!attempt.check_host(another_key().certificate()));
                attempt.failed("the handshake was ended");
            }
            Plan::Serve => {
                self.serve(attempt, true);
            }
            Plan::CloseBeforeReady => {
                if let Some(wire) = self.serve(attempt, false) {
                    wire.end("closed by the host");
                }
            }
            Plan::ServeUnready => {
                self.serve(attempt, false);
            }
            Plan::Hold => self.held.lock().unwrap().push(attempt),
        }
    }
}

struct Phone {
    link: Link,
    clock: Arc<Clock>,
    platform: Arc<Platform>,
    events: Arc<Mutex<Vec<LinkEvent>>>,
}

fn backoff() -> Backoff {
    Backoff {
        first: Duration::from_secs(1),
        cap: Duration::from_secs(4),
        bound: Duration::from_secs(6),
    }
}

fn phone(host: &Arc<Host>, storage: &Arc<Kept>, plans: &[Plan]) -> Phone {
    phone_with(host, storage, plans, Options::default())
}

fn phone_with(host: &Arc<Host>, storage: &Arc<Kept>, plans: &[Plan], client: Options) -> Phone {
    *host.storage.lock().unwrap() = Some(storage.clone());
    let clock = Arc::new(Clock::default());
    let platform = Platform::new(host.clone(), plans);
    let events = Arc::new(Mutex::new(Vec::new()));
    let told = events.clone();
    let link = Link::new(
        platform.clone(),
        storage.clone(),
        LinkOptions {
            client,
            timer: clock.clone(),
            backoff: backoff(),
            on_event: Some(Arc::new(move |event| told.lock().unwrap().push(event))),
        },
    );
    Phone {
        link,
        clock,
        platform,
        events,
    }
}

impl Phone {
    fn states(&self) -> Vec<LinkState> {
        self.events
            .lock()
            .unwrap()
            .iter()
            .filter_map(|event| match event {
                LinkEvent::State(state) => Some(*state),
                _ => None,
            })
            .collect()
    }

    fn kept_outcomes(&self) -> Vec<(String, KeptOutcome)> {
        self.events
            .lock()
            .unwrap()
            .iter()
            .filter_map(|event| match event {
                LinkEvent::KeptSend { send, outcome } => {
                    Some((send.message_id.clone(), outcome.clone()))
                }
                _ => None,
            })
            .collect()
    }

    fn joined(&self) -> Vec<String> {
        self.events
            .lock()
            .unwrap()
            .iter()
            .filter_map(|event| match event {
                LinkEvent::Joined(session) => Some(session.id().to_owned()),
                _ => None,
            })
            .collect()
    }

    fn session(&self, id: &str) -> Session {
        let client = self.link.client().expect("a connection");
        now(client.attach(id)).expect("answered").expect("joined")
    }
}

fn waiting(after: u64, past_bound: bool) -> LinkState {
    LinkState::Waiting {
        after: Duration::from_secs(after),
        past_bound,
    }
}

/// A connection refused before its handshake is tried again after a wait that doubles to the cap.
/// Once the waits through refusals in a row pass the bound, the link says so and keeps trying, and
/// a served connection ends the run of failures.
#[test]
fn a_refusal_before_the_handshake_is_tried_again_on_a_growing_wait_and_said_past_the_bound() {
    let host = Host::new("run-1", &[]);
    let phone = phone(&host, &paired(), &[Plan::Refuse; 4]);
    phone.link.foreground();
    assert_eq!(phone.link.state(), waiting(1, false));
    for _ in 0..3 {
        phone.clock.run_next();
    }
    assert_eq!(phone.link.state(), waiting(4, true));
    phone.clock.run_next();
    assert_eq!(phone.link.state(), LinkState::Connected);
    assert_eq!(phone.platform.attempts(), 5);
    assert_eq!(
        phone.states(),
        [
            LinkState::Connecting,
            waiting(1, false),
            LinkState::Connecting,
            waiting(2, false),
            LinkState::Connecting,
            waiting(4, true),
            LinkState::Connecting,
            waiting(4, true),
            LinkState::Connecting,
            LinkState::Connected,
        ]
    );
    assert!(phone.clock.pending().is_empty());
    // Served, the run of failures is over: the next end waits the first wait again.
    phone.platform.wire().end("the host ended it");
    assert_eq!(phone.link.state(), waiting(1, false));
}

/// A host whose key is not the pinned one is not tried again on its own. The person asking, or the
/// app returning to the foreground, tries once more.
#[test]
fn a_host_whose_key_is_not_the_pin_is_tried_again_only_when_asked_or_on_return() {
    let host = Host::new("run-1", &[]);
    let phone = phone(&host, &paired(), &[Plan::WrongKey, Plan::WrongKey]);
    phone.link.foreground();
    assert_eq!(
        phone.link.state(),
        LinkState::NotAccepted(NotAccepted::NotThePairedHost)
    );
    assert!(phone.clock.pending().is_empty(), "a wait was set");
    phone.link.retry();
    assert_eq!(phone.platform.attempts(), 2);
    phone.link.background();
    phone.link.foreground();
    assert_eq!(phone.platform.attempts(), 3);
    assert_eq!(phone.link.state(), LinkState::Connected);
}

/// A connection the host closes after its handshake and before `agent.ready`, as it closes a
/// revoked device, is not tried again on its own, and the pairing stays kept.
#[test]
fn a_connection_closed_before_the_host_served_it_is_not_tried_again_and_the_pairing_is_kept() {
    let host = Host::new("run-1", &[]);
    let storage = paired();
    let phone = phone(&host, &storage, &[Plan::CloseBeforeReady]);
    phone.link.foreground();
    assert_eq!(
        phone.link.state(),
        LinkState::NotAccepted(NotAccepted::NoLongerAccepted)
    );
    assert!(phone.clock.pending().is_empty(), "a wait was set");
    assert_eq!(phone.platform.attempts(), 1);
    assert!(storage.record.lock().unwrap().is_some());
    phone.link.retry();
    assert_eq!(phone.link.state(), LinkState::Connected);
}

/// Leaving the foreground closes the connection and stops a wait; returning connects again.
#[test]
fn leaving_the_foreground_closes_the_connection_and_stops_trying_and_returning_connects() {
    let host = Host::new("run-1", &[]);
    let phone = phone(&host, &paired(), &[Plan::Serve, Plan::Refuse]);
    phone.link.foreground();
    let wire = phone.platform.wire();
    phone.link.background();
    assert!(
        wire.closed.load(Ordering::SeqCst),
        "the connection was left open"
    );
    assert_eq!(phone.link.state(), LinkState::Background);
    assert!(phone.clock.pending().is_empty());
    phone.link.foreground();
    assert_eq!(phone.link.state(), waiting(1, false));
    phone.link.background();
    assert!(phone.clock.pending().is_empty(), "the wait was left set");
    // A wait whose cancel came too late does nothing.
    phone.clock.run_cancelled();
    assert_eq!(phone.platform.attempts(), 2);
    phone.link.foreground();
    assert_eq!(phone.link.state(), LinkState::Connected);
    assert_eq!(phone.platform.attempts(), 3);
}

/// A close the link asked for that the platform reports only after the app came back is the
/// link's own: the link has connected again at once, and the late end changes nothing.
#[test]
fn a_close_for_the_background_reported_after_the_app_returned_is_the_links_own() {
    let host = Host::new("run-1", &["s1"]);
    let phone = phone(&host, &paired(), &[Plan::Serve, Plan::Serve]);
    phone.link.foreground();
    phone.session("s1");
    let first = phone.platform.wire();
    first.late_close.store(true, Ordering::SeqCst);
    phone.link.background();
    phone.link.foreground();
    assert_eq!(
        phone.platform.attempts(),
        2,
        "the app came back to no connection"
    );
    assert_eq!(phone.link.state(), LinkState::Connected);
    first.end("the phone closed the connection");
    assert_eq!(phone.link.state(), LinkState::Connected);
    assert!(
        phone.clock.pending().is_empty(),
        "the link's own close was counted as a failure"
    );
    assert_eq!(
        phone.joined(),
        ["s1"],
        "the session held before the background was not joined again"
    );
}

/// The app is told of the link's states in the order the link took them, so the last state it is
/// told of is the link's, even when the app changes the state from inside a hook the link called
/// before it told the app of the state before.
#[test]
fn the_app_is_told_of_states_in_the_order_the_link_took_them() {
    let host = Host::new("run-1", &[]);
    let link_cell: Arc<std::sync::OnceLock<Link>> = Arc::new(std::sync::OnceLock::new());
    let reach = link_cell.clone();
    let client = Options {
        on_diagnostic: Some(Arc::new(move |message: &str| {
            if message.starts_with("a connection attempt failed")
                && let Some(link) = reach.get()
            {
                link.background();
            }
        })),
        ..Options::default()
    };
    let phone = phone_with(&host, &paired(), &[Plan::Refuse], client);
    assert!(link_cell.set(phone.link.clone()).is_ok());
    phone.link.foreground();
    assert_eq!(phone.link.state(), LinkState::Background);
    assert_eq!(
        phone.states(),
        [
            LinkState::Connecting,
            waiting(1, false),
            LinkState::Background
        ]
    );
}

/// The link makes one attempt at a time. One asked for while another is in flight is answered by
/// that one, and an attempt that ends after the app left the foreground is closed and not kept.
#[test]
fn one_attempt_is_made_at_a_time() {
    let host = Host::new("run-1", &[]);
    let phone = phone(&host, &paired(), &[Plan::Hold, Plan::Hold]);
    phone.link.foreground();
    phone.link.background();
    phone.link.foreground();
    phone.link.retry();
    assert_eq!(phone.platform.attempts(), 1, "a second attempt was made");
    assert_eq!(
        phone.link.state(),
        LinkState::Connecting,
        "back in the foreground with an attempt in flight, the link said it was not connecting"
    );
    let held = phone.platform.held.lock().unwrap().pop().unwrap();
    assert!(phone.platform.serve(held, true).is_some());
    assert_eq!(phone.link.state(), LinkState::Connected);
    assert_eq!(phone.platform.attempts(), 1);

    phone.link.background();
    phone.link.foreground();
    phone.link.background();
    let held = phone.platform.held.lock().unwrap().pop().unwrap();
    assert!(
        phone.platform.serve(held, true).is_none(),
        "a connection made in the background was kept"
    );
    assert!(phone.platform.wire().closed.load(Ordering::SeqCst));
    assert_eq!(phone.link.state(), LinkState::Background);
    assert_eq!(phone.platform.attempts(), 2);
}

/// A send is kept through the storage before its line is written, with the host's run and the
/// session, and dropped once the host answers. A storage that cannot keep it fails the send, and
/// nothing is written.
#[test]
fn a_send_is_kept_before_its_line_is_written_and_dropped_once_answered() {
    let host = Host::new("run-1", &["s1"]);
    let storage = paired();
    let phone = phone(&host, &storage, &[]);
    phone.link.foreground();
    let session = phone.session("s1");
    let sent = now(phone.link.send(&session, "hello")).unwrap().unwrap();
    assert_eq!(sent.turn, 2);
    let kept = host.kept_at_send.lock().unwrap().clone();
    assert_eq!(kept.len(), 1);
    assert_eq!(
        (
            kept[0][0].text.as_str(),
            kept[0][0].instance.as_str(),
            kept[0][0].session.as_str()
        ),
        ("hello", "run-1", "s1")
    );
    assert!(
        storage.sends.lock().unwrap().is_empty(),
        "an answered send was kept"
    );

    storage.failing.store(true, Ordering::SeqCst);
    let failed = now(phone.link.send(&session, "again"))
        .unwrap()
        .unwrap_err();
    assert!(matches!(failed, ClientError::Storage(_)), "{failed:?}");
    storage.failing.store(false, Ordering::SeqCst);
    storage.panicking.store(true, Ordering::SeqCst);
    let panicked = now(phone.link.send(&session, "once more"))
        .unwrap()
        .unwrap_err();
    assert!(matches!(panicked, ClientError::Storage(_)), "{panicked:?}");
    assert_eq!(
        host.methods()
            .iter()
            .filter(|method| *method == "turn.send")
            .count(),
        1,
        "a send that was not kept was written"
    );
}

/// A send the client refuses before it writes anything, here because the view missed an update
/// and ended, is not kept, so it is never looked up later and offered to be sent again.
#[test]
fn a_send_refused_before_its_line_is_written_is_not_kept() {
    let host = Host::new("run-1", &["s1"]);
    let storage = paired();
    let phone = phone(&host, &storage, &[]);
    phone.link.foreground();
    let session = phone.session("s1");
    let skipped = json!({"sequence": 9, "turn": 1, "target": 1, "status": "idle", "pending": null, "rows": []});
    phone.platform.wire().deliver(vec![
        json!({"event": "session.view.update", "session": "s1", "data": skipped}),
    ]);
    let refused = now(phone.link.send(&session, "hello"))
        .unwrap()
        .unwrap_err();
    assert!(
        !matches!(refused, ClientError::UnknownSend { .. }),
        "{refused:?}"
    );
    assert!(
        storage.sends.lock().unwrap().is_empty(),
        "a send that was never written was kept"
    );
    assert!(!host.methods().contains(&"turn.send".to_owned()));
}

/// A send whose answer the connection's end cut off stays kept. After the app restarts and the
/// host serves it again, the link joins the session and looks the send up, finds it accepted, and
/// drops its record without sending it again.
#[test]
fn a_send_cut_off_is_looked_up_after_a_restart_and_not_sent_again() {
    let host = Host::new("run-1", &["s1"]);
    let storage = paired();
    {
        let phone = phone(&host, &storage, &[]);
        phone.link.foreground();
        let session = phone.session("s1");
        host.silent_sends.store(true, Ordering::SeqCst);
        let mut sending = Box::pin(phone.link.send(&session, "hello"));
        assert!(now(sending.as_mut()).is_none());
        phone.platform.wire().end("the host ended it");
        let cut = now(sending).unwrap().unwrap_err();
        assert!(matches!(cut, ClientError::UnknownSend { .. }), "{cut:?}");
        assert_eq!(storage.sends.lock().unwrap().len(), 1);
    }
    host.silent_sends.store(false, Ordering::SeqCst);
    host.written.lock().unwrap().clear();
    let message_id = storage.sends.lock().unwrap()[0].message_id.clone();

    let restarted = phone(&host, &storage, &[]);
    restarted.link.foreground();
    assert_eq!(restarted.joined(), ["s1"]);
    assert_eq!(
        restarted.kept_outcomes(),
        [(
            message_id,
            KeptOutcome::Looked(MessageStatus::Accepted { turn: 2, target: 2 })
        )]
    );
    assert!(storage.sends.lock().unwrap().is_empty());
    assert!(
        !host.methods().contains(&"turn.send".to_owned()),
        "the send was sent again"
    );
}

fn kept_send(instance: &str, session: &str) -> KeptSend {
    KeptSend {
        message_id: "m-1".into(),
        text: "hello".into(),
        instance: instance.into(),
        session: session.into(),
    }
}

/// A kept send for another run of the host cannot be learned of. It is dropped as unknown, and
/// nothing is joined or looked up for it.
#[test]
fn a_kept_send_for_another_run_of_the_host_is_dropped_as_unknown() {
    let host = Host::new("run-2", &["s1"]);
    let storage = paired();
    storage.sends.lock().unwrap().push(kept_send("run-1", "s1"));
    let phone = phone(&host, &storage, &[]);
    phone.link.foreground();
    assert_eq!(
        phone.kept_outcomes(),
        [(
            "m-1".to_owned(),
            KeptOutcome::Unknown(Unsettled::HostRestarted)
        )]
    );
    assert!(storage.sends.lock().unwrap().is_empty());
    let methods = host.methods();
    assert!(
        !methods.iter().any(|method| method == "session.attach"
            || method == "turn.lookup"
            || method == "turn.send"),
        "{methods:?}"
    );
}

/// A kept send whose session the host refuses to let the phone join, or no longer holds, stays
/// unknown and kept, and is neither looked up nor sent again.
#[test]
fn a_kept_send_whose_session_cannot_be_joined_stays_unknown_and_is_not_sent_again() {
    for refused in [true, false] {
        let host = Host::new("run-1", if refused { &["s1"] } else { &[] });
        if refused {
            *host.refuse_attach.lock().unwrap() = Some(
                json!({"code": "not_allowed", "message": "stopped", "reason": "past_ceiling"}),
            );
        }
        let storage = paired();
        storage.sends.lock().unwrap().push(kept_send("run-1", "s1"));
        let phone = phone(&host, &storage, &[]);
        phone.link.foreground();
        assert_eq!(
            phone.kept_outcomes(),
            [(
                "m-1".to_owned(),
                KeptOutcome::Unknown(Unsettled::SessionNotJoined)
            )]
        );
        assert_eq!(storage.sends.lock().unwrap().len(), 1);
        let methods = host.methods();
        assert!(
            !methods
                .iter()
                .any(|method| method == "turn.lookup" || method == "turn.send"),
            "{methods:?}"
        );
        let events = phone.events.lock().unwrap();
        let told = events.iter().any(|event| match event {
            LinkEvent::JoinFailed { session, error } => {
                session == "s1" && matches!(error, ClientError::JoinRefused { .. })
            }
            LinkEvent::SessionGone(session) => session == "s1",
            _ => false,
        });
        assert!(told, "the session that could not be joined was not told of");
    }
}

/// A session whose join the host refused is not joined again on a later connection on the link's
/// own, though its kept send stays kept.
#[test]
fn a_refused_join_is_not_tried_again_on_the_next_connection() {
    let host = Host::new("run-1", &["s1"]);
    *host.refuse_attach.lock().unwrap() =
        Some(json!({"code": "not_allowed", "message": "stopped", "reason": "past_ceiling"}));
    let storage = paired();
    storage.sends.lock().unwrap().push(kept_send("run-1", "s1"));
    let phone = phone(&host, &storage, &[]);
    phone.link.foreground();
    phone.platform.wire().end("the host ended it");
    phone.clock.run_next();
    assert_eq!(phone.link.state(), LinkState::Connected);
    let attaches = host
        .methods()
        .iter()
        .filter(|method| *method == "session.attach")
        .count();
    assert_eq!(attaches, 1, "a refused join was tried again");
    assert_eq!(storage.sends.lock().unwrap().len(), 1);
}

/// A session the app joins itself as the connection opens, before the link joins it again, is
/// left to the app's join: the link tells no failed join and does not hold the session as refused.
#[test]
fn a_session_the_app_joins_itself_is_not_told_as_a_failed_join() {
    let host = Host::new("run-1", &["s1"]);
    let phone = phone(&host, &paired(), &[Plan::Serve, Plan::ServeUnready]);
    phone.link.foreground();
    phone.session("s1");
    phone.platform.wire().end("the host ended it");
    *host.withheld.lock().unwrap() = Some(Vec::new());
    phone.clock.run_next();
    let client = phone.link.client().expect("connected");
    let mut joining = Box::pin(client.attach("s1"));
    assert!(now(joining.as_mut()).is_none());
    let wire = phone.platform.wire();
    wire.deliver(vec![json!({"event": "agent.ready", "data": {}})]);
    let failed = phone
        .events
        .lock()
        .unwrap()
        .iter()
        .any(|event| matches!(event, LinkEvent::JoinFailed { .. }));
    assert!(!failed, "the app's own join was told as a failed one");
    let answers = host.withheld.lock().unwrap().take().unwrap();
    wire.deliver(answers);
    assert!(now(joining).unwrap().is_ok());
}

/// A kept send whose session the app is joining itself is left to the app, which looks it up once
/// its join is done; the link does not tell it as one whose session could not be joined.
#[test]
fn a_kept_send_in_a_session_the_app_joins_itself_is_looked_up_once_the_app_asks() {
    let host = Host::new("run-1", &["s1"]);
    let storage = paired();
    storage.sends.lock().unwrap().push(kept_send("run-1", "s1"));
    let phone = phone(&host, &storage, &[Plan::ServeUnready]);
    *host.withheld.lock().unwrap() = Some(Vec::new());
    phone.link.foreground();
    let client = phone.link.client().expect("connected");
    let mut joining = Box::pin(client.attach("s1"));
    assert!(now(joining.as_mut()).is_none());
    let wire = phone.platform.wire();
    wire.deliver(vec![json!({"event": "agent.ready", "data": {}})]);
    assert!(
        phone.kept_outcomes().is_empty(),
        "{:?}",
        phone.kept_outcomes()
    );
    let answers = host.withheld.lock().unwrap().take().unwrap();
    wire.deliver(answers);
    let session = now(joining).unwrap().unwrap();
    // A send the person makes once the session is on screen, kept while its answer has not come,
    // is not one kept before it.
    host.silent_sends.store(true, Ordering::SeqCst);
    let sending = phone.link.send(&session, "a new one");
    let mut sending = pin!(sending);
    assert!(now(sending.as_mut()).is_none());
    assert_eq!(storage.sends.lock().unwrap().len(), 2);
    now(phone.link.look_up_kept(&session)).unwrap();
    assert_eq!(
        phone.kept_outcomes(),
        [(
            "m-1".to_owned(),
            KeptOutcome::Looked(MessageStatus::NotReceived)
        )]
    );
    // Looked up once: a second call looks up nothing.
    now(phone.link.look_up_kept(&session)).unwrap();
    assert_eq!(phone.kept_outcomes().len(), 1);
    let lookups: Vec<Value> = host
        .written
        .lock()
        .unwrap()
        .iter()
        .filter(|line| line["method"] == "turn.lookup")
        .map(|line| line["params"]["messageId"].clone())
        .collect();
    assert_eq!(lookups, [json!("m-1")]);
}

/// A session of an earlier connection looks up none of the kept sends left to the app on the open
/// one, and leaves them for the session the app joined on it.
#[test]
fn a_session_of_an_earlier_connection_looks_up_none_of_the_sends_left_to_the_app() {
    let host = Host::new("run-1", &["s1"]);
    let storage = paired();
    let phone = phone(&host, &storage, &[Plan::Serve, Plan::ServeUnready]);
    phone.link.foreground();
    let earlier = phone.session("s1");
    phone.platform.wire().end("the host ended it");
    storage.sends.lock().unwrap().push(kept_send("run-1", "s1"));
    *host.withheld.lock().unwrap() = Some(Vec::new());
    phone.clock.run_next();
    let client = phone.link.client().expect("connected");
    let mut joining = Box::pin(client.attach("s1"));
    assert!(now(joining.as_mut()).is_none());
    let wire = phone.platform.wire();
    wire.deliver(vec![json!({"event": "agent.ready", "data": {}})]);
    let answers = host.withheld.lock().unwrap().take().unwrap();
    wire.deliver(answers);
    let session = now(joining).unwrap().unwrap();
    now(phone.link.look_up_kept(&earlier)).unwrap();
    assert!(
        phone.kept_outcomes().is_empty(),
        "{:?}",
        phone.kept_outcomes()
    );
    now(phone.link.look_up_kept(&session)).unwrap();
    assert_eq!(
        phone.kept_outcomes(),
        [(
            "m-1".to_owned(),
            KeptOutcome::Looked(MessageStatus::NotReceived)
        )]
    );
}

/// A kept send the host did not receive keeps its record, and may be sent again once under its
/// message id, after which the record is dropped.
#[test]
fn a_kept_send_the_host_did_not_receive_may_be_sent_again_once() {
    let host = Host::new("run-1", &["s1"]);
    let storage = paired();
    storage.sends.lock().unwrap().push(kept_send("run-1", "s1"));
    let phone = phone(&host, &storage, &[]);
    phone.link.foreground();
    assert_eq!(
        phone.kept_outcomes(),
        [(
            "m-1".to_owned(),
            KeptOutcome::Looked(MessageStatus::NotReceived)
        )]
    );
    assert_eq!(storage.sends.lock().unwrap().len(), 1);
    let session = phone.link.client().unwrap().sessions().pop().unwrap();
    let send = kept_send("run-1", "s1");
    now(phone.link.resend(&session, &send)).unwrap().unwrap();
    let sends: Vec<Value> = host
        .written
        .lock()
        .unwrap()
        .iter()
        .filter(|line| line["method"] == "turn.send")
        .cloned()
        .collect();
    assert_eq!(sends.len(), 1);
    assert_eq!(sends[0]["params"]["messageId"], "m-1");
    assert!(storage.sends.lock().unwrap().is_empty());
    let again = now(phone.link.resend(&session, &send))
        .unwrap()
        .unwrap_err();
    assert!(matches!(again, ClientError::StaleAction(_)), "{again:?}");
}

/// A session the host closed after it listed it, so that it answers the join with
/// `no_such_session`, is told to the app as gone and not as a refusal.
#[test]
fn a_session_closed_before_its_join_is_gone_and_not_refused() {
    let host = Host::new("run-1", &["s1"]);
    *host.refuse_attach.lock().unwrap() =
        Some(json!({"code": "no_such_session", "message": "no such session"}));
    let storage = paired();
    storage.sends.lock().unwrap().push(kept_send("run-1", "s1"));
    let phone = phone(&host, &storage, &[]);
    phone.link.foreground();
    let events = phone.events.lock().unwrap();
    assert!(
        events
            .iter()
            .any(|event| matches!(event, LinkEvent::SessionGone(session) if session == "s1")),
        "the closed session was not told of as gone"
    );
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, LinkEvent::JoinFailed { .. })),
        "a closed session was told of as a refused join"
    );
}

/// A resend the client refuses before writing it, here because the connection that offered it
/// ended, keeps the record of the send the host did not receive.
#[test]
fn a_resend_refused_before_it_is_written_keeps_the_send() {
    let host = Host::new("run-1", &["s1"]);
    let storage = paired();
    storage.sends.lock().unwrap().push(kept_send("run-1", "s1"));
    let phone = phone(&host, &storage, &[]);
    phone.link.foreground();
    let session = phone.link.client().unwrap().sessions().pop().unwrap();
    phone.platform.wire().end("the host ended it");
    let refused = now(phone.link.resend(&session, &kept_send("run-1", "s1")))
        .unwrap()
        .unwrap_err();
    assert!(
        !matches!(refused, ClientError::UnknownSend { .. }),
        "{refused:?}"
    );
    assert_eq!(
        storage.sends.lock().unwrap().len(),
        1,
        "the only record of a send the host never received was dropped"
    );
}

/// A resend the client refuses itself, here because as many requests as it lets wait are
/// waiting, keeps the record of the send the host did not receive.
#[test]
fn a_resend_past_the_waiting_limit_keeps_the_send() {
    let host = Host::new("run-1", &["s1"]);
    let storage = paired();
    storage.sends.lock().unwrap().push(kept_send("run-1", "s1"));
    let phone = phone(&host, &storage, &[]);
    phone.link.foreground();
    assert_eq!(
        phone.kept_outcomes(),
        [(
            "m-1".to_owned(),
            KeptOutcome::Looked(MessageStatus::NotReceived)
        )]
    );
    let client = phone.link.client().unwrap();
    let session = client.sessions().pop().unwrap();
    host.silent_instance.store(true, Ordering::SeqCst);
    let mut waiting: Vec<_> = (0..crate::client::MAX_PENDING)
        .map(|_| Box::pin(client.instance()))
        .collect();
    for asking in &mut waiting {
        assert!(now(asking.as_mut()).is_none());
    }
    let refused = now(phone.link.resend(&session, &kept_send("run-1", "s1")))
        .unwrap()
        .unwrap_err();
    assert_eq!(refused.code(), Some("request_limit"), "{refused:?}");
    assert_eq!(
        storage.sends.lock().unwrap().len(),
        1,
        "the only record of a send the host never received was dropped"
    );
}

/// The sessions a served connection held are joined again once the next connection is served.
#[test]
fn the_sessions_the_last_connection_held_are_joined_again_on_the_next() {
    let host = Host::new("run-1", &["s1", "s2"]);
    let phone = phone(&host, &paired(), &[]);
    phone.link.foreground();
    phone.session("s1");
    phone.session("s2");
    phone.platform.wire().end("the host ended it");
    assert_eq!(phone.link.state(), waiting(1, false));
    phone.clock.run_next();
    let mut joined = phone.joined();
    joined.sort();
    assert_eq!(joined, ["s1", "s2"]);
    let mut held: Vec<String> = phone
        .link
        .client()
        .unwrap()
        .sessions()
        .iter()
        .map(|session| session.id().to_owned())
        .collect();
    held.sort();
    assert_eq!(held, ["s1", "s2"]);
}

/// A served connection whose host cannot say which run it is is ended and tried again, so the
/// sessions and sends the link takes up on it are taken up on the next.
#[test]
fn a_connection_whose_host_run_cannot_be_learned_is_ended_and_tried_again() {
    let host = Host::new("run-1", &["s1"]);
    host.refuse_instance.store(1, Ordering::SeqCst);
    let storage = paired();
    storage.sends.lock().unwrap().push(kept_send("run-1", "s1"));
    let phone = phone(&host, &storage, &[]);
    phone.link.foreground();
    assert_eq!(phone.link.state(), waiting(1, false));
    phone.clock.run_next();
    assert_eq!(phone.link.state(), LinkState::Connected);
    assert_eq!(phone.platform.attempts(), 2);
    assert_eq!(phone.joined(), ["s1"]);
}

/// A host that keeps failing to say which run it is is tried again on the growing wait, as a
/// failure in a row, and not every first wait.
#[test]
fn a_host_that_keeps_failing_to_say_its_run_is_tried_on_the_growing_wait() {
    let host = Host::new("run-1", &[]);
    host.refuse_instance.store(3, Ordering::SeqCst);
    let phone = phone(&host, &paired(), &[]);
    phone.link.foreground();
    assert_eq!(phone.link.state(), waiting(1, false));
    phone.clock.run_next();
    assert_eq!(phone.link.state(), waiting(2, false));
    phone.clock.run_next();
    assert_eq!(phone.link.state(), waiting(4, true));
    phone.clock.run_next();
    assert_eq!(phone.link.state(), LinkState::Connected);
    phone.platform.wire().end("the host ended it");
    assert_eq!(phone.link.state(), waiting(1, false));
}

/// A link dropped while it waits on the host closes its connection then, and not once the host
/// answers.
#[test]
fn a_link_dropped_while_it_waits_on_the_host_closes_its_connection() {
    let host = Host::new("run-1", &[]);
    host.silent_instance.store(true, Ordering::SeqCst);
    let phone = phone(&host, &paired(), &[]);
    phone.link.foreground();
    let wire = phone.platform.wire();
    let Phone { link, .. } = phone;
    drop(link);
    assert!(
        wire.closed.load(Ordering::SeqCst),
        "the connection outlived its link"
    );
}

/// A connection the client ends itself, because a request's deadline passed, is closed at the
/// socket and tried again on the wait, before the host served it or after; it is not taken for
/// one the host closed before serving it, as it closes a revoked device.
#[test]
fn a_connection_the_client_ends_itself_is_closed_and_tried_again() {
    for served in [false, true] {
        let host = Host::new("run-1", &[]);
        host.silent_instance.store(true, Ordering::SeqCst);
        let deadlines = Arc::new(Clock::default());
        let client_options = Options {
            deadlines: Some(Deadlines {
                after: Duration::from_secs(5),
                timer: deadlines.clone(),
            }),
            ..Options::default()
        };
        let plan = if served {
            Plan::Serve
        } else {
            Plan::ServeUnready
        };
        let phone = phone_with(&host, &paired(), &[plan], client_options);
        phone.link.foreground();
        let wire = phone.platform.wire();
        let client = phone.link.client().expect("connected");
        let asking = client.instance();
        let mut asking = pin!(asking);
        assert!(now(asking.as_mut()).is_none());
        deadlines.run_next();
        assert!(client.closed());
        assert!(
            wire.closed.load(Ordering::SeqCst),
            "served {served}: the socket was left open"
        );
        assert_eq!(phone.link.state(), waiting(1, false), "served {served}");
    }
}

fn timed(clock: &Arc<Clock>) -> Options {
    Options {
        deadlines: Some(Deadlines {
            after: Duration::from_secs(5),
            timer: clock.clone(),
        }),
        ..Options::default()
    }
}

/// A connection the client ends itself while the link takes up its sessions, here because the
/// join of the session the last connection held timed out, does not end the run of failures: the
/// wait keeps growing.
#[test]
fn a_rejoin_that_times_out_keeps_the_wait_growing() {
    let host = Host::new("run-1", &["s1"]);
    let deadlines = Arc::new(Clock::default());
    let phone = phone_with(
        &host,
        &paired(),
        &[Plan::Serve, Plan::Refuse, Plan::Serve],
        timed(&deadlines),
    );
    phone.link.foreground();
    phone.session("s1");
    phone.platform.wire().end("the host ended it");
    assert_eq!(phone.link.state(), waiting(1, false));
    phone.clock.run_next();
    assert_eq!(phone.link.state(), waiting(2, false));
    *host.withheld.lock().unwrap() = Some(Vec::new());
    phone.clock.run_next();
    assert_eq!(phone.link.state(), LinkState::Connected);
    let client = phone.link.client().unwrap();
    deadlines.run_next();
    assert!(client.closed());
    assert_eq!(phone.link.state(), waiting(4, true));
}

/// A request of the app's own that times out once the link has taken up the connection's sessions
/// starts a new run of failures, at the first wait.
#[test]
fn a_request_that_times_out_after_the_link_took_up_the_connection_waits_the_first_wait() {
    let host = Host::new("run-1", &["s1"]);
    let deadlines = Arc::new(Clock::default());
    let phone = phone_with(
        &host,
        &paired(),
        &[Plan::Refuse, Plan::Serve],
        timed(&deadlines),
    );
    phone.link.foreground();
    assert_eq!(phone.link.state(), waiting(1, false));
    phone.clock.run_next();
    assert_eq!(phone.link.state(), LinkState::Connected);
    *host.withheld.lock().unwrap() = Some(Vec::new());
    let client = phone.link.client().unwrap();
    let joining = client.attach("s1");
    let mut joining = pin!(joining);
    assert!(now(joining.as_mut()).is_none());
    deadlines.run_next();
    assert!(client.closed());
    assert_eq!(phone.link.state(), waiting(1, false));
}

/// A link that is dropped closes the connection it held.
#[test]
fn a_dropped_link_closes_its_connection() {
    let host = Host::new("run-1", &[]);
    let phone = phone(&host, &paired(), &[]);
    phone.link.foreground();
    let wire = phone.platform.wire();
    let Phone { link, .. } = phone;
    drop(link);
    assert!(
        wire.closed.load(Ordering::SeqCst),
        "the connection outlived its link"
    );
}

/// With no pairing kept the link says so and makes no attempt.
#[test]
fn with_no_pairing_the_link_makes_no_attempt() {
    let host = Host::new("run-1", &[]);
    let storage = Arc::new(Kept::default());
    let phone = phone(&host, &storage, &[]);
    phone.link.foreground();
    assert_eq!(phone.link.state(), LinkState::NotPaired);
    assert_eq!(phone.platform.attempts(), 0);
}
