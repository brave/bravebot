// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! The client over one connection: framing, request correlation, and the sessions it holds.
//!
//! Responses are matched to requests by id and may arrive in any order. Events are applied as they
//! are read, so an event written before the response to the request that caused it is seen first.
//! What a response must register before the lines after it are read, such as the session
//! `session.new` opened, is registered while that response is read.
//!
//! The client holds its state under one lock and lets go of it before it calls out: before it
//! writes a line, calls a listener, a diagnostic hook or the close hook, schedules or cancels a
//! deadline, or wakes a task. A transport may therefore answer a request from inside its write,
//! and a listener may read the view, without either finding the state held.

use std::collections::{HashMap, HashSet, VecDeque};
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
use std::hash::{BuildHasher, RandomState};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::task::Waker;
use std::time::Duration;

use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::error::{ClientError, JoinRefusal, Outcome};
use crate::framing::LineFramer;
#[cfg(feature = "link")]
use crate::pairing::{self, PairingRecord, PairingRequest, Storage};
use crate::reply::{self, Answer, Reply};
use crate::view::{self, EndReason, ViewState};
use crate::wire::{
    self, DECISION_KINDS, Event, Fault, Incoming, SESSION_VIEW_RESYNC, SESSION_VIEW_START,
    SESSION_VIEW_VERSION, SessionViewCapability,
};

/// How many requests may wait for an answer at once, apart from a cancel or a close.
pub const MAX_PENDING: usize = 256;
/// The longest request the client writes, in bytes.
pub const MAX_REQUEST: usize = 8 * 1024 * 1024;

/// The codes of the refusals the client makes itself, before it writes a request's line: one whose
/// parameters cannot be written, one too long, and one past the limit on waiting requests. They
/// are the codes the TypeScript client gives the same refusals.
const UNWRITABLE: &str = "bad_request";
const TOO_LONG: &str = "frame_limit";
const TOO_MANY_WAITING: &str = "request_limit";
/// Those codes. The host may answer `bad_request` too, so an error with one of them may have
/// come from either.
#[cfg(feature = "link")]
pub(crate) const REFUSED_BEFORE_WRITING: [&str; 3] = [UNWRITABLE, TOO_LONG, TOO_MANY_WAITING];
const MAX_EARLY_PER_SESSION: usize = 256;
const MAX_EARLY_SESSIONS: usize = 64;

/// Where the client writes. The platform supplies it over its own connection; an error means the
/// line was not written. A transport may read the answer and pass it to `receive` before it returns;
/// those lines are applied after any the client read before them.
///
/// The client writes from whichever thread queued the line, so `write_line` may be called from
/// any thread. What the platform passes back, the bytes it reads and the end of the connection,
/// comes from the one thread that reads the connection, except an answer read inside
/// `write_line`, which the transport may pass to `receive` from the writing thread. Bytes passed
/// that way are the next bytes of the stream, after every byte passed before them, and so start
/// where the read thread's last read ended.
pub trait Transport: Send + Sync {
    fn write_line(&self, line: &str) -> Result<(), String>;

    /// Close the connection, as when the app leaves the foreground. The platform's read loop then
    /// ends and passes the end to `transport_closed`, as it does for an end it did not ask for.
    /// Every transport says what it does, so one that would leave a connection open in the
    /// background cannot be written by leaving this out.
    ///
    /// It may be called from any thread, including the one that reads the connection, from
    /// inside `receive`, `transport_closed` or a deadline's `fire`, and for a connection that has
    /// already ended, which the link closes whenever one ends. So it only asks for the close: it
    /// does not wait for the read loop to end, and it does nothing harmful on a connection that is
    /// already closed.
    fn close(&self);
}

/// Runs `fire` after `after`, unless the returned function is called first. `fire` is run on the
/// thread that reads the connection, one at a time with that thread's reads and its end of the
/// connection. It may overlap a read that a transport passes from inside `write_line` on another
/// thread, which the client allows for.
pub trait Timer: Send + Sync {
    fn schedule(&self, after: Duration, fire: Box<dyn FnOnce() + Send>)
    -> Box<dyn FnOnce() + Send>;
}

/// The longest a request waits for its answer. A request that waits longer ends the connection,
/// since its outcome is unknown and a later answer could no longer be matched to it.
#[derive(Clone)]
pub struct Deadlines {
    pub after: Duration,
    pub timer: Arc<dyn Timer>,
}

type Hook = Arc<dyn Fn(&str) + Send + Sync>;
type Listener = Arc<dyn Fn(&ViewState) + Send + Sync>;

/// A workspace a client may open. The id and name are shown; the directory stays inside the client.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Workspace {
    pub id: String,
    pub name: String,
    pub directory: String,
}

/// A workspace as a caller sees it: by id and name, never by path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WorkspaceName {
    pub id: String,
    pub name: String,
}

#[derive(Default, Clone)]
pub struct Options {
    pub workspaces: Vec<Workspace>,
    pub deadlines: Option<Deadlines>,
    /// Lines that could not be read and callbacks that failed, described without their content.
    pub on_diagnostic: Option<Hook>,
    /// Called once when the connection ends, for whatever reason.
    pub on_closed: Option<Hook>,
    /// Called once when the host sends `agent.ready`, which it sends a device it serves as soon as
    /// it connects.
    pub on_ready: Option<Arc<dyn Fn() + Send + Sync>>,
    /// How often the phone writes a blank line once it has sent a request, shorter than the host's
    /// silence limit, so a phone watching a turn that streams is not taken for one that went quiet.
    pub keepalive: Option<Keepalive>,
}

/// The shortest keepalive interval the client keeps to. A shorter one, such as zero from a setting
/// nobody filled in, is raised to this, so the phone cannot flood the host with blank lines.
pub const KEEPALIVE_FLOOR: Duration = Duration::from_millis(100);

/// A blank line written every `every` once the client has sent a request, run by `timer` on the
/// thread that reads the connection. A blank line reaches no service on the host.
#[derive(Clone)]
pub struct Keepalive {
    pub every: Duration,
    pub timer: Arc<dyn Timer>,
}

/// What the runtime says about itself. The state directory `agent.info` carries is dropped.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TargetInfo {
    pub build: Option<String>,
    pub version: Option<String>,
    pub configured: bool,
    pub default_model: Option<String>,
    pub session_view: SessionViewCapability,
    /// Whether the runtime names what a cancel is for, so a late cancel cannot stop a later turn.
    pub action_targets: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct SendResult {
    /// The turn number the bridge accepted the prompt as. Completion is reported by the view.
    pub turn: u64,
    /// What a cancel names to stop this turn. Never reused, unlike `turn`; 0 from a runtime that
    /// reports no targets.
    pub target: u64,
}

/// The error a lookup reports a send was refused with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Refusal {
    pub code: String,
    pub message: String,
}

/// What the host recorded under a message id. It says whether a turn started, not how it ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum MessageStatus {
    Accepted { turn: u64, target: u64 },
    Refused { error: Refusal },
    NotReceived,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct CancelResult {
    /// Whether the bridge stopped the named turn. `Some(false)`: it had already ended or another
    /// had begun. `None`: the cancel named nothing and stopped whatever was running, because the
    /// runtime cannot name a target, the view was not current, or a send was unanswered.
    pub cancelled: Option<bool>,
}

/// What a close established. The view is detached, which says nothing about the worker having
/// stopped or the record having been saved; both stay unknown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CloseOutcome {
    pub view_detached: bool,
    pub worker_terminated: &'static str,
    pub saved: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Approve,
    Reject,
}

/// One answer to an `ask` question, in the bridge's shape.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AskAnswer {
    Typed(String),
    Chosen(Vec<u64>),
    Decline,
}

impl Decision {
    /// Read a decision from its word, for a caller that holds it as text.
    pub fn from_word(word: &str) -> Result_<Self> {
        match word {
            "approve" => Ok(Decision::Approve),
            "reject" => Ok(Decision::Reject),
            _ => Err(ClientError::Unsupported(
                "a decision is 'approve' or 'reject'".into(),
            )),
        }
    }
}

impl AskAnswer {
    /// Read one answer in the bridge's shape, for a caller that holds it as JSON.
    pub fn from_json(value: &Value) -> Result_<Self> {
        let refused = || {
            ClientError::Unsupported("answers are a list of { typed }, { chosen } or null".into())
        };
        if value.is_null() {
            return Ok(AskAnswer::Decline);
        }
        if let Some(Value::String(text)) = value.get("typed") {
            return Ok(AskAnswer::Typed(text.clone()));
        }
        let chosen = value
            .get("chosen")
            .and_then(Value::as_array)
            .ok_or_else(refused)?;
        chosen
            .iter()
            .map(wire::count)
            .collect::<Option<Vec<_>>>()
            .map(AskAnswer::Chosen)
            .ok_or_else(refused)
    }

    fn to_json(&self) -> Value {
        match self {
            AskAnswer::Typed(text) => json!({ "typed": text }),
            AskAnswer::Chosen(indexes) => json!({ "chosen": indexes }),
            AskAnswer::Decline => Value::Null,
        }
    }
}

