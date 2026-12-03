// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! The client played through the language-independent scenarios in
//! `packages/agent-client/test-fixtures/scenarios`, which the TypeScript client plays too.
//!
//! A scenario is a transcript of a client against a scripted server (the fixtures' README lists
//! the steps). The server's lines reach the client in reads the scenario does not control, so each
//! scenario is played under several splittings of its bytes and must give the same result.

#![expect(
    clippy::panic,
    clippy::expect_used,
    reason = "a test fails by panicking"
)]
#![expect(
    clippy::needless_pass_by_value,
    reason = "each call is started with its own arguments"
)]

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};

use serde_json::{Value, json};

use crate::client::{AskAnswer, Client, Decision, Options, Session, Transport, Workspace};
use crate::error::ClientError;

/// How a scenario's server output is cut into reads.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Chunking {
    Batch,
    Line,
    Character,
    Byte,
    Odd,
}

pub(crate) const CHUNKINGS: [Chunking; 5] = [
    Chunking::Batch,
    Chunking::Line,
    Chunking::Character,
    Chunking::Byte,
    Chunking::Odd,
];

pub(crate) fn split(text: &str, chunking: Chunking) -> Vec<Vec<u8>> {
    let bytes = text.as_bytes();
    match chunking {
        Chunking::Batch => vec![bytes.to_vec()],
        Chunking::Line => text
            .split_inclusive('\n')
            .map(|line| line.as_bytes().to_vec())
            .collect(),
        Chunking::Character => text.chars().map(|c| c.to_string().into_bytes()).collect(),
        Chunking::Byte => bytes.iter().map(|byte| vec![*byte]).collect(),
        Chunking::Odd => bytes.chunks(7).map(<[u8]>::to_vec).collect(),
    }
}

pub(crate) fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../packages/agent-client/test-fixtures")
}

/// The capability the bridge advertises, as the wire contract file records it.
pub(crate) fn contract_capability() -> Value {
    let text = std::fs::read_to_string(fixtures().join("wire-contract.json")).unwrap();
    serde_json::from_str::<Value>(&text).unwrap()["capability"].clone()
}

/// The requests a client wrote, in order.
#[derive(Default)]
pub(crate) struct Recorder {
    pub(crate) lines: Mutex<Vec<Value>>,
}

impl Transport for Recorder {
    /// A recorder holds no connection to close.
    fn close(&self) {}

    fn write_line(&self, line: &str) -> Result<(), String> {
        // A blank line, which a phone writes to show it is there, is kept as an empty string.
        let parsed = match line.trim() {
            "" => Value::String(String::new()),
            text => serde_json::from_str(text).map_err(|error| error.to_string())?,
        };
        self.lines.lock().unwrap().push(parsed);
        Ok(())
    }
}

/// `expected` as a subset of `actual`: objects by their listed keys, arrays by length and element.
pub(crate) fn subset_mismatch(actual: &Value, expected: &Value, path: &str) -> Option<String> {
    match expected {
        Value::Array(items) => {
            let Some(found) = actual.as_array().filter(|found| found.len() == items.len()) else {
                return Some(format!("{path}: expected {expected}, got {actual}"));
            };
            items
                .iter()
                .zip(found)
                .enumerate()
                .find_map(|(at, (item, found))| {
                    subset_mismatch(found, item, &format!("{path}[{at}]"))
                })
        }
        Value::Object(fields) => {
            let Some(found) = actual.as_object() else {
                return Some(format!("{path}: expected an object, got {actual}"));
            };
            fields.iter().find_map(|(key, item)| {
                subset_mismatch(
                    found.get(key).unwrap_or(&Value::Null),
                    item,
                    &format!("{path}.{key}"),
                )
            })
        }
        _ => (actual != expected).then(|| format!("{path}: expected {expected}, got {actual}")),
    }
}

enum Done {
    Value(Value),
    Session(Session),
}

type Running = Pin<Box<dyn Future<Output = Result<Done, ClientError>> + Send>>;

