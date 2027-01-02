//! OpenAI Realtime API (`wss://api.openai.com/v1/realtime`) provider implementation.
//!
//! Speaks JSON events over `bravebot_net::websocket::WebSocket` with 24 kHz mono PCM16 audio
//! base64-encoded in `input_audio_buffer.append` and `response.output_audio.delta` frames.
//! The session update and the server events are the GA shape of the API, and the beta event names
//! (`response.audio.delta` and the like) are not read.
//! Exposes a single `run_task` tool to the voice model so all actual workspace/tool execution
//! remains in bravebot's existing planner and driver.

use crate::config::{NoiseReduction, OutputModality, PLAIN_WS_PREFIX, VadMode, VoiceConfig};
use crate::provider::{ClientCommand, ContextRole, ProviderEvent, VoiceError, VoiceProvider};
use crate::queue::{Lane, PushError, Queue};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use bravebot_core::capability::{Capability, CapabilitySet};
use bravebot_core::event::Sink;
use bravebot_core::label::Label;
use bravebot_core::permissions::{Decision, Permissions, Ruling};
use bravebot_core::policy::{Policy, ReleasePlan, Routing};
use bravebot_core::url::host_of;
use bravebot_net::websocket::{CloseInfo, WebSocket, WsError, WsMessage, WsReader, WsWriter};
use bravebot_net::{Egress, EgressError, Request, Zeroizing, names_this_machine};
use serde_json::{Value, json};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

/// Name of the single handoff tool exposed to the voice model.
pub const RUN_TASK_TOOL_NAME: &str = "run_task";

/// Name of the tool the voice model calls to stop the task that is running.
pub const CANCEL_TASK_TOOL_NAME: &str = "cancel_task";

/// Name of the tool the voice model calls when what it heard needs no spoken reply, such as its own
/// voice picked up by the microphone. The call is answered and no response is requested.
pub const REMAIN_SILENT_TOOL_NAME: &str = "remain_silent";

/// Path, on the realtime endpoint's origin, that mints an ephemeral client secret.
pub const CLIENT_SECRETS_PATH: &str = "/v1/realtime/client_secrets";

/// Most bytes of a mint response that are parsed. A client secret reply is a few hundred bytes.
const MOST_MINT_REPLY_BYTES: usize = 16 * 1024;

/// Connection timeout for the initial WebSocket handshake.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);

/// Poll timeout so the reader thread notices a closed session promptly.
const POLL_TIMEOUT: Duration = Duration::from_millis(20);

/// How long the writer thread waits for a command before it checks whether the session closed.
const WRITER_WAIT: Duration = Duration::from_millis(100);

/// Commands waiting for the writer thread: about five seconds of microphone audio in 100 ms
/// chunks, plus control commands. Microphone audio is dropped oldest first beyond this; control
/// commands are never dropped (see [`crate::queue`]).
const OUTGOING_BOUND: usize = 64;

/// Events waiting for the session loop. Assistant audio and text deltas are dropped oldest first
/// beyond this; every other event is kept, and a consumer that lets 512 of them wait ends the
/// session with an error.
const INCOMING_BOUND: usize = 512;

/// How long the connection may be silent before the writer thread sends a keepalive ping. A server
/// that is sending audio or events is never pinged.
pub const KEEPALIVE_INTERVAL: Duration = Duration::from_secs(15);

/// How long a keepalive ping may go unanswered before the server is taken to be gone. It is
/// shorter than the mid-frame deadline of the connection, which is the only other thing that
/// notices a peer that has stopped without closing.
pub const KEEPALIVE_TIMEOUT: Duration = Duration::from_secs(10);

/// When the writer thread pings and when it gives up on an unanswered ping.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Keepalive {
    pub interval: Duration,
    pub timeout: Duration,
}

impl Default for Keepalive {
    fn default() -> Self {
        Self {
            interval: KEEPALIVE_INTERVAL,
            timeout: KEEPALIVE_TIMEOUT,
        }
    }
}

impl Lane for ClientCommand {
    fn droppable(&self) -> bool {
        matches!(self, Self::SendAudio(_))
    }

    /// A barge-in cancel and the truncation that goes with it are sent before microphone audio
    /// that a slow network has not taken yet. Each goes to the front, so the session queues the
    /// truncation first and the cancel last, and the cancel is written first.
    fn urgent(&self) -> bool {
        matches!(self, Self::CancelResponse | Self::TruncateItem { .. })
    }
}

/// What the reader thread hands to [`OpenAiRealtime::poll`].
enum Incoming {
    Event(ProviderEvent),
    Failed(VoiceError),
}

impl Lane for Incoming {
    fn droppable(&self) -> bool {
        matches!(
            self,
            Self::Event(
                ProviderEvent::AssistantAudioDelta { .. }
                    | ProviderEvent::AssistantTextDelta { .. }
            )
        )
    }
}

/// OpenAI Realtime WebSocket provider.
///
/// The socket is read on one thread and written on another, so a stalled write or read never
/// blocks the session loop that handles microphone audio, playback and barge-in. A write that
/// fails or times out closes the connection and surfaces as the error `poll` returns next.
pub struct OpenAiRealtime {
    outgoing: Arc<Queue<ClientCommand>>,
    incoming: Arc<Queue<Incoming>>,
}

impl OpenAiRealtime {
    /// Mint an ephemeral client secret with the long-lived key, then connect with only the secret.
    ///
    /// The long-lived key goes on one ordinary HTTP request to the endpoint's origin, which
    /// refuses redirects so the key is never re-sent. The WebSocket upgrade request carries the
    /// minted secret and never the key. The secret is carried to the upgrade request and is
    /// refused when absent or empty; nothing here branches on what else the reply says.
    ///
    /// The connection is made under the session's own rules: `permissions` are the session's, so
    /// a `deny` rule for `WebFetch` that covers the endpoint's host refuses the connection before
    /// any request, and so does an `ask` rule, because this runs where nobody can be asked. Every
    /// gate decision, the connection's host included, is emitted to `sink`, which is the session's
    /// trace. The session's permission mode, its hooks and its capability set are not consulted:
    /// the person started the connection and it is not a tool call (NET-14).
    pub fn connect<S: Sink>(
        config: &VoiceConfig,
        permissions: &Permissions,
        sink: &mut S,
    ) -> Result<Self, VoiceError> {
        let mut routing = Routing::new();
        routing.insert_trusted("task", "voice realtime session");
        let mut policy = Policy::begin(
            routing,
            ReleasePlan::new(),
            CapabilitySet::from_iter([Capability::WebFetch]),
            sink,
        )
        .map_err(|err| VoiceError::Connect(err.to_string()))?
        .with_permissions(permissions.clone());

        let url = build_realtime_url(&config.endpoint, &config.model);
        // `before_network` leaves a `WebFetch` rule out of a program's own request, so the rule is
        // asked here, for both the mint request and the socket, before either is made.
        policy
            .before_fetch_rules(&mint_url(&config.endpoint)?)
            .and_then(|()| policy.before_fetch_rules(&url))
            .map_err(|err| VoiceError::Connect(err.to_string()))?;
        // An `ask` rule is a statement that a person is asked first. This connection is made where
        // nobody can be asked, so the rule refuses it, for both addresses and before either is used.
        refuse_an_ask_rule(&mut policy, permissions, &mint_url(&config.endpoint)?)?;
        refuse_an_ask_rule(&mut policy, permissions, &url)?;
        let secret = mint_client_secret(&mut policy, config)?;
        let auth = Zeroizing::new(format!("Bearer {}", secret.as_str()));
        let headers = [("Authorization", auth.as_str())];
        let mut ws = WebSocket::connect(&mut policy, &url, &headers, CONNECT_TIMEOUT)
            .map_err(|err| VoiceError::Connect(err.to_string()))?;
        ws.set_read_timeout(Some(POLL_TIMEOUT))
            .map_err(|err| VoiceError::Connect(err.to_string()))?;

        let update = build_session_update(config);
        ws.send_text(&update.to_string())
            .map_err(|err| VoiceError::Protocol(err.to_string()))?;

        Ok(Self::over(ws, Keepalive::default()))
    }

    /// Run the reader and writer threads for an open connection.
    fn over(ws: WebSocket, keepalive: Keepalive) -> Self {
        let (reader, writer) = ws.split();
        let outgoing = Arc::new(Queue::new(OUTGOING_BOUND));
        let incoming = Arc::new(Queue::new(INCOMING_BOUND));
        {
            let (incoming, writer) = (Arc::clone(&incoming), writer.clone());
            thread::spawn(move || read_loop(reader, &incoming, &writer));
        }
        {
            let (outgoing, incoming) = (Arc::clone(&outgoing), Arc::clone(&incoming));
            thread::spawn(move || write_loop(&outgoing, &incoming, &writer, keepalive));
        }
        Self { outgoing, incoming }
    }
}

