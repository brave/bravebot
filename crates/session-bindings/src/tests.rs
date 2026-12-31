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
use crate::ffi::given::{
    acted_last_message, added_line_message, ambient_entry_message, approval_state_message,
    asked_kind_announcement, asked_kind_message, attached_message, call_state_message,
    composer_control_message, composer_note_message, counts_message, effect_message,
    elided_message, end_reason_message, failure_message, hidden_message, intent_message,
    kept_line_message, label_message, link_message, list_status_message, not_here_message,
    omitted_message, own_answer_message, pairing_message, preview_message, problem_message,
    programs_message, project_message, questions_message, reach_message, ready_in_message,
    remark_message, removed_line_message, session_state_message, stopped_how_message,
    suggested_prompt_messages, unreadable_message, vetted_message, watch_message, way_out_message,
    went_message,
};
use crate::ffi::{
    ApprovalState, AskedKind, Backoff, BindingError, CallState, CardBody, ChatScreen,
    ClientSettings, ComposerControl, ComposerNote, EndReason, Fill, HostAddress, Intent, KeptSend,
    Label, LinkState, ListStatus, Message, NotAccepted, NotHereReason, Outcome, PairingDetails,
    PairingNote, PairingRecord, PinCheck, PlatformError, Problem, PromptAnswer, Reach, RowChange,
    RowKind, Segment, SessionState, SessionsScreen, Status, ViewState, WayOut, Went, chat_fixtures,
};
use crate::objects::{
    Attempt, ChatListener, ChatPresenter, Connection, Connector, Link, LinkEvent, LinkListener,
    PairingFlow, QueuedTask, ReadQueue, SessionsListener, SessionsPresenter, Signer, Storage,
    Transport, check_pin, phone_certificate, read_invitation,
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

/// [`ADDRESS`] as the platform is given it.
fn host_address() -> HostAddress {
    HostAddress {
        ip: vec![192, 0, 2, 7],
        port: 4711,
    }
}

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
    /// While set, the host answers nothing, so a request waits.
    silent: AtomicBool,
    /// The kind and the payload of the question the session waits on when it is joined.
    waiting: Mutex<(String, Value)>,
    /// What the host answers a cancel with: whether it stopped the turn.
    cancelled: AtomicBool,
    /// Whether the host says it can name the turn a cancel is for.
    names_targets: AtomicBool,
    /// The code the host refuses a send and a reply with, while set.
    refusing: Mutex<Option<String>>,
    /// While set, the host answers requests of this method with nothing and the rest as usual.
    holding: Mutex<Option<String>>,
    /// Requests of a method the host refuses as `not_allowed` with a reason, by the method and the
    /// reason.
    refusing_with_reason: Mutex<Option<(String, String)>>,
}