/// One session a host holds, as `instance.info` lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HeldSession {
    pub session: String,
    /// `open`, `closing` or `closed`.
    pub state: String,
    pub working: bool,
    /// Whether this connection is attached to it.
    pub attached: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct InstanceInfo {
    /// Names this run of the host. A different value means the host restarted and its sessions are gone.
    pub instance: String,
    pub sessions: Vec<HeldSession>,
    /// The answers the person allowed this connection to give: `confirm`, `run`, `fetch`, `ask`
    /// and `trust`. They grant nothing.
    pub answers: Vec<String>,
}

const HELD_STATES: [&str; 3] = ["open", "closing", "closed"];
const ANSWER_KINDS: [&str; 5] = ["confirm", "run", "fetch", "ask", "trust"];

type Result_<T> = Result<T, ClientError>;
type Completion = Box<dyn FnOnce(&mut State, Result_<Value>, &mut Effects) + Send>;
type Cancel = Box<dyn FnOnce() + Send>;

/// What the client does once it has let go of its state, in this order.
#[derive(Default)]
struct Effects {
    /// Requests refused before they were written. Their completions run once the state is let go
    /// of and taken again, so none runs while the caller holds a session.
    refusals: Vec<(Completion, ClientError)>,
    cancels: Vec<Cancel>,
    /// The sessions with views queued for their listeners.
    notify: Vec<Cell>,
    closed: Option<String>,
    diagnostics: Vec<String>,
    writes: Vec<Write>,
    /// Blank lines to write, which show the host the phone is there and reach no service.
    blanks: usize,
    /// Calls to the platform, such as its storage, which run with the state let go of.
    calls: Vec<Cancel>,
    /// Whether the host's `agent.ready` was read, for the hook that is told so.
    ready: bool,
    wake: Vec<Waker>,
}

struct Write {
    id: u64,
    line: String,
    method: String,
    timed: bool,
}

struct Waiting {
    complete: Completion,
    cancel: Option<Cancel>,
}

enum Capability {
    Unknown,
    Asking(Vec<Answer<Result_<TargetInfo>>>),
    Known(Result_<TargetInfo>),
}

struct SessionState {
    id: String,
    current: Option<Arc<ViewState>>,
    /// The startup question, with a number that tells a newer question from the one answered.
    trust: Option<(u64, Value)>,
    trust_asked: u64,
    watching: Vec<String>,
    listeners: Vec<(u64, Listener)>,
    replying: HashSet<u64>,
    /// Sends whose answer has not arrived, so the target of the turn they start is not known.
    sending: usize,
    /// How many resyncs have been asked for, so an answer can tell whether it is the latest.
    resyncs: u64,
    /// Why the view could not start, when a malformed event arrived before it existed.
    refused: Option<String>,
    /// Whether `session.attach` is unanswered, the only time a snapshot may start the view.
    attaching: bool,
    /// What went past the ceiling, where the host stopped the connection before the view started.
    stopped_early: Option<Vec<String>>,
    /// The ids whose latest lookup answered `not_received`, each of which may be resent once.
    resendable: HashSet<String>,
    names_targets: bool,
    retained: Option<u64>,
    /// The views to tell the listeners of, in the order they were set.
    outbox: VecDeque<(Vec<Listener>, Arc<ViewState>)>,
    /// Whether a thread is telling the listeners now. One that finds it set leaves its views in
    /// the outbox for that thread, so a session's listeners are told in order, one at a time.
    delivering: bool,
}

type Cell = Arc<Mutex<SessionState>>;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What a read leaves to be applied: a line, or the end of the connection after the lines before it.
enum Inbound {
    Line(Vec<u8>),
    /// The end, and whether the client made it, as it does for a line too long to read, rather
    /// than the transport.
    End(String, bool),
    /// A request's deadline passed. Applied in turn, it ends the connection only if the lines
    /// before it did not answer the request.
    Expired(u64, String),
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is a separate fact of the connection's progress, set and read on its own"
)]
struct State {
    framer: LineFramer,
    /// Lines read and not yet applied, in the order they arrived.
    inbox: VecDeque<Inbound>,
    /// The thread applying the inbox now, if one is. A read that finds one, from another thread
    /// or from a transport answering inside a write, leaves its lines for it, so lines are applied
    /// in the order they arrived.
    reading: Option<std::thread::ThreadId>,
    waiting: HashMap<u64, Waiting>,
    next_id: u64,
    ended: Option<String>,
    sessions: HashMap<String, Cell>,
    early: HashMap<String, Vec<Event>>,
    /// How many `session.new` requests are in flight. Startup trust is held only while one is.
    creating: usize,
    capability: Capability,
    sends: u64,
    next_listener: u64,
    /// Whether any line, a blank one included, has gone out on the connection.
    wrote: bool,
    /// Whether a request's line has been written, after which the keepalive may write.
    requested: bool,
    /// Whether a pairing waits for the host's answer, during which no other request goes out.
    pairing: bool,
    /// What stops the keepalive's next tick.
    keepalive: Option<Cancel>,
    /// Whether the host has sent `agent.ready`, which it sends a device it serves as soon as it
    /// connects and never sends one it closes, such as a revoked one.
    ready: bool,
    /// The sessions held with a view when the connection ended.
    held_at_end: Vec<String>,
    /// Whether the client ended the connection itself, rather than the transport.
    ended_itself: bool,
}

struct Shared {
    state: Mutex<State>,
    transport: Arc<dyn Transport>,
    options: Options,
}

#[derive(Clone, Copy, Default)]
struct RequestOptions {
    /// No deadline, for best-effort work whose silence must not end the connection.
    untimed: bool,
    /// Not held back by the limit on waiting requests, so a caller can always stop work.
    control: bool,
}

const CONTROL: RequestOptions = RequestOptions {
    untimed: false,
    control: true,
};

fn protocol(message: impl Into<String>) -> ClientError {
    ClientError::Protocol(message.into())
}

impl State {
    /// Register a request and queue its line. The line is written once the state is let go of.
    fn issue(
        &mut self,
        method: &str,
        params: Value,
        complete: Completion,
        options: RequestOptions,
        effects: &mut Effects,
    ) {
        if let Some(detail) = &self.ended {
            let error = ClientError::ConnectionLost {
                detail: detail.clone(),
            };
            effects.refusals.push((complete, error));
            return;
        }
        // The host reads nothing but the pairing on a connection until it pairs it.
        if self.pairing {
            let error = ClientError::Unsupported("a pairing waits for the host's answer".into());
            effects.refusals.push((complete, error));
            return;
        }
        let id = self.next_id + 1;
        let mut request = Map::new();
        request.insert("id".into(), json!(id));
        request.insert("method".into(), json!(method));
        request.insert("params".into(), params);
        let Ok(line) = serde_json::to_string(&request) else {
            let error = ClientError::rejected(UNWRITABLE, "the parameters cannot be written");
            effects.refusals.push((complete, error));
            return;
        };
        let line = line + "\n";
        // The size is checked before the waiting limit, as the TypeScript client checks them.
        let refused = if line.len() > MAX_REQUEST {
            Some(ClientError::rejected(
                TOO_LONG,
                format!("a request may be at most {MAX_REQUEST} bytes"),
            ))
        } else if !options.control && self.waiting.len() >= MAX_PENDING {
            Some(ClientError::rejected(
                TOO_MANY_WAITING,
                format!("at most {MAX_PENDING} requests may wait for an answer"),
            ))
        } else {
            None
        };
        if let Some(error) = refused {
            effects.refusals.push((complete, error));
            return;
        }
        self.next_id = id;
        self.waiting.insert(
            id,
            Waiting {
                complete,
                cancel: None,
            },
        );
        effects.writes.push(Write {
            id,
            line,
            method: method.to_owned(),
            timed: !options.untimed,
        });
    }

    /// End the connection, saying whether the client ended it itself, as for a request whose
    /// deadline passed, rather than the transport.
    fn end(&mut self, detail: &str, itself: bool, effects: &mut Effects) {
        if self.ended.is_none() {
            self.ended_itself = itself;
        }
        self.close(detail, effects);
    }

    /// End the connection: views end, waiting requests fail, and nothing is retried.
    fn close(&mut self, detail: &str, effects: &mut Effects) {
        if self.ended.is_some() {
            return;
        }
        self.ended = Some(detail.to_owned());
        self.framer.reset();
        effects.cancels.extend(self.keepalive.take());
        self.inbox.clear();
        let failed: Vec<Waiting> = self.waiting.drain().map(|(_, waiting)| waiting).collect();
        let mut failed: Vec<Completion> = failed
            .into_iter()
            .map(|waiting| {
                effects.cancels.extend(waiting.cancel);
                waiting.complete
            })
            .collect();
        self.early.clear();
        self.held_at_end = self
            .sessions
            .iter()
            .filter(|(_, cell)| lock(cell).current.is_some())
            .map(|(id, _)| id.clone())
            .collect();
        for cell in std::mem::take(&mut self.sessions).into_values() {
            let mut session = lock(&cell);
            session.end(EndReason::ConnectionLost, detail, self, &cell, effects);
        }
        effects.closed = Some(detail.to_owned());
        for complete in failed.drain(..) {
            complete(
                self,
                Err(ClientError::ConnectionLost {
                    detail: detail.to_owned(),
                }),
                effects,
            );
        }
    }