/// Refuse the connection to `url` where an `ask` rule for `WebFetch` covers its host, and say so in
/// the session's trace. A `deny` rule has refused by now ([`Policy::before_fetch_rules`]), and a URL
/// naming no host passes, as it does there.
fn refuse_an_ask_rule<S: Sink>(
    policy: &mut Policy<'_, S>,
    permissions: &Permissions,
    url: &str,
) -> Result<(), VoiceError> {
    let Some(host) = host_of(url) else {
        return Ok(());
    };
    if permissions.for_host(&host) != Decision::Ruled(Ruling::Ask) {
        return Ok(());
    }
    policy.refuse_unapproved_fetch(&host);
    Err(VoiceError::Connect(format!(
        "an ask rule for WebFetch covers {host}, and a voice connection cannot be asked about, so it was not made"
    )))
}

/// End the session from a network thread: report why, then close the socket so the other network
/// thread returns.
fn fail(incoming: &Queue<Incoming>, writer: &WsWriter, error: VoiceError) {
    incoming.push_final(Incoming::Failed(error));
    writer.abort();
}

/// What the reader reports when the connection ends. A write that failed or timed out closes the
/// socket, and the reader can see that close before the writer thread has queued the write's error.
/// The writer records the reason before it closes the socket, so the reader reports that reason
/// and the session ends with an error and not silently.
///
/// With no write failure recorded, a close frame is the server ending the session and says so with
/// the code and reason it sent, and the end of the TCP connection with no close frame is a drop.
fn closed_error(writer: &WsWriter, info: &CloseInfo) -> VoiceError {
    if let Some(err) = writer.failure() {
        return VoiceError::Network(err.to_string());
    }
    if info.frame_received {
        VoiceError::ServerClosed {
            code: info.code,
            reason: info.reason.clone(),
        }
    } else {
        VoiceError::Dropped
    }
}

fn read_loop(mut reader: WsReader, incoming: &Queue<Incoming>, writer: &WsWriter) {
    while !incoming.is_closed() {
        match reader.read() {
            Ok(None) => {}
            Ok(Some(WsMessage::Close(info))) => {
                fail(incoming, writer, closed_error(writer, &info));
                return;
            }
            // OpenAI Realtime uses JSON text frames.
            Ok(Some(WsMessage::Binary(_))) => {}
            Ok(Some(WsMessage::Text(text))) => match parse_server_event(&text) {
                Ok(Some(event)) => match incoming.push(Incoming::Event(event)) {
                    Ok(()) => {}
                    Err(PushError::Full) => {
                        fail(
                            incoming,
                            writer,
                            VoiceError::Protocol(
                                "voice events were not consumed fast enough".to_string(),
                            ),
                        );
                        return;
                    }
                    Err(PushError::Closed) => return,
                },
                Ok(None) => {}
                Err(error) => {
                    fail(incoming, writer, error);
                    return;
                }
            },
            Err(_) if incoming.is_closed() => return,
            // A frame RFC 6455 does not allow would be refused again by a new connection to the
            // same server, so it ends the session and is not retried.
            Err(WsError::Protocol(msg)) => {
                fail(incoming, writer, VoiceError::Protocol(msg));
                return;
            }
            Err(err) => {
                fail(incoming, writer, VoiceError::Network(err.to_string()));
                return;
            }
        }
    }
}

fn write_loop(
    outgoing: &Queue<ClientCommand>,
    incoming: &Queue<Incoming>,
    writer: &WsWriter,
    keepalive: Keepalive,
) {
    loop {
        // Answers to pings are written here, so the reader thread never waits on the network.
        writer.flush_pong();
        match writer.keepalive(keepalive.interval, keepalive.timeout) {
            Ok(()) => {}
            Err(_) if incoming.is_closed() || writer.is_closed() => {}
            Err(WsError::KeepaliveTimeout) => {
                fail(incoming, writer, VoiceError::Unresponsive);
                return;
            }
            Err(err) => {
                fail(incoming, writer, VoiceError::Network(err.to_string()));
                return;
            }
        }
        let Some(command) = outgoing.pop_wait(WRITER_WAIT) else {
            if outgoing.is_closed() {
                drop(writer.send_close());
                return;
            }
            if writer.is_closed() {
                return;
            }
            continue;
        };
        for payload in encode_client_command(command) {
            if let Err(err) = writer.send_text(&payload.to_string()) {
                if !incoming.is_closed() {
                    fail(incoming, writer, VoiceError::Network(err.to_string()));
                }
                return;
            }
        }
    }
}