impl Wire {
    fn new(storage: Arc<Memory>) -> Arc<Self> {
        Arc::new(Self {
            connection: Mutex::new(Weak::new()),
            storage,
            written: Mutex::new(Vec::new()),
            kept_at_send: Mutex::new(Vec::new()),
            closed: AtomicBool::new(false),
            silent: AtomicBool::new(false),
            waiting: Mutex::new(("ask".into(), asked())),
            cancelled: AtomicBool::new(true),
            names_targets: AtomicBool::new(false),
            refusing: Mutex::new(None),
            holding: Mutex::new(None),
            refusing_with_reason: Mutex::new(None),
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
        let method = request["method"].as_str().unwrap_or("");
        if let Some((refused, reason)) = self
            .refusing_with_reason
            .lock()
            .expect("the refusal")
            .clone()
            && refused == method
        {
            return vec![
                json!({"id": id, "error": {"code": "not_allowed", "message": "for a person", "reason": reason}}),
            ];
        }
        if matches!(method, "turn.send" | "ask.reply" | "confirm.reply")
            && let Some(code) = self.refusing.lock().expect("the refusal").clone()
        {
            return vec![json!({"id": id, "error": {"code": code, "message": "refused"}})];
        }
        match request["method"].as_str().unwrap_or("") {
            "agent.info" => {
                let text = std::fs::read_to_string(
                    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                        .join("../../packages/agent-client/test-fixtures/wire-contract.json"),
                )
                .expect("the wire contract");
                let contract: Value = serde_json::from_str(&text).expect("JSON");
                let mut capabilities = json!({"sessionView": contract["capability"]});
                if self.names_targets.load(Ordering::SeqCst) {
                    capabilities["actionTargets"] = contract["actionTargets"].clone();
                }
                vec![ok(json!({ "capabilities": capabilities }))]
            }
            "instance.info" => vec![ok(json!({
                "instance": "run-1",
                "sessions": [{"session": "s1", "state": "open", "working": false, "attached": false}],
                "answers": ["confirm", "run", "fetch", "ask", "trust"],
            }))],
            "session.attach" => {
                let (waiting_kind, waiting_data) =
                    self.waiting.lock().expect("the question").clone();
                let row = json!({"id": 1, "turn": 1, "kind": "narration", "event": null, "data": {"text": "a \"quoted\" é"}, "resolved": false});
                let snapshot = json!({"sequence": 3, "turn": 1, "target": 1, "status": "waiting", "rows": [row], "omitted": 0,
                    "pending": {"row": 1, "request": 7, "kind": waiting_kind, "supported": true, "data": waiting_data}});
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
            "ask.reply" | "confirm.reply" => vec![ok(Value::Null)],
            "turn.cancel" => vec![ok(
                json!({"cancelled": self.cancelled.load(Ordering::SeqCst)}),
            )],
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
        if self.holding.lock().expect("the held method").as_deref() == request["method"].as_str() {
            return Ok(());
        }
        if self.silent.load(Ordering::SeqCst) {
            return Ok(());
        }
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
struct Platform(Mutex<Vec<(HostAddress, Arc<Attempt>)>>);

impl Connector for Platform {
    fn connect(&self, address: HostAddress, attempt: Arc<Attempt>) {
        self.0
            .lock()
            .expect("the attempts")
            .push((address, attempt));
    }
}

impl Platform {
    fn attempt(&self) -> (HostAddress, Arc<Attempt>) {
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
    assert_eq!(address, host_address());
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

/// The agent's question the fake host has waiting, as the bridge sends one.
fn asked() -> Value {
    json!({"request": 7, "prompts": [{
        "header": "Branch", "question": "which?", "multiple": false, "key": "b",
        "place": null, "last": true, "rows": [{"index": 0, "label": "main", "detail": null}],
    }]})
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
    assert_eq!(question, asked());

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
    assert_eq!(invitation.addresses(), [host_address()]);
    assert_eq!(invitation.address_texts(), [ADDRESS]);
    assert_eq!(
        invitation.key_start(),
        invitation::spoken(&host_key().key_hash())
            .split(' ')
            .take(2)
            .collect::<Vec<_>>()
            .join(" ")
    );
    let phone = Identity::generate("a-phone").expect("a key");
    let storage = Arc::new(Memory::default());
    let wire = Wire::new(storage.clone());
    let flow = PairingFlow::begin(
        invitation,
        PairingDetails {
            address: host_address(),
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
            address: host_address(),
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
            address: host_address(),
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

/// The platform's listener of the chat screen, which keeps each screen it is told.
#[derive(Default)]
struct Screens(Mutex<Vec<(ChatScreen, Vec<RowChange>)>>);

impl ChatListener for Screens {
    fn on_chat(&self, screen: ChatScreen, changes: Vec<RowChange>) {
        self.0.lock().expect("the screens").push((screen, changes));
    }
}

impl Screens {
    fn last(&self) -> Option<ChatScreen> {
        self.0
            .lock()
            .expect("the screens")
            .last()
            .map(|(screen, _)| screen.clone())
    }
}

/// A presenter of the fake host's session, with the connection it is served on, which the fake
/// wire holds only weakly and so must outlive the test.
struct Presented {
    wire: Arc<Wire>,
    presenter: Arc<ChatPresenter>,
    screens: Arc<Screens>,
    connection: Arc<Connection>,
}

fn presented(phone: &Phone, answers: &[&str]) -> Presented {
    presented_with(phone, answers, |_| {})
}

/// [`presented`], with `setup` given the fake host before the session is joined.
fn presented_with(phone: &Phone, answers: &[&str], setup: impl FnOnce(&Wire)) -> Presented {
    let (wire, connection) = served(phone);
    setup(&wire);
    let session = now(connection.attach("s1".into()))
        .expect("answered")
        .expect("joined");
    let screens = Arc::new(Screens::default());
    let presenter = ChatPresenter::new(
        phone.link.clone(),
        session,
        answers.iter().map(|kind| (*kind).to_owned()).collect(),
        Some("storefront".into()),
        None,
        true,
        screens.clone(),
    );
    Presented {
        wire,
        presenter,
        screens,
        connection,
    }
}

/// The presenter tells the platform the chat screen at once, with its rows as insertions, and a
/// send through it is accepted and kept before its line is written.
#[test]
fn the_presenter_tells_the_screen_with_its_rows_as_changes_and_sends_through_the_link() {
    let phone = phone();
    let Presented {
        wire,
        presenter,
        screens,
        connection: _connection,
    } = presented(&phone, &["confirm", "run", "fetch", "ask"]);
    let told = screens.0.lock().expect("the screens").clone();
    let (first, changes) = &told[0];
    assert!(matches!(changes.as_slice(), [RowChange::Inserted { at: 0, row }] if row.id == 1));
    assert_eq!(first.composer.control, ComposerControl::Cancel);
    assert!(
        matches!(&first.card, Some(card) if card.request == Some(7) && card.answers.enabled
        && matches!(card.body, CardBody::Ask { .. }))
    );
    assert_eq!(presenter.rows().len(), 1);
    assert!(now(presenter.send("hello".into())).expect("answered"));
    assert_eq!(*wire.kept_at_send.lock().expect("the sends"), [1]);
    assert!(
        screens
            .last()
            .is_some_and(|screen| screen.composer.note.is_none())
    );
}

/// An answer goes to the request the card showed, and none goes while the app is in the
/// background, however the platform asks for it.
#[test]
fn an_answer_goes_to_the_request_the_card_showed_and_none_works_in_the_background() {
    let phone = phone();
    let Presented {
        wire,
        presenter,
        screens,
        connection: _connection,
    } = presented(&phone, &["confirm", "run", "fetch", "ask"]);
    presenter.set_foreground(false);
    assert!(screens.last().is_some_and(
        |screen| matches!(&screen.card, Some(card) if card.answers.offered && !card.answers.enabled)
    ));
    now(presenter.decline(7)).expect("answered");
    assert!(
        !wire.methods().iter().any(|method| method == "ask.reply"),
        "an answer went from the background"
    );
    presenter.set_foreground(true);
    assert!(
        screens
            .last()
            .is_some_and(|screen| matches!(&screen.card, Some(card) if card.answers.enabled))
    );
    now(presenter.decline(7)).expect("answered");
    let replies: Vec<Value> = wire
        .written
        .lock()
        .expect("the lines")
        .iter()
        .filter(|line| line["method"] == "ask.reply")
        .cloned()
        .collect();
    assert_eq!(replies.len(), 1);
    assert_eq!(replies[0]["params"]["request"], 7);
    assert!(
        screens
            .last()
            .is_some_and(|screen| screen.composer.note.is_none())
    );
}

/// An answer the client will not send, such as a yes to the agent's questions, which are not an
/// approval, says why on the composer's line and sends nothing.
#[test]
fn an_answer_the_client_will_not_send_says_why_and_sends_nothing() {
    let phone = phone();
    let Presented {
        wire,
        presenter,
        screens,
        connection: _connection,
    } = presented(&phone, &["confirm", "run", "fetch", "ask"]);
    // The yes of the agent's questions is open once a question has an answer.
    presenter.choose(7, 0, 0);
    now(presenter.decide(7, true)).expect("answered");
    assert!(screens.last().is_some_and(|screen| matches!(
        &screen.composer.note,
        Some(ComposerNote::Problem {
            problem: Problem::NotSent { .. }
        })
    )));
    assert!(
        !wire
            .methods()
            .iter()
            .any(|method| method.ends_with(".reply"))
    );
}

/// The fixtures the apps' screenshot tests draw are exported whole.
#[test]
fn the_fixtures_are_exported_whole() {
    let fixtures = chat_fixtures();
    assert_eq!(
        fixtures.len(),
        bravebot_session_presenter::fixtures::fixtures().len()
    );
    assert!(
        fixtures
            .iter()
            .any(|fixture| fixture.name == "card-write" && !fixture.rows.is_empty())
    );
}

/// A choice the platform reports is what the presenter sends, to the request the card showed, and
/// nothing is sent while no question has an answer.
#[test]
fn the_answers_sent_are_the_ones_the_card_shows() {
    let phone = phone();
    let Presented {
        wire,
        presenter,
        screens,
        connection: _connection,
    } = presented(&phone, &["confirm", "run", "fetch", "ask"]);
    now(presenter.send_answers(7)).expect("answered");
    assert!(!wire.methods().iter().any(|method| method == "ask.reply"));
    presenter.choose(7, 0, 0);
    assert!(screens.last().is_some_and(|screen| matches!(&screen.card,
        Some(card) if matches!(&card.body, CardBody::Ask { prompts, answered: true }
            if prompts[0].answer == PromptAnswer::Chosen { indices: vec![0] }))));
    now(presenter.send_answers(7)).expect("answered");
    let reply = wire
        .written
        .lock()
        .expect("the lines")
        .iter()
        .find(|line| line["method"] == "ask.reply")
        .cloned();
    assert!(
        matches!(&reply, Some(reply) if reply["params"]["request"] == 7
        && reply["params"]["answers"] == json!([{"chosen": [0]}])),
        "{reply:?}"
    );
}

/// The platform's listener of the sessions drawer, which keeps each drawer it is told.
#[derive(Default)]
struct Drawers(Mutex<Vec<SessionsScreen>>);

impl SessionsListener for Drawers {
    fn on_sessions(&self, screen: SessionsScreen) {
        self.0.lock().expect("the drawers").push(screen);
    }
}

impl Drawers {
    fn last(&self) -> Option<SessionsScreen> {
        self.0.lock().expect("the drawers").last().cloned()
    }
}

/// The drawer lists the host's sessions, and a pick opens one and puts it on screen, after which
/// its row follows its live view. Picking the session on screen opens nothing, and a session the
/// host will not make is said in the drawer until the drawer is opened again.
#[test]
fn the_drawer_lists_opens_and_says_what_failed() {
    let phone = phone();
    let (wire, connection) = served(&phone);
    let drawers = Arc::new(Drawers::default());
    let drawer = SessionsPresenter::new(
        connection.clone(),
        vec!["storefront".into()],
        vec!["confirm".into(), "ask".into()],
        None,
        drawers.clone(),
    );
    assert!(
        drawers
            .last()
            .is_some_and(|screen| screen.status == ListStatus::Asking)
    );
    now(drawer.refresh()).expect("answered");
    assert!(
        drawers
            .last()
            .is_some_and(|screen| screen.status == ListStatus::Listed
                && screen.rows.len() == 1
                && screen.rows[0].state == SessionState::Ready)
    );
    let opened = now(drawer.clone().pick("s1".into())).expect("answered");
    assert!(opened.is_some_and(|session| session.id() == "s1"));
    assert!(drawers.last().is_some_and(|screen| screen.rows[0].selected
        && screen.rows[0].state == SessionState::NeedsYourAnswer
        && screen.rows[0].answer));
    let attaches = |wire: &Wire| {
        wire.methods()
            .iter()
            .filter(|method| *method == "session.attach")
            .count()
    };
    let before = attaches(&wire);
    assert!(
        now(drawer.clone().pick("s1".into()))
            .expect("answered")
            .is_none()
    );
    assert_eq!(attaches(&wire), before);
    assert!(
        now(drawer.clone().new_session("storefront".into(), false))
            .expect("answered")
            .is_none()
    );
    assert!(
        drawers
            .last()
            .is_some_and(|screen| screen.problem.is_some() && screen.rows[0].selected)
    );
    drawer.opened();
    assert!(
        drawers
            .last()
            .is_some_and(|screen| screen.problem.is_none())
    );
}

/// A listener that calls back into the presenter from inside its call is told the screen that
/// makes after the one it is in, and nothing waits on the presenter's own lock.
#[test]
fn a_listener_may_call_back_into_the_presenter() {
    struct Reentering {
        presenter: std::sync::OnceLock<Weak<ChatPresenter>>,
        armed: AtomicBool,
        told: Mutex<Vec<bool>>,
    }
    impl ChatListener for Reentering {
        fn on_chat(&self, screen: ChatScreen, _changes: Vec<RowChange>) {
            let enabled = screen
                .card
                .as_ref()
                .is_some_and(|card| card.answers.enabled);
            self.told.lock().expect("the screens").push(enabled);
            if self.armed.swap(false, Ordering::SeqCst)
                && let Some(presenter) = self.presenter.get().and_then(Weak::upgrade)
            {
                presenter.set_foreground(true);
            }
        }
    }
    let phone = phone();
    let (_wire, connection) = served(&phone);
    let session = now(connection.attach("s1".into()))
        .expect("answered")
        .expect("joined");
    let listener = Arc::new(Reentering {
        presenter: std::sync::OnceLock::new(),
        armed: AtomicBool::new(false),
        told: Mutex::new(Vec::new()),
    });
    let presenter = ChatPresenter::new(
        phone.link.clone(),
        session,
        vec!["ask".into()],
        None,
        None,
        true,
        listener.clone(),
    );
    assert!(listener.presenter.set(Arc::downgrade(&presenter)).is_ok());
    listener.armed.store(true, Ordering::SeqCst);
    let (done, finished) = std::sync::mpsc::channel();
    let calling = presenter.clone();
    std::thread::spawn(move || {
        calling.set_foreground(false);
        // The test may have stopped waiting, in which case nobody receives this.
        done.send(()).ok();
    });
    assert!(
        finished.recv_timeout(Duration::from_secs(10)).is_ok(),
        "the presenter waited on itself"
    );
    let told = listener.told.lock().expect("the screens").clone();
    assert_eq!(told[told.len() - 2..], [false, true]);
}

/// A command the host's session waits on, as the bridge sends one.
fn waiting_run(private_value: bool) -> Value {
    json!({
        "request": 7,
        "stages": [{
            "program": "npm", "resolved": "/usr/local/bin/npm", "binary": "/usr/local/bin/node",
            "shownBinary": "/usr/local/bin/node", "startedAs": "/usr/local/bin/npm",
            "args": ["test"], "display": "npm test",
        }],
        "directory": "/work/storefront", "shownDirectory": "/work/storefront",
        "line": "npm test", "plan": "npm test", "writes": [], "shownWrites": [],
        "protected": false, "stdin": null, "releasesPrivate": false,
        "privateValue": private_value, "requestedScopes": [], "canBeRemembered": true,
        "ambient": [], "vouches": [],
        "confinement": {
            "heading": "Limited to", "directories": ["/work/storefront"],
            "shownDirectories": ["/work/storefront"], "sentences": ["Cannot reach the network."],
        },
        "notSandboxed": null, "unconfined": false, "unconfinedNote": null,
        "notRememberedNote": null, "summary": "Run the project's tests",
    })
}

/// An address the host's session waits on, as the bridge sends one.
fn waiting_fetch(private_value: bool) -> Value {
    json!({
        "request": 7, "url": "https://releases.example.net/2.4", "host": "releases.example.net",
        "redirectedFrom": null, "maySession": true, "privateValue": private_value,
        "ambient": [], "summary": "Fetch the release notes",
    })
}

/// A command or an address that carries a value the person registered as private says so on the
/// card the platform is given, and one that does not says it does not.
#[test]
fn a_run_or_fetch_card_says_whether_it_carries_a_private_value() {
    for private_value in [true, false] {
        for kind in ["run", "fetch"] {
            let data = if kind == "run" {
                waiting_run(private_value)
            } else {
                waiting_fetch(private_value)
            };
            let phone = phone();
            let Presented {
                screens,
                presenter: _presenter,
                connection: _connection,
                ..
            } = presented_with(&phone, &["run", "fetch"], |wire| {
                *wire.waiting.lock().expect("the question") = (kind.into(), data);
            });
            let carried = screens.last().and_then(|screen| match screen.card?.body {
                CardBody::Run { card } => Some(card.private_value),
                CardBody::Fetch { card } => Some(card.private_value),
                _ => None,
            });
            assert_eq!(
                carried,
                Some(private_value),
                "a {kind} card with privateValue {private_value}"
            );
        }
    }
}

/// A write the host's session waits on, as the bridge sends one.
fn waiting_write() -> Value {
    json!({
        "request": 7, "path": "notes.md", "shownPath": "notes.md", "intent": "edit",
        "untrusted": false, "remark": null, "credentials": [], "writtenSinceCheckout": false,
        "lineEndings": null, "hidden": 0, "hiddenNote": null, "outgoing": null, "existing": true, "added": 1,
        "removed": 0, "exact": true, "changes": [{"kind": "added", "text": "x"}],
    })
}

fn replies(wire: &Wire, method: &str) -> usize {
    wire.methods()
        .iter()
        .filter(|written| *written == method)
        .count()
}

/// The host's answer to a join of `session` that the fake host held back: its snapshot, with a
/// question waiting, and then its reply.
fn answer_join(wire: &Wire, session: &str) {
    let id = wire
        .written
        .lock()
        .expect("the lines")
        .iter()
        .rev()
        .find(|line| line["method"] == "session.attach" && line["params"]["session"] == session)
        .map(|line| line["id"].clone())
        .expect("a join was sent");
    let row = json!({"id": 1, "turn": 1, "kind": "narration", "event": null, "data": {"text": "hi"}, "resolved": false});
    let snapshot = json!({"sequence": 3, "turn": 1, "target": 1, "status": "waiting", "rows": [row], "omitted": 0,
        "pending": {"row": 1, "request": 7, "kind": "ask", "supported": true, "data": asked()}});
    wire.deliver(&[
        json!({"event": "session.view.snapshot", "session": session, "data": snapshot}),
        json!({"id": id, "ok": {"version": 1, "sequence": 3, "omitted": 0}}),
    ]);
}

fn poll_once<F: Future>(future: &mut std::pin::Pin<Box<F>>) -> Poll<F::Output> {
    future
        .as_mut()
        .poll(&mut Context::from_waker(Waker::noop()))
}

/// A second pick of a session whose join has not had its first snapshot is answered by that join,
/// which the client would refuse to repeat, and the answer goes to the newest pick.
#[test]
fn a_second_pick_of_a_session_still_being_joined_is_answered_by_that_join() {
    let phone = phone();
    let (wire, connection) = served(&phone);
    let drawers = Arc::new(Drawers::default());
    let drawer = SessionsPresenter::new(
        connection,
        Vec::new(),
        vec!["ask".into()],
        None,
        drawers.clone(),
    );
    *wire.holding.lock().expect("the held method") = Some("session.attach".into());
    let mut first = Box::pin(drawer.clone().pick("s1".into()));
    assert!(poll_once(&mut first).is_pending());
    assert!(
        now(drawer.clone().pick("s1".into()))
            .expect("answered")
            .is_none()
    );
    assert!(
        drawers
            .last()
            .is_some_and(|screen| screen.problem.is_none())
    );
    *wire.holding.lock().expect("the held method") = None;
    answer_join(&wire, "s1");
    let Poll::Ready(opened) = poll_once(&mut first) else {
        unreachable!("the join was answered");
    };
    assert!(opened.is_some_and(|session| session.id() == "s1"));
    assert!(
        drawers
            .last()
            .is_some_and(|screen| screen.problem.is_none())
    );
}

/// A join the host refuses, with a later pick of the same session waiting on it, says it failed to
/// that pick, and no session goes on screen.
#[test]
fn a_join_that_fails_says_so_to_the_pick_that_waited_on_it() {
    let phone = phone();
    let (wire, connection) = served(&phone);
    let drawers = Arc::new(Drawers::default());
    let drawer = SessionsPresenter::new(
        connection,
        Vec::new(),
        vec!["ask".into()],
        None,
        drawers.clone(),
    );
    // The list holds the session, so a row stands for it.
    now(drawer.refresh()).expect("answered");
    assert_eq!(drawers.last().map(|screen| screen.rows.len()), Some(1));
    *wire.holding.lock().expect("the held method") = Some("session.attach".into());
    let mut first = Box::pin(drawer.clone().pick("s1".into()));
    assert!(poll_once(&mut first).is_pending());
    assert!(
        now(drawer.clone().pick("s1".into()))
            .expect("answered")
            .is_none()
    );
    // The second pick made no join of its own, which the client would have refused.
    assert!(
        drawers
            .last()
            .is_some_and(|screen| screen.problem.is_none()),
        "the second pick said a problem before the host answered"
    );
    let id = wire
        .written
        .lock()
        .expect("the lines")
        .iter()
        .rev()
        .find(|line| line["method"] == "session.attach")
        .map(|line| line["id"].clone())
        .expect("a join was sent");
    *wire.holding.lock().expect("the held method") = None;
    wire.deliver(&[json!({"id": id, "error": {"code": "not_accepted", "message": "no"}})]);
    let Poll::Ready(opened) = poll_once(&mut first) else {
        unreachable!("the join was refused");
    };
    assert!(opened.is_none());
    let screen = drawers.last().expect("a drawer");
    assert_eq!(
        screen.problem,
        Some(Problem::Refused {
            code: plain("not_accepted")
        }),
        "the host's refusal was not what the pick said"
    );
    assert!(!screen.rows[0].selected);
}

/// A join the platform gives up leaves a later pick of the same session, which waited on it, with
/// a problem said and not with nothing, so the person may pick again.
#[test]
fn a_join_given_up_says_so_to_the_pick_that_waited_on_it() {
    let phone = phone();
    let (wire, connection) = served(&phone);
    let drawers = Arc::new(Drawers::default());
    let drawer = SessionsPresenter::new(
        connection,
        Vec::new(),
        vec!["ask".into()],
        None,
        drawers.clone(),
    );
    *wire.holding.lock().expect("the held method") = Some("session.attach".into());
    let mut first = Box::pin(drawer.clone().pick("s1".into()));
    assert!(poll_once(&mut first).is_pending());
    assert!(
        now(drawer.clone().pick("s1".into()))
            .expect("answered")
            .is_none()
    );
    assert!(
        drawers
            .last()
            .is_some_and(|screen| screen.problem.is_none())
    );
    drop(first);
    assert!(
        drawers
            .last()
            .is_some_and(|screen| screen.problem.is_some()),
        "a pick left waiting on a join that was given up said nothing"
    );
}

/// A session opened for a pick that a later pick replaced is not put on screen, but its row in
/// the drawer follows it, so a question that waits in it is shown.
#[test]
fn a_session_opened_for_a_replaced_pick_is_followed() {
    let phone = phone();
    let (wire, connection) = served(&phone);
    let drawers = Arc::new(Drawers::default());
    let drawer = SessionsPresenter::new(
        connection,
        Vec::new(),
        vec!["ask".into()],
        None,
        drawers.clone(),
    );
    now(drawer.refresh()).expect("answered");
    *wire.holding.lock().expect("the held method") = Some("session.attach".into());
    let mut first = Box::pin(drawer.clone().pick("s1".into()));
    assert!(poll_once(&mut first).is_pending());
    *wire.holding.lock().expect("the held method") = None;
    let second = now(drawer.clone().pick("s2".into()))
        .expect("answered")
        .expect("opened");
    assert_eq!(second.id(), "s2");
    answer_join(&wire, "s1");
    let Poll::Ready(late) = poll_once(&mut first) else {
        unreachable!("the join was answered");
    };
    assert!(late.is_none(), "a replaced pick was put on screen");
    assert!(
        drawers
            .last()
            .is_some_and(|screen| screen.rows[0].id == "s1"
                && screen.rows[0].answer
                && !screen.rows[0].selected),
        "a question waiting in the session the replaced pick opened was not shown"
    );
}

/// A pick the platform's listener makes while the drawer is told of an earlier arrival replaces
/// it, so the earlier call returns nothing and the later one returns its session.
#[test]
fn a_pick_made_while_an_arrival_is_told_replaces_it() {
    struct Reentering {
        drawer: std::sync::OnceLock<Weak<SessionsPresenter>>,
        armed: AtomicBool,
        inner: Mutex<Option<Option<String>>>,
    }
    impl SessionsListener for Reentering {
        fn on_sessions(&self, screen: SessionsScreen) {
            let Some(drawer) = self.drawer.get().and_then(Weak::upgrade) else {
                return;
            };
            if screen.rows.first().is_some_and(|row| row.selected)
                && self.armed.swap(false, Ordering::SeqCst)
            {
                let picked = now(drawer.pick("s2".into())).expect("answered");
                *self.inner.lock().expect("the pick") = Some(picked.map(|s| s.id()));
            }
        }
    }
    let phone = phone();
    let (_wire, connection) = served(&phone);
    let listener = Arc::new(Reentering {
        drawer: std::sync::OnceLock::new(),
        armed: AtomicBool::new(false),
        inner: Mutex::new(None),
    });
    let drawer = SessionsPresenter::new(
        connection,
        Vec::new(),
        vec!["ask".into()],
        None,
        listener.clone(),
    );
    assert!(listener.drawer.set(Arc::downgrade(&drawer)).is_ok());
    now(drawer.refresh()).expect("answered");
    // Both are held, so a pick of either completes at once.
    let second = now(drawer.clone().pick("s2".into()))
        .expect("answered")
        .expect("opened");
    assert_eq!(second.id(), "s2");
    listener.armed.store(true, Ordering::SeqCst);
    let first = now(drawer.clone().pick("s1".into())).expect("answered");
    assert_eq!(
        listener.inner.lock().expect("the pick").clone(),
        Some(Some("s2".to_owned())),
        "the pick the listener made was not returned its session"
    );
    assert!(
        first.is_none(),
        "the replaced arrival still returned its session"
    );
}

/// A session the person left is opened again by a later pick, from the handle the client still
/// holds, with no second join: the client refuses to join a session it holds.
#[test]
fn a_session_the_person_left_is_opened_again_by_picking_it() {
    let phone = phone();
    let (wire, connection) = served(&phone);
    let drawers = Arc::new(Drawers::default());
    let drawer = SessionsPresenter::new(
        connection,
        vec!["storefront".into()],
        vec!["confirm".into()],
        None,
        drawers.clone(),
    );
    now(drawer.refresh()).expect("answered");
    let attaches = |wire: &Wire| {
        wire.methods()
            .iter()
            .filter(|method| *method == "session.attach")
            .count()
    };
    for id in ["s1", "s2"] {
        let opened = now(drawer.clone().pick(id.into())).expect("answered");
        assert!(opened.is_some_and(|session| session.id() == id));
    }
    let joined = attaches(&wire);
    let again = now(drawer.clone().pick("s1".into())).expect("answered");
    assert!(again.is_some_and(|session| session.id() == "s1"));
    assert_eq!(attaches(&wire), joined, "a held session was joined again");
    assert!(
        drawers
            .last()
            .is_some_and(|screen| screen.problem.is_none())
    );
}

/// The platform's listener of the chat screen, which throws on the first screen it is told, as
/// the platform's does, which UniFFI makes a panic.
#[derive(Default)]
struct Throwing {
    thrown: std::sync::atomic::AtomicBool,
    told: Mutex<Vec<Vec<RowChange>>>,
}

impl ChatListener for Throwing {
    fn on_chat(&self, _screen: ChatScreen, changes: Vec<RowChange>) {
        assert!(
            self.thrown.swap(true, Ordering::SeqCst),
            "the platform's listener threw"
        );
        self.told.lock().expect("the told").push(changes);
    }
}

/// A screen the platform's listener throws on is lost, and the next is told as changes to the rows
/// it would have held, so the presenter is not left waiting on a screen it never finished telling.
#[test]
fn a_screen_the_listener_throws_on_is_lost_and_the_next_is_told() {
    let phone = phone();
    let (wire, connection) = served(&phone);
    let session = now(connection.attach("s1".into()))
        .expect("answered")
        .expect("joined");
    let listener = Arc::new(Throwing::default());
    let presenter = ChatPresenter::new(
        phone.link.clone(),
        session,
        vec!["confirm".into()],
        Some("storefront".into()),
        None,
        true,
        listener.clone(),
    );
    assert!(listener.told.lock().expect("the told").is_empty());
    assert_eq!(presenter.rows().len(), 1, "the lost screen's rows");
    let row = json!({"id": 2, "turn": 1, "kind": "narration", "event": "narration", "data": {"text": "more"}, "resolved": false});
    wire.deliver(&[json!({"event": "session.view.update", "session": "s1", "data": {
        "sequence": 4, "turn": 1, "target": 1, "status": "waiting", "rows": [row], "omitted": 0,
        "pending": {"row": 1, "request": 7, "kind": "confirm", "supported": true, "data": waiting_write()}}})]);
    let told = listener.told.lock().expect("the told").clone();
    assert!(
        matches!(told.as_slice(), [changes] if matches!(changes.as_slice(), [RowChange::Inserted { at: 1, row }] if row.id == 2)),
        "the next screen was not told as changes to the rows the lost one held"
    );
}

/// `text` as one run drawn as it is.
fn plain(text: &str) -> Vec<crate::Segment> {
    vec![crate::Segment {
        text: text.into(),
        escaped: false,
    }]
}

/// The title is the first prompt the person said, which stays once the view no longer keeps its
/// row, so a later prompt does not rename the session and the title is not lost.
#[test]
fn the_title_stays_the_first_prompt_after_the_view_drops_its_row() {
    let phone = phone();
    let Presented {
        wire,
        screens,
        presenter: _presenter,
        connection: _connection,
    } = presented(&phone, &["ask"]);
    let prompt = |id: u64, text: &str| {
        json!({"id": id, "turn": 1, "kind": "prompt", "event": "turn.started",
            "data": {"kind": "user", "text": text}, "resolved": true})
    };
    let update = |sequence: u64, rows: Vec<Value>, omitted: u64| {
        json!({"event": "session.view.update", "session": "s1", "data": {
            "sequence": sequence, "turn": 1, "target": 1, "status": "running", "rows": rows,
            "omitted": omitted, "pending": null}})
    };
    let title = || {
        screens
            .last()
            .and_then(|screen| screen.title)
            .map(|runs| runs.into_iter().map(|run| run.text).collect::<String>())
    };
    wire.deliver(&[update(4, vec![prompt(2, "first")], 0)]);
    assert_eq!(title().as_deref(), Some("first"));
    // The view keeps rows after the second only, so the first prompt's row goes.
    wire.deliver(&[update(5, vec![prompt(3, "second")], 2)]);
    assert_eq!(title().as_deref(), Some("first"));
}

/// A send or a reply the host refuses says why in the composer's line and leaves its control
/// working: a turn already running, a refusal with the host's code, and a failure on the host's
/// side that may have taken effect, which the host reports as `internal`.
#[test]
fn a_send_or_reply_the_host_refuses_says_why_and_its_control_works_again() {
    let writing = phone();
    let Presented {
        wire,
        presenter,
        screens,
        connection: _connection,
    } = presented_with(&writing, &["confirm"], |wire| {
        *wire.waiting.lock().expect("the question") = ("confirm".into(), waiting_write());
    });
    let note = || screens.last().and_then(|screen| screen.composer.note);
    let refuse = |code: Option<&str>| {
        *wire.refusing.lock().expect("the refusal") = code.map(str::to_owned);
    };
    refuse(Some("turn_in_flight"));
    assert!(!now(presenter.send("hello".into())).expect("answered"));
    assert!(matches!(
        note(),
        Some(ComposerNote::Problem {
            problem: Problem::TurnRunning
        })
    ));
    presenter.read_to_end(7);
    for (code, expected) in [
        (
            "forbidden",
            Problem::Refused {
                code: plain("forbidden"),
            },
        ),
        (
            "internal",
            Problem::Refused {
                code: plain("internal"),
            },
        ),
    ] {
        refuse(Some(code));
        now(presenter.decide(7, true)).expect("answered");
        assert!(
            matches!(note(), Some(ComposerNote::Problem { problem }) if problem == expected),
            "the note for {code}"
        );
    }
    // A code with a character that could reorder what is drawn crosses with a mark for it.
    refuse(Some("for\u{202e}bidden"));
    now(presenter.decide(7, true)).expect("answered");
    assert!(
        matches!(note(), Some(ComposerNote::Problem { problem: Problem::Refused { code } })
            if code.iter().any(|run| run.escaped) && code.iter().all(|run| run.text != "\u{202e}")),
        "a code the host sent was not marked"
    );
    refuse(None);
    let before = replies(&wire, "confirm.reply");
    now(presenter.decide(7, true)).expect("answered");
    assert_eq!(
        replies(&wire, "confirm.reply"),
        before + 1,
        "the card's answers did not work again after a refusal"
    );
    assert!(now(presenter.send("again".into())).expect("answered"));
}

/// The refusal of a send says why until the person changes the text it left in the field, and a
/// problem of an answer is left where it is, since the text is not what it is about.
#[test]
fn the_line_of_a_refused_send_goes_when_the_text_is_edited() {
    let writing = phone();
    let Presented {
        wire,
        presenter,
        screens,
        connection: _connection,
    } = presented_with(&writing, &["confirm"], |wire| {
        *wire.waiting.lock().expect("the question") = ("confirm".into(), waiting_write());
    });
    let note = || screens.last().and_then(|screen| screen.composer.note);
    *wire.refusing.lock().expect("the refusal") = Some("turn_in_flight".into());
    assert!(!now(presenter.send("hello".into())).expect("answered"));
    assert!(matches!(note(), Some(ComposerNote::Problem { .. })));
    presenter.edited();
    assert!(
        note().is_none(),
        "the refusal stayed after the text changed"
    );
    // An answer refused says so, and the text changing leaves that.
    presenter.read_to_end(7);
    *wire.refusing.lock().expect("the refusal") = Some("forbidden".into());
    now(presenter.decide(7, true)).expect("answered");
    assert!(matches!(note(), Some(ComposerNote::Problem { .. })));
    presenter.edited();
    assert!(matches!(note(), Some(ComposerNote::Problem { .. })));
}

/// The answers to the agent's questions are worked out as the reply starts, under the hold that
/// starts it: where none of the questions has an answer then, nothing starts, and where one has,
/// what starts carries the draft as it is at that point.
#[test]
fn the_answers_are_worked_out_as_the_reply_starts() {
    let phone = phone();
    let Presented {
        presenter,
        connection: _connection,
        ..
    } = presented(&phone, &["ask"]);
    let make = |view: &bravebot_session_presenter::screens::View<'_>,
                local: &bravebot_session_presenter::local::Local| {
        bravebot_session_presenter::screens::answers_to_send(view, local, 7)
    };
    assert!(
        presenter
            .begin_with(Some(7), true, Some(1), None, make)
            .is_none()
    );
    presenter.choose(7, 0, 0);
    let answers = presenter.begin_with(Some(7), true, Some(1), None, make);
    assert_eq!(answers, Some(vec![json!({"chosen": [0]})]));
    assert!(
        presenter
            .begin_with(Some(7), true, Some(1), None, make)
            .is_none(),
        "a second reply began while the first was in flight"
    );
}

/// An answer begun for a request that is not the card's, as when the card goes between the
/// platform's check and the start, is not sent and says the question is no longer waiting.
#[test]
fn an_answer_begun_for_a_card_that_went_says_so() {
    let writing = phone();
    let Presented {
        presenter,
        screens,
        connection: _connection,
        ..
    } = presented_with(&writing, &["confirm"], |wire| {
        *wire.waiting.lock().expect("the question") = ("confirm".into(), waiting_write());
    });
    assert!(!presenter.begin_answer(Some(9), false, None, None));
    assert!(screens.last().is_some_and(|screen| matches!(
        &screen.composer.note,
        Some(ComposerNote::Problem {
            problem: Problem::NotWaiting
        })
    )));
}

/// Each answer is checked against the card on screen when the platform asks for it: a yes on a
/// write that was not read to its end, an answer from the background, the trust question where it
/// is not on screen, and the answers of the agent's questions from the background are not sent. A
/// tap for a request that is not the card's says the question is no longer waiting.
#[test]
fn each_answer_is_checked_against_the_card_when_the_platform_asks_for_it() {
    let writing = phone();
    let Presented {
        wire,
        presenter,
        screens,
        connection: _connection,
    } = presented_with(
        &writing,
        &["confirm", "run", "fetch", "ask", "trust"],
        |wire| {
            *wire.waiting.lock().expect("the question") = ("confirm".into(), waiting_write());
        },
    );
    now(presenter.decide(7, true)).expect("answered");
    assert_eq!(
        replies(&wire, "confirm.reply"),
        0,
        "a yes on a card not read to its end"
    );
    presenter.set_foreground(false);
    now(presenter.decide(7, false)).expect("answered");
    assert_eq!(
        replies(&wire, "confirm.reply"),
        0,
        "a no from the background"
    );
    presenter.set_foreground(true);
    now(presenter.trust(true)).expect("answered");
    assert!(!wire.methods().iter().any(|method| method == "trust.reply"));
    assert!(screens.last().is_some_and(|screen| matches!(
        &screen.composer.note,
        Some(ComposerNote::Problem {
            problem: Problem::NotWaiting
        })
    )));
    now(presenter.decide(9, false)).expect("answered");
    assert!(screens.last().is_some_and(|screen| matches!(
        &screen.composer.note,
        Some(ComposerNote::Problem {
            problem: Problem::NotWaiting
        })
    )));
    presenter.read_to_end(7);
    now(presenter.decide(7, true)).expect("answered");
    assert_eq!(replies(&wire, "confirm.reply"), 1);

    let asking = phone();
    let Presented {
        wire,
        presenter,
        connection: _connection,
        ..
    } = presented(&asking, &["ask"]);
    presenter.choose(7, 0, 0);
    presenter.set_foreground(false);
    now(presenter.send_answers(7)).expect("answered");
    assert_eq!(
        replies(&wire, "ask.reply"),
        0,
        "answers from the background"
    );
}

/// A send or an answer whose call the platform gives up before it returns ends as one of unknown
/// outcome, so Send works again. While the client still holds the given-up answer, the card's
/// answers are pending and a tap on it waits quietly, rather than being refused as not waiting, and
/// they work again, with the screen told, once the client lets it go.
#[test]
fn an_action_given_up_before_it_returns_leaves_its_control_working() {
    let phone = phone();
    let Presented {
        wire,
        presenter,
        screens,
        connection: _connection,
    } = presented(&phone, &["confirm", "run", "fetch", "ask"]);
    wire.silent.store(true, Ordering::SeqCst);
    {
        let sending = presenter.send("hello".into());
        assert!(now(sending).is_none(), "the send did not wait");
    }
    assert!(screens.last().is_some_and(|screen| matches!(
        &screen.composer.note,
        Some(ComposerNote::Problem {
            problem: Problem::Failed
        })
    )));
    presenter.choose(7, 0, 0);
    {
        let answering = presenter.send_answers(7);
        assert!(now(answering).is_none(), "the answer did not wait");
    }
    // The card's answers are pending while the client still holds the given-up answer.
    assert!(
        screens.last().is_some_and(
            |screen| matches!(&screen.card, Some(card) if card.answers.offered && !card.answers.enabled)
        ),
        "the card offered an answer the client would refuse"
    );
    let before = replies(&wire, "ask.reply");
    now(presenter.send_answers(7)).expect("answered");
    assert_eq!(
        replies(&wire, "ask.reply"),
        before,
        "a second answer the client would refuse was sent"
    );
    assert!(
        !screens.last().is_some_and(|screen| matches!(
            &screen.composer.note,
            Some(ComposerNote::Problem {
                problem: Problem::NotWaiting
            })
        )),
        "a question still on screen was said to be no longer waiting"
    );
    wire.silent.store(false, Ordering::SeqCst);
    // The host now answers the reply it held, so the client lets the given-up answer go and the
    // next answer to the question is sent.
    let held = wire
        .written
        .lock()
        .expect("the lines")
        .iter()
        .find(|line| line["method"] == "ask.reply")
        .map(|line| line["id"].clone());
    let Some(id) = held else {
        unreachable!("no held reply");
    };
    wire.deliver(&[json!({"id": id, "error": {"code": "not_accepted", "message": "no"}})]);
    assert!(
        screens
            .last()
            .is_some_and(|screen| matches!(&screen.card, Some(card) if card.answers.enabled)),
        "the card's answers stayed pending after the client let the answer go"
    );
    now(presenter.send_answers(7)).expect("answered");
    assert_eq!(
        replies(&wire, "ask.reply"),
        before + 1,
        "the answer was not sent once the client let go"
    );
    assert!(now(presenter.send("again".into())).expect("answered"));
}

/// An approval the platform gives up after the view already showed its question resolved reads as
/// an answer of unknown outcome does, as what the person tapped, and not as one that never came
/// back.
#[test]
fn an_approval_given_up_after_its_question_resolved_reads_as_approved() {
    let writing = phone();
    let Presented {
        wire,
        presenter,
        connection: _connection,
        ..
    } = presented_with(&writing, &["confirm"], |wire| {
        *wire.waiting.lock().expect("the question") = ("confirm".into(), waiting_write());
    });
    presenter.read_to_end(7);
    wire.silent.store(true, Ordering::SeqCst);
    {
        let mut approving = pin!(presenter.decide(7, true));
        assert!(
            approving
                .as_mut()
                .poll(&mut Context::from_waker(Waker::noop()))
                .is_pending()
        );
        // The host took the approval and the view shows the question resolved, before the
        // platform gives the call up.
        let row = json!({"id": 1, "turn": 1, "kind": "approval", "event": "confirm.request", "data": waiting_write(), "resolved": true});
        wire.deliver(&[
            json!({"event": "session.view.update", "session": "s1", "data": {
            "sequence": 4, "turn": 1, "target": 1, "status": "running", "rows": [row], "omitted": 0,
            "pending": null}}),
        ]);
    }
    assert!(presenter.rows().iter().any(|row| matches!(
        row.body,
        crate::ScreenRowBody::Approval {
            state: crate::ApprovalState::Approved,
            ..
        }
    )));
}

/// The rows the presenter gives a platform that draws again are those of the last screen it was
/// told, never of one still queued, so a row the queued screen inserts is not drawn twice.
#[test]
fn the_rows_drawn_again_are_those_of_the_last_screen_told() {
    struct Redrawing {
        presenter: std::sync::OnceLock<Weak<ChatPresenter>>,
        wire: std::sync::OnceLock<Arc<Wire>>,
        armed: AtomicBool,
        seen: Mutex<Vec<(usize, usize)>>,
    }
    impl ChatListener for Redrawing {
        fn on_chat(&self, _screen: ChatScreen, changes: Vec<RowChange>) {
            let Some(presenter) = self.presenter.get().and_then(Weak::upgrade) else {
                return;
            };
            if self.armed.swap(false, Ordering::SeqCst)
                && let Some(wire) = self.wire.get()
            {
                let row = json!({"id": 2, "turn": 1, "kind": "narration", "event": "narration", "data": {"text": "more"}, "resolved": false});
                wire.deliver(&[json!({"event": "session.view.update", "session": "s1", "data": {
                    "sequence": 4, "turn": 1, "target": 1, "status": "waiting", "rows": [row], "omitted": 0,
                    "pending": {"row": 1, "request": 7, "kind": "ask", "supported": true, "data": asked()}}})]);
            }
            self.seen
                .lock()
                .expect("the redraws")
                .push((presenter.rows().len(), changes.len()));
        }
    }
    let phone = phone();
    let (wire, connection) = served(&phone);
    let session = now(connection.attach("s1".into()))
        .expect("answered")
        .expect("joined");
    let listener = Arc::new(Redrawing {
        presenter: std::sync::OnceLock::new(),
        wire: std::sync::OnceLock::new(),
        armed: AtomicBool::new(false),
        seen: Mutex::new(Vec::new()),
    });
    let presenter = ChatPresenter::new(
        phone.link.clone(),
        session,
        vec!["ask".into()],
        None,
        None,
        true,
        listener.clone(),
    );
    assert!(listener.presenter.set(Arc::downgrade(&presenter)).is_ok());
    assert!(listener.wire.set(wire).is_ok());
    listener.armed.store(true, Ordering::SeqCst);
    let (done, finished) = std::sync::mpsc::channel();
    let calling = presenter.clone();
    std::thread::spawn(move || {
        calling.set_foreground(true);
        // The test may have stopped waiting, in which case nobody receives this.
        done.send(()).ok();
    });
    assert!(
        finished.recv_timeout(Duration::from_secs(10)).is_ok(),
        "the redraw did not finish"
    );
    let seen = listener.seen.lock().expect("the redraws").clone();
    assert_eq!(
        seen,
        [(1, 0), (2, 1)],
        "a redraw held a row its screen had not been told"
    );
}

/// A cancel names no target of its own, so the client names the turn on screen where the host can
/// name one and none where it cannot, and one the host stopped says nothing while one that found
/// the turn ended says nothing was stopped.
#[test]
fn a_cancel_goes_as_the_client_names_it_and_says_what_it_did() {
    let cancels = |wire: &Wire| -> Vec<Value> {
        wire.written
            .lock()
            .expect("the lines")
            .iter()
            .filter(|line| line["method"] == "turn.cancel")
            .cloned()
            .collect()
    };
    let unnamed = phone();
    let Presented {
        wire,
        presenter,
        screens,
        connection: _connection,
    } = presented(&unnamed, &["confirm", "run", "fetch", "ask"]);
    now(presenter.cancel()).expect("answered");
    let sent = cancels(&wire);
    // The fake host cannot name a turn, so the client names none; a target of the presenter's own
    // would have had the client refuse the cancel without sending it.
    assert_eq!(sent.len(), 1, "the cancel was not sent");
    assert!(sent[0]["params"]["target"].is_null());
    assert!(
        screens
            .last()
            .is_some_and(|screen| screen.composer.note.is_none())
    );

    let named = phone();
    let Presented {
        wire,
        presenter,
        screens,
        connection: _connection,
    } = presented_with(&named, &["confirm", "run", "fetch", "ask"], |wire| {
        wire.names_targets.store(true, Ordering::SeqCst);
    });
    now(presenter.cancel()).expect("answered");
    assert_eq!(
        cancels(&wire)[0]["params"]["target"],
        1,
        "the client named the turn on screen"
    );
    assert!(
        screens
            .last()
            .is_some_and(|screen| screen.composer.note.is_none())
    );
    wire.cancelled.store(false, Ordering::SeqCst);
    now(presenter.cancel()).expect("answered");
    assert!(screens.last().is_some_and(|screen| matches!(
        &screen.composer.note,
        Some(ComposerNote::Problem {
            problem: Problem::NothingStopped
        })
    )));
}

/// Once the app has left the session, the presenter tells the platform nothing more for a call the
/// app makes after it left, though the call is still made.
#[test]
fn a_presenter_left_tells_nothing_more() {
    let phone = phone();
    let Presented {
        wire,
        presenter,
        screens,
        connection: _connection,
    } = presented(&phone, &["confirm", "run", "fetch", "ask"]);
    let told = screens.0.lock().expect("the screens").len();
    presenter.stop();
    presenter.set_foreground(false);
    assert!(now(presenter.send("hello".into())).expect("answered"));
    assert_eq!(screens.0.lock().expect("the screens").len(), told);
    assert_eq!(replies(&wire, "turn.send"), 1);
}

/// A listener that holds still inside its first call until it is let go, so a test can queue
/// screens behind the one being told.
struct Blocking {
    told: std::sync::atomic::AtomicUsize,
    block: AtomicBool,
    entered: Mutex<std::sync::mpsc::Sender<()>>,
    go: Mutex<std::sync::mpsc::Receiver<()>>,
}
impl ChatListener for Blocking {
    fn on_chat(&self, _screen: ChatScreen, _changes: Vec<RowChange>) {
        self.told.fetch_add(1, Ordering::SeqCst);
        if self.block.swap(false, Ordering::SeqCst) {
            self.entered.lock().expect("the sender").send(()).ok();
            self.go
                .lock()
                .expect("the receiver")
                .recv_timeout(Duration::from_secs(10))
                .ok();
        }
    }
}

/// A call still in flight when the app leaves the session ends without telling the platform, and a
/// screen queued behind the one being told when the app leaves is dropped, not told.
#[test]
fn a_presenter_left_mid_call_or_mid_telling_tells_nothing_more() {
    let phone = phone();
    let Presented {
        wire,
        presenter,
        screens,
        connection: _connection,
    } = presented(&phone, &["confirm", "run", "fetch", "ask"]);
    wire.silent.store(true, Ordering::SeqCst);
    let mut sending = Box::pin(presenter.send("hello".into()));
    assert!(
        sending
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop()))
            .is_pending()
    );
    let told = screens.0.lock().expect("the screens").len();
    presenter.stop();
    drop(sending);
    assert_eq!(
        screens.0.lock().expect("the screens").len(),
        told,
        "the end of a call in flight was told after the app left"
    );

    let other = self::phone();
    let (_wire, connection) = served(&other);
    let session = now(connection.attach("s1".into()))
        .expect("answered")
        .expect("joined");
    let (entered, entering) = std::sync::mpsc::channel();
    let (release, go) = std::sync::mpsc::channel();
    let listener = Arc::new(Blocking {
        told: std::sync::atomic::AtomicUsize::new(0),
        block: AtomicBool::new(false),
        entered: Mutex::new(entered),
        go: Mutex::new(go),
    });
    let presenter = ChatPresenter::new(
        other.link.clone(),
        session,
        vec!["ask".into()],
        None,
        None,
        true,
        listener.clone(),
    );
    assert_eq!(listener.told.load(Ordering::SeqCst), 1);
    listener.block.store(true, Ordering::SeqCst);
    let telling = presenter.clone();
    let (done, finished) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        telling.set_foreground(false);
        done.send(()).ok();
    });
    assert!(entering.recv_timeout(Duration::from_secs(10)).is_ok());
    presenter.set_foreground(true);
    presenter.stop();
    release.send(()).ok();
    assert!(finished.recv_timeout(Duration::from_secs(10)).is_ok());
    assert_eq!(
        listener.told.load(Ordering::SeqCst),
        2,
        "a screen queued behind the one being told was told after the app left"
    );
}

/// The session on screen when the drawer is made is listed as its live view says, before any
/// pick, as each session the drawer opens is.
#[test]
fn the_drawer_follows_the_session_on_screen_from_the_start() {
    let phone = phone();
    let (_wire, connection) = served(&phone);
    let session = now(connection.attach("s1".into()))
        .expect("answered")
        .expect("joined");
    let drawers = Arc::new(Drawers::default());
    let drawer = SessionsPresenter::new(
        connection.clone(),
        Vec::new(),
        vec!["ask".into()],
        Some(session),
        drawers.clone(),
    );
    now(drawer.refresh()).expect("answered");
    assert!(drawers.last().is_some_and(|screen| screen.rows[0].selected
        && screen.rows[0].state == SessionState::NeedsYourAnswer
        && screen.rows[0].answer));
}

/// A session in the drawer keeps the first prompt seen in its view after the view drops the row
/// that held it, so a later prompt does not rename it.
#[test]
fn a_drawer_row_keeps_the_first_prompt_after_the_view_drops_its_row() {
    let phone = phone();
    let (wire, connection) = served(&phone);
    let session = now(connection.attach("s1".into()))
        .expect("answered")
        .expect("joined");
    let drawers = Arc::new(Drawers::default());
    let drawer = SessionsPresenter::new(
        connection.clone(),
        Vec::new(),
        vec!["ask".into()],
        Some(session),
        drawers.clone(),
    );
    now(drawer.refresh()).expect("answered");
    let prompt = |id: u64, text: &str| {
        json!({"id": id, "turn": 1, "kind": "prompt", "event": "turn.started",
            "data": {"kind": "user", "text": text}, "resolved": true})
    };
    let update = |sequence: u64, rows: Vec<Value>, omitted: u64| {
        json!({"event": "session.view.update", "session": "s1", "data": {
            "sequence": sequence, "turn": 1, "target": 1, "status": "running", "rows": rows,
            "omitted": omitted, "pending": null}})
    };
    let title = || {
        drawers
            .last()
            .and_then(|screen| screen.rows[0].title.clone())
            .map(|runs| runs.into_iter().map(|run| run.text).collect::<String>())
    };
    wire.deliver(&[update(4, vec![prompt(2, "first")], 0)]);
    assert_eq!(title().as_deref(), Some("first"));
    wire.deliver(&[update(5, vec![prompt(3, "second")], 2)]);
    // The list is worked out again where it is asked for again.
    now(drawer.refresh()).expect("answered");
    assert_eq!(title().as_deref(), Some("first"));
}

/// The first prompt is kept from the first view the drawer watches, before the host's list holds
/// the session, so a later prompt does not become the title once the first row is evicted.
#[test]
fn a_prompt_seen_before_the_session_is_listed_is_kept() {
    let phone = phone();
    let (wire, connection) = served(&phone);
    let session = now(connection.attach("s1".into()))
        .expect("answered")
        .expect("joined");
    let drawers = Arc::new(Drawers::default());
    let drawer = SessionsPresenter::new(
        connection.clone(),
        Vec::new(),
        vec!["ask".into()],
        Some(session),
        drawers.clone(),
    );
    let prompt = |id: u64, text: &str| {
        json!({"id": id, "turn": 1, "kind": "prompt", "event": "turn.started",
            "data": {"kind": "user", "text": text}, "resolved": true})
    };
    let update = |sequence: u64, rows: Vec<Value>, omitted: u64| {
        json!({"event": "session.view.update", "session": "s1", "data": {
            "sequence": sequence, "turn": 1, "target": 1, "status": "running", "rows": rows,
            "omitted": omitted, "pending": null}})
    };
    wire.deliver(&[update(4, vec![prompt(2, "first")], 0)]);
    wire.deliver(&[update(5, vec![prompt(3, "second")], 2)]);
    // The list is asked for only now.
    now(drawer.refresh()).expect("answered");
    let title = drawers
        .last()
        .and_then(|screen| screen.rows[0].title.clone())
        .map(|runs| runs.into_iter().map(|run| run.text).collect::<String>());
    assert_eq!(title.as_deref(), Some("first"));
}

/// A newer pick that owns the join, with an older pick that reached it later waiting behind, gets
/// the join's answer: the older pick's number does not replace the owner's.
#[test]
fn a_newer_pick_that_owns_the_join_keeps_it_over_an_older_waiter() {
    type Pick = std::pin::Pin<Box<dyn Future<Output = Option<Arc<crate::SessionHandle>>> + Send>>;
    struct Reentering {
        drawer: std::sync::OnceLock<Weak<SessionsPresenter>>,
        armed: AtomicBool,
        newer: Mutex<Option<Pick>>,
    }
    impl SessionsListener for Reentering {
        fn on_sessions(&self, _screen: SessionsScreen) {
            let Some(drawer) = self.drawer.get().and_then(Weak::upgrade) else {
                return;
            };
            if self.armed.swap(false, Ordering::SeqCst) {
                // A newer pick of the session, made while the older one is being told, starts the
                // join, and is kept going after this call returns.
                let mut newer: Pick = Box::pin(drawer.pick("s1".into()));
                assert!(
                    newer
                        .as_mut()
                        .poll(&mut Context::from_waker(Waker::noop()))
                        .is_pending()
                );
                *self.newer.lock().expect("the pick") = Some(newer);
            }
        }
    }
    let phone = phone();
    let (wire, connection) = served(&phone);
    let listener = Arc::new(Reentering {
        drawer: std::sync::OnceLock::new(),
        armed: AtomicBool::new(false),
        newer: Mutex::new(None),
    });
    let drawer = SessionsPresenter::new(
        connection,
        Vec::new(),
        vec!["ask".into()],
        None,
        listener.clone(),
    );
    assert!(listener.drawer.set(Arc::downgrade(&drawer)).is_ok());
    *wire.holding.lock().expect("the held method") = Some("session.attach".into());
    listener.armed.store(true, Ordering::SeqCst);
    // The older pick is told to the drawer's listener, which makes the newer pick that owns the
    // join, and the older pick then waits behind it.
    assert!(
        now(drawer.clone().pick("s1".into()))
            .expect("answered")
            .is_none()
    );
    *wire.holding.lock().expect("the held method") = None;
    answer_join(&wire, "s1");
    let mut newer = listener
        .newer
        .lock()
        .expect("the pick")
        .take()
        .expect("the newer pick");
    let Poll::Ready(opened) = newer.as_mut().poll(&mut Context::from_waker(Waker::noop())) else {
        unreachable!("the join was answered");
    };
    assert!(
        opened.is_some_and(|session| session.id() == "s1"),
        "the newer pick that owned the join lost its answer to an older waiter"
    );
}

/// Picks take their numbers before they reach the join they share, so one that arrives later with
/// an older number does not replace a newer pick's, and the join's answer goes to the newest.
#[test]
fn a_pick_that_registers_late_with_an_older_number_does_not_replace_a_newer_one() {
    struct Reentering {
        drawer: std::sync::OnceLock<Weak<SessionsPresenter>>,
        armed: AtomicBool,
    }
    impl SessionsListener for Reentering {
        fn on_sessions(&self, _screen: SessionsScreen) {
            let Some(drawer) = self.drawer.get().and_then(Weak::upgrade) else {
                return;
            };
            if self.armed.swap(false, Ordering::SeqCst) {
                // A newer pick of the same session, made while an older one is being told.
                assert!(now(drawer.pick("s1".into())).expect("answered").is_none());
            }
        }
    }
    let phone = phone();
    let (wire, connection) = served(&phone);
    let listener = Arc::new(Reentering {
        drawer: std::sync::OnceLock::new(),
        armed: AtomicBool::new(false),
    });
    let drawer = SessionsPresenter::new(
        connection,
        Vec::new(),
        vec!["ask".into()],
        None,
        listener.clone(),
    );
    assert!(listener.drawer.set(Arc::downgrade(&drawer)).is_ok());
    *wire.holding.lock().expect("the held method") = Some("session.attach".into());
    let mut first = Box::pin(drawer.clone().pick("s1".into()));
    assert!(poll_once(&mut first).is_pending());
    listener.armed.store(true, Ordering::SeqCst);
    // The second pick takes its number, tells the drawer, and the listener makes the third, which
    // joins the wait first. The second then reaches the wait with the older number.
    assert!(
        now(drawer.clone().pick("s1".into()))
            .expect("answered")
            .is_none()
    );
    *wire.holding.lock().expect("the held method") = None;
    answer_join(&wire, "s1");
    let Poll::Ready(opened) = poll_once(&mut first) else {
        unreachable!("the join was answered");
    };
    assert!(
        opened.is_some_and(|session| session.id() == "s1"),
        "the join's answer was dropped for an older pick"
    );
}

/// Starting an answer makes the card's check itself, under the hold that starts the reply, so an
/// answer whose early check passed cannot start after the app left the foreground or while
/// another is in flight.
#[test]
fn starting_an_answer_makes_the_cards_check_itself() {
    let phone = phone();
    let Presented {
        wire,
        presenter,
        connection: _connection,
        ..
    } = presented(&phone, &["confirm", "run", "fetch", "ask"]);
    presenter.set_foreground(false);
    assert!(!presenter.begin_answer(Some(7), false, Some(1), None));
    presenter.set_foreground(true);
    assert!(presenter.begin_answer(Some(7), false, Some(1), None));
    assert!(
        !presenter.begin_answer(Some(7), false, Some(1), None),
        "a second answer began while the first was in flight"
    );
    assert_eq!(replies(&wire, "ask.reply"), 0);
}

/// A debug build of the app shows a recorded session with no host: its own link, over the
/// recording, connects once the app is in the foreground, a presenter of the session it serves
/// tells the screen, and the recording's unasked lines play when the app says. The library holds
/// the recording only through this, so a release build's check that it holds none can tell.
#[cfg(feature = "replay")]
#[test]
fn the_replay_build_carries_the_recorded_session() {
    let queue = Arc::new(Queue::default());
    let told = Arc::new(Told::default());
    let host = crate::objects::ReplayHost::new(queue, told, settings(), backoff())
        .expect("the recording is a list of steps");
    let link = host.link();
    link.foreground();
    assert_eq!(link.state(), LinkState::Connected);
    let connection = link.connection().expect("a connection is open");
    let session = now(connection.attach("s1".into()))
        .expect("answered")
        .expect("joined");
    let screens = Arc::new(Screens::default());
    let presenter = ChatPresenter::new(
        link,
        session,
        vec!["confirm".to_owned()],
        Some("storefront".into()),
        None,
        true,
        screens.clone(),
    );
    let first = screens.last().expect("the chat screen is told at once");
    assert!(first.card.is_none(), "{:?}", first.card);
    assert_eq!(presenter.rows().len(), 2);
    assert!(host.advance());
    // The question arrives as a card for the request.
    let asked = screens.last().expect("the screen after the question");
    assert!(
        matches!(&asked.card, Some(card) if card.request == Some(1)),
        "{:?}",
        asked.card
    );
    assert!(!host.advance(), "the next step waits for the answer");
}

/// The recorded session is what the debug app shows, so every row of it must read, and the
/// question it asks must be one the phone can answer, or the person sees "could not be shown" and
/// nothing to approve. A row whose payload has a shape the presenter does not read shows as
/// unreadable, and so fails this test.
#[cfg(feature = "replay")]
#[test]
fn the_recorded_session_reads_completely_and_each_of_its_questions_can_be_answered() {
    let queue = Arc::new(Queue::default());
    let told = Arc::new(Told::default());
    let host = crate::objects::ReplayHost::new(queue.clone(), told, settings(), backoff())
        .expect("the recording is a list of steps");
    let link = host.link();
    link.foreground();
    let connection = link.connection().expect("a connection is open");
    let session = now(connection.attach("s1".into()))
        .expect("answered")
        .expect("joined");
    let screens = Arc::new(Screens::default());
    let presenter = ChatPresenter::new(
        link,
        session,
        ["confirm", "run", "fetch", "ask"]
            .map(str::to_owned)
            .to_vec(),
        Some("storefront".into()),
        None,
        true,
        screens.clone(),
    );
    let unreadable = |rows: Vec<crate::ffi::ScreenRow>| {
        rows.into_iter()
            .filter(|row| matches!(row.body, crate::ffi::ScreenRowBody::Unreadable { .. }))
            .map(|row| row.id)
            .collect::<Vec<_>>()
    };
    assert_eq!(unreadable(presenter.rows()), Vec::<u64>::new());

    // Each question the recording asks is a card that offers its answers, and every row reads.
    let mut kinds = Vec::new();
    for request in 1..=4_u64 {
        assert!(host.advance(), "the question {request} plays");
        assert_eq!(unreadable(presenter.rows()), Vec::<u64>::new());
        let card = screens
            .last()
            .and_then(|screen| screen.card)
            .expect("the question is a card");
        kinds.push(match &card.body {
            crate::ffi::CardBody::Write { .. } => "write".to_owned(),
            crate::ffi::CardBody::Run { .. } => "run".to_owned(),
            crate::ffi::CardBody::Fetch { .. } => "fetch".to_owned(),
            crate::ffi::CardBody::Ask { .. } => "ask".to_owned(),
            // A card the recording does not ask fails the comparison below, naming it.
            other => format!("{other:?}"),
        });
        assert_eq!(card.request, Some(request));
        assert!(
            card.answers.offered && card.answers.enabled,
            "{:?}",
            card.answers
        );
        if matches!(card.body, crate::ffi::CardBody::Ask { .. }) {
            // The agent's questions are answered by choosing, and wait for no reading.
            assert!(!card.answers.after_reading, "{:?}", card.answers);
            // The send waits until some question has an answer.
            assert!(!card.answers.yes_enabled, "{:?}", card.answers);
            presenter.choose(request, 0, 1);
            assert!(screens.last().is_some_and(
                |screen| matches!(&screen.card, Some(card) if card.answers.yes_enabled)
            ));
            now(presenter.send_answers(request)).expect("answered");
        } else {
            // The yes works once the card has been read to its end, which the platform measures.
            assert!(
                card.answers.after_reading && !card.answers.yes_enabled,
                "{:?}",
                card.answers
            );
            presenter.read_to_end(request);
            assert!(screens.last().is_some_and(
                |screen| matches!(&screen.card, Some(card) if card.answers.yes_enabled)
            ));
            now(presenter.decide(request, true)).expect("answered");
        }
        queue.run_all();
    }
    assert_eq!(kinds, ["write", "run", "fetch", "ask"].map(str::to_owned));
    assert!(
        host.advance(),
        "the reply plays once the questions are answered"
    );
    assert_eq!(unreadable(presenter.rows()), Vec::<u64>::new());
    let last = presenter.rows().pop().expect("a row");
    assert!(
        matches!(&last.body, crate::ffi::ScreenRowBody::Reply { text } if text.iter().map(|s| s.text.as_str()).collect::<String>() == "Wrote notes.md."),
        "{:?}",
        last.body
    );
}

fn words(text: &str) -> Vec<Segment> {
    vec![
        Segment {
            text: text.to_owned(),
            escaped: false,
        },
        Segment {
            text: "\u{202e}".to_owned(),
            escaped: true,
        },
    ]
}

/// Every message the exported functions give, for every state of every kind and a value for every
/// hole, with the function and the state that gave it.
fn every_state_given() -> Vec<(String, Message)> {
    let mut all: Vec<(String, Message)> = Vec::new();
    let mut add = |what: String, message: Message| all.push((what, message));
    for reason in [
        EndReason::Detached,
        EndReason::ConnectionLost,
        EndReason::SequenceGap,
        EndReason::ProtocolError,
    ] {
        add(format!("{reason:?}"), end_reason_message(reason));
    }
    let notes = [
        ComposerNote::Ended {
            reason: EndReason::Detached,
        },
        ComposerNote::AnswerTrust,
        ComposerNote::TrustOnTheComputer,
        ComposerNote::WatchOnly,
        ComposerNote::Stopped,
        ComposerNote::Problem {
            problem: Problem::Stopped {
                session: words("s1"),
            },
        },
        ComposerNote::Problem {
            problem: Problem::KeptOut,
        },
        ComposerNote::Problem {
            problem: Problem::PastCeilingAtStart,
        },
        ComposerNote::Problem {
            problem: Problem::NotWaiting,
        },
        ComposerNote::Problem {
            problem: Problem::TurnRunning,
        },
        ComposerNote::Problem {
            problem: Problem::Refused {
                code: words("forbidden"),
            },
        },
        ComposerNote::Problem {
            problem: Problem::NotSent {
                detail: words("a kind"),
            },
        },
        ComposerNote::Problem {
            problem: Problem::NothingStopped,
        },
        ComposerNote::Problem {
            problem: Problem::Failed,
        },
    ];
    for note in notes {
        add(format!("{note:?}"), composer_note_message(note.clone()));
    }
    for control in [
        ComposerControl::Send,
        ComposerControl::Cancel,
        ComposerControl::NotOffered,
    ] {
        if let Some(message) = composer_control_message(control) {
            add(format!("{control:?}"), message);
        }
    }
    for kind in [
        AskedKind::Write,
        AskedKind::Run,
        AskedKind::Fetch,
        AskedKind::Ask,
        AskedKind::Other,
    ] {
        add(format!("{kind:?}"), asked_kind_message(kind));
        add(format!("{kind:?} announced"), asked_kind_announcement(kind));
    }
    all
}

/// The messages of a row's, a call's and a session's states, and of the link.
fn every_row_and_session_state_given() -> Vec<(String, Message)> {
    let mut all: Vec<(String, Message)> = Vec::new();
    let mut add = |what: String, message: Message| all.push((what, message));
    for state in [
        ApprovalState::Waiting,
        ApprovalState::Approved,
        ApprovalState::Rejected,
        ApprovalState::Answered,
        ApprovalState::Resolved,
    ] {
        add(format!("{state:?}"), approval_state_message(state));
    }
    for state in [
        CallState::Running,
        CallState::Unfinished,
        CallState::Done,
        CallState::Failed,
    ] {
        add(format!("{state:?}"), call_state_message(state));
    }
    for reach in [Reach::NotThePlanner, Reach::NoModel] {
        add(format!("{reach:?}"), reach_message(reach));
    }
    for kind in [
        RowKind::Prompt,
        RowKind::Narration,
        RowKind::Quarantined,
        RowKind::Approval,
        RowKind::Reply,
        RowKind::Error,
        RowKind::Activity,
    ] {
        add(format!("{kind:?} unreadable"), unreadable_message(kind));
    }
    for cancelled in [false, true] {
        add(format!("failure {cancelled}"), failure_message(cancelled));
    }
    for state in [
        SessionState::NeedsSetup,
        SessionState::Ready,
        SessionState::Working,
        SessionState::NeedsYourAnswer,
        SessionState::Done,
        SessionState::Failed,
        SessionState::Cancelled,
        SessionState::Closed,
        SessionState::Stopped,
    ] {
        add(format!("{state:?}"), session_state_message(state));
    }
    for status in [
        ListStatus::Asking,
        ListStatus::NotKept,
        ListStatus::Empty,
        ListStatus::Listed,
        ListStatus::Failed,
        ListStatus::Stale,
    ] {
        if let Some(message) = list_status_message(status) {
            add(format!("{status:?}"), message);
        }
    }
    for state in [
        LinkState::NotPaired,
        LinkState::Background,
        LinkState::Connecting,
        LinkState::Connected,
        LinkState::Waiting {
            after_ms: 1,
            past_bound: false,
        },
        LinkState::Waiting {
            after_ms: 1,
            past_bound: true,
        },
        LinkState::NotAccepted {
            reason: NotAccepted::NotThePairedHost,
        },
        LinkState::NotAccepted {
            reason: NotAccepted::NoLongerAccepted,
        },
    ] {
        add(format!("{state:?}"), link_message(state));
    }
    all
}

/// The messages of the rest: the cards' states, the labels and the messages that count.
fn every_other_message_given() -> Vec<(String, Message)> {
    let mut all: Vec<(String, Message)> = Vec::new();
    let mut add = |what: String, message: Message| all.push((what, message));
    for reason in [
        NotHereReason::Unreadable,
        NotHereReason::TrustUnreadable,
        NotHereReason::NotThisDevice,
        NotHereReason::OnTheComputer,
    ] {
        add(format!("{reason:?}"), not_here_message(reason));
    }
    for way in [
        WayOut::CancelTheTurn,
        WayOut::NewSession,
        WayOut::AnotherDevice,
    ] {
        add(format!("{way:?}"), way_out_message(way));
    }
    for note in [
        PairingNote::InvitationLabel,
        PairingNote::InvitationHint,
        PairingNote::InvitationUnreadable,
        PairingNote::HostAddress,
        PairingNote::HostKey,
        PairingNote::Pair,
        PairingNote::CodeInstruction,
        PairingNote::Waiting,
        PairingNote::Paired,
        PairingNote::Refused,
        PairingNote::KeyDiffers,
        PairingNote::NoSecureLock,
        PairingNote::NoRoute,
        PairingNote::NotAccepted,
        PairingNote::ClosedBeforeHandshake,
        PairingNote::WorkspaceLabel,
        PairingNote::WorkspaceHint,
        PairingNote::LocalNetworkDenied,
        PairingNote::KeyUnavailable,
        PairingNote::Failed,
        PairingNote::ReplaceQuestion,
        PairingNote::ReplaceConfirm,
        PairingNote::ReplaceCancel,
    ] {
        add(format!("{note:?}"), pairing_message(note));
    }
    for intent in [
        Intent::Create,
        Intent::Overwrite,
        Intent::Edit,
        Intent::Remove,
    ] {
        add(format!("{intent:?}"), intent_message(intent));
    }
    for label in Label::ALL {
        add(format!("{label:?}"), label_message(*label));
    }
    add("omitted".into(), omitted_message(3));
    add("ready in".into(), ready_in_message(words("shop")));
    add("project".into(), project_message(words("shop")));
    add("acted last".into(), acted_last_message(words("desk")));
    add("preview".into(), preview_message(2, 9));
    add("watch".into(), watch_message(4, words("a.txt")));
    add("attached".into(), attached_message(words("a.txt")));
    add("vetted".into(), vetted_message(words("ref")));
    for existing in [false, true] {
        add(format!("effect {existing}"), effect_message(existing));
    }
    for exact in [false, true] {
        add(format!("counts {exact}"), counts_message(5, 2, exact));
    }
    add("remark".into(), remark_message(6));
    add("hidden".into(), hidden_message(7));
    add("added line".into(), added_line_message(words("x")));
    add("removed line".into(), removed_line_message(words("x")));
    add("kept line".into(), kept_line_message(words("x")));
    add(
        "ambient entry".into(),
        ambient_entry_message(words("authority"), words("named")),
    );
    add("elided".into(), elided_message(8));
    add("programs".into(), programs_message(2));
    add("questions".into(), questions_message(3));
    add("own answer".into(), own_answer_message(words("header")));
    all
}

/// The messages of a session the host stopped this phone for.
fn every_stopped_message_given() -> Vec<(String, Message)> {
    let mut all: Vec<(String, Message)> = Vec::new();
    let mut add = |what: String, message: Message| all.push((what, message));
    add("stopped how".into(), stopped_how_message(words("s1")));
    for went in [
        Went::ProjectDirectory,
        Went::OpenDirectories,
        Went::TrustedPaths,
        Went::DistrustedPaths,
        Went::UndecidedPaths,
        Went::Programs,
        Went::ExposedFiles,
        Went::McpServers,
        Went::References,
        Went::SkillDirectories,
        Went::Checkouts,
        Went::LanguageServers,
        Went::StandingAnswers,
        Went::AllowRules,
        Went::AskRules,
        Went::DenyRules,
        Went::SandboxMode,
        Went::PermissionMode,
        Went::ReadsOutsideTheWorkspace,
        Went::AutomaticVetting,
        Went::ConfinedLines,
        Went::Unknown,
    ] {
        add(format!("{went:?}"), went_message(went));
    }
    all
}

/// Every message the exported functions give, with the function and the state that gave it.
fn every_message_given() -> Vec<(String, Message)> {
    let mut all = every_state_given();
    all.extend(every_row_and_session_state_given());
    all.extend(every_other_message_given());
    all.extend(every_stopped_message_given());
    all
}

/// Each function the apps call says the message of its own state: its words are what `say` makes of
/// the message the helper of the same name gives for the same arguments. Several functions take the
/// same arguments, so a function that called another's helper would compile and is found here.
#[test]
fn each_exported_function_says_the_message_of_its_own_state() {
    macro_rules! says {
        ($($name:ident($($arg:expr),*)),* $(,)?) => {$(
            assert_eq!(
                crate::ffi::$name("en-US", $($arg),*),
                crate::ffi::say("en-US", &$name($($arg),*)),
                stringify!($name)
            );
        )*};
    }
    macro_rules! says_if_any {
        ($($name:ident($($arg:expr),*)),* $(,)?) => {$(
            assert_eq!(
                crate::ffi::$name("en-US", $($arg),*),
                $name($($arg),*).map(|message| crate::ffi::say("en-US", &message)),
                stringify!($name)
            );
        )*};
    }
    says!(
        end_reason_message(EndReason::ConnectionLost),
        composer_note_message(ComposerNote::WatchOnly),
        problem_message(Problem::Failed),
        asked_kind_message(AskedKind::Write),
        asked_kind_announcement(AskedKind::Run),
        approval_state_message(ApprovalState::Approved),
        call_state_message(CallState::Failed),
        reach_message(Reach::NoModel),
        unreadable_message(RowKind::Reply),
        failure_message(true),
        session_state_message(SessionState::Closed),
        link_message(LinkState::Connecting),
        not_here_message(NotHereReason::OnTheComputer),
        way_out_message(WayOut::NewSession),
        pairing_message(PairingNote::Paired),
        intent_message(Intent::Edit),
        label_message(Label::Close),
        omitted_message(3),
        ready_in_message(words("a")),
        project_message(words("b")),
        preview_message(2, 9),
        watch_message(4, words("c")),
        attached_message(words("d")),
        vetted_message(words("e")),
        effect_message(true),
        counts_message(5, 2, true),
        remark_message(6),
        hidden_message(7),
        added_line_message(words("f")),
        removed_line_message(words("g")),
        kept_line_message(words("h")),
        ambient_entry_message(words("i"), words("j")),
        elided_message(8),
        programs_message(9),
        questions_message(10),
        own_answer_message(words("k")),
        went_message(Went::TrustedPaths),
        stopped_how_message(words("l")),
    );
    says_if_any!(
        composer_control_message(ComposerControl::Send),
        composer_control_message(ComposerControl::NotOffered),
        list_status_message(ListStatus::Empty),
    );
    assert_eq!(
        crate::ffi::suggested_prompt_messages("fr"),
        suggested_prompt_messages()
            .iter()
            .map(|message| crate::ffi::say("fr", message))
            .collect::<Vec<_>>()
    );
}

/// The message the bindings give is the message of the same id in the phone's table, so the name
/// the join chose and the id the presenter gave say the same message.
#[test]
fn every_message_given_is_joined_to_the_message_of_its_own_id() {
    for (what, message) in every_message_given() {
        assert_eq!(message.phone.id(), message.id, "{what}");
    }
}

/// Each message the functions give is one of the phone's catalog and carries the values for exactly
/// the holes the catalog reads, a number for a count and segments for words, so `say` forms its
/// words from it with nothing else to decide.
#[test]
fn every_message_given_is_one_of_the_catalog_with_the_values_for_its_holes() {
    let given = every_message_given();
    assert!(given.len() > 150, "{} messages", given.len());
    for (what, message) in &given {
        let Some(spec) = bravebot_session_presenter::messages::ALL
            .iter()
            .find(|spec| spec.id == message.id)
        else {
            unreachable!(
                "{what} gave {}, which the presenter does not name",
                message.id
            )
        };
        let holes: Vec<bool> = spec
            .holes
            .iter()
            .map(|(_, hole)| matches!(hole, bravebot_session_presenter::messages::Hole::Count))
            .collect();
        let fills: Vec<bool> = message
            .fills
            .iter()
            .map(|fill| matches!(fill, Fill::Count { .. }))
            .collect();
        assert_eq!(fills, holes, "{what} ({}) fills other holes", message.id);
    }
}

/// The values cross as the presenter gave them: a count as its number, in the order the message
/// reads its holes, and words as the segments the presenter marked, with each mark still a mark.
#[test]
fn the_values_of_a_message_cross_as_the_presenter_gave_them() {
    let message = counts_message(5, 2, true);
    assert_eq!(
        message.fills,
        [Fill::Count { value: 5 }, Fill::Count { value: 2 }]
    );
    let marked = vec![
        Segment {
            text: "a".to_owned(),
            escaped: false,
        },
        Segment {
            text: "\u{202e}".to_owned(),
            escaped: true,
        },
    ];
    assert_eq!(
        watch_message(4, marked.clone()).fills,
        [
            Fill::Count { value: 4 },
            Fill::Runs {
                segments: marked.clone()
            }
        ]
    );
    let refused = composer_note_message(ComposerNote::Problem {
        problem: Problem::Refused {
            code: marked.clone(),
        },
    });
    assert_eq!(refused.fills, [Fill::Runs { segments: marked }]);
}

/// The announcement of a kind of question is not its name, a cancelled call is not a failed one, the
/// round control names itself and a control not offered has no name.
#[test]
fn each_exported_function_gives_the_message_of_its_own_state() {
    assert_ne!(
        asked_kind_announcement(AskedKind::Write).id,
        asked_kind_message(AskedKind::Write).id
    );
    assert_eq!(failure_message(true).id, "phone-failure-cancelled");
    assert_eq!(failure_message(false).id, "phone-failure-failed");
    assert_eq!(
        composer_control_message(ComposerControl::Send).map(|message| message.id),
        Some("phone-control-send")
    );
    assert_eq!(
        composer_control_message(ComposerControl::Cancel).map(|message| message.id),
        Some("phone-control-cancel")
    );
    assert_eq!(composer_control_message(ComposerControl::NotOffered), None);
    assert_eq!(
        approval_state_message(ApprovalState::Approved).id,
        "phone-approval-approved"
    );
    assert_ne!(
        approval_state_message(ApprovalState::Approved).id,
        approval_state_message(ApprovalState::Rejected).id
    );
    assert_eq!(
        end_reason_message(EndReason::ConnectionLost).id,
        "phone-note-connection-lost"
    );
    // The drawer's problem is said as the composer says the same problem.
    let refused = Problem::Refused {
        code: vec![Segment {
            text: "forbidden".to_owned(),
            escaped: false,
        }],
    };
    assert_eq!(
        problem_message(refused.clone()),
        composer_note_message(ComposerNote::Problem { problem: refused })
    );
}

/// Every message of the presenter's is given by some function, and the prompts an empty session
/// offers are given in the order they are shown, so a message added to the presenter's list and
/// left unexported is found here.
#[test]
fn every_message_of_the_presenter_is_given_by_some_function() {
    let mut given: Vec<&str> = every_message_given()
        .into_iter()
        .map(|(_, message)| message.id)
        .collect();
    let prompts: Vec<&str> = suggested_prompt_messages()
        .into_iter()
        .map(|message| message.id)
        .collect();
    assert_eq!(
        prompts,
        [
            "phone-chat-suggest-summarise",
            "phone-chat-suggest-find-a-bug"
        ]
    );
    given.extend(prompts);
    let missing: Vec<&str> = bravebot_session_presenter::messages::ALL
        .iter()
        .map(|spec| spec.id)
        .filter(|id| !given.iter().any(|given| given == id))
        .collect();
    assert!(missing.is_empty(), "no function gives {missing:?}");
}

/// The words are the catalog's, in the language the platform names, with the plural of that
/// language, and a language no catalog answers is the reference's.
#[test]
fn a_state_is_said_in_the_language_the_platform_names() {
    let words = |text: crate::ffi::Text| -> String {
        text.pieces
            .into_iter()
            .map(|piece| match piece {
                crate::ffi::Piece::Words { text } => text,
                crate::ffi::Piece::Content { .. } => "<content>".to_owned(),
            })
            .collect()
    };
    assert_eq!(
        words(crate::ffi::omitted_message("en-US", 1)),
        "1 earlier item is no longer kept, so it is not shown."
    );
    assert_eq!(
        words(crate::ffi::omitted_message("fr", 2)),
        "2 éléments précédents ne sont plus conservés, ils ne sont donc pas affichés."
    );
    // French counts zero as one, as the catalog's language does, and not as the words' English.
    assert_eq!(
        words(crate::ffi::omitted_message("fr-CA", 0)),
        "0 élément précédent n'est plus conservé, il n'est donc pas affiché."
    );
    assert_eq!(
        words(crate::ffi::omitted_message("xx", 1)),
        words(crate::ffi::omitted_message("en-US", 1))
    );
}

/// Words from outside are not part of the catalog's words: they come back as the segments the
/// presenter marked, in the place the message holds them, each mark still a mark.
#[test]
fn content_from_outside_is_kept_apart_from_the_words_with_its_marks() {
    let marked = vec![
        Segment {
            text: "a".to_owned(),
            escaped: false,
        },
        Segment {
            text: "\u{202e}".to_owned(),
            escaped: true,
        },
    ];
    assert_eq!(
        crate::ffi::ready_in_message("en-US", marked.clone()).pieces,
        [
            crate::ffi::Piece::Words {
                text: "Ready in ".to_owned()
            },
            crate::ffi::Piece::Content { segments: marked }
        ]
    );
}

/// Every message the functions give is said, in each catalog the phone ships in, as words and
/// not as nothing, so no state is drawn blank.
#[test]
fn every_message_given_is_said_in_every_catalog() {
    for locale in bravebot_i18n::LOCALES {
        for (what, message) in every_message_given() {
            let said = crate::ffi::say(locale.tag(), &message);
            assert!(
                !said.pieces.is_empty(),
                "{what} said nothing in {}",
                locale.tag()
            );
        }
    }
}

/// The platform asks its TLS stack for the exporter value with the label and the context the host
/// checks the pairing proof against, which it takes from here rather than writing them again.
#[test]
fn the_exporter_label_and_context_are_the_hosts() {
    assert_eq!(
        crate::objects::exporter_label().as_bytes(),
        bravebot_listener::pairing::EXPORTER_LABEL
    );
    assert_eq!(
        crate::objects::exporter_context(),
        bravebot_listener::pairing::EXPORTER_CONTEXT
    );
}

/// An address crosses to the platform as its bytes and its port, for an IPv4 and an IPv6 address,
/// and comes back the same; bytes that are not 4 or 16 are refused, so a name cannot reach it.
#[test]
fn an_address_crosses_as_bytes_and_a_port() {
    for text in ["192.0.2.7:4711", "[2001:db8::1]:80"] {
        let socket: std::net::SocketAddr = text.parse().expect("an address");
        let crossed = HostAddress::from(socket);
        assert_eq!(crossed.ip.len(), if socket.is_ipv4() { 4 } else { 16 });
        assert_eq!(crossed.port, socket.port());
        assert_eq!(std::net::SocketAddr::try_from(crossed), Ok(socket));
    }
    for ip in [
        vec![],
        vec![1, 2, 3],
        vec![0; 5],
        b"cafe.be".to_vec(),
        vec![0; 17],
    ] {
        let bad = HostAddress { ip, port: 1 };
        assert!(matches!(
            std::net::SocketAddr::try_from(bad),
            Err(BindingError::Unsupported { .. })
        ));
    }
}

/// The connection screen crosses as the presenter works it out, with the fact the platform knows
/// about how the last attempt ended: a link that waits on a host that ended the connection before
/// the handshake offers to pair and, where sends are kept, to discard them.
#[test]
fn the_connection_screen_crosses_with_what_a_host_that_ended_the_connection_early_is_offered() {
    use crate::ffi::connection_screen;
    let waiting = LinkState::Waiting {
        after_ms: 1000,
        past_bound: false,
    };
    let plain = connection_screen(waiting, 2, false);
    assert!(plain.retry && !plain.pair && !plain.discard);
    let early = connection_screen(waiting, 2, true);
    assert!(early.retry && early.pair && early.discard);
    let connected = connection_screen(LinkState::Connected, 2, true);
    assert!(!connected.retry && !connected.pair && !connected.discard);
}

/// The pairing screen crosses as the presenter works it out: what to draw, and what a tap and a yes
/// do, are the presenter's own answers for the same facts, converted and nothing more.
#[test]
fn the_pairing_screen_crosses_as_the_presenter_gives_it() {
    use crate::ffi::{
        PairingEnding, PairingInput, PairingProgress, PairingStep, PairingTone, pairing_confirm,
        pairing_screen, pairing_tap,
    };
    let held = |progress| PairingInput {
        typed: true,
        readable: true,
        progress,
        secure_lock: true,
        paired: true,
    };
    // A pairing the phone holds is asked about before it is replaced.
    assert_eq!(pairing_tap(held(PairingProgress::Idle)), PairingStep::Ask);
    let asking = pairing_screen(held(PairingProgress::Confirming));
    let question = asking.question.expect("a question");
    assert_eq!(question.ask, PairingNote::ReplaceQuestion);
    assert!(!asking.can_pair && asking.connected);
    assert_eq!(
        pairing_confirm(held(PairingProgress::Confirming)),
        PairingStep::Start
    );
    assert_eq!(
        pairing_tap(PairingInput {
            paired: false,
            ..held(PairingProgress::Idle)
        }),
        PairingStep::Start
    );
    // An ending is a line in its tone, with the code and the waiting left to the progress.
    let ended = pairing_screen(held(PairingProgress::Ended {
        ending: PairingEnding::KeyDiffers,
    }));
    let line = ended.line.expect("a line");
    assert_eq!(
        (line.note, line.tone),
        (PairingNote::KeyDiffers, PairingTone::Bad)
    );
    let closed = pairing_screen(held(PairingProgress::Ended {
        ending: PairingEnding::ClosedBeforeHandshake,
    }));
    let line = closed.line.expect("a line");
    assert_eq!(
        (line.note, line.tone),
        (PairingNote::ClosedBeforeHandshake, PairingTone::Bad)
    );
    assert!(!closed.settings);
    let waiting = pairing_screen(held(PairingProgress::Pairing {
        code: Some("123456".into()),
    }));
    assert!(waiting.waiting && waiting.code.as_deref() == Some("123456"));
    assert_eq!(
        pairing_tap(PairingInput {
            secure_lock: false,
            ..held(PairingProgress::Idle)
        }),
        PairingStep::End {
            ending: PairingEnding::NoSecureLock
        }
    );
}

// ---------------------------------------------------------------- a session the host stopped

/// The host's event that stops this connection for `session`.
fn stop_for(session: &str, widened: &[&str]) -> Value {
    json!({"event": "session.suspended", "session": session, "data": {"widened": widened}})
}

/// The view the host sends again when the person approves the phone.
fn the_view_again(wire: &Wire, session: &str) {
    let snapshot = json!({"sequence": 3, "turn": 1, "target": 1, "status": "idle", "rows": [], "omitted": 0, "pending": null});
    wire.deliver(&[
        json!({"event": "session.view.snapshot", "session": session, "data": snapshot}),
    ]);
}

/// The chat screen of a session the host stopped says so at once, with what went past in the
/// presenter's own kinds and the session to name on the computer, and offers no card, Close or Send.
/// The host's view sent again ends it by itself, and the words say what to type in each language.
#[test]
fn a_stopped_phone_is_told_so_and_is_freed_by_the_view_sent_again() {
    let phone = phone();
    let Presented {
        wire,
        presenter,
        screens,
        connection,
    } = presented(&phone, &["confirm", "run", "fetch", "ask"]);
    let before = screens.last().expect("a screen");
    assert!(before.stopped.is_none() && before.card.is_some() && before.close);
    wire.deliver(&[stop_for("s1", &["the trusted paths", "something new"])]);
    let stopped = screens.last().expect("a screen");
    let told = stopped.stopped.clone().expect("the stop was not told");
    assert_eq!(told.went, [Went::TrustedPaths, Went::Unknown]);
    assert_eq!(told.session, Some(plain("s1")));
    assert!(stopped.card.is_none() && !stopped.close && !stopped.working);
    assert!(!stopped.composer.editable && !stopped.composer.can_send);
    assert_eq!(stopped.composer.control, ComposerControl::Send);
    assert_eq!(stopped.composer.note, Some(ComposerNote::Stopped));
    let how = |locale: &str| {
        crate::ffi::stopped_how_message(locale, told.session.clone().expect("a session"))
    };
    let said = |text: crate::ffi::Text| {
        text.pieces
            .iter()
            .map(|piece| match piece {
                crate::ffi::Piece::Words { text } => text.clone(),
                crate::ffi::Piece::Content { segments } => segments
                    .iter()
                    .map(|segment| segment.text.clone())
                    .collect(),
            })
            .collect::<String>()
    };
    assert!(
        said(how("en")).contains("approve NAME s1"),
        "{}",
        said(how("en"))
    );
    assert!(
        said(how("fr")).contains("approve NOM s1"),
        "{}",
        said(how("fr"))
    );
    let handle = connection
        .sessions()
        .into_iter()
        .next()
        .expect("the session");
    assert_eq!(
        handle.view().and_then(|view| view.stopped),
        Some(vec![
            "the trusted paths".to_owned(),
            "something new".to_owned()
        ])
    );
    the_view_again(&wire, "s1");
    let freed = screens.last().expect("a screen");
    assert!(freed.stopped.is_none() && freed.composer.editable);
    // A refusal said while the phone was stopped does not come back once it is approved.
    *wire.refusing_with_reason.lock().expect("the refusal") =
        Some(("turn.send".into(), "past_ceiling".into()));
    wire.deliver(&[stop_for("s1", &["the sandbox mode"])]);
    assert!(!now(presenter.send("hello".into())).expect("answered"));
    *wire.refusing_with_reason.lock().expect("the refusal") = None;
    the_view_again(&wire, "s1");
    let after = screens.last().expect("a screen");
    assert!(after.stopped.is_none() && after.composer.note.is_none());
}

/// A send the host refuses for a stop the phone has not yet been told of says it was stopped in
/// that session, in words of its own and not by the host's code.
#[test]
fn a_send_refused_as_past_the_ceiling_says_the_phone_is_stopped() {
    let phone = phone();
    let Presented {
        wire,
        presenter,
        screens,
        connection: _connection,
    } = presented(&phone, &["confirm"]);
    *wire.refusing_with_reason.lock().expect("the refusal") =
        Some(("turn.send".into(), "past_ceiling".into()));
    assert!(!now(presenter.send("hello".into())).expect("answered"));
    assert_eq!(
        screens.last().and_then(|screen| screen.composer.note),
        Some(ComposerNote::Problem {
            problem: Problem::Stopped {
                session: plain("s1")
            }
        })
    );
    // A reason this phone does not read leaves the host's own code, as before.
    *wire.refusing_with_reason.lock().expect("the refusal") =
        Some(("turn.send".into(), "something_new".into()));
    assert!(!now(presenter.send("hello".into())).expect("answered"));
    assert_eq!(
        screens.last().and_then(|screen| screen.composer.note),
        Some(ComposerNote::Problem {
            problem: Problem::Refused {
                code: plain("not_allowed")
            }
        })
    );
}

/// The sessions list marks the session the phone is stopped in from its live view, and a join the
/// host refuses as stopped marks its row too and says so in its own words. A join refused for a
/// grant for one turn says that, and a session the host will not start past the ceiling says that,
/// and neither marks a row as stopped.
#[test]
fn the_list_and_a_refused_join_say_the_phone_is_stopped() {
    let phone = phone();
    let (wire, connection) = served(&phone);
    let drawers = Arc::new(Drawers::default());
    let drawer = SessionsPresenter::new(
        connection,
        vec!["storefront".into()],
        vec!["confirm".into(), "ask".into()],
        None,
        drawers.clone(),
    );
    now(drawer.refresh()).expect("answered");
    let row = |drawers: &Drawers| drawers.last().map(|screen| screen.rows[0].clone());
    assert_eq!(
        row(&drawers).map(|row| row.state == SessionState::Stopped),
        Some(false)
    );

    // A refused join, for a stop first and for a grant after it.
    *wire.refusing_with_reason.lock().expect("the refusal") =
        Some(("session.attach".into(), "one_turn_grant".into()));
    assert!(
        now(drawer.clone().pick("s1".into()))
            .expect("answered")
            .is_none()
    );
    let screen = drawers.last().expect("a drawer");
    assert_eq!(screen.problem, Some(Problem::KeptOut));
    assert_ne!(screen.rows[0].state, SessionState::Stopped);
    *wire.refusing_with_reason.lock().expect("the refusal") =
        Some(("session.attach".into(), "past_ceiling".into()));
    assert!(
        now(drawer.clone().pick("s1".into()))
            .expect("answered")
            .is_none()
    );
    let screen = drawers.last().expect("a drawer");
    assert_eq!(
        screen.problem,
        Some(Problem::Stopped {
            session: plain("s1")
        })
    );
    assert_eq!(screen.rows[0].state, SessionState::Stopped);

    // Joined once the person approved it, the row is not marked, and follows the live view.
    *wire.refusing_with_reason.lock().expect("the refusal") = None;
    let opened = now(drawer.clone().pick("s1".into())).expect("answered");
    assert!(opened.is_some());
    assert_ne!(
        drawers.last().expect("a drawer").rows[0].state,
        SessionState::Stopped
    );
    wire.deliver(&[stop_for("s1", &["the sandbox mode"])]);
    assert_eq!(
        drawers.last().expect("a drawer").rows[0].state,
        SessionState::Stopped
    );
    the_view_again(&wire, "s1");
    assert_ne!(
        drawers.last().expect("a drawer").rows[0].state,
        SessionState::Stopped
    );
}

/// A refusal for going past the ceiling is told in words of its own by what the request was about:
/// a stop in a session, or a session the host will not start. A reason the phone does not read, and
/// a refusal with none, stay the host's code.
#[test]
fn a_refusal_past_the_ceiling_reads_by_what_it_was_about() {
    use crate::objects::{About, ended};
    use bravebot_session_presenter::local::{Ended, Problem as Said};
    let refused = |code: &str, reason: Option<&str>| {
        Err::<(), _>(core::ClientError::Rpc {
            code: code.to_owned(),
            message: "for a person".to_owned(),
            outcome: core::Outcome::Rejected,
            reason: reason.map(str::to_owned),
        })
    };
    let problem =
        |code: &str, reason: Option<&str>, about| match ended(&refused(code, reason), about) {
            Ended::Refused(problem) => problem,
            other => unreachable!("{other:?}"),
        };
    assert_eq!(
        problem("not_allowed", Some("past_ceiling"), About::Session("s1")),
        Said::stopped("s1")
    );
    assert_eq!(
        problem("not_allowed", Some("past_ceiling"), About::NewSession),
        Said::PastCeilingAtStart
    );
    assert_eq!(
        problem("not_allowed", Some("one_turn_grant"), About::Session("s1")),
        Said::KeptOut
    );
    assert_eq!(
        problem("not_allowed", Some("new"), About::Session("s1")),
        Said::refused("not_allowed")
    );
    assert_eq!(
        problem("not_allowed", None, About::NewSession),
        Said::refused("not_allowed")
    );
    // The host gives a grant's reason only for a join, so a new session refused with it is not
    // told as one kept out by a grant.
    assert_eq!(
        problem("not_allowed", Some("one_turn_grant"), About::NewSession),
        Said::refused("not_allowed")
    );
}