fn value<T: serde::Serialize>(result: Result<T, ClientError>) -> Result<Done, ClientError> {
    result.map(|ok| Done::Value(serde_json::to_value(ok).unwrap()))
}

/// Replace `"$name"` strings with the id of the request bound to that name.
fn resolve(value: &Value, ids: &HashMap<String, Value>) -> Value {
    match value {
        Value::String(text) if text.starts_with('$') => ids
            .get(text.trim_start_matches('$'))
            .cloned()
            .unwrap_or_else(|| panic!("the scenario refers to unbound request {text}")),
        Value::Array(items) => Value::Array(items.iter().map(|item| resolve(item, ids)).collect()),
        Value::Object(fields) => Value::Object(
            fields
                .iter()
                .map(|(key, item)| (key.clone(), resolve(item, ids)))
                .collect(),
        ),
        other => other.clone(),
    }
}

fn devices(args: &Value) -> Vec<String> {
    args.get("devices")
        .and_then(Value::as_array)
        .map(|names| {
            names
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn start(client: &Client, call: &str, args: Value, session: Option<Session>) -> Running {
    let client = client.clone();
    let target = move || session.clone().expect("the scenario names a bound session");
    let text = |name: &str| {
        args.get(name)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    match call {
        "describe" => Box::pin(async move { value(client.describe().await) }),
        "instance" => Box::pin(async move { value(client.instance().await) }),
        "createSession" => {
            let workspace = text("workspace");
            Box::pin(async move { client.create_session(&workspace).await.map(Done::Session) })
        }
        "attach" => {
            let id = text("session");
            Box::pin(async move { client.attach(&id).await.map(Done::Session) })
        }
        "raw" => {
            let method = text("method");
            let params = args.get("params").cloned().unwrap_or_else(|| json!({}));
            Box::pin(async move { value(client.raw(&method, params).await) })
        }
        "answerTrust" => {
            let (session, trusted, named) =
                (target(), args["trusted"].as_bool().unwrap(), devices(&args));
            Box::pin(async move { value(session.answer_trust(trusted, &named).await) })
        }
        "send" => {
            let (session, prompt) = (target(), text("text"));
            Box::pin(async move { value(session.send(&prompt).await) })
        }
        "resend" => {
            let (session, id, prompt) = (target(), text("messageId"), text("text"));
            Box::pin(async move { value(session.resend(&id, &prompt).await) })
        }
        "messageStatus" => {
            let (session, id) = (target(), text("messageId"));
            Box::pin(async move { value(session.message_status(&id).await) })
        }
        "decide" => {
            let (session, request, named) =
                (target(), args["request"].as_u64().unwrap(), devices(&args));
            let decision = Decision::from_word(&text("decision"));
            Box::pin(async move { value(session.decide(request, decision?, &named).await) })
        }
        "answer" => {
            let (session, request) = (target(), args["request"].as_u64().unwrap());
            let answers: Result<Vec<_>, _> = args["answers"]
                .as_array()
                .unwrap()
                .iter()
                .map(AskAnswer::from_json)
                .collect();
            Box::pin(async move { value(session.answer(request, &answers?).await) })
        }
        "cancel" => {
            let (session, named) = (target(), args.get("target").and_then(Value::as_u64));
            Box::pin(async move { value(session.cancel(named).await) })
        }
        "close" => {
            let session = target();
            Box::pin(async move { value(session.close().await) })
        }
        other => panic!("unknown call {other}"),
    }
}

/// Poll every running operation until none makes progress. The client settles an answer while it
/// reads the line, and an operation of several requests writes its next one when it is polled.
fn settle(
    running: &mut HashMap<String, Running>,
    finished: &mut HashMap<String, Result<Done, ClientError>>,
) {
    let mut context = Context::from_waker(Waker::noop());
    loop {
        let ready: Vec<String> = running
            .iter_mut()
            .filter_map(
                |(name, operation)| match operation.as_mut().poll(&mut context) {
                    Poll::Ready(done) => {
                        finished.insert(name.clone(), done);
                        Some(name.clone())
                    }
                    Poll::Pending => None,
                },
            )
            .collect();
        if ready.is_empty() {
            return;
        }
        for name in ready {
            running.remove(&name);
        }
    }
}

fn is_message_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

/// Play one scenario under one chunking, panicking with the step that failed.
#[expect(
    clippy::too_many_lines,
    reason = "one arm per kind of step, as the fixtures' README lists them"
)]
pub(crate) fn play(scenario: &Value, chunking: Chunking) {
    let name = scenario["name"].as_str().unwrap();
    let recorder = Arc::new(Recorder::default());
    let workspaces = ["work", "one", "two"]
        .into_iter()
        .map(|id| Workspace {
            id: id.into(),
            name: id
                .chars()
                .take(1)
                .flat_map(char::to_uppercase)
                .chain(id.chars().skip(1))
                .collect(),
            directory: format!("/{id}"),
        })
        .collect();
    let client = Client::new(
        recorder.clone(),
        Options {
            workspaces,
            ..Options::default()
        },
    );
    let mut ids: HashMap<String, Value> = HashMap::new();
    let mut sent: HashMap<String, Value> = HashMap::new();
    let mut message_ids: HashSet<String> = HashSet::new();
    let mut sessions: HashMap<String, Session> = HashMap::new();
    let mut running: HashMap<String, Running> = HashMap::new();
    let mut finished: HashMap<String, Result<Done, ClientError>> = HashMap::new();

    for (at, step) in scenario["steps"].as_array().unwrap().iter().enumerate() {
        let place = format!("{name} [{chunking:?}] step {at}");
        let field = |key: &str| {
            step.get(key)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned()
        };
        if let Some(label) = step.get("start").and_then(Value::as_str) {
            let session = step
                .get("session")
                .and_then(Value::as_str)
                .and_then(|bound| sessions.get(bound).cloned());
            let args = step.get("args").cloned().unwrap_or_else(|| json!({}));
            running.insert(
                label.to_owned(),
                start(&client, &field("call"), args, session),
            );
            settle(&mut running, &mut finished);
        } else if let Some(label) = step.get("expectRequest").and_then(Value::as_str) {
            settle(&mut running, &mut finished);
            let mut lines = recorder.lines.lock().unwrap();
            assert!(
                !lines.is_empty(),
                "{place}: the client sent no request, expected {}",
                field("method")
            );
            let request = lines.remove(0);
            drop(lines);
            assert_eq!(
                request["method"], step["method"],
                "{place}: the next request"
            );
            let mut expected = step.get("params").cloned().unwrap_or_else(|| json!({}));
            if expected.get("messageId") == Some(&json!("$fresh")) {
                let id = request["params"]["messageId"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned();
                assert!(
                    is_message_id(&id),
                    "{place}: {id} is not a message id the bridge takes"
                );
                assert!(
                    message_ids.insert(id.clone()),
                    "{place}: message id {id} was sent before"
                );
                expected["messageId"] = json!(id);
            }
            assert_eq!(
                request["params"], expected,
                "{place}: params of {}",
                request["method"]
            );
            ids.insert(label.to_owned(), request["id"].clone());
            sent.insert(label.to_owned(), request["params"].clone());
        } else if step.get("expectNoRequest").is_some() {
            settle(&mut running, &mut finished);
            let lines = recorder.lines.lock().unwrap();
            assert!(
                lines.is_empty(),
                "{place}: the client sent a request it should have refused: {lines:?}"
            );
        } else if let Some(Value::Array(lines)) = step.get("send") {
            let text: String = lines
                .iter()
                .map(|line| match line {
                    Value::String(raw) => raw.clone(),
                    other => resolve(other, &ids).to_string(),
                })
                .collect::<Vec<_>>()
                .join("\n")
                + "\n";
            for chunk in split(&text, chunking) {
                client.receive(&chunk);
            }
            settle(&mut running, &mut finished);
        } else if let Some(label) = step.get("await").and_then(Value::as_str) {
            settle(&mut running, &mut finished);
            let outcome = finished
                .remove(label)
                .unwrap_or_else(|| panic!("{place}: {label} did not settle"));
            match (step.get("error"), outcome) {
                (Some(expected), Err(error)) => {
                    assert_eq!(
                        Some(error.name()),
                        expected["name"].as_str(),
                        "{place}: {error}"
                    );
                    if let Some(code) = expected.get("code").and_then(Value::as_str) {
                        assert_eq!(error.code(), Some(code), "{place}: code of {error}");
                    }
                    if let Some(label) = expected.get("messageIdOf").and_then(Value::as_str) {
                        let ClientError::UnknownSend { message_id, .. } = &error else {
                            panic!("{place}: {error} names no message id");
                        };
                        assert_eq!(
                            Some(message_id.as_str()),
                            sent[label]["messageId"].as_str(),
                            "{place}: the id it names"
                        );
                    }
                    if let Some(outcome) = expected.get("outcome").and_then(Value::as_str) {
                        assert_eq!(
                            error.outcome().map(|o| o.as_str()),
                            Some(outcome),
                            "{place}: outcome of {error}"
                        );
                    }
                }
                (Some(expected), Ok(_)) => {
                    panic!("{place}: expected {expected}, the call succeeded")
                }
                (None, Err(error)) => panic!("{place}: the call failed: {error}"),
                (None, Ok(done)) => {
                    if let (Some(bind), Done::Session(session)) =
                        (step.get("bindSession").and_then(Value::as_str), &done)
                    {
                        sessions.insert(bind.to_owned(), session.clone());
                    }
                    if let (Some(expected), Done::Value(actual)) = (step.get("result"), &done) {
                        assert_eq!(
                            subset_mismatch(actual, expected, "$"),
                            None,
                            "{place}: result"
                        );
                    }
                }
            }
        } else if let Some(bound) = step.get("expectView").and_then(Value::as_str) {
            let session = sessions
                .get(bound)
                .unwrap_or_else(|| panic!("{place}: unbound session {bound}"));
            let view = serde_json::to_value(&*session.view().expect("a session's view")).unwrap();
            let mut expected = step.clone();
            expected.as_object_mut().unwrap().remove("expectView");
            assert_eq!(
                subset_mismatch(&view, &expected, "$"),
                None,
                "{place}: view of {bound}"
            );
        } else if step.get("expectWorkspaces").is_some() {
            let workspaces = serde_json::to_value(client.workspaces()).unwrap();
            assert_eq!(workspaces, step["expectWorkspaces"], "{place}: workspaces");
        } else if let Some(bound) = step.get("expectDevices").and_then(Value::as_str) {
            let devices = serde_json::to_value(sessions[bound].devices()).unwrap();
            assert_eq!(devices, step["value"], "{place}: devices of {bound}");
        } else if let Some(bound) = step.get("expectStartupTrust").and_then(Value::as_str) {
            let trust = sessions[bound].startup_trust().unwrap_or(Value::Null);
            assert_eq!(trust, step["value"], "{place}: startup trust");
        } else if let Some(detail) = step.get("closeTransport") {
            client.transport_closed(detail.as_str().unwrap_or("closed"));
            settle(&mut running, &mut finished);
        } else {
            panic!("{place}: unknown step {step}");
        }
    }
}

pub(crate) fn load() -> Vec<Value> {
    let mut paths: Vec<PathBuf> = std::fs::read_dir(fixtures().join("scenarios"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .collect();
    paths.sort();
    paths
        .iter()
        .map(|path| serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap())
        .collect()
}

/// Every scenario, under every chunking, gives the result it records.
#[test]
fn the_shared_scenarios_pass_under_every_chunking() {
    let scenarios = load();
    assert!(
        scenarios.len() >= 30,
        "found only {} scenarios",
        scenarios.len()
    );
    for scenario in &scenarios {
        for chunking in CHUNKINGS {
            play(scenario, chunking);
        }
    }
}