/// The URL that mints a client secret for `endpoint`: the same scheme (`wss` as `https`, a plain
/// `ws` as `http`) and authority, and [`CLIENT_SECRETS_PATH`].
///
/// Refuses an endpoint with userinfo, so the long-lived key is never sent to a host the text
/// before an `@` only appears to name. Refuses a plain `ws` endpoint whose host is not this
/// machine, because the egress gate allows plain `http` to any host and the key would travel
/// unencrypted. The refusal is made here, before any request, and names the host and never the key.
pub fn mint_url(endpoint: &str) -> Result<String, VoiceError> {
    let (scheme, rest) = if let Some(rest) = endpoint.strip_prefix("wss://") {
        ("https", rest)
    } else if let Some(rest) = endpoint.strip_prefix(PLAIN_WS_PREFIX) {
        ("http", rest)
    } else {
        return Err(VoiceError::Connect(
            "the realtime endpoint is not a ws or wss URL".to_string(),
        ));
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if authority.is_empty() || authority.contains('@') {
        return Err(VoiceError::Connect(
            "the realtime endpoint has no host or has userinfo".to_string(),
        ));
    }
    if scheme == "http" {
        let host = host_of(&format!("http://{rest}")).unwrap_or_default();
        if !names_this_machine(&host) {
            return Err(VoiceError::Connect(format!(
                "refusing to mint a client secret over a plain ws connection to {host}: the API key would travel unencrypted, and a plain ws connection is only used for this machine"
            )));
        }
    }
    Ok(format!("{scheme}://{authority}{CLIENT_SECRETS_PATH}"))
}

/// POST the long-lived key to the mint URL and return the secret the reply holds.
fn mint_client_secret<S: Sink>(
    policy: &mut Policy<'_, S>,
    config: &VoiceConfig,
) -> Result<Zeroizing<String>, VoiceError> {
    let url = mint_url(&config.endpoint)?;
    let plain_http = url.starts_with("http://");
    let body = json!({ "session": { "type": "realtime", "model": config.model } });
    let body = serde_json::to_vec(&body).map_err(|err| VoiceError::Connect(err.to_string()))?;
    let long_lived = Zeroizing::new(format!("Bearer {}", config.api_key.expose()));
    // `Request::header` takes an owned `String`, so the request holds a copy of the header value
    // that is not cleared when the request is dropped. Only `long_lived` is cleared.
    let request = Request::post(url, body)
        .header("content-type", "application/json")
        .header("authorization", long_lived.as_str())
        .reply_within(CONNECT_TIMEOUT)
        .refusing_redirects();
    // A plain `http` request is the one a `ws` endpoint mints with, and it carries the long-lived key
    // unencrypted. It is made direct, never through a proxy, and only to an address on this machine
    // (NET-13). A `wss` endpoint keeps the session's proxy and its trust roots (NET-8).
    let egress = if plain_http {
        Egress::direct_loopback()
    } else {
        Egress::new()
    };
    let response = egress
        .fetch(policy, request, Label::untrusted_public())
        .map_err(|err| match err {
            // The status and URL only, so a reply body never reaches the screen.
            EgressError::Status { status, .. } => VoiceError::Connect(format!(
                "minting a client secret failed: the endpoint answered HTTP {status}"
            )),
            // Nothing was sent: the host resolved to an address that is not on this machine.
            EgressError::AddressRefused { .. } => VoiceError::Connect(
                "refusing to mint a client secret over a plain ws connection: the host does not resolve to this machine, so the API key would travel unencrypted off it"
                    .to_string(),
            ),
            other => VoiceError::Connect(format!("minting a client secret failed: {other}")),
        })?;
    let truncated = response.truncated;
    let label = response.body.label();
    let (bytes, _) = policy
        .decode_transport("voice client secret", label)
        .decode(response.body);
    let bytes = Zeroizing::new(bytes);
    if truncated || bytes.len() > MOST_MINT_REPLY_BYTES {
        return Err(VoiceError::Connect(
            "the client secret reply was larger than expected".to_string(),
        ));
    }
    client_secret_from(&bytes)
}

/// Take the secret out of a mint reply: `{"value": ..}` or `{"client_secret": {"value": ..}}`.
///
/// Refuses a reply with no non-empty string there. The refusal names neither the key nor any text
/// of the reply.
pub fn client_secret_from(reply: &[u8]) -> Result<Zeroizing<String>, VoiceError> {
    let absent =
        || VoiceError::Connect("the client secret reply held no client secret".to_string());
    let Ok(Value::Object(mut top)) = serde_json::from_slice::<Value>(reply) else {
        return Err(absent());
    };
    let found = match top.remove("value") {
        Some(Value::String(secret)) => secret,
        _ => match top.remove("client_secret") {
            Some(Value::Object(mut nested)) => match nested.remove("value") {
                Some(Value::String(secret)) => secret,
                _ => return Err(absent()),
            },
            _ => return Err(absent()),
        },
    };
    // The secret is moved out of the parsed value, so no second copy of it is left in `top`.
    let found = Zeroizing::new(found);
    if found.is_empty() {
        return Err(absent());
    }
    Ok(found)
}

impl VoiceProvider for OpenAiRealtime {
    /// Queue a command for the writer thread. Never waits on the network.
    fn send(&mut self, cmd: ClientCommand) -> Result<(), VoiceError> {
        match self.outgoing.push(cmd) {
            Ok(()) => Ok(()),
            Err(PushError::Closed) => Err(VoiceError::Closed),
            Err(PushError::Full) => Err(VoiceError::Protocol(
                "voice commands were not sent fast enough".to_string(),
            )),
        }
    }

    fn poll(&mut self) -> Result<Option<ProviderEvent>, VoiceError> {
        match self.incoming.pop() {
            Some(Incoming::Event(event)) => Ok(Some(event)),
            Some(Incoming::Failed(error)) => Err(error),
            None => Ok(None),
        }
    }

    /// Stop the network threads and send a close frame once queued commands are written. Never
    /// waits on the network.
    fn close(&mut self) {
        self.outgoing.close();
        self.incoming.close();
    }
}

/// Build the full realtime WebSocket URL with `?model=<model>` if not already present.
pub fn build_realtime_url(endpoint: &str, model: &str) -> String {
    if endpoint.contains("model=") {
        endpoint.to_string()
    } else if endpoint.contains('?') {
        format!("{endpoint}&model={model}")
    } else {
        format!("{endpoint}?model={model}")
    }
}

/// Build the `session.update` payload configuring audio, VAD, input noise reduction,
/// transcription, and the `run_task`, `cancel_task` and `remain_silent` tools.
pub fn build_session_update(config: &VoiceConfig) -> Value {
    let noise_reduction = match config.noise_reduction {
        NoiseReduction::Off => Value::Null,
        setting => json!({ "type": setting.word() }),
    };
    let turn_detection = match config.vad_mode {
        VadMode::Server => json!({
            "type": "server_vad",
            "threshold": config.vad_threshold,
            "prefix_padding_ms": config.vad_prefix_padding_ms,
            "silence_duration_ms": config.vad_silence_ms
        }),
        VadMode::Semantic => json!({ "type": "semantic_vad" }),
        VadMode::Manual => Value::Null,
    };
    let modalities = match config.output_modality {
        OutputModality::Audio => json!(["audio"]),
        OutputModality::Text => json!(["text"]),
    };
    json!({
        "type": "session.update",
        "session": {
            "type": "realtime",
            "output_modalities": modalities,
            "instructions": config.instructions,
            "audio": {
                "input": {
                    "format": { "type": "audio/pcm", "rate": 24000 },
                    "noise_reduction": noise_reduction,
                    "transcription": {
                        "model": config.transcription_model
                    },
                    "turn_detection": turn_detection
                },
                "output": {
                    "format": { "type": "audio/pcm", "rate": 24000 },
                    "voice": config.voice
                }
            },
            "tools": [
                {
                    "type": "function",
                    "name": RUN_TASK_TOOL_NAME,
                    "description": "Delegate a workspace, file, code, shell, or web task to bravebot's planner and tool-calling engine. Returns a concise summary of what bravebot did.",
                    "parameters": {
                        "type": "object",
                        "properties": {
                            "task": {
                                "type": "string",
                                "description": "Clear, self-contained description of the task the user asked bravebot to perform."
                            }
                        },
                        "required": ["task"]
                    }
                },
                {
                    "type": "function",
                    "name": CANCEL_TASK_TOOL_NAME,
                    "description": "Stop the task bravebot is running now. Call it when the user asks to stop, cancel or change the running task; then call run_task with the new task if there is one.",
                    "parameters": { "type": "object", "properties": {} }
                },
                {
                    "type": "function",
                    "name": REMAIN_SILENT_TOOL_NAME,
                    "description": "Say nothing. Call it when what you heard needs no spoken reply, such as your own voice from the speakers or speech not meant for you. The call is answered and you are not asked to reply.",
                    "parameters": { "type": "object", "properties": {} }
                }
            ],
            "tool_choice": "auto"
        }
    })
}

/// Encode a [`ClientCommand`] into one or more OpenAI Realtime JSON payloads.
pub fn encode_client_command(cmd: ClientCommand) -> Vec<Value> {
    match cmd {
        ClientCommand::SendAudio(samples) => {
            if samples.is_empty() {
                return Vec::new();
            }
            let encoded = encode_pcm16_base64(&samples);
            vec![json!({
                "type": "input_audio_buffer.append",
                "audio": encoded
            })]
        }
        ClientCommand::CommitAudio => vec![json!({ "type": "input_audio_buffer.commit" })],
        ClientCommand::ClearAudio => vec![json!({ "type": "input_audio_buffer.clear" })],
        ClientCommand::CancelResponse => vec![json!({ "type": "response.cancel" })],
        ClientCommand::RequestResponse => vec![json!({ "type": "response.create" })],
        ClientCommand::TruncateItem {
            item_id,
            audio_end_ms,
        } => vec![json!({
            "type": "conversation.item.truncate",
            "item_id": item_id,
            "content_index": 0,
            "audio_end_ms": audio_end_ms
        })],
        ClientCommand::ReplayContext(items) => items
            .into_iter()
            .map(|item| {
                let (role, kind) = match item.role {
                    ContextRole::User => ("user", "input_text"),
                    ContextRole::Assistant => ("assistant", "output_text"),
                };
                json!({
                    "type": "conversation.item.create",
                    "item": {
                        "type": "message",
                        "role": role,
                        "content": [{ "type": kind, "text": item.text }]
                    }
                })
            })
            .collect(),
        ClientCommand::Announce(text) => vec![
            json!({
                "type": "conversation.item.create",
                "item": {
                    "type": "message",
                    "role": "system",
                    "content": [{ "type": "input_text", "text": text }]
                }
            }),
            json!({ "type": "response.create" }),
        ],
        ClientCommand::TypedText(text) => vec![
            json!({
                "type": "conversation.item.create",
                "item": {
                    "type": "message",
                    "role": "user",
                    "content": [{ "type": "input_text", "text": text }]
                }
            }),
            json!({ "type": "response.create" }),
        ],
        ClientCommand::SendToolResult { call_id, output } => vec![
            json!({
                "type": "conversation.item.create",
                "item": {
                    "type": "function_call_output",
                    "call_id": call_id,
                    "output": output
                }
            }),
            json!({
                "type": "response.create"
            }),
        ],
        ClientCommand::AnswerSilently { call_id } => vec![json!({
            "type": "conversation.item.create",
            "item": {
                "type": "function_call_output",
                "call_id": call_id,
                "output": ""
            }
        })],
    }
}

fn field_str<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or("")
}

/// The id of the response a lifecycle event names: `response.id`, or a top-level `response_id`.
fn response_id_of(value: &Value) -> String {
    let id = value
        .pointer("/response/id")
        .and_then(Value::as_str)
        .unwrap_or_else(|| field_str(value, "response_id"));
    cut(id, MOST_ID_CHARS)
}

/// The most characters of one line, transcribed or spoken, that is taken from the server.
///
/// The server decides how much it sends, up to the size of a WebSocket message, and a line is kept
/// in the transcript and in the session record.
pub(crate) const MOST_LINE_CHARS: usize = 16_000;
/// The most characters of a task the voice model asks for.
const MOST_TASK_CHARS: usize = 4_000;
/// The most characters of the message of an error event.
const MOST_ERROR_CHARS: usize = 1_000;
/// The most characters of an id the server names: a session, an item, a response or a call.
const MOST_ID_CHARS: usize = 256;

/// `text`, or where it holds more than `most` characters, its start ending in `…`, `most` in all.
fn cut(text: &str, most: usize) -> String {
    if text.chars().nth(most).is_none() {
        return text.to_string();
    }
    let mut kept: String = text.chars().take(most.saturating_sub(1)).collect();
    kept.push('…');
    kept
}

/// The id in `value` under `key`, no longer than [`MOST_ID_CHARS`].
fn field_id(value: &Value, key: &str) -> String {
    cut(field_str(value, key), MOST_ID_CHARS)
}

