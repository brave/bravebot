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
use std::sync::{Arc, Mutex, PoisonError};

use serde_json::{Value, json};

use crate::client::{Client, Options, Transport, WeakClient};

/// A session a phone joins: a prompt, a quarantined page, a write it asks to make, and the reply.
pub const ONE_TURN: &str = include_str!("../recordings/one-turn.json");

struct Step {
    on: Option<String>,
    lines: Vec<Value>,
}

struct Script {
    steps: VecDeque<Step>,
    client: Option<WeakClient>,
}

/// The transport side: it answers the client's requests from the recording.
pub struct ScriptedTransport {
    script: Mutex<Script>,
}

/// The test's side: the client over the recording, and the unasked lines still to play.
pub struct Player {
    pub client: Client,
    transport: Arc<ScriptedTransport>,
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

impl ScriptedTransport {
    fn client(&self) -> Option<Client> {
        let script = self.script.lock().unwrap_or_else(PoisonError::into_inner);
        script.client.as_ref().and_then(WeakClient::upgrade)
    }
}

impl Transport for ScriptedTransport {
    /// A recording holds no connection to close.
    fn close(&self) {}

    fn write_line(&self, line: &str) -> Result<(), String> {
        let request: Value = serde_json::from_str(line)
            .map_err(|_| "the client wrote a line that is not JSON".to_owned())?;
        let (id, method) = (
            request["id"].clone(),
            request["method"].as_str().unwrap_or_default().to_owned(),
        );
        let lines = {
            let mut script = self.script.lock().unwrap_or_else(PoisonError::into_inner);
            // The first step for this method, among the answers before the next unasked batch.
            let found = script
                .steps
                .iter()
                .take_while(|step| step.on.is_some())
                .position(|step| step.on.as_deref() == Some(method.as_str()));
            match found.and_then(|at| script.steps.remove(at)) {
                Some(step) => step.lines,
                None => {
                    let message = format!("the recording has no answer for {method} here");
                    vec![
                        json!({ "id": "$id", "error": { "code": "not_recorded", "message": message } }),
                    ]
                }
            }
        };
        let lines: Vec<Value> = lines.iter().map(|line| with_id(line, &id)).collect();
        if let Some(client) = self.client() {
            client.receive(&text(&lines));
        }
        Ok(())
    }
}

impl Player {
    /// A client over `recording`, with `options` as a real connection would have.
    pub fn new(recording: &str, options: Options) -> Result<Self, BadRecording> {
        let transport = Arc::new(ScriptedTransport {
            script: Mutex::new(Script {
                steps: steps(recording)?,
                client: None,
            }),
        });
        let client = Client::new(transport.clone(), options);
        transport
            .script
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .client = Some(client.downgrade());
        Ok(Self { client, transport })
    }

    /// Play the next batch of unasked lines, if the next step is one. Returns whether it played.
    pub fn advance(&self) -> bool {
        let lines = {
            let mut script = self
                .transport
                .script
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            match script.steps.front() {
                Some(step) if step.on.is_none() => script.steps.pop_front().map(|step| step.lines),
                _ => None,
            }
        };
        let Some(lines) = lines else { return false };
        self.client.receive(&text(&lines));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::Decision;
    use crate::error::ClientError;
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
    /// carries the quarantined row and the question whole, and takes the answer to the question.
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
        assert!(player.advance());
        let view = session.view().unwrap();
        assert_eq!((view.status, view.rows.len()), (Status::Completed, 4));
        assert!(!player.advance());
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