    fn deliver(&mut self, line: &[u8], effects: &mut Effects) {
        let Ok(parsed) = serde_json::from_slice::<Value>(line) else {
            // The text is not echoed: a line the bridge garbled may hold prompt or transcript content.
            effects
                .diagnostics
                .push(format!("unparseable line of {} bytes", line.len()));
            return;
        };
        match wire::decode_incoming(parsed) {
            Err(error) => effects.diagnostics.push(error.to_string()),
            Ok(Incoming::Event(event)) => self.route(event, effects),
            Ok(Incoming::Response { id, result }) => {
                let Some(waiting) = self.waiting.remove(&id) else {
                    effects
                        .diagnostics
                        .push(format!("response {id} matches no request"));
                    return;
                };
                effects.cancels.extend(waiting.cancel);
                let result = result.map_err(
                    |Fault {
                         code,
                         message,
                         reason,
                     }| {
                        // `internal` is the bridge reporting its own fault, possibly after acting.
                        let outcome = if code == "internal" {
                            Outcome::Unknown
                        } else {
                            Outcome::Rejected
                        };
                        ClientError::Rpc {
                            code,
                            message,
                            outcome,
                            reason,
                        }
                    },
                );
                (waiting.complete)(self, result, effects);
            }
        }
    }

    fn route(&mut self, event: Event, effects: &mut Effects) {
        let Some(id) = event.session.clone() else {
            // The host asks a phone it has written nothing to for a while to show it is there.
            if event.event == "heartbeat" {
                effects.blanks += 1;
            }
            if event.event == "agent.ready" && !self.ready {
                self.ready = true;
                effects.ready = true;
            }
            return;
        };
        if let Some(cell) = self.sessions.get(&id).cloned() {
            let mut session = lock(&cell);
            session.handle(event, self, &cell, effects);
            return;
        }
        // Only startup trust can come before the response that registers a session, so nothing is
        // held unless a creation is waiting for one. Other events may be from sessions already closed.
        if event.event != "trust.request" || self.creating == 0 {
            return;
        }
        if let Some(held) = self.early.get_mut(&id) {
            if held.len() < MAX_EARLY_PER_SESSION {
                held.push(event);
            }
        } else if self.early.len() < MAX_EARLY_SESSIONS {
            // When a flood fills the map the earliest entries are kept: they belong to the creation
            // most likely still waiting.
            self.early.insert(id, vec![event]);
        }
    }

    /// Drop a session from routing, if the cell routed under its id is this one.
    fn forget(&mut self, id: &str, cell: &Cell) {
        if self
            .sessions
            .get(id)
            .is_some_and(|held| Arc::ptr_eq(held, cell))
        {
            self.sessions.remove(id);
        }
    }

    fn new_message_id(&mut self) -> String {
        self.sends += 1;
        let millis = now_millis();
        // Needs only to differ from the session's other sends: the time, a count, and 64 random bits.
        let random = random_bits(self.sends, millis);
        format!("{millis:x}-{:x}-{random:016x}", self.sends)
    }
}

/// The time in milliseconds since the Unix epoch, 0 where the clock is before it.
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
fn now_millis() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_millis())
}

/// The same, from JavaScript's clock: the target has no operating system to ask.
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
fn now_millis() -> u128 {
    // A clock before the epoch reads negative, and a float is not a count of milliseconds.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the time is a non-negative whole number of milliseconds well inside 128 bits"
    )]
    let millis = js_sys::Date::now().max(0.0) as u128;
    millis
}

/// 64 random bits for a message id. The standard library's keys are fixed in every process on
/// the browser-style WebAssembly target, so the bits come from JavaScript's random source there.
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
fn random_bits(_sends: u64, _millis: u128) -> u64 {
    let mut bytes = [0u8; 8];
    // No random source is a client that cannot send safely: ids that repeat could make a second
    // send read as the first.
    #[expect(
        clippy::expect_used,
        reason = "a client with no random source must stop, not send an id that may repeat"
    )]
    getrandom::fill(&mut bytes).expect("the platform has a random source");
    u64::from_le_bytes(bytes)
}

/// 64 random bits for a message id, from the standard library's randomly keyed hasher.
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
fn random_bits(sends: u64, millis: u128) -> u64 {
    RandomState::new().hash_one((sends, millis))
}

impl SessionState {
    fn new(id: String, names_targets: bool, retained: Option<u64>) -> Self {
        Self {
            id,
            current: None,
            trust: None,
            trust_asked: 0,
            watching: Vec::new(),
            listeners: Vec::new(),
            replying: HashSet::new(),
            sending: 0,
            resyncs: 0,
            refused: None,
            attaching: false,
            stopped_early: None,
            resendable: HashSet::new(),
            names_targets,
            retained,
            outbox: VecDeque::new(),
            delivering: false,
        }
    }

    fn params(&self, extra: Value) -> Value {
        let mut params = Map::new();
        params.insert("session".into(), Value::String(self.id.clone()));
        if let Value::Object(extra) = extra {
            params.extend(extra);
        }
        Value::Object(params)
    }

    fn set(&mut self, next: Arc<ViewState>, state: &mut State, cell: &Cell, effects: &mut Effects) {
        if self
            .current
            .as_ref()
            .is_some_and(|current| Arc::ptr_eq(current, &next))
        {
            return;
        }
        // A view that arrives detached means the session closed, whichever attached client closed
        // it, so it is no longer held and nothing more is routed to it. So does a view that starts
        // detached.
        let was_live = self
            .current
            .as_ref()
            .is_none_or(|view| view.ended.is_none());
        if was_live
            && next
                .ended
                .as_ref()
                .is_some_and(|end| end.reason == EndReason::Detached)
        {
            state.forget(&self.id, cell);
        }
        self.current = Some(next.clone());
        self.notify(next, cell, effects);
    }

    fn notify(&mut self, view: Arc<ViewState>, cell: &Cell, effects: &mut Effects) {
        let listeners = self
            .listeners
            .iter()
            .map(|(_, listener)| listener.clone())
            .collect();
        self.outbox.push_back((listeners, view));
        effects.notify.push(cell.clone());
    }

    fn end(
        &mut self,
        reason: EndReason,
        detail: &str,
        state: &mut State,
        cell: &Cell,
        effects: &mut Effects,
    ) {
        if let Some(current) = self.current.clone() {
            self.set(view::end(&current, reason, detail), state, cell, effects);
        }
    }

    /// Apply one event addressed to this session. Anything that is not view state is ignored.
    fn handle(&mut self, event: Event, state: &mut State, cell: &Cell, effects: &mut Effects) {
        // A startup that broke the protocol stays broken; a later valid-looking event cannot repair it.
        if self.refused.is_some() {
            return;
        }
        if let Err(error) = self.apply(event, state, cell, effects) {
            let ClientError::Protocol(detail) = error else {
                return;
            };
            if self.current.is_none() {
                self.refused = Some(detail);
            } else {
                self.end(EndReason::ProtocolError, &detail, state, cell, effects);
            }
        }
    }

    fn apply(
        &mut self,
        event: Event,
        state: &mut State,
        cell: &Cell,
        effects: &mut Effects,
    ) -> Result_<()> {
        match event.event.as_str() {
            "trust.request" => {
                self.trust_asked += 1;
                self.trust = Some((self.trust_asked, event.data));
            }
            "session.devices" => {
                let devices = event.data.get("devices").unwrap_or(&Value::Null);
                self.watching = wire::decode_devices(devices, "session.devices")?;
                // Told to the listeners as a change, with the view as it stands.
                if let Some(current) = self.current.clone() {
                    self.notify(current, cell, effects);
                }
            }
            "session.view.initial" => {
                if self.current.is_some() {
                    return Err(protocol("a second initial view arrived"));
                }
                let mut started = view::start(wire::decode_update(&event.data)?)?;
                if let Some(widened) = self.stopped_early.take() {
                    started = view::stop(&started, widened);
                }
                self.set(started, state, cell, effects);
            }
            "session.suspended" => {
                let widened = wire::decode_widened(&event.data);
                // The host refuses every request of a stopped connection, so a resync still out is
                // not an answer that ends the view: the snapshot sent when the person approves
                // replaces it.
                self.resyncs += 1;
                match self.current.clone() {
                    Some(current) => self.set(view::stop(&current, widened), state, cell, effects),
                    None => self.stopped_early = Some(widened),
                }
            }
            "session.view.update" => {
                let Some(current) = self.current.clone() else {
                    return Err(protocol("a view update arrived before the initial view"));
                };
                let update = wire::decode_update(&event.data)?;
                let gap = Some(update.sequence) != current.sequence.checked_add(1);
                if self.retained.is_some() && current.ended.is_none() && !current.resyncing && gap {
                    self.resync(&current, state, cell, effects);
                } else {
                    self.set(
                        view::apply(&current, update, self.retained),
                        state,
                        cell,
                        effects,
                    );
                }
            }
            "session.view.snapshot" => {
                let snapshot = wire::decode_snapshot(&event.data)?;
                let next = match self.current.clone() {
                    Some(current) => view::apply_snapshot(&current, snapshot)?,
                    None if self.attaching => {
                        let started = view::from_snapshot(snapshot)?;
                        match self.stopped_early.take() {
                            Some(widened) => view::stop(&started, widened),
                            None => started,
                        }
                    }
                    None => {
                        return Err(protocol("a view snapshot arrived before the initial view"));
                    }
                };
                self.set(next, state, cell, effects);
            }
            _ => {}
        }
        Ok(())
    }

