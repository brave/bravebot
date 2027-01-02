//! Client for agents run by other programs: the Agent Client Protocol over a reader and a writer.
//!
//! The other program is a **worker**. Every byte it writes is untrusted. What a caller gets from
//! this crate is the worker's answer as a labelled value, the words of a permission request as
//! labelled values for a person's screen, and a [`Failure`] with no field, so no word of the
//! worker's can ride on one. WORKER-3.
//!
//! This crate reads a line's `method` and `id`, whether a reply holds an `error` or a `result`, the
//! session id, which parts of a `session/update` are the agent's text, and of a permission request
//! the number of options, the length of each string drawn and each option's id. WORKER-3 lists
//! them. It reads no stop reason and no option kind, and it advertises no file or terminal
//! capability, so a worker has nothing here to ask for. WORKER-1.
//!
//! It starts no program. The caller starts the worker under confinement and hands over its streams,
//! and stops it: a [`Client`] that returns a failure leaves the process as it is.
//!
//! The [`a2a`] module is apart from all of the above: the wire format of a remote agent reached over
//! the Agent2Agent protocol. It does no I/O.

#![forbid(unsafe_code)]

pub mod a2a;

use bravebot_core::capability::{Capability, ServerAlias};
use bravebot_core::invisible::draws_as_nothing;
use bravebot_core::label::Label;
use bravebot_core::value::Labelled;
use bravebot_mcp::protocol::{
    Incoming, JSONRPC_VERSION, MAX_ELICITATION_TEXT, RpcId, RpcNotification, RpcReply, RpcRequest,
    RpcResponse, classify, shown, tolerant_decode,
};
use bravebot_mcp::stdio::{MAX_LINE_BYTES, Writer, read_lines};
use serde::Deserialize;
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

/// The protocol version this client offers.
pub const PROTOCOL_VERSION: u32 = 1;

/// The most bytes of a worker's answer that are held for one prompt.
pub const MAX_ANSWER_BYTES: usize = 1024 * 1024;

/// The most options a permission request may offer. One offering more is answered `cancelled`.
pub const MAX_PERMISSION_OPTIONS: usize = 8;

/// The most permission requests of one prompt a person is asked about. Later ones are answered
/// `cancelled`.
pub const MAX_PERMISSION_ASKS: usize = 16;

/// How long a wait for a line lasts before the stop flag and the deadline are looked at again.
const LOOK_EVERY: Duration = Duration::from_millis(50);

/// Why a worker did not finish what it was asked.
///
/// The variants have no fields, so what a caller says about a failure is its own words. WORKER-3.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    /// The worker answered the request with a JSON-RPC error.
    ErrorReply,
    /// The worker closed its output or stopped reading its input.
    Exited,
    /// The deadline passed with no reply.
    TimedOut,
    /// The caller set the stop flag.
    Stopped,
    /// The worker wrote a line or a reply this client cannot use.
    Unusable,
}

/// How long a worker may take, and what ends a request early.
#[derive(Debug, Clone, Copy)]
pub struct Bound<'a> {
    /// The time the worker may take over this request and every earlier one of the same client,
    /// not counting time a person spends on a permission request.
    pub within: Duration,
    /// Set by the caller to end the request.
    pub stop: &'a AtomicBool,
}

/// What a worker asks permission to do, in the worker's words.
///
/// Every string is the worker's, filtered for a terminal and labelled untrusted and private, so it
/// reaches a screen through a display gate and nothing else.
#[derive(Debug)]
pub struct PermissionRequest {
    /// What the worker says it wants to do.
    pub title: Labelled<String>,
    /// The arguments the worker says it would do it with.
    pub input: Option<Labelled<String>>,
    /// The words of each option, in the order the worker listed them.
    pub options: Vec<Labelled<String>>,
}

/// Who picks an option of a permission request.
pub trait Asker {
    /// The index of the option picked, or `None` to answer `cancelled`.
    fn choose(&mut self, request: PermissionRequest) -> Option<usize>;
}

