//! The wire format of the Agent2Agent (A2A) protocol, version 1.0, over its JSON-RPC binding.
//!
//! This module is not part of the driver. It reads the agent card and the reply, which a remote
//! machine wrote, so that neither `bravebot-core` nor `bravebot-agent` has to
//! ([REMOTE-12](../../../docs/specs/remote-agents.md#REMOTE-12)). Every string it takes out of
//! them is labelled untrusted and private before it is returned. What it returns unlabelled is whether
//! a card gave an interface and a tenant, a count, and a value of [`Ending`], none of which holds a
//! word the remote side wrote.
//!
//! It does no I/O. A caller sends the request and hands the bytes of the reply back.

use bravebot_core::label::Label;
use bravebot_core::value::Labelled;
use serde_json::{Map, Value, json};

/// The header that states the protocol version on every request, and its value.
pub const VERSION_HEADER: (&str, &str) = ("A2A-Version", "1.0");

const BINDING: &str = "JSONRPC";
const VERSION: &str = "1.0";

/// The interface of an agent card that a message is sent to, as the card wrote it.
#[derive(Debug)]
pub struct Interface {
    url: Labelled<String>,
    tenant: Option<Labelled<String>>,
}

impl Interface {
    /// The endpoint the card gave.
    pub fn url(&self) -> &Labelled<String> {
        &self.url
    }

    /// The tenant the card gave for that endpoint, where it gave one.
    pub fn tenant(&self) -> Option<&Labelled<String>> {
        self.tenant.as_ref()
    }
}

/// How a reply ended.
///
/// The set is closed, so the sentence a caller writes for it holds no word of the remote side's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ending {
    Completed,
    Failed,
    Canceled,
    Rejected,
    NeedsInput,
    NeedsAuthentication,
    /// The task was still submitted or working when the agent answered.
    Unfinished,
    /// Not a reply this client can read.
    Unusable,
}

/// A reply to `SendMessage`.
#[derive(Debug)]
pub struct Reply {
    text: Labelled<String>,
    left_out: usize,
    ending: Ending,
}

impl Reply {
    /// The text parts, one to a line: the artifacts' or the direct message's, then those of the
    /// task's status message.
    pub fn text(&self) -> &Labelled<String> {
        &self.text
    }

    /// How many parts held no text and were left out.
    pub fn left_out(&self) -> usize {
        self.left_out
    }

    pub fn ending(&self) -> Ending {
        self.ending
    }
}

/// The first interface of a card whose binding is `JSONRPC` and whose version is `1.0`.
///
/// `None` where the bytes are no card, the card has no such interface, or the first such interface
/// names no URL. No other field of the card is read.
pub fn read_card(bytes: &[u8]) -> Option<Interface> {
    let card: Value = serde_json::from_slice(bytes).ok()?;
    let interface = card
        .get("supportedInterfaces")?
        .as_array()?
        .iter()
        .find(|interface| {
            string(interface, "protocolBinding") == Some(BINDING)
                && string(interface, "protocolVersion") == Some(VERSION)
        })?;
    let url = string(interface, "url").filter(|url| !url.is_empty())?;
    Some(Interface {
        url: held(url.to_string()),
        tenant: string(interface, "tenant")
            .filter(|tenant| !tenant.is_empty())
            .map(|tenant| held(tenant.to_string())),
    })
}

/// A reply to `SendMessage`.
///
/// Anything that is not one comes back as [`Ending::Unusable`] with no text. A JSON-RPC error is
/// [`Ending::Failed`], and its code and message are not read.
pub fn read_reply(bytes: &[u8]) -> Reply {
    let parsed: Option<Value> = serde_json::from_slice(bytes).ok();
    parsed
        .as_ref()
        .and_then(read_envelope)
        .unwrap_or_else(|| empty(Ending::Unusable))
}

fn read_envelope(envelope: &Value) -> Option<Reply> {
    if string(envelope, "jsonrpc") != Some("2.0") {
        return None;
    }
    let result = match (field(envelope, "result"), field(envelope, "error")) {
        (Some(result), None) => result,
        (None, Some(Value::Object(_))) => return Some(empty(Ending::Failed)),
        _ => return None,
    };
    match (field(result, "task"), field(result, "message")) {
        (Some(task), None) => read_task(task),
        (None, Some(message)) => {
            let mut parts = Parts::default();
            parts.take(message)?;
            Some(parts.end(Ending::Completed))
        }
        _ => None,
    }
}

fn read_task(task: &Value) -> Option<Reply> {
    let status = task.get("status")?;
    let ending = match string(status, "state")? {
        "TASK_STATE_COMPLETED" => Ending::Completed,
        "TASK_STATE_FAILED" => Ending::Failed,
        "TASK_STATE_CANCELED" => Ending::Canceled,
        "TASK_STATE_REJECTED" => Ending::Rejected,
        "TASK_STATE_INPUT_REQUIRED" => Ending::NeedsInput,
        "TASK_STATE_AUTH_REQUIRED" => Ending::NeedsAuthentication,
        "TASK_STATE_SUBMITTED" | "TASK_STATE_WORKING" => Ending::Unfinished,
        _ => return None,
    };
    let mut parts = Parts::default();
    match field(task, "artifacts") {
        None => {}
        Some(artifacts) => {
            for artifact in artifacts.as_array()? {
                parts.take(artifact)?;
            }
        }
    }
    if let Some(message) = field(status, "message") {
        parts.take(message)?;
    }
    Some(parts.end(ending))
}

#[derive(Default)]
struct Parts {
    text: Vec<String>,
    left_out: usize,
}

impl Parts {
    /// Take the parts of an artifact or a message. `None` where it holds no list of parts.
    fn take(&mut self, holder: &Value) -> Option<()> {
        for part in holder.get("parts")?.as_array()? {
            match string(part, "text") {
                Some(text) => self.text.push(text.to_string()),
                None => self.left_out += 1,
            }
        }
        Some(())
    }

    fn end(self, ending: Ending) -> Reply {
        Reply {
            text: held(self.text.join("\n")),
            left_out: self.left_out,
            ending,
        }
    }
}

fn empty(ending: Ending) -> Reply {
    Parts::default().end(ending)
}

/// A field that is absent or `null`, which the protocol's JSON mapping reads alike, is `None`.
fn field<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    value.get(key).filter(|found| !found.is_null())
}

fn string<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key)?.as_str()
}

/// A string the remote side wrote. No caller chooses the label.
fn held(text: String) -> Labelled<String> {
    Labelled::new(text, Label::untrusted_private())
}

/// The body of a `SendMessage` request.
///
/// `body` is the definition's, `task` is the planner's and `entry` is the fan-out entry where the
/// call had one, each sent as one text part in that order. An empty `body` is no part. `tenant` is
/// the value the person approved with the endpoint. The message names no earlier task or context.
pub fn send_message(
    message_id: &str,
    body: &str,
    task: &str,
    entry: Option<&str>,
    tenant: Option<&str>,
) -> Vec<u8> {
    let parts: Vec<Value> = Some(body)
        .filter(|body| !body.is_empty())
        .into_iter()
        .chain(Some(task))
        .chain(entry)
        .map(|text| json!({ "text": text }))
        .collect();

    let mut params = Map::new();
    params.insert(
        "message".to_string(),
        json!({ "messageId": message_id, "role": "ROLE_USER", "parts": parts }),
    );
    if let Some(tenant) = tenant {
        params.insert("tenant".to_string(), Value::from(tenant));
    }

    json!({ "jsonrpc": "2.0", "id": 1, "method": "SendMessage", "params": params })
        .to_string()
        .into_bytes()
}