    /// An update was missed: hold the view, ask for a snapshot, and continue from it. The bridge
    /// writes the snapshot before its answer, so a view still waiting when the answer arrives ends.
    fn resync(
        &mut self,
        current: &Arc<ViewState>,
        state: &mut State,
        cell: &Cell,
        effects: &mut Effects,
    ) {
        self.set(view::await_snapshot(current), state, cell, effects);
        // A later gap asks again once this snapshot has arrived, and only its answer can end the view.
        self.resyncs += 1;
        let asked = self.resyncs;
        let owner = cell.clone();
        let complete: Completion = Box::new(move |state, result, effects| {
            let mut session = lock(&owner);
            let waiting = session
                .current
                .as_ref()
                .is_some_and(|view| view.ended.is_none() && view.resyncing);
            if asked != session.resyncs || !waiting {
                return;
            }
            let detail = match result {
                Ok(_) => "the snapshot did not arrive before the resync answer".to_owned(),
                Err(error) => format!("the resync was refused: {error}"),
            };
            session.end(EndReason::SequenceGap, &detail, state, &owner, effects);
        });
        state.issue(
            SESSION_VIEW_RESYNC,
            self.params(json!({})),
            complete,
            CONTROL,
            effects,
        );
    }

    /// The view, if actions may be taken on what it shows.
    fn live(&self, what: &str) -> Result_<Arc<ViewState>> {
        let Some(view) = self.current.clone() else {
            return Err(protocol("the view has not started"));
        };
        if let Some(ended) = &view.ended {
            let reason = serde_json::to_value(ended.reason)
                .ok()
                .and_then(|value| value.as_str().map(str::to_owned));
            return Err(ClientError::Unsupported(format!(
                "cannot {what}: the view ended ({})",
                reason.unwrap_or_default()
            )));
        }
        if view.resyncing {
            return Err(ClientError::StaleAction(format!(
                "cannot {what}: the view is waiting for a snapshot"
            )));
        }
        Ok(view)
    }
}

/// The `devices` field of an answer naming `devices`, sent as given: the host decides which names
/// count. Nothing where none are named, so the answer carries no `devices` field.
fn naming(body: &mut Map<String, Value>, devices: &[String]) {
    if !devices.is_empty() {
        body.insert("devices".into(), json!(devices));
    }
}

fn read_message_status(value: &Value) -> Result_<MessageStatus> {
    let state = value.get("state").and_then(Value::as_str);
    let turn = value.get("turn").and_then(wire::count);
    let target = value.get("target").and_then(wire::count);
    let error = value.get("error");
    let code = error
        .and_then(|error| error.get("code"))
        .and_then(Value::as_str);
    let message = error
        .and_then(|error| error.get("message"))
        .and_then(Value::as_str);
    match (state, turn, target, code, message) {
        (Some("not_received"), ..) => Ok(MessageStatus::NotReceived),
        (Some("accepted"), Some(turn), Some(target), ..) => {
            Ok(MessageStatus::Accepted { turn, target })
        }
        (Some("refused"), _, _, Some(code), Some(message)) => Ok(MessageStatus::Refused {
            error: Refusal {
                code: code.to_owned(),
                message: message.to_owned(),
            },
        }),
        _ => Err(protocol("turn.lookup answered in a shape it does not have")),
    }
}

fn read_held(value: &Value) -> Option<HeldSession> {
    let state = value.get("state")?.as_str()?;
    HELD_STATES.contains(&state).then_some(())?;
    Some(HeldSession {
        session: value.get("session")?.as_str()?.to_owned(),
        state: state.to_owned(),
        working: value.get("working")?.as_bool()?,
        attached: value.get("attached")?.as_bool()?,
    })
}

fn read_instance(value: &Value) -> Result_<InstanceInfo> {
    let (Some(instance), Some(sessions)) = (
        value.get("instance").and_then(Value::as_str),
        value.get("sessions").and_then(Value::as_array),
    ) else {
        return Err(protocol(
            "instance.info did not name an instance and its sessions",
        ));
    };
    let sessions = sessions
        .iter()
        .map(read_held)
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| protocol("instance.info listed a session in a shape it does not have"))?;
    let answers = value
        .get("answers")
        .and_then(Value::as_array)
        .and_then(|answers| {
            answers
                .iter()
                .map(|kind| {
                    kind.as_str()
                        .filter(|kind| ANSWER_KINDS.contains(kind))
                        .map(str::to_owned)
                })
                .collect::<Option<Vec<_>>>()
        })
        .ok_or_else(|| {
            protocol("instance.info did not list the answers this connection may give")
        })?;
    Ok(InstanceInfo {
        instance: instance.to_owned(),
        sessions,
        answers,
    })
}

fn read_target(info: &Value) -> Result_<TargetInfo> {
    let session_view = wire::read_session_view_capability(info).ok_or_else(|| {
        ClientError::Capability(format!(
            "the runtime does not advertise session view version {SESSION_VIEW_VERSION}; update bravebot-rpc"
        ))
    })?;
    let text = |name: &str| info.get(name).and_then(Value::as_str).map(str::to_owned);
    Ok(TargetInfo {
        build: text("build"),
        version: text("version"),
        configured: info.get("configured") == Some(&Value::Bool(true)),
        default_model: text("defaultModel"),
        session_view,
        action_targets: wire::read_action_targets(info),
    })
}

/// The client over one connection to a bridge or a host. Cheap to clone; every clone is the same
/// client.
#[derive(Clone)]
pub struct Client {
    shared: Arc<Shared>,
}

/// One session with a view. Every method addresses exactly this session.
#[derive(Clone)]
pub struct Session {
    shared: Arc<Shared>,
    cell: Cell,
    id: String,
}

impl Shared {
    /// Do what the state queued, now that it is let go of.
    fn run(self: &Arc<Self>, mut effects: Effects) {
        let refusals = std::mem::take(&mut effects.refusals);
        for cancel in effects.cancels.drain(..) {
            cancel();
        }
        // A callback the client does not own may panic. That is its own failure: it is reported,
        // and the lines, writes and wake-ups queued with it still go ahead.
        let mut failed = Vec::new();
        for cell in effects.notify.drain(..) {
            deliver(&cell, &mut failed);
        }
        if let (true, Some(hook)) = (std::mem::take(&mut effects.ready), &self.options.on_ready)
            && !isolated(|| hook())
        {
            failed.push("the ready hook panicked".to_owned());
        }
        if let (Some(detail), Some(hook)) = (effects.closed.take(), &self.options.on_closed)
            && !isolated(|| hook(&detail))
        {
            failed.push("the close hook panicked".to_owned());
        }
        if let Some(hook) = &self.options.on_diagnostic {
            for message in effects.diagnostics.drain(..).chain(failed) {
                // A diagnostic hook that panics has nowhere left to be reported.
                isolated(|| hook(&message));
            }
        }
        // A call to the platform, such as keeping a pairing, settles what waits on it itself.
        for call in effects.calls.drain(..) {
            isolated(call);
        }
        // After the listeners are told what queued the refused request, so the last view a
        // listener is told of is the one the refusal leaves.
        if !refusals.is_empty() {
            self.with(|state, effects| {
                for (complete, error) in refusals {
                    complete(state, Err(error), effects);
                }
            });
        }
        // Woken before the writes, so a transport that panics while writing cannot strand a task
        // whose answer is already set.
        for waker in effects.wake.drain(..) {
            waker.wake();
        }
        for write in effects.writes.drain(..) {
            self.write(&write);
        }
        for _ in 0..effects.blanks {
            self.write_blank();
        }
    }

    /// Write a blank line, unless the connection has ended. A blank line that cannot be written
    /// is reported and fails nothing: it answers no request.
    fn write_blank(self: &Arc<Self>) {
        {
            let mut state = lock(&self.state);
            if state.ended.is_some() {
                return;
            }
            state.wrote = true;
        }
        if let (Err(failure), Some(hook)) =
            (self.transport.write_line("\n"), &self.options.on_diagnostic)
        {
            isolated(|| hook(&format!("a blank line could not be written: {failure}")));
        }
    }

    /// Write a blank line once a request's line has gone out, and set the next tick, until the
    /// connection ends.
    fn tick(self: &Arc<Self>) {
        let going = self.with(|state, effects| {
            if state.ended.is_some() {
                return false;
            }
            // Not before the first request's line has gone out, since the host reads a
            // connection's first line as a request to pair. After it, at every tick, so the host
            // never goes a tick without one.
            if state.requested {
                effects.blanks += 1;
            }
            true
        });
        if going {
            self.schedule_tick();
        }
    }

    /// Set the keepalive's next tick, unless the connection has ended or there is no keepalive.
    fn schedule_tick(self: &Arc<Self>) {
        let Some(keepalive) = self.options.keepalive.clone() else {
            return;
        };
        let weak = Arc::downgrade(self);
        let cancel = keepalive.timer.schedule(
            keepalive.every.max(KEEPALIVE_FLOOR),
            Box::new(move || {
                if let Some(shared) = weak.upgrade() {
                    shared.tick();
                }
            }),
        );
        let mut state = lock(&self.state);
        if state.ended.is_some() {
            drop(state);
            cancel();
        } else {
            state.keepalive = Some(cancel);
        }
    }