/// Answers every permission request `cancelled`, for a session with nobody to ask.
#[derive(Debug, Default)]
pub struct NobodyToAsk;

impl Asker for NobodyToAsk {
    fn choose(&mut self, _request: PermissionRequest) -> Option<usize> {
        None
    }
}

/// What one prompt produced.
#[derive(Debug)]
pub struct Turn {
    /// The text the worker sent as its message, which is what it had sent when a failure ended it.
    pub text: Labelled<String>,
    /// Whether text was left out because it passed [`MAX_ANSWER_BYTES`].
    pub cut: bool,
    /// Why the prompt did not finish, or `None` where the worker answered it.
    pub failure: Option<Failure>,
}

/// The worker's session id. Sent back as it came and never read, compared or printed.
struct SessionId(String);

/// The answer being collected, or nothing where the request is not a prompt.
#[derive(Default)]
struct Collected {
    text: String,
    cut: bool,
    asked: usize,
}

impl Collected {
    /// Keep `chunk`, unless it or an earlier one passed the cap.
    fn keep(&mut self, chunk: &str) {
        if !bravebot_core::paging::keeps(self.cut, self.text.len(), chunk.len(), MAX_ANSWER_BYTES) {
            self.cut = true;
            return;
        }
        self.text.push_str(chunk);
    }
}

/// One conversation with one worker over its standard streams.
pub struct Client {
    name: String,
    writer: Writer,
    lines: Receiver<std::io::Result<String>>,
    next_id: u64,
    session: Option<SessionId>,
    /// The time spent waiting on the worker so far, over every request.
    spent: Duration,
}

impl std::fmt::Debug for Client {
    /// Holds no byte of the worker's, so printing one cannot put a worker's words in a log.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Client")
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

impl Client {
    /// A client for the worker the person declared as `name`, writing to `stdin` and reading
    /// `stdout`.
    pub fn new(
        name: impl Into<String>,
        stdin: impl Write + Send + 'static,
        stdout: impl Read + Send + 'static,
    ) -> Self {
        Self {
            name: name.into(),
            writer: Writer::start(stdin),
            lines: read_lines(stdout, MAX_LINE_BYTES),
            next_id: 0,
            session: None,
            spent: Duration::ZERO,
        }
    }

    /// Do the handshake and open the one session every prompt is sent in, rooted at `cwd`.
    ///
    /// The session is offered no MCP server, and the client no capability.
    ///
    /// # Errors
    ///
    /// The [`Failure`] that ended the handshake.
    pub fn open(&mut self, cwd: &str, bound: Bound<'_>) -> Result<(), Failure> {
        #[derive(Deserialize)]
        struct Opened {
            #[serde(rename = "sessionId")]
            session_id: String,
        }
        let mut collected = None;
        self.request(
            "initialize",
            json!({
                "protocolVersion": PROTOCOL_VERSION,
                "clientCapabilities": {
                    "fs": {"readTextFile": false, "writeTextFile": false},
                    "terminal": false,
                },
                "clientInfo": {"name": "bravebot", "version": env!("CARGO_PKG_VERSION")},
            }),
            bound,
            &mut collected,
            &mut NobodyToAsk,
        )?;
        let opened = self.request(
            "session/new",
            json!({"cwd": cwd, "mcpServers": []}),
            bound,
            &mut collected,
            &mut NobodyToAsk,
        )?;
        let opened: Opened = serde_json::from_value(opened).map_err(|_| Failure::Unusable)?;
        self.session = Some(SessionId(opened.session_id));
        Ok(())
    }

