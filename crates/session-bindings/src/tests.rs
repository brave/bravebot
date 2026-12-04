// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! The exported interface driven as the platform drives it, through fakes of the interfaces the
//! platform implements: a host that answers inside the write, a connector, a storage, a read queue
//! whose tasks the test runs, and a listener.

#![expect(clippy::expect_used, reason = "a test fails by panicking")]

use std::future::Future;
use std::pin::pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::task::{Context, Poll, Waker};
use std::time::Duration;

use bravebot_listener::identity::Identity;
use bravebot_listener::invitation;
use bravebot_session_client as core;
use bravebot_session_client::Timer as _;
use serde_json::{Value, json};

use crate::bridge::QueueTimer;
use crate::ffi::{
    Backoff, BindingError, ClientSettings, KeptSend, LinkState, NotAccepted, Outcome,
    PairingDetails, PairingRecord, PinCheck, PlatformError, RowKind, Status, ViewState,
};
use crate::objects::{
    Attempt, Connection, Connector, Link, LinkEvent, LinkListener, PairingFlow, QueuedTask,
    ReadQueue, Signer, Storage, Transport, check_pin, phone_certificate, read_invitation,
};

/// Poll a future the client settles as it reads, and say whether it is done.
fn now<F: Future>(future: F) -> Option<F::Output> {
    match pin!(future)
        .as_mut()
        .poll(&mut Context::from_waker(Waker::noop()))
    {
        Poll::Ready(value) => Some(value),
        Poll::Pending => None,
    }
}

fn host_key() -> &'static Identity {
    static HOST: std::sync::OnceLock<Identity> = std::sync::OnceLock::new();
    HOST.get_or_init(|| Identity::generate("bravebot-host").expect("a key"))
}

const ADDRESS: &str = "192.0.2.7:4711";

/// The platform's read queue: the tasks posted, which the test runs. It can be told to throw on
/// the next post, which UniFFI makes a panic.
#[derive(Default)]
struct Queue(Mutex<Vec<Arc<QueuedTask>>>, AtomicBool);

impl ReadQueue for Queue {
    fn post(&self, task: Arc<QueuedTask>) {
        assert!(
            !self.1.swap(false, Ordering::SeqCst),
            "the executor was shut down"
        );
        self.0.lock().expect("the queue").push(task);
    }
}

impl Queue {
    fn run_all(&self) -> usize {
        let tasks: Vec<_> = self.0.lock().expect("the queue").drain(..).collect();
        for task in &tasks {
            task.run();
        }
        tasks.len()
    }
}

/// The platform's storage, in memory, which can be told to fail to read the kept sends.
#[derive(Default)]
struct Memory {
    record: Mutex<Option<PairingRecord>>,
    sends: Mutex<Vec<KeptSend>>,
    unreadable: AtomicBool,
}

impl Storage for Memory {
    fn keep_pairing(&self, record: PairingRecord) -> Result<(), PlatformError> {
        *self.record.lock().expect("the record") = Some(record);
        Ok(())
    }
    fn pairing(&self) -> Result<Option<PairingRecord>, PlatformError> {
        Ok(self.record.lock().expect("the record").clone())
    }
    fn keep_send(&self, send: KeptSend) -> Result<(), PlatformError> {
        let mut sends = self.sends.lock().expect("the sends");
        sends.retain(|kept| kept.message_id != send.message_id);
        sends.push(send);
        Ok(())
    }
    fn forget_send(&self, message_id: String) -> Result<(), PlatformError> {
        self.sends
            .lock()
            .expect("the sends")
            .retain(|kept| kept.message_id != message_id);
        Ok(())
    }
    fn kept_sends(&self) -> Result<Vec<KeptSend>, PlatformError> {
        if self.unreadable.load(Ordering::SeqCst) {
            return Err(PlatformError::Failed {
                detail: "the keystore is locked".into(),
            });
        }
        Ok(self.sends.lock().expect("the sends").clone())
    }
}