    fn write(self: &Arc<Self>, write: &Write) {
        // A request the connection's end has already failed is not written: its caller has been
        // told it may not have happened, and the host is not to act on it.
        {
            let mut state = lock(&self.state);
            if !state.waiting.contains_key(&write.id) {
                return;
            }
            state.wrote = true;
        }
        if write.timed
            && let Some(deadlines) = &self.options.deadlines
        {
            let weak: Weak<Shared> = Arc::downgrade(self);
            let (id, after) = (write.id, deadlines.after);
            let detail = format!(
                "{} had no answer within {}ms; its outcome is unknown",
                write.method,
                after.as_millis()
            );
            let cancel = deadlines.timer.schedule(
                after,
                Box::new(move || {
                    if let Some(shared) = weak.upgrade() {
                        shared.expire(id, &detail);
                    }
                }),
            );
            let mut state = lock(&self.state);
            match state.waiting.get_mut(&write.id) {
                Some(waiting) => waiting.cancel = Some(cancel),
                None => {
                    drop(state);
                    cancel();
                    return;
                }
            }
        }
        let written = self.transport.write_line(&write.line);
        if written.is_ok() {
            lock(&self.state).requested = true;
        }
        if let Err(failure) = written {
            let mut effects = Effects::default();
            {
                let mut state = lock(&self.state);
                if let Some(waiting) = state.waiting.remove(&write.id) {
                    effects.cancels.extend(waiting.cancel);
                    (waiting.complete)(
                        &mut state,
                        Err(ClientError::Rpc {
                            code: "write_failed".into(),
                            message: failure,
                            outcome: Outcome::Unknown,
                            reason: None,
                        }),
                        &mut effects,
                    );
                }
            }
            self.run(effects);
        }
    }

    fn expire(self: &Arc<Self>, id: u64, detail: &str) {
        // An answer read before the deadline and still waiting to be applied settles the request,
        // so with lines waiting the deadline waits behind them. With none waiting it ends the
        // connection now, even while another thread is busy applying lines or writing.
        self.with(|state, effects| {
            let answer_may_wait = state
                .inbox
                .iter()
                .any(|next| matches!(next, Inbound::Line(_)));
            if !answer_may_wait {
                if state.waiting.contains_key(&id) {
                    state.end(detail, true, effects);
                }
            } else {
                state
                    .inbox
                    .push_back(Inbound::Expired(id, detail.to_owned()));
            }
        });
        self.apply();
    }

    /// Apply the inbox in order, unless a call is doing so already, from another thread or further
    /// up this one, in which case that call applies what was just added after what came before it.
    fn apply(self: &Arc<Self>) {
        let start = self.with(|state, _| {
            let start = state.reading.is_none() && !state.inbox.is_empty();
            if start {
                state.reading = Some(std::thread::current().id());
            }
            start
        });
        if !start {
            return;
        }
        let _guard = Reading(self);
        loop {
            let more = self.with(|state, effects| {
                let next = if state.ended.is_some() {
                    None
                } else {
                    state.inbox.pop_front()
                };
                match next {
                    Some(Inbound::Line(line)) => {
                        state.deliver(&line, effects);
                        true
                    }
                    Some(Inbound::End(detail, itself)) => {
                        state.end(&detail, itself, effects);
                        true
                    }
                    Some(Inbound::Expired(id, detail)) => {
                        if state.waiting.contains_key(&id) {
                            state.end(&detail, true, effects);
                        }
                        true
                    }
                    None => {
                        state.reading = None;
                        false
                    }
                }
            });
            if !more {
                return;
            }
        }
    }

    /// Run `f` with the state held, then do what it queued.
    fn with<T>(self: &Arc<Self>, f: impl FnOnce(&mut State, &mut Effects) -> T) -> T {
        let mut effects = Effects::default();
        let out = {
            let mut state = lock(&self.state);
            f(&mut state, &mut effects)
        };
        self.run(effects);
        out
    }

    /// Send a request and return its answer, settled as soon as the answer is read.
    fn request(
        self: &Arc<Self>,
        method: &str,
        params: Value,
        options: RequestOptions,
    ) -> Reply<Result_<Value>> {
        let (answer, reply) = reply::channel();
        self.with(|state, effects| state.issue(method, params, settle(answer), options, effects));
        reply
    }
}

/// Tell a session's listeners of its queued views, in order, unless another thread, or a frame
/// further up this one, is doing so already, in which case that one tells them of these too.
fn deliver(cell: &Cell, failed: &mut Vec<String>) {
    let mut next = {
        let mut session = lock(cell);
        if session.delivering {
            return;
        }
        let next = session.outbox.pop_front();
        session.delivering = next.is_some();
        next
    };
    while let Some((listeners, view)) = next {
        for listener in listeners {
            // A view a listener before this one has already replaced is not told, so the last
            // view a listener is told of is the session's own.
            let current = lock(cell)
                .current
                .as_ref()
                .is_some_and(|held| Arc::ptr_eq(held, &view));
            if current && !isolated(|| listener(&view)) {
                failed.push("a view listener panicked".to_owned());
            }
        }
        let mut session = lock(cell);
        next = session.outbox.pop_front();
        session.delivering = next.is_some();
    }
}

/// Clears `reading` when a panic unwinds out of the loop applying lines, so a later read applies
/// the lines left in the inbox rather than leaving them there for a call that has gone.
struct Reading<'a>(&'a Arc<Shared>);

impl Drop for Reading<'_> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            lock(&self.0.state).reading = None;
        }
    }
}

/// A join the host refused for one of the two reasons a phone acts on, told apart by the word the
/// host gives and not by its message, which is for a person. Any other failure is as it was.
fn join_refusal(error: ClientError) -> ClientError {
    let ClientError::Rpc {
        code,
        message,
        reason: Some(reason),
        ..
    } = &error
    else {
        return error;
    };
    let reason = match (code.as_str(), reason.as_str()) {
        ("not_allowed", "past_ceiling") => JoinRefusal::StoppedUntilApproved,
        ("not_allowed", "one_turn_grant") => JoinRefusal::ClosedWhileAGrantHolds,
        _ => return error,
    };
    ClientError::JoinRefused {
        reason,
        message: message.clone(),
    }
}

/// A pairing asked for: the code the phone shows, and the record once the host has paired it.
#[cfg(feature = "link")]
pub struct Pairing {
    code: String,
    reply: Reply<Result_<PairingRecord>>,
}

#[cfg(feature = "link")]
impl Pairing {
    /// The six digits the phone shows for the person to type on the host.
    pub fn code(&self) -> &str {
        &self.code
    }

    /// The record kept once the host answered that the phone is paired. A pairing the host ends,
    /// as it does for a wrong code, a window that ran out or one another phone took, fails with the
    /// connection, and nothing is kept.
    pub async fn paired(self) -> Result_<PairingRecord> {
        self.reply.await
    }
}

/// Run a callback the client does not own, and say whether it returned rather than panicked.
fn isolated(callback: impl FnOnce()) -> bool {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(callback)).is_ok()
}

/// A completion that hands the result to the task awaiting it.
fn settle(answer: Answer<Result_<Value>>) -> Completion {
    Box::new(move |_, result, effects| {
        effects.wake.extend(answer.set(result));
    })
}

/// A client that does not keep the connection's state alive, for a transport that answers
/// through the client it serves.
#[derive(Clone)]
pub struct WeakClient {
    shared: Weak<Shared>,
}

impl WeakClient {
    pub fn upgrade(&self) -> Option<Client> {
        self.shared.upgrade().map(|shared| Client { shared })
    }
}

impl Client {
    pub fn downgrade(&self) -> WeakClient {
        WeakClient {
            shared: Arc::downgrade(&self.shared),
        }
    }

    pub fn new(transport: Arc<dyn Transport>, options: Options) -> Self {
        let state = State {
            framer: LineFramer::default(),
            inbox: VecDeque::new(),
            reading: None,
            waiting: HashMap::new(),
            next_id: 0,
            ended: None,
            sessions: HashMap::new(),
            early: HashMap::new(),
            creating: 0,
            capability: Capability::Unknown,
            sends: 0,
            next_listener: 0,
            wrote: false,
            requested: false,
            pairing: false,
            keepalive: None,
            ready: false,
            held_at_end: Vec::new(),
            ended_itself: false,
        };
        let shared = Arc::new(Shared {
            state: Mutex::new(state),
            transport,
            options,
        });
        shared.schedule_tick();
        Self { shared }
    }

    /// Feed bytes read from the transport. Called from the thread that reads the connection, one
    /// read at a time, as `transport_closed` and the timer's deadlines are, or by a transport from
    /// inside `write_line` with the answer it read there.
    pub fn receive(&self, chunk: &[u8]) {
        self.shared.with(|state, _| {
            if state.ended.is_some() {
                return;
            }
            match state.framer.push(chunk) {
                Ok(lines) => state.inbox.extend(lines.into_iter().map(Inbound::Line)),
                Err(too_long) => {
                    let detail = format!("a message exceeded {} bytes without ending", too_long.0);
                    state.inbox.push_back(Inbound::End(detail, true));
                }
            }
        });
        self.shared.apply();
    }