    /// Send `text` to the worker and collect its answer. Called again, it continues the same
    /// session.
    pub fn prompt(&mut self, text: &str, bound: Bound<'_>, asker: &mut dyn Asker) -> Turn {
        let mut collected = Some(Collected::default());
        let failure = match self.session.as_ref().map(|session| session.0.clone()) {
            // The reply is taken whole and not read: how a worker says it stopped is its own
            // word, and the answer is the text it sent. WORKER-3.
            Some(session) => self
                .request(
                    "session/prompt",
                    json!({"sessionId": session, "prompt": [{"type": "text", "text": text}]}),
                    bound,
                    &mut collected,
                    asker,
                )
                .err(),
            None => Some(Failure::Unusable),
        };
        let collected = collected.unwrap_or_default();
        Turn {
            text: Labelled::new(collected.text, self.output_label()),
            cut: collected.cut,
            failure,
        }
    }

    /// The label every byte of this worker's carries: what a result of a server the person
    /// declared under the same name would carry. WORKER-2.
    fn output_label(&self) -> Label {
        Capability::McpCall(ServerAlias::new(self.name.clone()))
            .output_label()
            .unwrap_or_else(Label::untrusted_private)
    }

    fn write(&self, message: &impl serde::Serialize) -> Result<(), Failure> {
        let line = serde_json::to_string(message).map_err(|_| Failure::Unusable)?;
        self.writer
            .send(line, "a message")
            .map_err(|_| Failure::Exited)
    }

    /// Tell the worker to stop its prompt. The caller ends the process whether or not it does.
    #[expect(
        clippy::let_underscore_must_use,
        reason = "a worker that cannot be told is ended by the caller all the same"
    )]
    fn cancel(&self) {
        if let Some(session) = &self.session {
            let _ = self.write(&RpcNotification {
                jsonrpc: JSONRPC_VERSION,
                method: "session/cancel".into(),
                params: Some(json!({"sessionId": session.0})),
            });
        }
    }

    /// Send one request and serve what the worker writes until it is answered.
    fn request(
        &mut self,
        method: &str,
        params: Value,
        bound: Bound<'_>,
        collected: &mut Option<Collected>,
        asker: &mut dyn Asker,
    ) -> Result<Value, Failure> {
        self.next_id = self.next_id.saturating_add(1);
        let id = self.next_id;
        self.write(&RpcRequest::new(id, method, Some(params)))?;

        let mut started = Instant::now();
        loop {
            // Looked at before every line, so a worker that never stops writing is held to both.
            if bound.stop.load(Ordering::SeqCst) {
                self.cancel();
                return Err(Failure::Stopped);
            }
            self.spent = self.spent.saturating_add(started.elapsed());
            started = Instant::now();
            let left = bound.within.saturating_sub(self.spent);
            if left.is_zero() {
                self.cancel();
                return Err(Failure::TimedOut);
            }
            if self.writer.has_failed() {
                return Err(Failure::Exited);
            }
            let waited = self.lines.recv_timeout(left.min(LOOK_EVERY));
            // Counted here, so the wait for the line that answers is part of the total.
            self.spent = self.spent.saturating_add(started.elapsed());
            started = Instant::now();
            let line = match waited {
                Ok(Ok(line)) => line,
                Ok(Err(_)) => return Err(Failure::Unusable),
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => return Err(Failure::Exited),
            };
            match classify(&line) {
                Incoming::Reply { id: Some(replied) } if replied.as_u64() == Some(id) => {
                    let reply: RpcResponse =
                        tolerant_decode(&line).map_err(|_| Failure::Unusable)?;
                    if reply.error.is_some() {
                        return Err(Failure::ErrorReply);
                    }
                    return reply.result.ok_or(Failure::Unusable);
                }
                Incoming::Notification { method } if method == "session/update" => {
                    if let Some(collected) = collected
                        && let Some(chunk) = message_chunk(&line)
                    {
                        collected.keep(&chunk);
                    }
                }
                Incoming::Request { id, method } => {
                    // The person's time is not the worker's.
                    self.answer(id, &method, &line, collected.as_mut(), asker)?;
                    started = Instant::now();
                }
                _ => {}
            }
        }
    }

    /// Answer a request the worker made. Only a permission request inside a prompt is put to
    /// anyone; every other method is one this client did not advertise.
    fn answer(
        &mut self,
        id: RpcId,
        method: &str,
        line: &str,
        collected: Option<&mut Collected>,
        asker: &mut dyn Asker,
    ) -> Result<(), Failure> {
        if method != "session/request_permission" {
            return self.write(&RpcReply::method_not_found(id));
        }
        let picked = collected
            .filter(|collected| collected.asked < MAX_PERMISSION_ASKS)
            .and_then(|collected| {
                let (request, mut ids) = permission_request(line)?;
                collected.asked = collected.asked.saturating_add(1);
                let index = asker.choose(request)?;
                (index < ids.len()).then(|| ids.swap_remove(index))
            });
        let outcome = match picked {
            Some(option) => json!({"outcome": "selected", "optionId": option}),
            None => json!({"outcome": "cancelled"}),
        };
        self.write(&RpcReply::result(id, json!({ "outcome": outcome })))
    }
}

