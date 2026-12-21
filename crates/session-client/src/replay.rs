// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! A transport that plays a recorded session through the real client, with no host.
//!
//! The phone apps' first screens and their tests run against it before they connect to a host. It
//! is in test builds only: the crate does not compile with it in a release build, so a release
//! build has no way to show a session that no pinned host sent. Its recordings hold synthetic data.
//!
//! A recording is a list of steps. A step with `on` answers a request of that method: its lines
//! are read by the client from inside the write, with `"$id"` standing for the request's id. A step
//! without `on` is a batch of lines the host would send unasked, played by [`Player::advance`]. A
//! request is answered by the first step for its method before the next unasked batch; one the
//! recording has no such step for is refused with `not_recorded`, and nothing moves.

use std::collections::VecDeque;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex, PoisonError};

use serde_json::{Value, json};

use crate::client::{Client, Options, Transport, WeakClient};
use crate::link::{Attempt, Connector, Link, LinkOptions};
use crate::pairing::{KeptSend, PairingRecord, Storage};

/// A session a phone joins: a prompt, a quarantined page, a write it asks to make, and the reply.
pub const ONE_TURN: &str = include_str!("../recordings/one-turn.json");

#[derive(Clone)]
struct Step {
    on: Option<String>,
    lines: Vec<Value>,
}

struct Script {
    steps: VecDeque<Step>,
    client: Option<WeakClient>,
    /// What was answered before the connection's client was known, to be read once it is.
    pending: Vec<Vec<u8>>,
    /// Whether the connection was closed, after which it answers nothing.
    closed: bool,
    /// Whether what was answered before the client was known has been read, after which an answer
    /// is read as it is written and not before.
    settled: bool,
}

impl Script {
    fn new(steps: VecDeque<Step>) -> Self {
        Self {
            steps,
            client: None,
            pending: Vec::new(),
            closed: false,
            settled: false,
        }
    }
}

/// The transport side: it answers the client's requests from the recording.
pub struct ReplayTransport {
    script: Mutex<Script>,
}

/// The test's side: the client over the recording, and the unasked lines still to play.
pub struct Player {
    pub client: Client,
    transport: Arc<ReplayTransport>,
}

/// A recording that is not a list of steps of lines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BadRecording(pub String);

fn steps(recording: &str) -> Result<VecDeque<Step>, BadRecording> {
    let bad = |why: &str| BadRecording(why.to_owned());
    let parsed: Value =
        serde_json::from_str(recording).map_err(|_| bad("the recording is not JSON"))?;
    let steps = parsed
        .get("steps")
        .and_then(Value::as_array)
        .ok_or_else(|| bad("the recording has no steps"))?;
    steps
        .iter()
        .map(|step| {
            let lines = step
                .get("lines")
                .and_then(Value::as_array)
                .ok_or_else(|| bad("a step has no lines"))?;
            let on = match step.get("on") {
                None => None,
                Some(Value::String(method)) => Some(method.clone()),
                Some(_) => return Err(bad("a step's `on` is not a method")),
            };
            Ok(Step {
                on,
                lines: lines.clone(),
            })
        })
        .collect()
}

/// Replace `"$id"` with the request's id.
fn with_id(value: &Value, id: &Value) -> Value {
    match value {
        Value::String(text) if text == "$id" => id.clone(),
        Value::Array(items) => Value::Array(items.iter().map(|item| with_id(item, id)).collect()),
        Value::Object(fields) => Value::Object(
            fields
                .iter()
                .map(|(key, item)| (key.clone(), with_id(item, id)))
                .collect(),
        ),
        other => other.clone(),
    }
}

fn text(lines: &[Value]) -> Vec<u8> {
    lines
        .iter()
        .map(|line| line.to_string() + "\n")
        .collect::<String>()
        .into_bytes()
}

impl ReplayTransport {
    fn client(&self) -> Option<Client> {
        let script = self.script.lock().unwrap_or_else(PoisonError::into_inner);
        script.client.as_ref().and_then(WeakClient::upgrade)
    }
}

impl Transport for ReplayTransport {
    /// The connection ends as a real one does when the app asks: nothing more is answered, and the
    /// client is told its connection is gone.
    fn close(&self) {
        let client = {
            let mut script = self.script.lock().unwrap_or_else(PoisonError::into_inner);
            script.closed = true;
            script.client.take().and_then(|client| client.upgrade())
        };
        if let Some(client) = client {
            client.transport_closed("the app closed the connection");
        }
    }

