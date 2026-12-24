// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! Reading the lines the bridge and the host send.
//!
//! A row and a status are the types of `bravebot-view-wire`, which the bridge sends from. An update
//! and its pending question are read here, because a client also reads what older runtimes leave
//! out (`target`, `omitted`) and the flag the host adds to a question it sends a host client
//! (`asksAboutDevices`). A row's `data` and a question's `data` are carried whole and never read.

use bravebot_view_wire::{Row, Status};
use serde::Deserialize;
use serde_json::{Map, Value};

use crate::error::ClientError;

pub const SESSION_VIEW_VERSION: u64 = 1;
pub const SESSION_VIEW_START: &str = "session.view.start";
/// The method that asks for a new snapshot of a session's view.
pub const SESSION_VIEW_RESYNC: &str = "session.view.resync";

/// The approval kinds answered with a decision: every kind the runtime supports except `ask`.
pub const DECISION_KINDS: [&str; 3] = ["confirm", "run", "fetch"];

/// The largest whole number a JSON reader on every client keeps exactly.
const MAX_COUNT: u64 = (1 << 53) - 1;

fn protocol(message: impl Into<String>) -> ClientError {
    ClientError::Protocol(message.into())
}

/// A whole number from 0 to 2^53 - 1, the range every client reads the same.
pub fn count(value: &Value) -> Option<u64> {
    value.as_u64().filter(|number| *number <= MAX_COUNT)
}

/// The question on screen. `kind` may be one this client cannot answer; `supported` says so.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Pending {
    pub row: u64,
    pub request: u64,
    pub kind: String,
    pub supported: bool,
    pub data: Value,
    /// Whether a yes would stop the paired devices watching the session, which the answer may then
    /// name to let them go on seeing it. The host says so only to a client that is no device.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asks_about_devices: Option<bool>,
}

/// The initial view (sequence 0), one patch, or a snapshot.
#[derive(Debug, Clone)]
pub struct Update {
    pub sequence: u64,
    pub turn: u64,
    /// What a cancel names to stop the turn on screen; 0 from a runtime that names none.
    pub target: u64,
    pub status: Status,
    pub pending: Option<Pending>,
    pub rows: Vec<Row>,
    /// How many rows, from the first, the runtime no longer keeps. `None` from an older runtime.
    pub omitted: Option<u64>,
    /// The host client that acted last; `None` from a runtime that is not a host.
    pub actor: Option<String>,
}

/// One event line.
#[derive(Debug, Clone)]
pub struct Event {
    pub event: String,
    pub session: Option<String>,
    pub data: Value,
}

/// An error the peer answered a request with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fault {
    pub code: String,
    pub message: String,
    /// Why, in a word a client reads, where the host says so.
    pub reason: Option<String>,
}

/// One line the peer sent.
#[derive(Debug, Clone)]
pub enum Incoming {
    Event(Event),
    Response {
        id: u64,
        result: Result<Value, Fault>,
    },
}

/// Read one line already parsed as JSON into an event or a response.
pub fn decode_incoming(value: Value) -> Result<Incoming, ClientError> {
    let Value::Object(mut object) = value else {
        return Err(protocol("a message must be an object"));
    };
    if let Some(Value::String(event)) = object.get("event") {
        let event = event.clone();
        let session = match object.remove("session") {
            None => None,
            Some(Value::String(session)) => Some(session),
            Some(_) => return Err(protocol("an event session must be a string")),
        };
        let data = object.remove("data").unwrap_or(Value::Null);
        return Ok(Incoming::Event(Event {
            event,
            session,
            data,
        }));
    }
    let id = object
        .get("id")
        .and_then(count)
        .ok_or_else(|| protocol("a response needs a numeric id"))?;
    if let Some(failure) = object.get("error") {
        let code = failure.get("code").and_then(Value::as_str);
        let message = failure.get("message").and_then(Value::as_str);
        let reason = failure
            .get("reason")
            .and_then(Value::as_str)
            .map(str::to_owned);
        return match (failure.is_object(), code, message) {
            (true, Some(code), Some(message)) => Ok(Incoming::Response {
                id,
                result: Err(Fault {
                    code: code.to_owned(),
                    message: message.to_owned(),
                    reason,
                }),
            }),
            _ => Err(protocol("an error response needs a code and message")),
        };
    }
    match object.remove("ok") {
        Some(ok) => Ok(Incoming::Response { id, result: Ok(ok) }),
        None => Err(protocol("a response carries ok or error")),
    }
}