/// A host that answers inside the write, once it has the connection to answer to.
struct Wire {
    connection: Mutex<Weak<Connection>>,
    storage: Arc<Memory>,
    written: Mutex<Vec<Value>>,
    /// What the storage held as each `turn.send` was written.
    kept_at_send: Mutex<Vec<usize>>,
    closed: AtomicBool,
}

impl Wire {
    fn new(storage: Arc<Memory>) -> Arc<Self> {
        Arc::new(Self {
            connection: Mutex::new(Weak::new()),
            storage,
            written: Mutex::new(Vec::new()),
            kept_at_send: Mutex::new(Vec::new()),
            closed: AtomicBool::new(false),
        })
    }

    fn deliver(&self, lines: &[Value]) {
        let Some(connection) = self.connection.lock().expect("the connection").upgrade() else {
            return;
        };
        for line in lines {
            connection.receive(format!("{line}\n").into_bytes());
        }
    }

    fn methods(&self) -> Vec<String> {
        self.written
            .lock()
            .expect("the lines")
            .iter()
            .map(|line| line["method"].as_str().unwrap_or("").to_owned())
            .collect()
    }

    fn answer(&self, request: &Value) -> Vec<Value> {
        let id = request["id"].clone();
        let ok = |value: Value| json!({"id": id, "ok": value});
        match request["method"].as_str().unwrap_or("") {
            "agent.info" => {
                let text = std::fs::read_to_string(
                    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                        .join("../../packages/agent-client/test-fixtures/wire-contract.json"),
                )
                .expect("the wire contract");
                let contract: Value = serde_json::from_str(&text).expect("JSON");
                vec![ok(
                    json!({"capabilities": {"sessionView": contract["capability"]}}),
                )]
            }
            "instance.info" => vec![ok(json!({
                "instance": "run-1",
                "sessions": [{"session": "s1", "state": "open", "working": false, "attached": false}],
                "answers": ["confirm", "run", "fetch", "ask", "trust"],
            }))],
            "session.attach" => {
                let row = json!({"id": 1, "turn": 1, "kind": "narration", "event": null, "data": {"text": "a \"quoted\" é"}, "resolved": false});
                let snapshot = json!({"sequence": 3, "turn": 1, "target": 1, "status": "waiting", "rows": [row], "omitted": 0,
                    "pending": {"row": 1, "request": 7, "kind": "ask", "supported": true, "data": {"questions": [{"question": "which?"}]}}});
                vec![
                    json!({"event": "session.view.snapshot", "session": request["params"]["session"], "data": snapshot}),
                    ok(json!({"version": 1, "sequence": 3, "omitted": 0})),
                ]
            }
            "turn.send" => {
                self.kept_at_send
                    .lock()
                    .expect("the sends")
                    .push(self.storage.sends.lock().expect("the sends").len());
                vec![ok(json!({"turn": 2, "target": 2}))]
            }
            "pair.begin" => Vec::new(),
            _ => vec![json!({"id": id, "error": {"code": "unknown_method", "message": "no"}})],
        }
    }
}

impl Transport for Wire {
    fn write_line(&self, line: String) -> Result<(), PlatformError> {
        if line.trim().is_empty() {
            return Ok(());
        }
        let request: Value = serde_json::from_str(&line).expect("JSON");
        self.written
            .lock()
            .expect("the lines")
            .push(request.clone());
        let answers = self.answer(&request);
        self.deliver(&answers);
        Ok(())
    }

    fn close_connection(&self) {
        self.closed.store(true, Ordering::SeqCst);
    }
}

/// The platform's connector: each attempt is kept for the test to finish.
#[derive(Default)]
struct Platform(Mutex<Vec<(String, Arc<Attempt>)>>);

impl Connector for Platform {
    fn connect(&self, address: String, attempt: Arc<Attempt>) {
        self.0
            .lock()
            .expect("the attempts")
            .push((address, attempt));
    }
}