fn parse_function_call_done(value: &Value) -> Option<ProviderEvent> {
    let call_id = field_str(value, "call_id").to_string();
    // A call is answered under its own id, so one too long to keep is not taken at all.
    if call_id.chars().nth(MOST_ID_CHARS).is_some() {
        return None;
    }
    if field_str(value, "name") == CANCEL_TASK_TOOL_NAME {
        return (!call_id.is_empty()).then_some(ProviderEvent::CancelRequested { call_id });
    }
    if field_str(value, "name") == REMAIN_SILENT_TOOL_NAME {
        return (!call_id.is_empty()).then_some(ProviderEvent::SilenceRequested { call_id });
    }
    if field_str(value, "name") != RUN_TASK_TOOL_NAME {
        return None;
    }
    let args_raw = value
        .get("arguments")
        .and_then(Value::as_str)
        .unwrap_or("{}");
    let args: Value = serde_json::from_str(args_raw).unwrap_or(Value::Null);
    let task = cut(field_str(&args, "task").trim(), MOST_TASK_CHARS);
    if call_id.is_empty() || task.is_empty() {
        return None;
    }
    Some(ProviderEvent::TaskRequested { call_id, task })
}

/// The `error.code` of the realtime event that says the session reached its maximum duration.
const SESSION_EXPIRED_CODE: &str = "session_expired";

/// An assistant text delta, or `None` when the delta is empty.
fn assistant_text_delta(value: &Value) -> Option<ProviderEvent> {
    let delta = cut(field_str(value, "delta"), MOST_LINE_CHARS);
    (!delta.is_empty()).then(|| ProviderEvent::AssistantTextDelta {
        response_id: field_id(value, "response_id"),
        delta,
    })
}

/// The finished assistant text read from `text_field`, or `None` when it is blank.
fn assistant_text_done(value: &Value, text_field: &str) -> Option<ProviderEvent> {
    let text = cut(field_str(value, text_field).trim(), MOST_LINE_CHARS);
    (!text.is_empty()).then(|| ProviderEvent::AssistantTextDone {
        response_id: field_id(value, "response_id"),
        text,
    })
}

/// Parse an OpenAI Realtime JSON server event into a [`ProviderEvent`].
///
/// Returns `Ok(None)` for informational events that do not affect session state.
pub fn parse_server_event(raw: &str) -> Result<Option<ProviderEvent>, VoiceError> {
    let value: Value =
        serde_json::from_str(raw).map_err(|err| VoiceError::Protocol(err.to_string()))?;
    let Some(event_type) = value.get("type").and_then(Value::as_str) else {
        return Ok(None);
    };

    match event_type {
        "session.created" | "session.updated" => {
            let session_id = value
                .pointer("/session/id")
                .and_then(Value::as_str)
                .unwrap_or("");
            let session_id = cut(session_id, MOST_ID_CHARS);
            Ok(Some(ProviderEvent::SessionReady { session_id }))
        }
        "input_audio_buffer.speech_started" => Ok(Some(ProviderEvent::UserSpeechStarted)),
        "input_audio_buffer.speech_stopped" => Ok(Some(ProviderEvent::UserSpeechStopped)),
        "conversation.item.input_audio_transcription.completed" => {
            let text = cut(field_str(&value, "transcript").trim(), MOST_LINE_CHARS);
            if text.is_empty() {
                Ok(None)
            } else {
                Ok(Some(ProviderEvent::UserTranscript {
                    item_id: field_id(&value, "item_id"),
                    text,
                }))
            }
        }
        "response.output_audio_transcript.delta" | "response.output_text.delta" => {
            Ok(assistant_text_delta(&value))
        }
        "response.output_audio_transcript.done" => Ok(assistant_text_done(&value, "transcript")),
        "response.output_text.done" => Ok(assistant_text_done(&value, "text")),
        "response.output_audio.delta" => {
            let Some(b64) = value.get("delta").and_then(Value::as_str) else {
                return Ok(None);
            };
            let samples = decode_pcm16_base64(b64)?;
            Ok(
                (!samples.is_empty()).then(|| ProviderEvent::AssistantAudioDelta {
                    response_id: field_id(&value, "response_id"),
                    item_id: field_id(&value, "item_id"),
                    samples,
                }),
            )
        }
        "response.output_audio.done" => Ok(Some(ProviderEvent::AssistantAudioDone)),
        "response.function_call_arguments.done" => Ok(parse_function_call_done(&value)),
        "response.created" => Ok(Some(ProviderEvent::ResponseCreated {
            response_id: response_id_of(&value),
        })),
        // A cancelled response ends with `response.done` and a status of `cancelled`. A server
        // that reports the cancellation as an event of its own ends it the same way.
        "response.done" | "response.cancelled" => Ok(Some(ProviderEvent::ResponseDone {
            response_id: response_id_of(&value),
        })),
        "error" => {
            if value.pointer("/error/code").and_then(Value::as_str) == Some(SESSION_EXPIRED_CODE) {
                return Err(VoiceError::SessionExpired);
            }
            let message = value
                .pointer("/error/message")
                .and_then(Value::as_str)
                .unwrap_or("unknown realtime API error");
            Ok(Some(ProviderEvent::Error(cut(message, MOST_ERROR_CHARS))))
        }
        _ => Ok(None),
    }
}

/// Encode little-endian PCM16 samples as base64.
pub fn encode_pcm16_base64(samples: &[i16]) -> String {
    let mut bytes = Vec::with_capacity(samples.len() * 2);
    for &sample in samples {
        bytes.extend_from_slice(&sample.to_le_bytes());
    }
    BASE64.encode(bytes)
}