    /// The transport ended: views end with `connection_lost` and waiting requests fail, once the
    /// lines read before the end are applied. Called from the thread that reads the connection.
    pub fn transport_closed(&self, detail: &str) {
        self.shared.with(|state, effects| {
            // With nothing left to apply it ends the connection now, unless another thread is
            // applying lines; otherwise it waits behind the lines read before it.
            let mine = state
                .reading
                .is_none_or(|thread| thread == std::thread::current().id());
            if mine && state.inbox.is_empty() {
                state.close(detail, effects);
            } else {
                state
                    .inbox
                    .push_back(Inbound::End(detail.to_owned(), false));
            }
        });
        self.shared.apply();
    }

    /// Whether the connection has ended.
    pub fn closed(&self) -> bool {
        lock(&self.shared.state).ended.is_some()
    }

    /// Whether the host has sent `agent.ready` on this connection, which it sends a device it
    /// serves as soon as it connects. A connection that ends without it was closed before the host
    /// served it, as a revoked device's is.
    pub fn ready(&self) -> bool {
        lock(&self.shared.state).ready
    }

    #[cfg(feature = "link")]
    /// Whether `session` is one of this client's, and not of another connection's client.
    pub(crate) fn owns(&self, session: &Session) -> bool {
        Arc::ptr_eq(&self.shared, &session.shared)
    }

    #[cfg(feature = "link")]
    /// Whether this client holds session `id`, or has a join or a new session of it under way.
    pub(crate) fn holds(&self, id: &str) -> bool {
        lock(&self.shared.state).sessions.contains_key(id)
    }

    /// The sessions this client held with a view when its connection ended, so they can be joined
    /// again on the next.
    pub fn held_when_ended(&self) -> Vec<String> {
        lock(&self.shared.state).held_at_end.clone()
    }

    /// Whether the client ended the connection itself, as for a request whose deadline passed or a
    /// line too long to read, rather than the transport. The transport may still be open.
    pub fn ended_itself(&self) -> bool {
        lock(&self.shared.state).ended_itself
    }

    /// Ask the transport to close the connection. The end reaches the client as any end does,
    /// through `transport_closed` from the thread that reads.
    pub fn disconnect(&self) {
        self.shared.transport.close();
    }

    /// Describe the runtime. Fails with `Capability` if it lacks session view version 1. A refusal
    /// of the capability or a lost connection is final; any other failure may be retried.
    pub async fn describe(&self) -> Result_<TargetInfo> {
        let (answer, reply) = reply::channel();
        self.shared
            .with(|state, effects| match &mut state.capability {
                Capability::Known(known) => effects.wake.extend(answer.set(known.clone())),
                Capability::Asking(waiting) => waiting.push(answer),
                Capability::Unknown => {
                    state.capability = Capability::Asking(vec![answer]);
                    let complete: Completion = Box::new(|state, result, effects| {
                        let outcome = result.and_then(|info| read_target(&info));
                        let lasting = outcome.is_ok()
                            || matches!(outcome, Err(ClientError::Capability(_)))
                            || state.ended.is_some();
                        let next = if lasting {
                            Capability::Known(outcome.clone())
                        } else {
                            Capability::Unknown
                        };
                        if let Capability::Asking(waiting) =
                            std::mem::replace(&mut state.capability, next)
                        {
                            for answer in waiting {
                                effects.wake.extend(answer.set(outcome.clone()));
                            }
                        }
                    });
                    state.issue(
                        "agent.info",
                        json!({}),
                        complete,
                        RequestOptions::default(),
                        effects,
                    );
                }
            });
        reply.await
    }

    /// The workspaces this client may open, by id and name. Paths are never given out.
    pub fn workspaces(&self) -> Vec<WorkspaceName> {
        let workspaces = &self.shared.options.workspaces;
        workspaces
            .iter()
            .map(|w| WorkspaceName {
                id: w.id.clone(),
                name: w.name.clone(),
            })
            .collect()
    }

    /// The sessions this client holds with a view: the ones it created or joined whose updates
    /// are routed to it. A caller that stopped waiting for a join or a new session finds it here.
    pub fn sessions(&self) -> Vec<Session> {
        let cells: Vec<Cell> = lock(&self.shared.state)
            .sessions
            .values()
            .filter(|cell| lock(cell).current.is_some())
            .cloned()
            .collect();
        cells.into_iter().map(|cell| self.session(cell)).collect()
    }

    fn session(&self, cell: Cell) -> Session {
        let id = lock(&cell).id.clone();
        Session {
            shared: self.shared.clone(),
            cell,
            id,
        }
    }

    /// The host's run and the sessions it holds. A runtime that is not a host refuses it.
    pub async fn instance(&self) -> Result_<InstanceInfo> {
        let info = self
            .shared
            .request("instance.info", json!({}), RequestOptions::default())
            .await?;
        read_instance(&info)
    }

    /// Join a session the host holds and start its view from the snapshot the host sends before
    /// its answer. A session this client holds is refused without sending.
    pub async fn attach(&self, id: &str) -> Result_<Session> {
        let held = |client: &Client| {
            if lock(&client.shared.state).sessions.contains_key(id) {
                return Err(ClientError::rejected(
                    "bad_request",
                    "this client already holds that session",
                ));
            }
            Ok(())
        };
        held(self)?;
        let described = self.describe().await?;
        let mut session = SessionState::new(
            id.to_owned(),
            described.action_targets,
            described.session_view.retained_rows,
        );
        session.attaching = true;
        let cell: Cell = Arc::new(Mutex::new(session));
        let reply = self.shared.with(|state, effects| {
            if state.sessions.contains_key(id) {
                return Err(ClientError::rejected(
                    "bad_request",
                    "this client already holds that session",
                ));
            }
            // Registered before the request, because the host sends the snapshot before its answer.
            state.sessions.insert(id.to_owned(), cell.clone());
            let (answer, reply) = reply::channel();
            let (owner, handle) = (cell.clone(), id.to_owned());
            // Settled as the answer is read, so a caller that stops waiting leaves nothing behind.
            let complete: Completion = Box::new(move |state, result, effects| {
                let joined = {
                    let mut session = lock(&owner);
                    session.attaching = false;
                    result.map_err(join_refusal).and_then(|_| {
                        match (&session.refused, &session.current) {
                            (Some(refused), _) => Err(protocol(refused.clone())),
                            (None, None) => Err(protocol(
                                "the snapshot did not arrive before the attach answer",
                            )),
                            (None, Some(_)) => Ok(()),
                        }
                    })
                };
                if joined.is_err() {
                    state.forget(&handle, &owner);
                }
                effects.wake.extend(answer.set(joined));
            });
            state.issue(
                "session.attach",
                json!({ "session": id }),
                complete,
                RequestOptions::default(),
                effects,
            );
            Ok(reply)
        })?;
        reply.await?;
        Ok(self.session(cell))
    }