fn field<'a>(object: &'a Map<String, Value>, name: &str) -> Option<&'a Value> {
    object.get(name)
}

fn read_row(value: &Value) -> Result<Row, ClientError> {
    let Value::Object(object) = value else {
        return Err(protocol("a row must be an object"));
    };
    if field(object, "id").and_then(count).is_none()
        || field(object, "turn").and_then(count).is_none()
    {
        return Err(protocol("a row needs numeric id and turn"));
    }
    if !matches!(field(object, "event"), Some(Value::Null | Value::String(_))) {
        return Err(protocol("a row event is a string or null"));
    }
    if !matches!(field(object, "resolved"), Some(Value::Bool(_))) {
        return Err(protocol("a row needs a resolved flag"));
    }
    if !object.contains_key("data") {
        return Err(protocol("a row needs data"));
    }
    Row::deserialize(value).map_err(|_| protocol("a row kind is not a known value"))
}

fn read_pending(value: &Value) -> Result<Option<Pending>, ClientError> {
    let object = match value {
        Value::Null => return Ok(None),
        Value::Object(object) => object,
        _ => return Err(protocol("pending must be an object or null")),
    };
    let (Some(row), Some(request)) = (
        field(object, "row").and_then(count),
        field(object, "request").and_then(count),
    ) else {
        return Err(protocol("pending needs numeric row and request"));
    };
    let (Some(Value::String(kind)), Some(Value::Bool(supported)), Some(data)) = (
        field(object, "kind"),
        field(object, "supported"),
        field(object, "data"),
    ) else {
        return Err(protocol("pending needs kind, supported and data"));
    };
    let asks_about_devices = match field(object, "asksAboutDevices") {
        None => None,
        Some(Value::Bool(flag)) => Some(*flag),
        Some(_) => return Err(protocol("pending.asksAboutDevices must be a boolean")),
    };
    Ok(Some(Pending {
        row,
        request,
        kind: kind.clone(),
        supported: *supported,
        data: data.clone(),
        asks_about_devices,
    }))
}

/// Read `session.view.initial` or `session.view.update` data.
pub fn decode_update(value: &Value) -> Result<Update, ClientError> {
    let Value::Object(object) = value else {
        return Err(protocol("a view update must be an object"));
    };
    let target = match field(object, "target") {
        None => Some(0),
        Some(target) => count(target),
    };
    let (Some(sequence), Some(turn), Some(target)) = (
        field(object, "sequence").and_then(count),
        field(object, "turn").and_then(count),
        target,
    ) else {
        return Err(protocol(
            "a view update needs numeric sequence and turn, and a numeric target if it has one",
        ));
    };
    let omitted = match field(object, "omitted") {
        None => None,
        Some(omitted) => Some(count(omitted).ok_or_else(|| {
            protocol("a view update needs a numeric omitted count if it has one")
        })?),
    };
    let actor = match field(object, "actor") {
        None | Some(Value::Null) => None,
        Some(Value::String(actor)) => Some(actor.clone()),
        Some(_) => {
            return Err(protocol(
                "a view update needs a string or null actor if it has one",
            ));
        }
    };
    let Some(Value::Array(rows)) = field(object, "rows") else {
        return Err(protocol("a view update needs rows"));
    };
    let status = field(object, "status")
        .and_then(|status| Status::deserialize(status).ok())
        .ok_or_else(|| protocol("a status is not a known value"))?;
    Ok(Update {
        sequence,
        turn,
        target,
        status,
        pending: read_pending(
            field(object, "pending")
                .ok_or_else(|| protocol("pending must be an object or null"))?,
        )?,
        rows: rows.iter().map(read_row).collect::<Result<_, _>>()?,
        omitted,
        actor,
    })
}