    fn write_line(&self, line: &str) -> Result<(), String> {
        let request: Value = serde_json::from_str(line)
            .map_err(|_| "the client wrote a line that is not JSON".to_owned())?;
        let (id, method) = (
            request["id"].clone(),
            request["method"].as_str().unwrap_or_default().to_owned(),
        );
        let mut script = self.script.lock().unwrap_or_else(PoisonError::into_inner);
        if script.closed {
            return Err("the connection is closed".to_owned());
        }
        // The first step for this method, among the answers before the next unasked batch.
        let found = script
            .steps
            .iter()
            .take_while(|step| step.on.is_some())
            .position(|step| step.on.as_deref() == Some(method.as_str()));
        let lines = match found.and_then(|at| script.steps.remove(at)) {
            Some(step) => step.lines,
            None => {
                let message = format!("the recording has no answer for {method} here");
                vec![
                    json!({ "id": "$id", "error": { "code": "not_recorded", "message": message } }),
                ]
            }
        };
        let lines: Vec<Value> = lines.iter().map(|line| with_id(line, &id)).collect();
        // Whether the answer is read now or kept is decided under the lock that sets the client,
        // so it is read once, whichever thread writes.
        let client = script
            .client
            .as_ref()
            .and_then(WeakClient::upgrade)
            .filter(|_| script.settled);
        match client {
            Some(client) => {
                drop(script);
                client.receive(&text(&lines));
            }
            None => script.pending.push(text(&lines)),
        }
        Ok(())
    }
}

impl Player {
    /// A client over `recording`, with `options` as a real connection would have.
    pub fn new(recording: &str, options: Options) -> Result<Self, BadRecording> {
        let transport = Arc::new(ReplayTransport {
            script: Mutex::new(Script::new(steps(recording)?)),
        });
        let client = Client::new(transport.clone(), options);
        {
            let mut script = transport
                .script
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            script.client = Some(client.downgrade());
            script.settled = true;
        }
        Ok(Self { client, transport })
    }

    /// Play the next batch of unasked lines, if the next step is one. Returns whether it played.
    pub fn advance(&self) -> bool {
        self.transport.advance(&self.client)
    }
}

impl ReplayTransport {
    /// Play the next batch of unasked lines to `client`, if the next step is one.
    fn advance(&self, client: &Client) -> bool {
        let lines = {
            let mut script = self.script.lock().unwrap_or_else(PoisonError::into_inner);
            if script.closed {
                return false;
            }
            match script.steps.front() {
                Some(step) if step.on.is_none() => script.steps.pop_front().map(|step| step.lines),
                _ => None,
            }
        };
        let Some(lines) = lines else { return false };
        client.receive(&text(&lines));
        true
    }
}

/// The platform's side of a connection to a recording: each attempt the link makes is served at
/// once, by a transport of its own that plays the recording from its first step, as a host that
/// serves the session again would, and the host says it is ready.
struct ReplayConnector {
    steps: VecDeque<Step>,
    /// The transport of the connection made last, which the app plays on through.
    current: Arc<Mutex<Option<Arc<ReplayTransport>>>>,
}

impl Connector for ReplayConnector {
    fn connect(&self, _address: SocketAddr, attempt: Attempt) {
        let transport = Arc::new(ReplayTransport {
            script: Mutex::new(Script::new(self.steps.clone())),
        });
        *self.current.lock().unwrap_or_else(PoisonError::into_inner) = Some(transport.clone());
        let Some(client) = attempt.connected(transport.clone()) else {
            return;
        };
        // The link tells the app it is connected before it returns the client, and the app may
        // write at once, so what the recording answered meanwhile is read now, in order, before
        // anything written later is read. A connection closed in the meantime is told so, since
        // the close found no client to tell.
        let closed = {
            let mut script = transport
                .script
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            script.client = Some(client.downgrade());
            script.closed
        };
        if closed {
            client.transport_closed("the app closed the connection");
            return;
        }
        loop {
            let batch = {
                let mut script = transport
                    .script
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner);
                if script.pending.is_empty() {
                    script.settled = true;
                    break;
                }
                std::mem::take(&mut script.pending)
            };
            for answer in batch {
                client.receive(&answer);
            }
        }
        client.receive(&text(&[json!({"event": "agent.ready", "data": {}})]));
    }
}

/// The pairing a link over a recording holds: an address and a key nothing connects to, and the
/// sends kept in memory, which nothing reads after the app is gone.
struct ReplayStorage {
    sends: Mutex<Vec<KeptSend>>,
}