impl Platform {
    fn attempt(&self) -> (String, Arc<Attempt>) {
        self.0
            .lock()
            .expect("the attempts")
            .pop()
            .expect("an attempt")
    }
}

#[derive(Default)]
struct Told {
    states: Mutex<Vec<LinkState>>,
    joined: Mutex<Vec<String>>,
    diagnostics: Mutex<Vec<String>>,
}

impl LinkListener for Told {
    fn on_event(&self, event: LinkEvent) {
        match event {
            LinkEvent::State { state } => self.states.lock().expect("the states").push(state),
            LinkEvent::Joined { session } => {
                self.joined.lock().expect("the joins").push(session.id());
            }
            _ => {}
        }
    }
    fn on_diagnostic(&self, message: String) {
        self.diagnostics
            .lock()
            .expect("the diagnostics")
            .push(message);
    }
}

fn settings() -> ClientSettings {
    ClientSettings {
        workspaces: Vec::new(),
        deadline_ms: None,
        keepalive_ms: None,
    }
}

fn backoff() -> Backoff {
    Backoff {
        first_ms: 1000,
        cap_ms: 4000,
        bound_ms: 6000,
    }
}

struct Phone {
    link: Arc<Link>,
    platform: Arc<Platform>,
    storage: Arc<Memory>,
    told: Arc<Told>,
    queue: Arc<Queue>,
}

fn phone() -> Phone {
    phone_with(backoff())
}

fn phone_with(backoff: Backoff) -> Phone {
    let storage = Arc::new(Memory::default());
    *storage.record.lock().expect("the record") = Some(PairingRecord {
        address: ADDRESS.into(),
        pin: host_key().key_hash().to_vec(),
        label: None,
        key_alias: "alias".into(),
    });
    let (platform, told, queue) = (
        Arc::new(Platform::default()),
        Arc::new(Told::default()),
        Arc::new(Queue::default()),
    );
    let link = Link::new(
        platform.clone(),
        storage.clone(),
        queue.clone(),
        told.clone(),
        settings(),
        backoff,
    );
    Phone {
        link,
        platform,
        storage,
        told,
        queue,
    }
}

/// Connect `phone` through its platform: the pin check passes on the host's certificate, the
/// handshake completes and the host serves the connection.
fn served(phone: &Phone) -> (Arc<Wire>, Arc<Connection>) {
    phone.link.foreground();
    let (address, attempt) = phone.platform.attempt();
    assert_eq!(address, ADDRESS);
    assert!(attempt.check_host(host_key().certificate().to_vec()));
    let wire = Wire::new(phone.storage.clone());
    let connection = attempt.connected(wire.clone()).expect("a connection");
    *wire.connection.lock().expect("the connection") = Arc::downgrade(&connection);
    connection.receive(b"{\"event\":\"agent.ready\",\"data\":{}}\n".to_vec());
    (wire, connection)
}

/// The platform connects through the link with the pin check the link hands it, and is told the
/// link's states; a host with another key ends the attempt as not the paired host, and the
/// attempt answers nothing a second time.
#[test]
fn the_platform_connects_through_the_link_and_is_told_its_states() {
    let first = phone();
    let (_wire, connection) = served(&first);
    assert_eq!(first.link.state(), LinkState::Connected);
    assert!(connection.ready());
    assert!(first.link.connection().is_some());
    assert_eq!(
        first.told.states.lock().expect("the states")[..2],
        [LinkState::Connecting, LinkState::Connected]
    );

    let other = phone();
    other.link.foreground();
    let (_, attempt) = other.platform.attempt();
    let stranger = Identity::generate("bravebot-host").expect("a key");
    assert!(!attempt.check_host(stranger.certificate().to_vec()));
    attempt.failed("the handshake was ended".into());
    assert_eq!(
        other.link.state(),
        LinkState::NotAccepted {
            reason: NotAccepted::NotThePairedHost
        }
    );
    attempt.failed("again".into());
    // A handshake that completes after the attempt ended has its transport closed.
    let late = Wire::new(other.storage.clone());
    assert!(attempt.connected(late.clone()).is_none());
    assert!(
        late.closed.load(Ordering::SeqCst),
        "a late connection was left open"
    );
}