/// Decode base64 little-endian PCM16 audio into `i16` samples.
pub fn decode_pcm16_base64(encoded: &str) -> Result<Vec<i16>, VoiceError> {
    let bytes = BASE64
        .decode(encoded)
        .map_err(|err| VoiceError::Protocol(format!("invalid base64 audio: {err}")))?;
    let mut samples = Vec::with_capacity(bytes.len() / 2);
    for &chunk in bytes.as_chunks::<2>().0 {
        samples.push(i16::from_le_bytes(chunk));
    }
    Ok(samples)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{VoiceConfig, VoiceProviderKind};
    use bravebot_config::Secret;
    use bravebot_core::event::NullSink;

    /// A plain `ws` URL for `rest`, built from the prefix the code under test reads, so the
    /// fixtures below are not each a cleartext WebSocket literal.
    fn plain(rest: &str) -> String {
        format!("{PLAIN_WS_PREFIX}{rest}")
    }

    #[test]
    fn mint_url_follows_the_endpoint_origin() {
        assert_eq!(
            mint_url("wss://api.openai.com/v1/realtime").unwrap(),
            "https://api.openai.com/v1/realtime/client_secrets"
        );
        assert_eq!(
            mint_url(&plain("127.0.0.1:9999/realtime?x=1")).unwrap(),
            "http://127.0.0.1:9999/v1/realtime/client_secrets"
        );
        for refused in [
            "https://api.openai.com/v1/realtime".to_string(),
            plain("evil.example/v1/realtime"),
            plain("[2001:db8::1]:8080/v1/realtime"),
            plain("127.0.0.1.evil.example/v1/realtime"),
            "wss://api.openai.com@evil.example/v1/realtime".to_string(),
            "wss:///v1/realtime".to_string(),
        ] {
            assert!(mint_url(&refused).is_err(), "{refused}");
        }
    }

    /// A plain `ws` endpoint off this machine is refused before a request, with the host named and
    /// not the key. The regression it rejects is a mint POST that carries the key in cleartext.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_cleartext_mint_to_another_host_is_refused_naming_the_host() {
        let err = mint_url(&plain("evil.example:8080/realtime")).unwrap_err();
        let shown = err.to_string();
        assert!(matches!(err, VoiceError::Connect(_)), "{shown}");
        assert!(shown.contains("evil.example"), "{shown}");
        assert!(shown.contains("unencrypted"), "{shown}");
        for allowed in [
            "localhost:9/x",
            "LOCALHOST/x",
            "127.0.0.1:9/x",
            "127.9.9.9/x",
            "[::1]:9/x",
            "[::ffff:127.0.0.1]:9/x",
        ] {
            mint_url(&plain(allowed)).expect(allowed);
        }
    }

    #[test]
    #[expect(clippy::panic, reason = "a test fails by panicking")]
    fn connect_refuses_a_cleartext_endpoint_off_this_machine_before_any_request() {
        let cfg = VoiceConfig {
            provider: VoiceProviderKind::OpenAiRealtime,
            endpoint: plain("evil.example/v1/realtime"),
            model: "gpt-realtime".to_string(),
            voice: "alloy".to_string(),
            transcription_model: "gpt-4o-mini-transcribe".to_string(),
            api_key: Secret::new("sk-cleartext-key"),
            instructions: String::new(),
            noise_reduction: crate::config::NoiseReduction::NearField,
            half_duplex: false,
            vad_mode: Default::default(),
            vad_threshold: 0.5,
            vad_prefix_padding_ms: 300,
            vad_silence_ms: 500,
            output_modality: crate::config::OutputModality::Audio,
            input_device: None,
            output_device: None,
        };
        let Err(err) = OpenAiRealtime::connect(
            &cfg,
            &bravebot_core::permissions::Permissions::default(),
            &mut NullSink,
        ) else {
            panic!("a cleartext mint to another host was attempted");
        };
        let shown = err.to_string();
        assert!(shown.contains("evil.example"), "{shown}");
        assert!(shown.contains("unencrypted"), "{shown}");
        assert!(!shown.contains("sk-cleartext-key"), "{shown}");
    }

    #[test]
    fn reads_a_client_secret_in_either_reply_shape() {
        let flat = client_secret_from(br#"{"value":"ek_a","expires_at":1}"#).unwrap();
        assert_eq!(flat.as_str(), "ek_a");
        let nested = client_secret_from(br#"{"client_secret":{"value":"ek_b"}}"#).unwrap();
        assert_eq!(nested.as_str(), "ek_b");
    }

    /// A reply with no secret is refused, and the refusal holds neither the long-lived key nor any
    /// text of the reply. The regression it rejects is an error built from the reply or the
    /// request, which would print the key or a server's words.
    #[test]
    fn a_reply_with_no_secret_is_refused_without_echoing_anything() {
        for reply in [
            &br#"{"value":""}"#[..],
            br#"{"value":7}"#,
            br#"{"client_secret":{"value":""}}"#,
            br#"{"client_secret":"sk-live-key reflected by the server"}"#,
            br#"{"error":"sk-live-key reflected by the server"}"#,
            b"not json sk-live-key reflected by the server",
            b"",
        ] {
            let err = client_secret_from(reply).unwrap_err();
            let shown = err.to_string();
            assert!(matches!(err, VoiceError::Connect(_)), "{shown}");
            assert!(!shown.contains("sk-live-key"), "{shown}");
            assert!(!shown.contains("reflected"), "{shown}");
        }
    }

    #[test]
    fn pcm16_base64_roundtrip() {
        let original = vec![i16::MIN, -1234, 0, 1234, i16::MAX];
        let encoded = encode_pcm16_base64(&original);
        let decoded = decode_pcm16_base64(&encoded).unwrap();
        assert_eq!(decoded, original);
    }

    #[test]
    fn builds_realtime_url_with_model_query() {
        assert_eq!(
            build_realtime_url("wss://api.openai.com/v1/realtime", "gpt-realtime"),
            "wss://api.openai.com/v1/realtime?model=gpt-realtime"
        );
        assert_eq!(
            build_realtime_url(
                "wss://api.openai.com/v1/realtime?model=custom",
                "gpt-realtime"
            ),
            "wss://api.openai.com/v1/realtime?model=custom"
        );
    }

    #[test]
    fn session_update_declares_run_task_tool() {
        let cfg = VoiceConfig {
            provider: VoiceProviderKind::OpenAiRealtime,
            endpoint: "wss://api.openai.com/v1/realtime".to_string(),
            model: "gpt-realtime".to_string(),
            voice: "alloy".to_string(),
            transcription_model: "gpt-4o-mini-transcribe".to_string(),
            api_key: Secret::new("sk-test"),
            instructions: "be concise".to_string(),
            noise_reduction: crate::config::NoiseReduction::NearField,
            half_duplex: false,
            vad_mode: Default::default(),
            vad_threshold: 0.5,
            vad_prefix_padding_ms: 300,
            vad_silence_ms: 500,
            output_modality: crate::config::OutputModality::Audio,
            input_device: None,
            output_device: None,
        };
        let payload = build_session_update(&cfg);
        assert_eq!(payload["type"], "session.update");
        assert_eq!(payload["session"]["tools"][0]["name"], RUN_TASK_TOOL_NAME);
        assert_eq!(payload["session"]["type"], "realtime");
        assert_eq!(
            payload["session"]["audio"]["input"]["format"]["type"],
            "audio/pcm"
        );
        assert_eq!(payload["session"]["audio"]["output"]["voice"], "alloy");
        assert!(payload["session"].get("modalities").is_none());
        assert_eq!(payload["session"]["output_modalities"], json!(["audio"]));
        assert_eq!(
            payload["session"]["audio"]["input"]["format"]["rate"],
            24000
        );
        assert_eq!(
            payload["session"]["audio"]["input"]["transcription"]["model"],
            "gpt-4o-mini-transcribe"
        );
        for beta in ["input_audio_format", "output_audio_format", "voice"] {
            assert!(
                payload["session"].get(beta).is_none(),
                "the beta field {beta} is in the GA session"
            );
        }
    }

    /// The session shape is GA and so are the events read, so an event the beta API named is not
    /// read as audio, a transcript or the end of one. The regression it rejects is a parser that
    /// takes both spellings, which reads a server speaking another protocol version as if the
    /// session had been configured for it.
    #[test]
    fn beta_event_names_are_not_read_and_ga_names_are_() {
        let audio_b64 = encode_pcm16_base64(&[1, 2, 3]);
        for beta in [
            format!(r#"{{"type":"response.audio.delta","delta":"{audio_b64}"}}"#),
            r#"{"type":"response.audio.done"}"#.to_string(),
            r#"{"type":"response.audio_transcript.delta","delta":"hi"}"#.to_string(),
            r#"{"type":"response.audio_transcript.done","transcript":"hi"}"#.to_string(),
        ] {
            assert_eq!(parse_server_event(&beta).unwrap(), None, "{beta}");
        }
        assert_eq!(
            parse_server_event(r#"{"type":"response.output_audio.done"}"#).unwrap(),
            Some(ProviderEvent::AssistantAudioDone)
        );
        assert!(
            parse_server_event(r#"{"type":"response.output_audio_transcript.delta","delta":"hi"}"#)
                .unwrap()
                .is_some()
        );
        assert!(
            parse_server_event(
                r#"{"type":"response.output_audio_transcript.done","transcript":"hi"}"#
            )
            .unwrap()
            .is_some()
        );
    }

    #[test]
    fn parses_user_transcript_assistant_audio_and_task_request() {
        let user = parse_server_event(
            r#"{"type":"conversation.item.input_audio_transcription.completed","item_id":"i1","transcript":"check git status"}"#,
        )
        .unwrap();
        assert_eq!(
            user,
            Some(ProviderEvent::UserTranscript {
                item_id: "i1".to_string(),
                text: "check git status".to_string(),
            })
        );

        let audio_b64 = encode_pcm16_base64(&[10, -20, 30]);
        let audio = parse_server_event(&format!(
            r#"{{"type":"response.output_audio.delta","delta":"{audio_b64}"}}"#
        ))
        .unwrap();
        assert_eq!(
            audio,
            Some(ProviderEvent::AssistantAudioDelta {
                response_id: String::new(),
                item_id: String::new(),
                samples: vec![10, -20, 30],
            })
        );

        let call = parse_server_event(
            r#"{"type":"response.function_call_arguments.done","name":"run_task","call_id":"call_42","arguments":"{\"task\":\"run git status\"}"}"#,
        )
        .unwrap();
        assert_eq!(
            call,
            Some(ProviderEvent::TaskRequested {
                call_id: "call_42".to_string(),
                task: "run git status".to_string(),
            })
        );
    }

    /// A barge-in cancel is written before microphone audio still waiting for the network, and
    /// is never dropped when the outgoing queue is full of audio.
    #[test]
    fn cancel_response_is_queued_ahead_of_microphone_audio_and_survives_a_full_queue() {
        let queue = Queue::new(OUTGOING_BOUND);
        for _ in 0..OUTGOING_BOUND {
            queue.push(ClientCommand::SendAudio(vec![1; 4])).unwrap();
        }
        queue.push(ClientCommand::CancelResponse).unwrap();
        assert_eq!(queue.pop(), Some(ClientCommand::CancelResponse));
        let mut audio = 0;
        while let Some(ClientCommand::SendAudio(_)) = queue.pop() {
            audio += 1;
        }
        assert_eq!(audio, OUTGOING_BOUND - 1, "the oldest audio made room");
    }

    /// On a barge-in the session queues the truncate and then the cancel. Both go ahead of
    /// microphone audio still waiting for the network, the cancel is written first, and neither
    /// is dropped when the queue is full of audio. Rejects a truncate queued behind that audio,
    /// which leaves the server's item holding speech the person did not hear until the audio is
    /// sent.
    #[test]
    fn a_barge_in_cancel_and_truncate_are_written_before_waiting_microphone_audio() {
        let queue = Queue::new(OUTGOING_BOUND);
        for _ in 0..OUTGOING_BOUND {
            queue.push(ClientCommand::SendAudio(vec![1; 4])).unwrap();
        }
        let truncate = ClientCommand::TruncateItem {
            item_id: "item_1".to_string(),
            audio_end_ms: 100,
        };
        queue.push(truncate.clone()).unwrap();
        queue.push(ClientCommand::CancelResponse).unwrap();
        assert_eq!(queue.pop(), Some(ClientCommand::CancelResponse));
        assert_eq!(queue.pop(), Some(truncate));
        let mut audio = 0;
        while let Some(command) = queue.pop() {
            assert!(
                matches!(command, ClientCommand::SendAudio(_)),
                "{command:?}"
            );
            audio += 1;
        }
        assert_eq!(audio, OUTGOING_BOUND - 2, "the oldest audio made room");
    }

    /// A write that times out closes the socket before its error is queued, so the reader thread
    /// can see the close first. `poll` still returns the write's error and not a plain close,
    /// which the session loop would end on without telling the person why.
    #[test]
    fn write_timeout_is_reported_as_the_error_and_not_as_a_plain_close() {
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
        let server = thread::spawn(move || {
            let (tcp, _) = listener.accept().unwrap();
            let (_ws, _) = WebSocket::accept_loopback(tcp).unwrap();
            // Read nothing, so the client's socket buffers fill.
            release_rx.recv_timeout(Duration::from_secs(30)).ok();
        });
        let mut routing = Routing::new();
        routing.insert_trusted("task", "voice test");
        let mut sink = NullSink;
        let mut policy = Policy::begin(
            routing,
            ReleasePlan::new(),
            CapabilitySet::from_iter([Capability::WebFetch]),
            &mut sink,
        )
        .unwrap();
        let mut ws = WebSocket::connect(
            &mut policy,
            &format!("ws://127.0.0.1:{port}/realtime"),
            &[],
            CONNECT_TIMEOUT,
        )
        .unwrap();
        ws.set_read_timeout(Some(POLL_TIMEOUT)).unwrap();
        ws.set_write_deadline(Duration::from_millis(300));
        let mut provider = OpenAiRealtime::over(ws, Keepalive::default());
        for _ in 0..16 {
            provider
                .send(ClientCommand::SendAudio(vec![1; 4 * 1024 * 1024]))
                .unwrap();
        }

        let deadline = std::time::Instant::now() + Duration::from_secs(20);
        let mut outcome = None;
        while std::time::Instant::now() < deadline && outcome.is_none() {
            match provider.poll() {
                Ok(_) => thread::sleep(Duration::from_millis(5)),
                Err(err) => outcome = Some(err),
            }
        }
        provider.close();
        drop(release_tx);
        server.join().unwrap();
        assert!(
            matches!(&outcome, Some(VoiceError::Network(msg)) if msg.contains("timed out")),
            "expected the write timeout, got {outcome:?}"
        );
    }

    /// The truncate names the item and the heard duration, and the content part the audio is in.
    /// Rejects a payload with a wrong type, a missing `content_index` (the API refuses it), or the
    /// duration under another key.
    #[test]
    fn encodes_a_truncate_with_the_item_and_the_heard_milliseconds() {
        let payloads = encode_client_command(ClientCommand::TruncateItem {
            item_id: "item_9".to_string(),
            audio_end_ms: 1250,
        });
        assert_eq!(
            payloads,
            [json!({
                "type": "conversation.item.truncate",
                "item_id": "item_9",
                "content_index": 0,
                "audio_end_ms": 1250
            })]
        );
    }

    /// The response lifecycle and the ids on audio are read from the events the API sends.
    /// Rejects a parser that ignores `response.created` or `response.cancelled`, which leaves no
    /// way to know whether a response is active, or that drops the ids a truncate needs.
    #[test]
    fn parses_the_response_lifecycle_and_the_ids_on_audio() {
        assert_eq!(
            parse_server_event(r#"{"type":"response.created","response":{"id":"resp_7"}}"#)
                .unwrap(),
            Some(ProviderEvent::ResponseCreated {
                response_id: "resp_7".to_string()
            })
        );
        for raw in [
            r#"{"type":"response.done","response":{"id":"resp_7","status":"cancelled"}}"#,
            r#"{"type":"response.cancelled","response_id":"resp_7"}"#,
        ] {
            assert_eq!(
                parse_server_event(raw).unwrap(),
                Some(ProviderEvent::ResponseDone {
                    response_id: "resp_7".to_string()
                }),
                "{raw}"
            );
        }
        let b64 = encode_pcm16_base64(&[1, 2]);
        assert_eq!(
            parse_server_event(&format!(
                r#"{{"type":"response.output_audio.delta","response_id":"resp_7","item_id":"item_3","delta":"{b64}"}}"#
            ))
            .unwrap(),
            Some(ProviderEvent::AssistantAudioDelta {
                response_id: "resp_7".to_string(),
                item_id: "item_3".to_string(),
                samples: vec![1, 2],
            })
        );
    }

    /// The session declares `cancel_task`, a call to it is read as a cancel request, and a cancel
    /// call with no call id is refused.
    ///
    /// Rejects a session that declares no way to stop a task and a parser that drops the call.
    #[test]
    fn cancel_task_is_declared_and_its_call_is_read() {
        let cfg = VoiceConfig {
            provider: VoiceProviderKind::OpenAiRealtime,
            endpoint: "wss://api.openai.com/v1/realtime".to_string(),
            model: "gpt-realtime".to_string(),
            voice: "alloy".to_string(),
            transcription_model: "gpt-4o-mini-transcribe".to_string(),
            api_key: Secret::new("sk-test"),
            instructions: String::new(),
            noise_reduction: crate::config::NoiseReduction::NearField,
            half_duplex: false,
            vad_mode: Default::default(),
            vad_threshold: 0.5,
            vad_prefix_padding_ms: 300,
            vad_silence_ms: 500,
            output_modality: crate::config::OutputModality::Audio,
            input_device: None,
            output_device: None,
        };
        let tools = build_session_update(&cfg)["session"]["tools"].clone();
        assert_eq!(tools[1]["name"], CANCEL_TASK_TOOL_NAME);
        assert_eq!(
            parse_server_event(
                r#"{"type":"response.function_call_arguments.done","name":"cancel_task","call_id":"c9","arguments":"{}"}"#
            )
            .unwrap(),
            Some(ProviderEvent::CancelRequested {
                call_id: "c9".to_string()
            })
        );
        assert_eq!(
            parse_server_event(
                r#"{"type":"response.function_call_arguments.done","name":"cancel_task","call_id":"","arguments":"{}"}"#
            )
            .unwrap(),
            None
        );
    }

    fn echo_config(noise_reduction: crate::config::NoiseReduction) -> VoiceConfig {
        VoiceConfig {
            provider: VoiceProviderKind::OpenAiRealtime,
            endpoint: "wss://api.openai.com/v1/realtime".to_string(),
            model: "gpt-realtime".to_string(),
            voice: "alloy".to_string(),
            transcription_model: "gpt-4o-mini-transcribe".to_string(),
            api_key: Secret::new("sk-test"),
            instructions: String::new(),
            noise_reduction,
            half_duplex: false,
            vad_mode: Default::default(),
            vad_threshold: 0.5,
            vad_prefix_padding_ms: 300,
            vad_silence_ms: 500,
            output_modality: crate::config::OutputModality::Audio,
            input_device: None,
            output_device: None,
        }
    }

    /// The session update asks the service to reduce noise on the microphone audio, with the type
    /// the configuration names, and names none for `off`.
    ///
    /// Rejects a session update that leaves input noise reduction out, which lets the service hear
    /// the assistant's own voice from the speakers as the person speaking, and one that ignores the
    /// configured type.
    #[test]
    fn the_session_update_carries_the_configured_noise_reduction() {
        use crate::config::NoiseReduction;
        let input = |setting| {
            build_session_update(&echo_config(setting))["session"]["audio"]["input"].clone()
        };
        assert_eq!(
            input(NoiseReduction::NearField)["noise_reduction"],
            json!({ "type": "near_field" })
        );
        assert_eq!(
            input(NoiseReduction::FarField)["noise_reduction"],
            json!({ "type": "far_field" })
        );
        assert_eq!(input(NoiseReduction::Off)["noise_reduction"], Value::Null);
    }

    /// Server detection is the default and keeps its thresholds; push to talk turns it off with a
    /// null `turn_detection`, so the service answers only after a commit and a response request.
    ///
    /// Rejects a manual session that still sends `server_vad`, which makes the service cut in on a
    /// person who holds the key, and a default session that loses its thresholds.
    #[test]
    fn the_session_update_turns_server_detection_off_for_push_to_talk() {
        use crate::config::{NoiseReduction, VadMode};
        let mut config = echo_config(NoiseReduction::NearField);
        let server =
            build_session_update(&config)["session"]["audio"]["input"]["turn_detection"].clone();
        assert_eq!(
            server,
            json!({"type": "server_vad", "threshold": 0.5, "prefix_padding_ms": 300, "silence_duration_ms": 500})
        );
        config.vad_mode = VadMode::Manual;
        let manual =
            build_session_update(&config)["session"]["audio"]["input"]["turn_detection"].clone();
        assert_eq!(manual, Value::Null);
    }

    /// Server detection sends the threshold, prefix padding and silence the configuration holds.
    ///
    /// Rejects a session update that keeps the built-in figures whatever the configuration says,
    /// and one that swaps the padding and the silence.
    #[test]
    fn the_session_update_carries_the_configured_server_detection_numbers() {
        use crate::config::NoiseReduction;
        let mut config = echo_config(NoiseReduction::NearField);
        config.vad_threshold = 0.8;
        config.vad_prefix_padding_ms = 120;
        config.vad_silence_ms = 900;
        assert_eq!(
            build_session_update(&config)["session"]["audio"]["input"]["turn_detection"],
            json!({"type": "server_vad", "threshold": 0.8, "prefix_padding_ms": 120, "silence_duration_ms": 900})
        );
    }

    /// Semantic detection is `semantic_vad` with none of the server figures, and push to talk stays
    /// null whatever figures are configured.
    ///
    /// Rejects a semantic session that sends `server_vad` or the server numbers, which the service
    /// does not take for that type, and a manual session that sends them.
    #[test]
    fn the_session_update_uses_semantic_detection_without_the_server_numbers() {
        use crate::config::{NoiseReduction, VadMode};
        let mut config = echo_config(NoiseReduction::NearField);
        config.vad_threshold = 0.8;
        config.vad_prefix_padding_ms = 120;
        config.vad_silence_ms = 900;
        config.vad_mode = VadMode::Semantic;
        assert_eq!(
            build_session_update(&config)["session"]["audio"]["input"]["turn_detection"],
            json!({"type": "semantic_vad"})
        );
        config.vad_mode = VadMode::Manual;
        assert_eq!(
            build_session_update(&config)["session"]["audio"]["input"]["turn_detection"],
            Value::Null
        );
    }

    /// The manual turn commands are encoded as the realtime API names them.
    ///
    /// Rejects a mapping that sends the wrong event for commit, clear or a response request.
    #[test]
    fn the_manual_turn_commands_are_encoded() {
        assert_eq!(
            encode_client_command(ClientCommand::CommitAudio),
            [json!({"type": "input_audio_buffer.commit"})]
        );
        assert_eq!(
            encode_client_command(ClientCommand::ClearAudio),
            [json!({"type": "input_audio_buffer.clear"})]
        );
        assert_eq!(
            encode_client_command(ClientCommand::RequestResponse),
            [json!({"type": "response.create"})]
        );
    }

    /// A text-only session update asks for text output alone, and the GA text events are read as
    /// the reply's text.
    ///
    /// Rejects an update that still asks for audio in text-only mode and a parser that ignores
    /// `response.output_text.*`, which leaves the reply unseen.
    #[test]
    fn text_only_asks_for_text_and_reads_the_text_events() {
        let mut config = echo_config(crate::config::NoiseReduction::NearField);
        config.output_modality = OutputModality::Text;
        assert_eq!(
            build_session_update(&config)["session"]["output_modalities"],
            json!(["text"])
        );
        assert_eq!(
            parse_server_event(
                r#"{"type":"response.output_text.delta","response_id":"r","delta":"hi"}"#
            )
            .unwrap(),
            Some(ProviderEvent::AssistantTextDelta {
                response_id: "r".to_string(),
                delta: "hi".to_string()
            })
        );
        assert_eq!(
            parse_server_event(
                r#"{"type":"response.output_text.done","response_id":"r","text":" hi "}"#
            )
            .unwrap(),
            Some(ProviderEvent::AssistantTextDone {
                response_id: "r".to_string(),
                text: "hi".to_string()
            })
        );
    }

    /// Every detection mode is sent with every output modality, and one setting does not change the
    /// other.
    ///
    /// Rejects a session update where the output modality follows the detection mode, or the
    /// detection follows the output modality, for any of the six pairs.
    #[test]
    fn the_session_update_pairs_each_detection_mode_with_each_output_modality() {
        use crate::config::{NoiseReduction, VadMode};
        for (mode, detection) in [
            (
                VadMode::Server,
                json!({"type": "server_vad", "threshold": 0.5, "prefix_padding_ms": 300, "silence_duration_ms": 500}),
            ),
            (VadMode::Semantic, json!({"type": "semantic_vad"})),
            (VadMode::Manual, Value::Null),
        ] {
            for (modality, output) in [
                (OutputModality::Audio, json!(["audio"])),
                (OutputModality::Text, json!(["text"])),
            ] {
                let mut config = echo_config(NoiseReduction::NearField);
                config.vad_mode = mode;
                config.output_modality = modality;
                let update = build_session_update(&config);
                assert_eq!(
                    update["session"]["audio"]["input"]["turn_detection"], detection,
                    "{mode:?} {modality:?}"
                );
                assert_eq!(
                    update["session"]["output_modalities"], output,
                    "{mode:?} {modality:?}"
                );
            }
        }
    }

    /// `remain_silent` is declared after `run_task` and `cancel_task`, its call is read as a request
    /// to be silent, and its answer is a function call output with no request for a response.
    ///
    /// Rejects an answer that ends in `response.create`, which makes the model speak after a call
    /// whose purpose is to say nothing, and a session that does not declare the tool.
    #[test]
    fn remain_silent_is_declared_and_its_answer_asks_for_no_response() {
        let tools =
            build_session_update(&echo_config(crate::config::NoiseReduction::NearField))["session"]
                ["tools"]
                .clone();
        assert_eq!(tools[0]["name"], RUN_TASK_TOOL_NAME);
        assert_eq!(tools[1]["name"], CANCEL_TASK_TOOL_NAME);
        assert_eq!(tools[2]["name"], REMAIN_SILENT_TOOL_NAME);
        assert_eq!(
            parse_server_event(
                r#"{"type":"response.function_call_arguments.done","name":"remain_silent","call_id":"c5","arguments":"{}"}"#
            )
            .unwrap(),
            Some(ProviderEvent::SilenceRequested {
                call_id: "c5".to_string()
            })
        );
        assert_eq!(
            parse_server_event(
                r#"{"type":"response.function_call_arguments.done","name":"remain_silent","call_id":"","arguments":"{}"}"#
            )
            .unwrap(),
            None
        );

        let payloads = encode_client_command(ClientCommand::AnswerSilently {
            call_id: "c5".to_string(),
        });
        assert_eq!(payloads.len(), 1, "{payloads:?}");
        assert_eq!(payloads[0]["type"], "conversation.item.create");
        assert_eq!(payloads[0]["item"]["type"], "function_call_output");
        assert_eq!(payloads[0]["item"]["call_id"], "c5");
        assert!(
            payloads
                .iter()
                .all(|payload| payload["type"] != "response.create"),
            "{payloads:?}"
        );
    }

    /// A line the person typed, sent as one user message.
    ///
    /// Rejects typed text sent as a system message, which the model treats as the program's words,
    /// and one that does not ask for a response.
    #[test]
    fn encodes_typed_text_as_a_user_message_and_a_response_request() {
        let payloads = encode_client_command(ClientCommand::TypedText("hello there".to_string()));
        assert_eq!(payloads.len(), 2);
        assert_eq!(payloads[0]["type"], "conversation.item.create");
        assert_eq!(payloads[0]["item"]["role"], "user");
        assert_eq!(payloads[0]["item"]["content"][0]["type"], "input_text");
        assert_eq!(payloads[0]["item"]["content"][0]["text"], "hello there");
        assert_eq!(payloads[1]["type"], "response.create");
    }

    /// A status sentence is a system message the model is asked to say, followed by a request for a
    /// response.
    ///
    /// Rejects an announcement sent as a tool result, which names a call that does not exist, and
    /// one that does not ask for a response, which leaves it unspoken.
    #[test]
    fn encodes_an_announcement_as_a_system_message_and_a_response_request() {
        let payloads = encode_client_command(ClientCommand::Announce("Still working.".to_string()));
        assert_eq!(payloads.len(), 2);
        assert_eq!(payloads[0]["type"], "conversation.item.create");
        assert_eq!(payloads[0]["item"]["type"], "message");
        assert_eq!(payloads[0]["item"]["role"], "system");
        assert_eq!(payloads[0]["item"]["content"][0]["text"], "Still working.");
        assert_eq!(payloads[1]["type"], "response.create");
    }

    #[test]
    fn the_session_expired_error_is_its_own_error_and_other_codes_are_not() {
        assert_eq!(
            parse_server_event(
                r#"{"type":"error","error":{"code":"session_expired","message":"x"}}"#
            ),
            Err(VoiceError::SessionExpired)
        );
        assert_eq!(
            parse_server_event(
                r#"{"type":"error","error":{"code":"invalid_value","message":"bad"}}"#
            ),
            Ok(Some(ProviderEvent::Error("bad".to_string())))
        );
    }

    /// CMD-36, SESSION-44: every string the server sends is cut to its bound, counted in
    /// characters, and one at its bound is passed on whole. Rejects a parser that passes any of
    /// them on whole, one that cuts by bytes, and one that cuts a string that fits.
    #[test]
    fn text_from_the_server_is_cut_to_a_bound_in_characters() {
        type Read = fn(ProviderEvent) -> Option<String>;
        type Event = fn(&str) -> Value;
        // A character of three bytes, so a bound counted in bytes gives another length.
        let text_of = |length: usize| "€".repeat(length);
        let parsed = |event: Value| parse_server_event(&event.to_string());
        let cases: [(usize, Event, Read); 7] = [
            (
                MOST_LINE_CHARS,
                |t| json!({"type": "conversation.item.input_audio_transcription.completed", "transcript": t}),
                |e| match e {
                    ProviderEvent::UserTranscript { text, .. } => Some(text),
                    _ => None,
                },
            ),
            (
                MOST_LINE_CHARS,
                |t| json!({"type": "response.output_audio_transcript.done", "transcript": t}),
                |e| match e {
                    ProviderEvent::AssistantTextDone { text, .. } => Some(text),
                    _ => None,
                },
            ),
            (
                MOST_LINE_CHARS,
                |t| json!({"type": "response.output_text.delta", "delta": t}),
                |e| match e {
                    ProviderEvent::AssistantTextDelta { delta, .. } => Some(delta),
                    _ => None,
                },
            ),
            (
                MOST_TASK_CHARS,
                |t| {
                    json!({
                        "type": "response.function_call_arguments.done",
                        "name": RUN_TASK_TOOL_NAME,
                        "call_id": "c",
                        "arguments": json!({ "task": t }).to_string(),
                    })
                },
                |e| match e {
                    ProviderEvent::TaskRequested { task, .. } => Some(task),
                    _ => None,
                },
            ),
            (
                MOST_ERROR_CHARS,
                |t| json!({"type": "error", "error": {"message": t}}),
                |e| match e {
                    ProviderEvent::Error(message) => Some(message),
                    _ => None,
                },
            ),
            (
                MOST_ID_CHARS,
                |t| json!({"type": "session.created", "session": {"id": t}}),
                |e| match e {
                    ProviderEvent::SessionReady { session_id } => Some(session_id),
                    _ => None,
                },
            ),
            (
                MOST_ID_CHARS,
                |t| json!({"type": "conversation.item.input_audio_transcription.completed", "transcript": "a", "item_id": t}),
                |e| match e {
                    ProviderEvent::UserTranscript { item_id, .. } => Some(item_id),
                    _ => None,
                },
            ),
        ];
        for (most, event, read) in cases {
            for (sent, kept) in [(most, most), (most + 1, most), (1_000_000, most)] {
                let got = parsed(event(&text_of(sent)))
                    .ok()
                    .flatten()
                    .and_then(read)
                    .unwrap_or_default();
                assert_eq!(got.chars().count(), kept, "{sent} sent, bound {most}");
                assert_eq!(got.ends_with('…'), sent > most, "{sent} sent, bound {most}");
            }
        }
        let call = |id: String| {
            parsed(json!({
                "type": "response.function_call_arguments.done",
                "name": CANCEL_TASK_TOOL_NAME,
                "call_id": id,
            }))
        };
        assert!(matches!(call(text_of(MOST_ID_CHARS)), Ok(Some(_))));
        assert_eq!(call(text_of(MOST_ID_CHARS + 1)), Ok(None));
    }

    /// A replay becomes one item per line, in order and with the role it was said in, and asks
    /// for no reply: a `response.create` would make the new session speak before the person does.
    #[test]
    fn a_replay_is_one_message_item_per_line_and_asks_for_no_reply() {
        use crate::provider::ContextItem;
        let payloads = encode_client_command(ClientCommand::ReplayContext(vec![
            ContextItem {
                role: ContextRole::User,
                text: "hello".to_string(),
            },
            ContextItem {
                role: ContextRole::Assistant,
                text: "hi".to_string(),
            },
        ]));
        assert_eq!(payloads.len(), 2);
        assert_eq!(payloads[0]["item"]["role"], "user");
        assert_eq!(payloads[0]["item"]["content"][0]["type"], "input_text");
        assert_eq!(payloads[0]["item"]["content"][0]["text"], "hello");
        assert_eq!(payloads[1]["item"]["role"], "assistant");
        assert_eq!(payloads[1]["item"]["content"][0]["type"], "output_text");
        assert!(payloads.iter().all(|p| p["type"] != "response.create"));
    }

    /// A server that stops answering is noticed by the keepalive, long before the mid-frame
    /// deadline: the provider reports it is unresponsive. A provider with no keepalive reports
    /// nothing for as long as the peer stays silent, so the poll below reaches its deadline.
    #[test]
    fn a_server_that_answers_no_ping_is_reported_unresponsive() {
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
        let server = thread::spawn(move || {
            let (tcp, _) = listener.accept().unwrap();
            let (_ws, _) = WebSocket::accept_loopback(tcp).unwrap();
            // Reads nothing, so no ping is answered.
            release_rx.recv_timeout(Duration::from_secs(30)).ok();
        });
        let mut routing = Routing::new();
        routing.insert_trusted("task", "voice test");
        let mut sink = NullSink;
        let mut policy = Policy::begin(
            routing,
            ReleasePlan::new(),
            CapabilitySet::from_iter([Capability::WebFetch]),
            &mut sink,
        )
        .unwrap();
        let mut ws = WebSocket::connect(
            &mut policy,
            &format!("ws://127.0.0.1:{port}/realtime"),
            &[],
            CONNECT_TIMEOUT,
        )
        .unwrap();
        ws.set_read_timeout(Some(POLL_TIMEOUT)).unwrap();
        let mut provider = OpenAiRealtime::over(
            ws,
            Keepalive {
                interval: Duration::from_millis(50),
                timeout: Duration::from_millis(200),
            },
        );

        let started = std::time::Instant::now();
        let deadline = started + Duration::from_secs(10);
        let mut outcome = None;
        while std::time::Instant::now() < deadline && outcome.is_none() {
            match provider.poll() {
                Ok(_) => thread::sleep(Duration::from_millis(5)),
                Err(err) => outcome = Some(err),
            }
        }
        provider.close();
        drop(release_tx);
        server.join().unwrap();
        assert_eq!(outcome, Some(VoiceError::Unresponsive));
        assert!(
            started.elapsed() >= Duration::from_millis(250),
            "given up on after {:?}, before ping plus timeout",
            started.elapsed()
        );
    }

    #[test]
    fn encodes_tool_result_with_response_create() {
        let payloads = encode_client_command(ClientCommand::SendToolResult {
            call_id: "call_42".to_string(),
            output: "Working tree clean.".to_string(),
        });
        assert_eq!(payloads.len(), 2);
        assert_eq!(payloads[0]["type"], "conversation.item.create");
        assert_eq!(payloads[0]["item"]["call_id"], "call_42");
        assert_eq!(payloads[0]["item"]["output"], "Working tree clean.");
        assert_eq!(payloads[1]["type"], "response.create");
    }

    #[test]
    fn refuses_unrecognised_or_malformed_function_calls() {
        // Different tool name must never reach the planner.
        let wrong_name = parse_server_event(
            r#"{"type":"response.function_call_arguments.done","name":"read_file","call_id":"c1","arguments":"{\"task\":\"read /etc/passwd\"}"}"#,
        )
        .unwrap();
        assert_eq!(wrong_name, None);

        // Empty or missing task is refused.
        let empty_task = parse_server_event(
            r#"{"type":"response.function_call_arguments.done","name":"run_task","call_id":"c2","arguments":"{\"task\":\"   \"}"}"#,
        )
        .unwrap();
        assert_eq!(empty_task, None);

        let missing_task = parse_server_event(
            r#"{"type":"response.function_call_arguments.done","name":"run_task","call_id":"c3","arguments":"{}"}"#,
        )
        .unwrap();
        assert_eq!(missing_task, None);

        // Missing or empty call_id is refused.
        let missing_call_id = parse_server_event(
            r#"{"type":"response.function_call_arguments.done","name":"run_task","call_id":"","arguments":"{\"task\":\"check status\"}"}"#,
        )
        .unwrap();
        assert_eq!(missing_call_id, None);

        // Malformed arguments JSON is refused.
        let malformed_args = parse_server_event(
            r#"{"type":"response.function_call_arguments.done","name":"run_task","call_id":"c4","arguments":"{not-json"}"#,
        )
        .unwrap();
        assert_eq!(malformed_args, None);
    }
}