impl Storage for ReplayStorage {
    fn keep_pairing(&self, _record: &PairingRecord) -> Result<(), String> {
        Ok(())
    }

    fn pairing(&self) -> Result<Option<PairingRecord>, String> {
        Ok(Some(PairingRecord {
            address: SocketAddr::from(([127, 0, 0, 1], 0)),
            pin: [0; 32],
            label: Some("Recording".to_owned()),
            key_alias: "replay".to_owned(),
        }))
    }

    fn keep_send(&self, send: &KeptSend) -> Result<(), String> {
        let mut sends = self.sends.lock().unwrap_or_else(PoisonError::into_inner);
        sends.retain(|kept| kept.message_id != send.message_id);
        sends.push(send.clone());
        Ok(())
    }

    fn forget_send(&self, message_id: &str) -> Result<(), String> {
        self.sends
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|kept| kept.message_id != message_id);
        Ok(())
    }

    fn kept_sends(&self) -> Result<Vec<KeptSend>, String> {
        Ok(self
            .sends
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone())
    }
}

/// The phone's own link over a recording, and the unasked lines still to play.
pub struct ReplayHost {
    pub link: Link,
    current: Arc<Mutex<Option<Arc<ReplayTransport>>>>,
}

/// The phone's link over `recording`, with `options` as a real link's: it connects once the app
/// says it is in the foreground, to a host that serves the recording from its first step on each
/// connection, and keeps the sends in memory.
pub fn link(recording: &str, options: LinkOptions) -> Result<ReplayHost, BadRecording> {
    let current = Arc::new(Mutex::new(None));
    let link = Link::new(
        Arc::new(ReplayConnector {
            steps: steps(recording)?,
            current: current.clone(),
        }),
        Arc::new(ReplayStorage {
            sends: Mutex::new(Vec::new()),
        }),
        options,
    );
    Ok(ReplayHost { link, current })
}

impl ReplayHost {
    /// Play the next batch of unasked lines of the connection open now, if the next step is one.
    /// Returns whether it played.
    pub fn advance(&self) -> bool {
        let transport = self
            .current
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let Some(transport) = transport else {
            return false;
        };
        match transport.client() {
            Some(client) => transport.advance(&client),
            None => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::Decision;
    use crate::error::ClientError;
    use crate::link::LinkOptions;
    use bravebot_view_wire::{RowKind, Status};
    use std::future::Future;
    use std::pin::pin;
    use std::task::{Context, Poll, Waker};

    fn now<F: Future>(future: F) -> Option<F::Output> {
        match pin!(future).poll(&mut Context::from_waker(Waker::noop())) {
            Poll::Ready(value) => Some(value),
            Poll::Pending => None,
        }
    }

    /// The recording, played through the real client, joins its session from the snapshot,
    /// carries the quarantined row and each question whole, and takes the answer to each.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_recording_played_through_the_client_shows_its_session_and_takes_an_answer() {
        let player = Player::new(ONE_TURN, Options::default()).unwrap();
        let instance = now(player.client.instance()).unwrap().unwrap();
        assert_eq!(instance.sessions[0].session, "s1");
        let session = now(player.client.attach("s1"))
            .expect("the recording answers inside the write")
            .unwrap();
        let view = session.view().unwrap();
        assert_eq!(
            (view.sequence, view.status, view.actor.as_deref()),
            (2, Status::Running, Some("desktop"))
        );
        assert_eq!(view.rows[1].kind, RowKind::Quarantined);
        assert_eq!(view.rows[1].data["reach"], "not_the_planner");

        assert!(player.advance());
        let view = session.view().unwrap();
        let pending = view
            .pending
            .clone()
            .expect("the question the recording asks");
        assert_eq!((pending.kind.as_str(), pending.request), ("confirm", 1));
        assert!(!player.advance(), "the next step waits for the answer");

        now(session.decide(1, Decision::Approve, &[]))
            .unwrap()
            .unwrap();
        assert!(session.view().unwrap().rows[2].resolved);

        // The recording goes on to ask for a command and a fetch, which are approved, and a
        // question, which is answered by choosing.
        for (request, kind) in [(2, "run"), (3, "fetch")] {
            assert!(player.advance());
            let pending = session.view().unwrap().pending.clone().unwrap();
            assert_eq!((pending.kind.as_str(), pending.request), (kind, request));
            now(session.decide(request, Decision::Approve, &[]))
                .unwrap()
                .unwrap();
        }
        assert!(player.advance());
        let pending = session.view().unwrap().pending.clone().unwrap();
        assert_eq!((pending.kind.as_str(), pending.request), ("ask", 4));
        now(session.answer(4, &[crate::client::AskAnswer::Chosen(vec![1])]))
            .unwrap()
            .unwrap();

        assert!(player.advance());
        let view = session.view().unwrap();
        assert_eq!((view.status, view.rows.len()), (Status::Completed, 7));
        assert!(!player.advance());
    }

    /// A timer that never fires: the waits of a link over a recording are never needed, since the
    /// recording does not drop the connection.
    struct Idle;

    impl crate::client::Timer for Idle {
        fn schedule(
            &self,
            _after: std::time::Duration,
            _fire: Box<dyn FnOnce() + Send>,
        ) -> Box<dyn FnOnce() + Send> {
            Box::new(|| {})
        }
    }

    fn link_options() -> LinkOptions {
        LinkOptions {
            client: Options::default(),
            timer: Arc::new(Idle),
            backoff: crate::link::Backoff::default(),
            on_event: None,
        }
    }

    /// The phone's own link, over a recording, connects once the app is in the foreground and
    /// serves its session, so an app can show a session with no host: the same link the real
    /// connection is held by, and the recording's unasked lines played when the app says.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_link_over_the_recording_connects_serves_its_session_and_plays_on() {
        let host = link(
            ONE_TURN,
            LinkOptions {
                client: Options::default(),
                timer: Arc::new(Idle),
                backoff: crate::link::Backoff::default(),
                on_event: None,
            },
        )
        .expect("the recording is a list of steps");
        assert_eq!(host.link.state(), crate::link::LinkState::Background);
        host.link.foreground();
        assert_eq!(host.link.state(), crate::link::LinkState::Connected);
        let client = host.link.client().expect("a connection is open");
        let session = now(client.attach("s1"))
            .expect("the recording answers inside the write")
            .unwrap();
        assert_eq!(session.view().unwrap().sequence, 2);
        assert!(host.advance());
        let pending = session.view().unwrap().pending.clone();
        assert_eq!(pending.map(|pending| pending.request), Some(1));
    }