/// A session joined through the exported interface shows its view with each payload as the JSON
/// value the host sent, whole, and a send through the link is kept through the platform's storage
/// before its line is written and dropped once answered.
#[test]
fn a_view_carries_its_payloads_whole_and_a_send_is_kept_before_it_is_written() {
    let phone = phone();
    let (wire, connection) = served(&phone);
    let session = now(connection.attach("s1".into()))
        .expect("answered")
        .expect("joined");
    let view: ViewState = session.view().expect("a view");
    assert_eq!(view.status, Status::Waiting);
    assert_eq!(view.rows.len(), 1);
    assert_eq!(view.rows[0].kind, RowKind::Narration);
    let payload: Value = serde_json::from_str(&view.rows[0].data_json).expect("JSON");
    assert_eq!(payload, json!({"text": "a \"quoted\" é"}));
    let pending = view.pending.expect("a question");
    let question: Value = serde_json::from_str(&pending.data_json).expect("JSON");
    assert_eq!(question, json!({"questions": [{"question": "which?"}]}));

    let sent = now(phone.link.send(session.clone(), "hello".into()))
        .expect("answered")
        .expect("sent");
    assert_eq!((sent.turn, sent.target), (2, 2));
    assert_eq!(*wire.kept_at_send.lock().expect("the sends"), [1]);
    assert!(phone.storage.sends.lock().expect("the sends").is_empty());
}

/// Answers that are not a JSON array are refused without anything sent.
#[test]
fn answers_that_are_not_a_json_array_are_refused_without_sending() {
    let phone = phone();
    let (wire, connection) = served(&phone);
    let session = now(connection.attach("s1".into()))
        .expect("answered")
        .expect("joined");
    for answers in ["not json", "{\"a\": 1}"] {
        let refused = now(session.answer(7, answers.into()))
            .expect("answered")
            .expect_err("refused");
        assert!(
            matches!(refused, BindingError::Unsupported { .. }),
            "{refused:?}"
        );
    }
    assert!(!wire.methods().contains(&"ask.reply".to_owned()));
}