    /// Open a fresh session in a configured workspace. An unknown id is refused without sending.
    #[expect(
        clippy::too_many_lines,
        reason = "each step runs as a completion inside the one before it, in the order the answers arrive"
    )]
    pub async fn create_session(&self, workspace: &str) -> Result_<Session> {
        let Some(directory) = self
            .shared
            .options
            .workspaces
            .iter()
            .find(|w| w.id == workspace)
            .map(|w| w.directory.clone())
        else {
            return Err(ClientError::rejected(
                "unknown_workspace",
                "that workspace is not configured",
            ));
        };
        let described = self.describe().await?;
        let (names_targets, retained) = (
            described.action_targets,
            described.session_view.retained_rows,
        );
        let (answer, reply) = reply::channel::<Result_<Cell>>();
        self.shared.with(|state, effects| {
            state.creating += 1;
            // Each step runs as its answer is read, so a caller that stops waiting still has the
            // view started, or a session that failed to start closed.
            let complete: Completion = Box::new(move |state, result, effects| {
                let opened = result.map(|ok| {
                    let id = ok.get("session").and_then(Value::as_str)?.to_owned();
                    let cell: Cell = Arc::new(Mutex::new(SessionState::new(
                        id.clone(),
                        names_targets,
                        retained,
                    )));
                    state.sessions.insert(id.clone(), cell.clone());
                    let held = state.early.remove(&id).unwrap_or_default();
                    for event in held {
                        let mut session = lock(&cell);
                        session.handle(event, state, &cell, effects);
                    }
                    Some((id, cell))
                });
                state.creating -= 1;
                if state.creating == 0 {
                    state.early.clear();
                }
                let (id, cell) = match opened {
                    Ok(Some(opened)) => opened,
                    Ok(None) => {
                        let error = protocol("session.new did not return a session handle");
                        effects.wake.extend(answer.set(Err(error)));
                        return;
                    }
                    Err(error) => {
                        effects.wake.extend(answer.set(Err(error)));
                        return;
                    }
                };
                let params = json!({ "session": id, "version": SESSION_VIEW_VERSION });
                let started: Completion = Box::new(move |state, result, effects| {
                    let outcome = result.and_then(|_| {
                        let session = lock(&cell);
                        match (&session.refused, &session.current) {
                            (Some(refused), _) => Err(protocol(refused.clone())),
                            (None, None) => Err(protocol(
                                "the initial view did not arrive before the start response",
                            )),
                            (None, Some(_)) => Ok(()),
                        }
                    });
                    if outcome.is_err() {
                        // Best effort: the caller gets the startup failure now. The close has no
                        // deadline, so a silent bridge leaves it waiting rather than ending the
                        // connection.
                        state.forget(&id, &cell);
                        let ignore: Completion = Box::new(|_, _, _| {});
                        let close = RequestOptions {
                            untimed: true,
                            control: true,
                        };
                        state.issue(
                            "session.close",
                            json!({ "session": id }),
                            ignore,
                            close,
                            effects,
                        );
                    }
                    effects.wake.extend(answer.set(outcome.map(|()| cell)));
                });
                state.issue(
                    SESSION_VIEW_START,
                    params,
                    started,
                    RequestOptions::default(),
                    effects,
                );
            });
            state.issue(
                "session.new",
                json!({ "directory": directory }),
                complete,
                RequestOptions::default(),
                effects,
            );
        });
        let cell = reply.await?;
        Ok(self.session(cell))
    }

    /// Ask to pair, as the first line of the connection: send the proof the host checks, made from
    /// the invitation's secret, the value both ends took from this connection's TLS session and the
    /// phone's key, and show the code the person types on the host. The record is kept through
    /// `storage` once the host answers that the phone is paired, which is after the person typed the
    /// code; the request has no deadline, since the host ends the pairing window itself.
    #[cfg(feature = "link")]
    pub fn begin_pairing(
        &self,
        request: &PairingRequest<'_>,
        storage: Arc<dyn Storage>,
    ) -> Result_<Pairing> {
        let prepared = pairing::prepare(request)?;
        let (answer, reply) = reply::channel();
        let record = prepared.record;
        self.shared.with(|state, effects| {
            if let Some(detail) = &state.ended {
                return Err(ClientError::ConnectionLost {
                    detail: detail.clone(),
                });
            }
            if state.wrote || state.next_id != 0 {
                return Err(ClientError::Unsupported(
                    "pairing is the first line of a connection".into(),
                ));
            }
            let complete: Completion = Box::new(move |state, result, effects| {
                state.pairing = false;
                match result.and_then(|ok| match ok.get("paired") {
                    Some(Value::Bool(true)) => Ok(()),
                    _ => Err(protocol("pair.begin was answered with no pairing")),
                }) {
                    Err(error) => effects.wake.extend(answer.set(Err(error))),
                    // Kept with the state let go of, since the storage is the platform's.
                    Ok(()) => effects.calls.push(Box::new(move || {
                        // A storage that panics fails the pairing rather than leave it waiting.
                        let keep = std::panic::AssertUnwindSafe(|| storage.keep_pairing(&record));
                        let kept = match std::panic::catch_unwind(keep) {
                            Ok(kept) => kept.map_err(ClientError::Storage),
                            Err(_) => Err(ClientError::Storage("the storage panicked".into())),
                        }
                        .map(|()| record);
                        // A new pairing drops the sends kept for the host before it. A send left
                        // behind cannot be settled with the new host, whose run differs, so a
                        // storage that cannot drop one, or panics, does not fail the pairing.
                        if kept.is_ok() {
                            #[expect(
                                clippy::let_underscore_must_use,
                                reason = "a send the storage cannot drop, or a storage that panics, does not fail the pairing"
                            )]
                            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                for send in storage.kept_sends().unwrap_or_default() {
                                    #[expect(
                                        clippy::let_underscore_must_use,
                                        reason = "a send left behind cannot be settled with the new host"
                                    )]
                                    let _ = storage.forget_send(&send.message_id);
                                }
                            }));
                        }
                        if let Some(waker) = answer.set(kept) {
                            waker.wake();
                        }
                    })),
                }
            });
            let options = RequestOptions {
                untimed: true,
                control: false,
            };
            state.issue(pairing::BEGIN, prepared.params, complete, options, effects);
            state.pairing = true;
            Ok(())
        })?;
        Ok(Pairing {
            code: prepared.code,
            reply,
        })
    }

    /// Send any method. For tests and diagnosis, and so hidden from the documentation: it is not
    /// confined to configured workspaces and answers nothing on a caller's behalf. The host
    /// refuses a method it does not offer, so it does no more than the calls above
    /// ([CLIENT-23](../../../docs/specs/session-client.md#CLIENT-23)).
    #[doc(hidden)]
    #[cfg(any(test, feature = "raw"))]
    pub async fn raw(&self, method: &str, params: Value) -> Result_<Value> {
        self.shared
            .request(method, params, RequestOptions::default())
            .await
    }
}

impl Session {
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The latest view. Replaced, never changed in place.
    pub fn view(&self) -> Option<Arc<ViewState>> {
        lock(&self.cell).current.clone()
    }

    /// The startup trust question as the bridge sent it, until it is answered. Carried whole.
    pub fn startup_trust(&self) -> Option<Value> {
        lock(&self.cell)
            .trust
            .as_ref()
            .map(|(_, question)| question.clone())
    }

    /// Whether an answer to `request` is still being sent: it went and neither its reply nor its
    /// deadline has come. A second answer to it is refused until then.
    pub fn replying(&self, request: u64) -> bool {
        lock(&self.cell).replying.contains(&request)
    }

    /// The paired devices watching the session, as the host last said. A yes to a question that
    /// asks about devices may name them.
    pub fn devices(&self) -> Vec<String> {
        lock(&self.cell).watching.clone()
    }

    /// Call `listener` on every change, including when the view ends, with the state not held. A
    /// listener may start an operation, but must not wait for its answer: the answer is read after
    /// the listener returns.
    /// Returns the number that `unsubscribe` takes.
    pub fn subscribe(&self, listener: impl Fn(&ViewState) + Send + Sync + 'static) -> u64 {
        self.shared.with(|state, _| {
            state.next_listener += 1;
            lock(&self.cell)
                .listeners
                .push((state.next_listener, Arc::new(listener)));
            state.next_listener
        })
    }

    /// Stop calling the listener `subscribe` returned `number` for. A view queued for it before
    /// this returns may still be told to it once.
    pub fn unsubscribe(&self, number: u64) {
        lock(&self.cell)
            .listeners
            .retain(|(held, _)| *held != number);
    }

    /// Check, then send, with the state held from one to the other so nothing changes between
    /// them. `complete` runs while the answer is read.
    fn act<C: Send + 'static, T: Send + 'static>(
        &self,
        check: impl FnOnce(&mut SessionState) -> Result_<(String, Value, C)>,
        options: RequestOptions,
        complete: impl FnOnce(&mut State, &mut SessionState, C, Result_<Value>) -> Result_<T>
        + Send
        + 'static,
    ) -> Reply<Result_<T>> {
        let (answer, reply) = reply::channel();
        self.shared.with(|state, effects| {
            let checked = check(&mut lock(&self.cell));
            let (method, params, carried) = match checked {
                Ok(checked) => checked,
                Err(error) => {
                    effects.wake.extend(answer.set(Err(error)));
                    return;
                }
            };
            let cell = self.cell.clone();
            let completion: Completion = Box::new(move |state, result, effects| {
                let mut session = lock(&cell);
                let replying = session.replying.clone();
                let outcome = complete(state, &mut session, carried, result);
                // A reply that settled changes what a listener may tell of the session, which is
                // what it holds as being answered, so the listeners are told the view again.
                if session.replying != replying
                    && let Some(view) = session.current.clone()
                {
                    session.notify(view, &cell, effects);
                }
                drop(session);
                effects.wake.extend(answer.set(outcome));
            });
            state.issue(&method, params, completion, options, effects);
        });
        reply
    }

    /// Answer the startup trust question. Never sent unless a caller asks, and never remembered.
    /// A yes may name devices from `devices`, which go on seeing the session it widens; the host
    /// passes over a name that is not watching, and a no keeps none.
    pub async fn answer_trust(&self, trusted: bool, devices: &[String]) -> Result_<()> {
        self.act(
            |session| {
                session.live("answer trust")?;
                let asked = session.trust.as_ref().map(|(number, _)| *number);
                let mut body = Map::new();
                body.insert("trusted".into(), Value::Bool(trusted));
                naming(&mut body, devices);
                Ok((
                    "trust.reply".into(),
                    session.params(Value::Object(body)),
                    asked,
                ))
            },
            RequestOptions::default(),
            |_, session, asked, result| {
                result?;
                // An answered question is not offered again; a newer one that arrived meanwhile stays.
                if session.trust.as_ref().map(|(number, _)| *number) == asked {
                    session.trust = None;
                }
                Ok(())
            },
        )
        .await
    }

    /// Send a prompt under a new message id. A failure that may have reached the bridge is an
    /// `UnknownSend` naming that id.
    pub async fn send(&self, text: &str) -> Result_<SendResult> {
        let id = lock(&self.shared.state).new_message_id();
        self.submit(text, id, false).await
    }