    /// The app leaves the foreground and comes back: the link connects again and the recording
    /// serves its session from the first step, so the app is not left with an ended session.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_link_over_the_recording_serves_its_session_again_after_the_app_returns() {
        let host = link(ONE_TURN, link_options()).expect("the recording is a list of steps");
        host.link.foreground();
        let first = host.link.client().expect("a connection is open");
        now(first.attach("s1")).unwrap().unwrap();
        assert!(host.advance());
        host.link.background();
        assert!(
            first.closed(),
            "the old connection ended with the app's leaving"
        );
        assert!(
            !host.advance(),
            "nothing plays into a connection that is gone"
        );
        host.link.foreground();
        assert_eq!(host.link.state(), crate::link::LinkState::Connected);
        let second = host.link.client().expect("a connection is open again");
        assert!(
            now(first.attach("s1")).is_some_and(|attached| attached.is_err()),
            "the old connection answers nothing"
        );
        // The link joined the session again by itself, as it does for a real host.
        let session = second
            .sessions()
            .into_iter()
            .find(|session| session.id() == "s1")
            .expect("the session is joined again");
        assert_eq!(session.view().unwrap().sequence, 2);
        assert!(host.advance(), "the recording plays on from its start");
    }

    /// An app that writes the moment it is told the link is connected is answered: what the
    /// recording says in reply is read once the connection's client is known.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn an_app_that_writes_as_it_is_told_of_the_connection_is_answered() {
        type Asking = std::pin::Pin<Box<dyn Future<Output = bool> + Send>>;
        let made: Arc<Mutex<Option<Link>>> = Arc::new(Mutex::new(None));
        let asking: Arc<Mutex<Option<Asking>>> = Arc::new(Mutex::new(None));
        let (seen, held) = (made.clone(), asking.clone());
        let mut options = link_options();
        options.on_event = Some(Arc::new(move |event| {
            if matches!(
                event,
                crate::link::LinkEvent::State(crate::link::LinkState::Connected)
            ) {
                let link = seen.lock().unwrap().clone();
                if let Some(client) = link.and_then(|link| link.client()) {
                    let mut asked: Asking =
                        Box::pin(async move { client.attach("s1").await.is_ok() });
                    // The write is made as the app asks, and nothing is read yet.
                    assert!(
                        asked
                            .as_mut()
                            .poll(&mut Context::from_waker(Waker::noop()))
                            .is_pending()
                    );
                    *held.lock().unwrap() = Some(asked);
                }
            }
        }));
        let host = link(ONE_TURN, options).expect("the recording is a list of steps");
        *made.lock().unwrap() = Some(host.link.clone());
        host.link.foreground();
        let mut asked = asking.lock().unwrap().take().expect("the app asked");
        let answered = asked.as_mut().poll(&mut Context::from_waker(Waker::noop()));
        assert_eq!(answered, Poll::Ready(true));
    }

    /// The app leaves the foreground while it is being told the link is connected: the connection
    /// that was made is ended, not left open with nothing to say it is gone.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_connection_closed_as_the_app_is_told_of_it_ends() {
        let made: Arc<Mutex<Option<Link>>> = Arc::new(Mutex::new(None));
        let grabbed: Arc<Mutex<Option<Client>>> = Arc::new(Mutex::new(None));
        let (seen, held) = (made.clone(), grabbed.clone());
        let mut options = link_options();
        options.on_event = Some(Arc::new(move |event| {
            if matches!(
                event,
                crate::link::LinkEvent::State(crate::link::LinkState::Connected)
            ) {
                let link = seen.lock().unwrap().clone();
                if let Some(link) = link {
                    *held.lock().unwrap() = link.client();
                    link.background();
                }
            }
        }));
        let host = link(ONE_TURN, options).expect("the recording is a list of steps");
        *made.lock().unwrap() = Some(host.link.clone());
        host.link.foreground();
        let client = grabbed
            .lock()
            .unwrap()
            .take()
            .expect("the app held the client");
        assert!(client.closed(), "the connection is left open");
    }

    #[test]
    fn a_request_the_recording_does_not_answer_before_its_next_batch_is_refused() {
        let player = Player::new(ONE_TURN, Options::default()).unwrap();
        let session = now(player.client.attach("s1")).unwrap().unwrap();
        let refused = now(session.send("hello")).unwrap();
        assert!(
            matches!(refused, Err(ClientError::Rpc { ref code, .. }) if code == "not_recorded"),
            "{refused:?}"
        );
    }

    #[test]
    fn a_recording_that_is_not_a_list_of_steps_is_refused() {
        for bad in [
            "[",
            "{}",
            r#"{"steps": [{"on": 3, "lines": []}]}"#,
            r#"{"steps": [{}]}"#,
        ] {
            assert!(
                Player::new(bad, Options::default()).is_err(),
                "{bad} was taken"
            );
        }
    }

    /// A recording in the order a host writes it: an update after a gap went out before the host
    /// read the resync, so the snapshot answering the resync comes after it. The client asks once,
    /// applies the snapshot, and keeps the view.
    #[test]
    fn lines_answered_inside_a_write_are_applied_after_the_lines_read_before_them() {
        let update = |sequence: u64| json!({"event": "session.view.update", "session": "s1", "data": {"sequence": sequence, "turn": 1, "target": 1, "status": "running", "pending": null, "rows": [], "omitted": 0}});
        let snapshot = |sequence: u64| json!({"event": "session.view.snapshot", "session": "s1", "data": {"sequence": sequence, "turn": 1, "target": 1, "status": "running", "pending": null, "rows": [], "omitted": 0}});
        let info = json!({"capabilities": {"sessionView": {"version": 1, "start": "session.view.start", "scope": "fresh_session", "approvals": ["confirm"], "resync": "session.view.resync", "retainedRows": 256}}});
        let recording = json!({"steps": [
            {"on": "agent.info", "lines": [{"id": "$id", "ok": info}]},
            {"on": "session.attach", "lines": [snapshot(0), {"id": "$id", "ok": {"version": 1, "sequence": 0, "omitted": 0}}]},
            {"lines": [update(1), update(3), update(4)]},
            {"on": "session.view.resync", "lines": [snapshot(4), {"id": "$id", "ok": {"version": 1, "sequence": 4, "omitted": 0}}]},
        ]});
        let player = Player::new(&recording.to_string(), Options::default()).unwrap();
        let session = now(player.client.attach("s1")).unwrap().unwrap();
        assert!(player.advance());
        let view = session.view().unwrap();
        assert_eq!(
            (view.sequence, view.resyncing, view.ended.clone()),
            (4, false, None)
        );
    }
}