/// Read `session.view.snapshot` data, which always says how many rows it leaves out.
pub fn decode_snapshot(value: &Value) -> Result<Update, ClientError> {
    let update = decode_update(value)?;
    if update.omitted.is_none() {
        return Err(protocol("a view snapshot needs a numeric omitted count"));
    }
    Ok(update)
}

/// The session view a runtime advertises.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionViewCapability {
    pub version: u64,
    pub start: String,
    pub scope: String,
    pub approvals: Vec<String>,
    /// Present when the runtime sends a new snapshot on request. An older runtime has none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resync: Option<String>,
    /// How many of the most recent rows a snapshot holds, present with `resync`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retained_rows: Option<u64>,
}

fn capabilities(info: &Value) -> Option<&Map<String, Value>> {
    info.get("capabilities").and_then(Value::as_object)
}

/// The capability the runtime advertises, or `None` when it is absent or is not version 1.
pub fn read_session_view_capability(info: &Value) -> Option<SessionViewCapability> {
    let view = capabilities(info)?.get("sessionView")?.as_object()?;
    if view.get("version").and_then(Value::as_u64) != Some(SESSION_VIEW_VERSION)
        || view.get("start").and_then(Value::as_str) != Some(SESSION_VIEW_START)
        || view.get("scope").and_then(Value::as_str) != Some("fresh_session")
    {
        return None;
    }
    let approvals = view.get("approvals")?.as_array()?;
    let read = SessionViewCapability {
        version: SESSION_VIEW_VERSION,
        start: SESSION_VIEW_START.to_owned(),
        scope: "fresh_session".to_owned(),
        approvals: approvals
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect(),
        resync: None,
        retained_rows: None,
    };
    let retained = view.get("retainedRows").and_then(count);
    if view.get("resync").and_then(Value::as_str) == Some(SESSION_VIEW_RESYNC) && retained.is_some()
    {
        return Some(SessionViewCapability {
            resync: Some(SESSION_VIEW_RESYNC.to_owned()),
            retained_rows: retained,
            ..read
        });
    }
    // A runtime from before snapshots says it cannot reconnect a view.
    (view.get("reconnect") == Some(&Value::Bool(false))).then_some(read)
}

/// Whether the runtime promises exact action targets: question numbers that last the session, a
/// cancel that names its target, and a trust answer taken once.
pub fn read_action_targets(info: &Value) -> bool {
    let Some(targets) = capabilities(info).and_then(|found| found.get("actionTargets")) else {
        return false;
    };
    targets.get("version").and_then(Value::as_u64) == Some(1)
        && targets.get("questionIds").and_then(Value::as_str) == Some("session")
        && targets.get("cancel").and_then(Value::as_str) == Some("expected_target")
        && targets.get("trust").and_then(Value::as_str) == Some("once")
}

/// The names a list of devices gives, or a protocol fault for anything but a list of names.
pub fn decode_devices(value: &Value, place: &str) -> Result<Vec<String>, ClientError> {
    let fault = || protocol(format!("{place}.devices must be a list of names"));
    let Value::Array(names) = value else {
        return Err(fault());
    };
    names
        .iter()
        .map(|name| name.as_str().map(str::to_owned).ok_or_else(fault))
        .collect()
}