    /// As [`Session::send`], first handing the new message id to `keep`, with the client's state
    /// let go of, so the platform stores the send before its line is written. A `keep` that fails,
    /// or panics, fails the send with `Storage`, and nothing is written.
    pub async fn send_kept(
        &self,
        text: &str,
        keep: impl FnOnce(&str) -> Result<(), String>,
    ) -> Result_<SendResult> {
        // A send the session would refuse is refused before anything is kept.
        lock(&self.cell).live("send")?;
        let id = lock(&self.shared.state).new_message_id();
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| keep(&id))) {
            Ok(Ok(())) => self.submit(text, id, false).await,
            Ok(Err(failure)) => Err(ClientError::Storage(format!(
                "the send could not be kept: {failure}"
            ))),
            Err(_) => Err(ClientError::Storage("keeping the send panicked".into())),
        }
    }

    /// Send `text` again under `message_id`. Refused with `StaleAction`, and nothing is sent,
    /// unless this session's latest lookup of the id answered `not_received`; each such answer
    /// allows one resend. The text must be the one first sent, which nothing checks.
    pub async fn resend(&self, message_id: &str, text: &str) -> Result_<SendResult> {
        self.submit(text, message_id.to_owned(), true).await
    }

    async fn submit(&self, text: &str, message_id: String, resend: bool) -> Result_<SendResult> {
        let prompt = text.to_owned();
        self.act(
            move |session| {
                session.live(if resend { "resend" } else { "send" })?;
                if resend && !session.resendable.remove(&message_id) {
                    return Err(ClientError::StaleAction(format!(
                        "message {message_id} has not been looked up as not received"
                    )));
                }
                session.sending += 1;
                let params = session.params(json!({ "prompt": prompt, "messageId": message_id }));
                Ok(("turn.send".into(), params, message_id))
            },
            RequestOptions::default(),
            |_, session, message_id, result| {
                session.sending -= 1;
                let ok = result.map_err(|error| match error {
                    ClientError::Rpc {
                        code,
                        message,
                        outcome: Outcome::Unknown,
                        ..
                    } => ClientError::UnknownSend {
                        message_id: message_id.clone(),
                        code,
                        message,
                    },
                    ClientError::ConnectionLost { detail } => ClientError::UnknownSend {
                        message_id: message_id.clone(),
                        code: "agent_gone".into(),
                        message: detail,
                    },
                    other => other,
                })?;
                let Some(turn) = ok.get("turn").and_then(wire::count) else {
                    return Err(protocol("turn.send did not report a turn"));
                };
                // A runtime that does not advertise action targets reports none; 0 is the idle target.
                let target = match ok.get("target") {
                    None => Some(0),
                    Some(target) => wire::count(target),
                };
                let target = target
                    .ok_or_else(|| protocol("turn.send reported a target that is not a count"))?;
                Ok(SendResult { turn, target })
            },
        )
        .await
    }

    /// What the host recorded for a send under `message_id`. Any failure, `no_such_session`
    /// included, leaves the send's outcome unknown, never not sent.
    pub async fn message_status(&self, message_id: &str) -> Result_<MessageStatus> {
        let id = message_id.to_owned();
        self.act(
            move |session| {
                session.resendable.remove(&id);
                let params = session.params(json!({ "messageId": id }));
                Ok(("turn.lookup".into(), params, id))
            },
            RequestOptions::default(),
            |_, session, id, result| {
                let status = read_message_status(&result?)?;
                if status == MessageStatus::NotReceived {
                    session.resendable.insert(id);
                }
                Ok(status)
            },
        )
        .await
    }

    /// The question on screen, if it is the one being answered and this client can answer it.
    fn question(session: &SessionState, request: u64) -> Result_<wire::Pending> {
        let view = session.live("reply")?;
        let Some(pending) = view
            .pending
            .clone()
            .filter(|pending| pending.request == request)
        else {
            return Err(ClientError::StaleAction(format!(
                "request {request} is not the question on screen"
            )));
        };
        if !pending.supported {
            return Err(ClientError::Unsupported(format!(
                "a {} question cannot be answered here",
                pending.kind
            )));
        }
        Ok(pending)
    }

    /// One reply per request at a time. The bridge would refuse the second; the caller learns it here.
    async fn reply(
        &self,
        request: u64,
        method: impl FnOnce(&wire::Pending) -> Result_<(String, Map<String, Value>)>,
    ) -> Result_<()> {
        self.act(
            |session| {
                let pending = Self::question(session, request)?;
                let (method, mut body) = method(&pending)?;
                if !session.replying.insert(request) {
                    return Err(ClientError::StaleAction(format!(
                        "a reply to request {request} is already being sent"
                    )));
                }
                body.insert("request".into(), json!(request));
                Ok((method, session.params(Value::Object(body)), request))
            },
            RequestOptions::default(),
            |_, session, request, result| {
                session.replying.remove(&request);
                result.map(|_| ())
            },
        )
        .await
    }

    /// Approve or reject the `confirm`, `run` (once, never remembered) or `fetch` question on
    /// screen. An approval of a question that asks about devices may name devices from `devices`.
    pub async fn decide(
        &self,
        request: u64,
        decision: Decision,
        devices: &[String],
    ) -> Result_<()> {
        self.reply(request, |pending| {
            if !DECISION_KINDS.contains(&pending.kind.as_str()) {
                return Err(ClientError::Unsupported(format!(
                    "a {} question is not an approval to approve or reject",
                    pending.kind
                )));
            }
            let mut body = Map::new();
            let word = match decision {
                Decision::Approve => "approve",
                Decision::Reject => "reject",
            };
            body.insert("decision".into(), json!(word));
            naming(&mut body, devices);
            Ok((format!("{}.reply", pending.kind), body))
        })
        .await
    }

    /// Answer the `ask` question on screen.
    pub async fn answer(&self, request: u64, answers: &[AskAnswer]) -> Result_<()> {
        self.reply(request, |pending| {
            if pending.kind != "ask" {
                return Err(ClientError::Unsupported(format!(
                    "a {} question takes a decision, not answers",
                    pending.kind
                )));
            }
            let mut body = Map::new();
            body.insert(
                "answers".into(),
                Value::Array(answers.iter().map(AskAnswer::to_json).collect()),
            );
            Ok(("ask.reply".into(), body))
        })
        .await
    }

    /// Ask the bridge to cancel a turn, which also refuses a question waiting in it. `target` is
    /// one a `SendResult` or the view reported; without it the turn on screen is named, unless a
    /// send is unanswered or the view is not current, when the cancel names nothing. A runtime that
    /// cannot name a target refuses one, rather than stop something else.
    pub async fn cancel(&self, target: Option<u64>) -> Result_<CancelResult> {
        self.act(
            |session| {
                if target.is_some() && !session.names_targets {
                    return Err(ClientError::Unsupported(
                        "this runtime cannot cancel a named turn".into(),
                    ));
                }
                let current = session
                    .current
                    .as_ref()
                    .filter(|view| view.ended.is_none() && !view.resyncing);
                let shown = current
                    .filter(|_| session.sending == 0)
                    .map(|view| view.target);
                let named = if session.names_targets {
                    target.or(shown)
                } else {
                    None
                };
                let params = match named {
                    Some(named) => session.params(json!({ "target": named })),
                    None => session.params(json!({})),
                };
                Ok(("turn.cancel".into(), params, named))
            },
            CONTROL,
            |_, _, named, result| {
                let ok = result?;
                let stopped = ok.get("cancelled").and_then(Value::as_bool);
                Ok(CancelResult {
                    cancelled: named.and(stopped),
                })
            },
        )
        .await
    }

    /// Close the session. The view is detached; whether the worker stopped and the record was
    /// saved stay unknown.
    pub async fn close(&self) -> Result_<CloseOutcome> {
        reply_close(self).await
    }
}

fn reply_close(session: &Session) -> Reply<Result_<CloseOutcome>> {
    let (cell, id) = (session.cell.clone(), session.id.clone());
    let (answer, reply) = reply::channel();
    session.shared.with(|state, effects| {
        let params = lock(&cell).params(json!({}));
        let owner = cell.clone();
        let completion: Completion = Box::new(move |state, result, effects| {
            let outcome = match result {
                Err(error) => {
                    // The bridge says the session is already gone, so nothing is left to keep registered.
                    if error.code() == Some("no_such_session") {
                        state.forget(&id, &owner);
                    }
                    Err(error)
                }
                Ok(_) => {
                    state.forget(&id, &owner);
                    let mut session = lock(&owner);
                    // The bridge detaches the view when it closes the session. Its update normally
                    // arrives first; one that arrives after this answer is no longer routed here.
                    if session
                        .current
                        .as_ref()
                        .is_some_and(|view| view.ended.is_none())
                    {
                        session.end(
                            EndReason::Detached,
                            "the bridge closed the session",
                            state,
                            &owner,
                            effects,
                        );
                    }
                    let detached = session
                        .current
                        .as_ref()
                        .and_then(|view| view.ended.as_ref())
                        .is_some_and(|end| end.reason == EndReason::Detached);
                    Ok(CloseOutcome {
                        view_detached: detached,
                        worker_terminated: "unknown",
                        saved: "unknown",
                    })
                }
            };
            effects.wake.extend(answer.set(outcome));
        });
        state.issue("session.close", params, completion, CONTROL, effects);
    });
    reply
}

#[cfg(test)]
mod tests {
    use super::{now_millis, random_bits};

    /// A message id only has to differ from the client's other ids, and the random bits are what
    /// keep two clients that start in the same millisecond with the same count apart.
    ///
    /// Rejects random bits that repeat for the same inputs on the machine's own build. The
    /// WebAssembly build takes its bits from another source, and the Node smoke test of
    /// `crates/session-wasm` is what rejects that source repeating from one process to the next.
    #[test]
    fn random_bits_for_the_same_count_and_time_differ_between_calls() {
        let millis = now_millis();
        let first = random_bits(1, millis);
        let second = random_bits(1, millis);
        assert_ne!(first, second);
    }
}