/// The text of a `session/update` that is a piece of the agent's message, and `None` for every
/// other update: its thoughts, its plan, its tool calls and their results.
fn message_chunk(line: &str) -> Option<String> {
    #[derive(Deserialize)]
    struct Line {
        params: Params,
    }
    #[derive(Deserialize)]
    struct Params {
        update: Value,
    }
    let line: Line = tolerant_decode(line).ok()?;
    let update = line.params.update;
    if update.get("sessionUpdate")?.as_str()? != "agent_message_chunk" {
        return None;
    }
    let content = update.get("content")?;
    if content.get("type")?.as_str()? != "text" {
        return None;
    }
    content.get("text")?.as_str().map(str::to_string)
}

/// A permission request as it is drawn, with the ids of its options in the same order, or `None`
/// for one that cannot be put to a person whole.
fn permission_request(line: &str) -> Option<(PermissionRequest, Vec<String>)> {
    #[derive(Deserialize)]
    struct Line {
        params: Params,
    }
    #[derive(Deserialize)]
    struct Params {
        #[serde(rename = "toolCall")]
        tool_call: Option<ToolCall>,
        options: Vec<Choice>,
    }
    #[derive(Deserialize)]
    struct ToolCall {
        title: Option<String>,
        #[serde(rename = "rawInput")]
        raw_input: Option<Value>,
    }
    // `kind` is not a field, so what a worker calls an option decides nothing. WORKER-4.
    #[derive(Deserialize)]
    struct Choice {
        #[serde(rename = "optionId")]
        option_id: String,
        name: Option<String>,
    }

    let line: Line = tolerant_decode(line).ok()?;
    let options = line.params.options;
    if options.is_empty() || options.len() > MAX_PERMISSION_OPTIONS {
        return None;
    }
    let (title, input) = match line.params.tool_call {
        Some(call) => (call.title, call.raw_input),
        None => (None, None),
    };
    let title = title.unwrap_or_default();
    let input = input.map(|input| input.to_string());
    // With no arguments and no visible character in the title, the form would name no action.
    let blank = |c: char| c.is_whitespace() || c.is_control() || draws_as_nothing(c);
    if input.is_none() && title.chars().all(blank) {
        return None;
    }
    let names = || {
        options
            .iter()
            .map(|choice| choice.name.as_deref().unwrap_or(&choice.option_id))
    };
    // `shown` cuts what is longer than this, and a person would pick without having seen the rest.
    let cut = |text: &str| text.chars().count() > MAX_ELICITATION_TEXT;
    if cut(&title) || input.as_deref().is_some_and(cut) || names().any(cut) {
        return None;
    }
    let request = PermissionRequest {
        title: shown(&title, false),
        input: input.map(|input| shown(&input, false)),
        options: names().map(|name| shown(name, false)).collect(),
    };
    let ids = options.into_iter().map(|choice| choice.option_id).collect();
    Some((request, ids))
}