/// A wait the timer sets is posted onto the platform's read queue when it falls due, and runs
/// only when the platform runs it; one cancelled first is never posted.
#[test]
fn a_wait_is_posted_onto_the_read_queue_when_due_and_a_cancelled_one_is_not() {
    let queue = Arc::new(Queue::default());
    let timer = QueueTimer::new(queue.clone());
    let fired = Arc::new(Mutex::new(Vec::new()));
    let (first, second) = (fired.clone(), fired.clone());
    // The cancelled wait falls due before the other, so a cancel that did nothing would have it
    // posted by the time the other is, and the margin is wide enough that the test thread is not
    // held off until after it falls due.
    let cancel = timer.schedule(
        Duration::from_millis(500),
        Box::new(move || second.lock().expect("fired").push("cancelled")),
    );
    cancel();
    let _keep = timer.schedule(
        Duration::from_millis(600),
        Box::new(move || first.lock().expect("fired").push("due")),
    );
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while queue.0.lock().expect("the queue").is_empty() {
        assert!(std::time::Instant::now() < deadline, "nothing was posted");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(
        fired.lock().expect("fired").is_empty(),
        "a wait ran before the platform ran it"
    );
    assert_eq!(queue.run_all(), 1, "a cancelled wait was posted");
    assert_eq!(*fired.lock().expect("fired"), ["due"]);
}

/// A task the platform runs twice runs once.
#[test]
fn a_queued_task_runs_once() {
    let count = Arc::new(Mutex::new(0));
    let counted = count.clone();
    let task = QueuedTask::new(Box::new(move || *counted.lock().expect("count") += 1));
    task.run();
    task.run();
    assert_eq!(*count.lock().expect("count"), 1);
}

/// The link's wait after a refusal is posted onto the platform's read queue, and the next attempt
/// is made when the platform runs it.
#[test]
fn the_links_wait_after_a_refusal_runs_on_the_read_queue() {
    let phone = phone_with(Backoff {
        first_ms: 10,
        cap_ms: 10,
        bound_ms: 1000,
    });
    phone.link.foreground();
    let (_, attempt) = phone.platform.attempt();
    attempt.failed("refused".into());
    assert!(matches!(phone.link.state(), LinkState::Waiting { .. }));
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while phone.queue.0.lock().expect("the queue").is_empty() {
        assert!(
            std::time::Instant::now() < deadline,
            "the wait was not posted"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(
        phone.platform.0.lock().expect("the attempts").is_empty(),
        "the next attempt was made off the read queue"
    );
    phone.queue.run_all();
    assert_eq!(phone.platform.0.lock().expect("the attempts").len(), 1);
}

/// A pairing through the exported interface sends the host's proof as the connection's first
/// line, shows a six-digit code, and keeps the record through the platform's storage once the
/// host pairs the phone; it is waited for once.
#[test]
fn a_pairing_keeps_its_record_through_the_platforms_storage() {
    let address: std::net::SocketAddr = ADDRESS.parse().expect("an address");
    let link = invitation::link(&host_key().key_hash(), &[address], &[9u8; 32]);
    let invitation = read_invitation(link).expect("an invitation");
    assert_eq!(invitation.host(), host_key().key_hash().to_vec());
    assert_eq!(invitation.addresses(), [ADDRESS]);
    let phone = Identity::generate("a-phone").expect("a key");
    let storage = Arc::new(Memory::default());
    let wire = Wire::new(storage.clone());
    let flow = PairingFlow::begin(
        invitation,
        PairingDetails {
            address: ADDRESS.into(),
            exporter: vec![1; 32],
            phone_certificate: phone.certificate().to_vec(),
            host_certificate: host_key().certificate().to_vec(),
            label: Some("kitchen".into()),
            key_alias: "alias-1".into(),
        },
        wire.clone(),
        storage.clone(),
        Arc::new(Queue::default()),
        settings(),
    )
    .expect("a pairing");
    assert_eq!(wire.methods(), ["pair.begin"]);
    assert_eq!(flow.code().len(), 6);
    assert!(flow.code().chars().all(|c| c.is_ascii_digit()));
    flow.connection()
        .receive(b"{\"id\":1,\"ok\":{\"paired\":true}}\n".to_vec());
    let record = now(flow.paired()).expect("answered").expect("paired");
    assert_eq!(record.pin, host_key().key_hash().to_vec());
    assert_eq!(record.label.as_deref(), Some("kitchen"));
    assert_eq!(storage.pairing(), Ok(Some(record)));
    let again = now(flow.paired()).expect("answered").expect_err("refused");
    assert!(matches!(again, BindingError::Unsupported { .. }));
}

/// A pairing record or a pin the platform passes in a shape the client cannot use is refused.
#[test]
fn a_record_or_pin_in_a_shape_the_client_cannot_use_is_refused() {
    let bad_address = PairingRecord {
        address: "nowhere".into(),
        pin: vec![0; 32],
        label: None,
        key_alias: "a".into(),
    };
    assert!(matches!(
        core::pairing::PairingRecord::try_from(bad_address),
        Err(BindingError::Unsupported { .. })
    ));
    let short_pin = PairingRecord {
        address: ADDRESS.into(),
        pin: vec![0; 31],
        label: None,
        key_alias: "a".into(),
    };
    assert!(matches!(
        core::pairing::PairingRecord::try_from(short_pin),
        Err(BindingError::Unsupported { .. })
    ));
    assert_eq!(
        check_pin(host_key().certificate().to_vec(), vec![0; 3]),
        PinCheck::Differs
    );
    assert_eq!(
        check_pin(
            host_key().certificate().to_vec(),
            host_key().key_hash().to_vec()
        ),
        PinCheck::Matches
    );
}

/// Each of the core's failures reaches the platform with its code and outcome.
#[test]
fn a_failure_keeps_its_code_and_outcome() {
    let rejected: BindingError = core::ClientError::Rpc {
        code: "bad_request".into(),
        message: "no".into(),
        outcome: core::Outcome::Rejected,
        reason: Some("past_ceiling".into()),
    }
    .into();
    assert_eq!(
        rejected,
        BindingError::Rpc {
            code: "bad_request".into(),
            detail: "no".into(),
            outcome: Outcome::Rejected,
            reason: Some("past_ceiling".into())
        }
    );
    let unknown: BindingError = core::ClientError::UnknownSend {
        message_id: "m-1".into(),
        code: "agent_gone".into(),
        message: "cut".into(),
    }
    .into();
    assert!(matches!(unknown, BindingError::UnknownSend { message_id, .. } if message_id == "m-1"));
    let refusal = crate::ffi::Failure::from(core::ClientError::JoinRefused {
        reason: core::JoinRefusal::ClosedWhileAGrantHolds,
        message: "held".into(),
    });
    assert_eq!(refusal.code.as_deref(), Some("not_allowed"));
    assert_eq!(
        refusal.refusal,
        Some(crate::ffi::JoinRefusal::ClosedWhileAGrantHolds)
    );
}

/// A wait cancelled after it was posted does nothing when the platform runs it.
#[test]
fn a_wait_cancelled_after_it_was_posted_does_nothing() {
    let queue = Arc::new(Queue::default());
    let timer = QueueTimer::new(queue.clone());
    let fired = Arc::new(AtomicBool::new(false));
    let seen = fired.clone();
    let cancel = timer.schedule(
        Duration::from_millis(5),
        Box::new(move || seen.store(true, Ordering::SeqCst)),
    );
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while queue.0.lock().expect("the queue").is_empty() {
        assert!(std::time::Instant::now() < deadline, "nothing was posted");
        std::thread::sleep(Duration::from_millis(5));
    }
    cancel();
    assert_eq!(queue.run_all(), 1);
    assert!(!fired.load(Ordering::SeqCst), "a cancelled wait ran");
}

/// A storage that cannot read the kept sends throws, and the link says so, rather than taking the
/// failure for no kept sends.
#[test]
fn a_storage_that_cannot_read_the_kept_sends_is_told_as_a_failure() {
    let phone = phone();
    phone.storage.unreadable.store(true, Ordering::SeqCst);
    served(&phone);
    let diagnostics = phone.told.diagnostics.lock().expect("the diagnostics");
    assert!(
        diagnostics
            .iter()
            .any(|message| message.contains("the kept sends could not be read")),
        "{diagnostics:?}"
    );
}

/// A wait for a pairing's answer that the caller gives up leaves the answer to the next wait.
#[test]
fn a_pairing_wait_given_up_leaves_the_answer_to_the_next() {
    let address: std::net::SocketAddr = ADDRESS.parse().expect("an address");
    let link = invitation::link(&host_key().key_hash(), &[address], &[9u8; 32]);
    let invitation = read_invitation(link).expect("an invitation");
    let phone = Identity::generate("a-phone").expect("a key");
    let storage = Arc::new(Memory::default());
    let flow = PairingFlow::begin(
        invitation,
        PairingDetails {
            address: ADDRESS.into(),
            exporter: vec![1; 32],
            phone_certificate: phone.certificate().to_vec(),
            host_certificate: host_key().certificate().to_vec(),
            label: None,
            key_alias: "alias-1".into(),
        },
        Wire::new(storage.clone()),
        storage.clone(),
        Arc::new(Queue::default()),
        settings(),
    )
    .expect("a pairing");
    assert!(now(flow.paired()).is_none(), "answered before the host did");
    flow.connection()
        .receive(b"{\"id\":1,\"ok\":{\"paired\":true}}\n".to_vec());
    assert!(now(flow.paired()).expect("answered").is_ok());
}

/// A platform queue that throws on a post loses that wait, and the timer goes on posting the next.
#[test]
fn a_post_that_throws_does_not_stop_the_timer() {
    let queue = Arc::new(Queue::default());
    queue.1.store(true, Ordering::SeqCst);
    let timer = QueueTimer::new(queue.clone());
    let fired = Arc::new(AtomicBool::new(false));
    let seen = fired.clone();
    let _lost = timer.schedule(Duration::from_millis(5), Box::new(|| {}));
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while queue.1.load(Ordering::SeqCst) {
        assert!(std::time::Instant::now() < deadline, "nothing was posted");
        std::thread::sleep(Duration::from_millis(5));
    }
    let _next = timer.schedule(
        Duration::from_millis(5),
        Box::new(move || seen.store(true, Ordering::SeqCst)),
    );
    while queue.0.lock().expect("the queue").is_empty() {
        assert!(
            std::time::Instant::now() < deadline,
            "the timer stopped after a post threw"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    queue.run_all();
    assert!(fired.load(Ordering::SeqCst));
}

/// Sets a short wait on `timer` and waits, with a deadline, until it is posted, then checks that it
/// was the only post. The timer posts its waits in the order they fall due, so a wait set earlier
/// that fell due by mistake would be posted with or before this one.
fn only_a_short_wait_is_posted(timer: &QueueTimer, queue: &Queue) {
    let fired = Arc::new(AtomicBool::new(false));
    let seen = fired.clone();
    let _short = timer.schedule(
        Duration::from_millis(5),
        Box::new(move || seen.store(true, Ordering::SeqCst)),
    );
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while queue.0.lock().expect("the queue").is_empty() {
        assert!(
            std::time::Instant::now() < deadline,
            "the short wait was not posted"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(
        queue.run_all(),
        1,
        "a wait that should not fall due was posted"
    );
    assert!(
        fired.load(Ordering::SeqCst),
        "the post was not the short wait"
    );
}

/// A wait too long to add to the clock never falls due, and does not panic.
#[test]
fn a_wait_too_long_for_the_clock_never_falls_due() {
    let queue = Arc::new(Queue::default());
    let timer = QueueTimer::new(queue.clone());
    let cancel = timer.schedule(Duration::MAX, Box::new(|| {}));
    only_a_short_wait_is_posted(&timer, &queue);
    cancel();
}

/// A second wait for a pairing's answer while one is under way is refused, since only one can be
/// woken; once the first is given up, the next waits.
#[test]
fn a_second_wait_for_a_pairing_while_one_is_under_way_is_refused() {
    let address: std::net::SocketAddr = ADDRESS.parse().expect("an address");
    let link = invitation::link(&host_key().key_hash(), &[address], &[9u8; 32]);
    let invitation = read_invitation(link).expect("an invitation");
    let phone = Identity::generate("a-phone").expect("a key");
    let storage = Arc::new(Memory::default());
    let flow = PairingFlow::begin(
        invitation,
        PairingDetails {
            address: ADDRESS.into(),
            exporter: vec![1; 32],
            phone_certificate: phone.certificate().to_vec(),
            host_certificate: host_key().certificate().to_vec(),
            label: None,
            key_alias: "alias-1".into(),
        },
        Wire::new(storage.clone()),
        storage.clone(),
        Arc::new(Queue::default()),
        settings(),
    )
    .expect("a pairing");
    let mut first = Box::pin(flow.paired());
    assert!(now(first.as_mut()).is_none());
    let second = now(flow.paired()).expect("answered").expect_err("refused");
    assert!(
        matches!(second, BindingError::Unsupported { .. }),
        "{second:?}"
    );
    drop(first);
    let mut third = Box::pin(flow.paired());
    assert!(
        now(third.as_mut()).is_none(),
        "the wait after a given-up one was refused"
    );
    flow.connection()
        .receive(b"{\"id\":1,\"ok\":{\"paired\":true}}\n".to_vec());
    assert!(now(third).expect("answered").is_ok());
}

/// The longest wait the platform can pass, `u64::MAX` milliseconds, is set like any other and is
/// not posted while the app runs.
#[test]
fn the_longest_wait_the_platform_can_pass_is_not_posted() {
    let queue = Arc::new(Queue::default());
    let timer = QueueTimer::new(queue.clone());
    let cancel = timer.schedule(Duration::from_millis(u64::MAX), Box::new(|| {}));
    only_a_short_wait_is_posted(&timer, &queue);
    cancel();
}

/// A pairing record the platform's storage returns in a shape the client cannot use is a failure
/// of the storage: the link says so and holds the phone as not paired.
#[test]
fn a_pairing_record_the_client_cannot_use_leaves_the_phone_not_paired() {
    let phone = phone();
    *phone.storage.record.lock().expect("the record") = Some(PairingRecord {
        address: "nowhere".into(),
        pin: host_key().key_hash().to_vec(),
        label: None,
        key_alias: "alias".into(),
    });
    phone.link.foreground();
    assert_eq!(phone.link.state(), LinkState::NotPaired);
    assert!(phone.platform.0.lock().expect("the attempts").is_empty());
    let diagnostics = phone.told.diagnostics.lock().expect("the diagnostics");
    assert!(
        diagnostics
            .iter()
            .any(|message| message.contains("the pairing could not be read")),
        "{diagnostics:?}"
    );
}

/// A connection whose close throws, as a Kotlin `closeConnection` that throws does.
struct ThrowsOnClose;

impl Transport for ThrowsOnClose {
    fn write_line(&self, _line: String) -> Result<(), PlatformError> {
        Ok(())
    }

    #[expect(
        clippy::panic,
        reason = "UniFFI makes a throw in close_connection a panic, which this fake stands in for"
    )]
    fn close_connection(&self) {
        panic!("the platform could not close the connection");
    }
}

/// The phone's key, signing through the platform's interface, or throwing as a Kotlin `sign`
/// that throws does.
struct Key(Option<Identity>);

impl Signer for Key {
    fn sign(&self, message: Vec<u8>) -> Option<Vec<u8>> {
        let key = self.0.as_ref().expect("the platform could not sign");
        key.sign(&message).ok()
    }
}

/// A connection whose close throws still ends a late attempt, and one of a link that is gone,
/// as none; a signer that throws gets no certificate, as one that does not sign.
#[test]
fn a_close_or_a_signature_that_throws_ends_as_one_that_failed() {
    let ended = phone();
    ended.link.foreground();
    let (_, attempt) = ended.platform.attempt();
    attempt.failed("the handshake was ended".into());
    assert!(attempt.connected(Arc::new(ThrowsOnClose)).is_none());

    let Phone { link, platform, .. } = phone();
    link.foreground();
    let (_, attempt) = platform.attempt();
    drop(link);
    assert!(attempt.connected(Arc::new(ThrowsOnClose)).is_none());

    let held = Identity::generate("bravebot-phone").expect("a key");
    let point = held.public_point().to_vec();
    assert!(phone_certificate(point.clone(), Arc::new(Key(Some(held)))).is_ok());
    assert!(matches!(
        phone_certificate(point, Arc::new(Key(None))),
        Err(BindingError::Unsupported { .. })
    ));
}