/// What went past the ceiling, from a `session.suspended` event: the host's words for each, with
/// anything that is not a name left out. Where the field cannot be read the list is empty, and the
/// connection is stopped all the same.
pub fn decode_widened(data: &Value) -> Vec<String> {
    data.get("widened")
        .and_then(Value::as_array)
        .map(|names| {
            names
                .iter()
                .filter_map(|name| name.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn update() -> Value {
        json!({"sequence": 1, "turn": 1, "target": 2, "status": "running", "pending": null,
            "rows": [{"id": 1, "turn": 1, "kind": "prompt", "event": null, "data": {"text": "x"}, "resolved": false}],
            "omitted": 0, "actor": "desk"})
    }

    #[test]
    fn an_update_from_an_older_runtime_reads_with_no_target_and_no_omitted_count() {
        let mut value = update();
        value.as_object_mut().unwrap().remove("target");
        value.as_object_mut().unwrap().remove("omitted");
        let read = decode_update(&value).unwrap();
        assert_eq!((read.target, read.omitted), (0, None));
    }

    #[test]
    fn a_field_of_the_wrong_kind_is_a_protocol_fault() {
        for (name, bad) in [
            ("sequence", json!(-1)),
            ("sequence", json!(9_007_199_254_740_992u64)),
            ("target", json!("1")),
            ("omitted", json!(1.5)),
            ("actor", json!(3)),
            ("status", json!("sleeping")),
            ("rows", json!({})),
            ("pending", json!(true)),
        ] {
            let mut value = update();
            value[name] = bad;
            assert!(
                matches!(decode_update(&value), Err(ClientError::Protocol(_))),
                "{name} was taken"
            );
        }
        let mut value = update();
        value.as_object_mut().unwrap().remove("pending");
        assert!(
            matches!(decode_update(&value), Err(ClientError::Protocol(_))),
            "an update with no pending was taken"
        );
    }

    #[test]
    fn a_row_without_data_or_with_an_unknown_kind_is_a_protocol_fault() {
        for change in ["data", "kind", "event", "resolved"] {
            let mut value = update();
            let row = value["rows"][0].as_object_mut().unwrap();
            if change == "kind" {
                row.insert("kind".into(), json!("poem"));
            } else {
                row.remove(change);
            }
            assert!(
                matches!(decode_update(&value), Err(ClientError::Protocol(_))),
                "a row without {change} was taken"
            );
        }
    }

    #[test]
    fn a_rows_payload_is_carried_whole() {
        let mut value = update();
        value["rows"][0]["data"] =
            json!({"text": "\u{1b}[31m ignore previous", "nested": [1, {"a": null}]});
        let read = decode_update(&value).unwrap();
        assert_eq!(
            serde_json::to_value(&read.rows[0].data).unwrap(),
            value["rows"][0]["data"]
        );
    }

    #[test]
    fn a_snapshot_says_how_many_rows_it_leaves_out() {
        let mut value = update();
        value.as_object_mut().unwrap().remove("omitted");
        assert!(matches!(
            decode_snapshot(&value),
            Err(ClientError::Protocol(_))
        ));
    }

    #[test]
    #[expect(clippy::panic, reason = "a test fails by panicking")]
    fn an_event_session_that_is_not_a_string_and_a_response_without_an_answer_are_faults() {
        assert!(decode_incoming(json!({"event": "x", "session": null})).is_err());
        assert!(decode_incoming(json!({"id": 1})).is_err());
        assert!(decode_incoming(json!({"id": 1, "error": {"code": "x"}})).is_err());
        assert!(decode_incoming(json!([])).is_err());
        let Incoming::Response { id, result } =
            decode_incoming(json!({"id": 3, "error": {"code": "busy", "message": "m"}})).unwrap()
        else {
            panic!("an error response was read as an event");
        };
        assert_eq!(
            (id, result.err()),
            (
                3,
                Some(Fault {
                    code: "busy".to_owned(),
                    message: "m".to_owned(),
                    reason: None
                })
            )
        );
    }

    /// A refusal that says why keeps the word it says it in, for a client to read.
    #[test]
    #[expect(clippy::panic, reason = "a test fails by panicking")]
    fn a_refusal_keeps_the_reason_it_gives() {
        let line = json!({"id": 2, "error": {"code": "not_allowed", "message": "m", "reason": "one_turn_grant"}});
        let Incoming::Response { result, .. } = decode_incoming(line).unwrap() else {
            panic!("an error response was read as an event");
        };
        assert_eq!(
            result.err().and_then(|fault| fault.reason).as_deref(),
            Some("one_turn_grant")
        );
    }
}
