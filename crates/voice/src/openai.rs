//! OpenAI Realtime API (`wss://api.openai.com/v1/realtime`) provider implementation.
//!
//! Speaks JSON events over `bravebot_net::websocket::WebSocket` with 24 kHz mono PCM16 audio
//! base64-encoded in `input_audio_buffer.append` and `response.audio.delta` frames.
//! Exposes a single `run_task` tool to the voice model so all actual workspace/tool execution
//! remains in bravebot's existing planner and driver.

use crate::config::VoiceConfig;
use crate::provider::{ClientCommand, ProviderEvent, VoiceError, VoiceProvider};
use crate::queue::{Lane, PushError, Queue};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use bravebot_core::capability::{Capability, CapabilitySet};
use bravebot_core::event::NullSink;
use bravebot_core::policy::{Policy, ReleasePlan, Routing};
use bravebot_net::websocket::{WebSocket, WsMessage, WsReader, WsWriter};
use serde_json::{Value, json};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

/// Name of the single handoff tool exposed to the voice model.
pub const RUN_TASK_TOOL_NAME: &str = "run_task";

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

impl Lane for ClientCommand {
    fn droppable(&self) -> bool {
        matches!(self, Self::SendAudio(_))
    }

    /// A barge-in cancel is sent before microphone audio that a slow network has not taken yet.
    fn urgent(&self) -> bool {
        matches!(self, Self::CancelResponse)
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
                ProviderEvent::AssistantAudioDelta(_) | ProviderEvent::AssistantTextDelta { .. }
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
    /// Connect to the OpenAI Realtime API and send the initial `session.update` configuration.
    pub fn connect(config: &VoiceConfig) -> Result<Self, VoiceError> {
        let url = build_realtime_url(&config.endpoint, &config.model);
        let auth = format!("Bearer {}", config.api_key.expose());
        let headers = [("Authorization", auth.as_str())];
        let mut routing = Routing::new();
        routing.insert_trusted("task", "voice realtime session");
        let mut sink = NullSink;
        let mut policy = Policy::begin(
            routing,
            ReleasePlan::new(),
            CapabilitySet::from_iter([Capability::WebFetch]),
            &mut sink,
        )
        .map_err(|err| VoiceError::Connect(err.to_string()))?;
        let mut ws = WebSocket::connect(&mut policy, &url, &headers, CONNECT_TIMEOUT)
            .map_err(|err| VoiceError::Connect(err.to_string()))?;
        ws.set_read_timeout(Some(POLL_TIMEOUT))
            .map_err(|err| VoiceError::Connect(err.to_string()))?;

        let update = build_session_update(config);
        ws.send_text(&update.to_string())
            .map_err(|err| VoiceError::Protocol(err.to_string()))?;

        Ok(Self::over(ws))
    }

    /// Run the reader and writer threads for an open connection.
    fn over(ws: WebSocket) -> Self {
        let (reader, writer) = ws.split();
        let outgoing = Arc::new(Queue::new(OUTGOING_BOUND));
        let incoming = Arc::new(Queue::new(INCOMING_BOUND));
        {
            let (incoming, writer) = (Arc::clone(&incoming), writer.clone());
            thread::spawn(move || read_loop(reader, &incoming, &writer));
        }
        {
            let (outgoing, incoming) = (Arc::clone(&outgoing), Arc::clone(&incoming));
            thread::spawn(move || write_loop(&outgoing, &incoming, &writer));
        }
        Self { outgoing, incoming }
    }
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
fn closed_error(writer: &WsWriter) -> VoiceError {
    writer.failure().map_or(VoiceError::Closed, |err| {
        VoiceError::Protocol(err.to_string())
    })
}

fn read_loop(mut reader: WsReader, incoming: &Queue<Incoming>, writer: &WsWriter) {
    while !incoming.is_closed() {
        match reader.read() {
            Ok(None) => {}
            Ok(Some(WsMessage::Close)) => {
                fail(incoming, writer, closed_error(writer));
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
            Err(err) => {
                fail(incoming, writer, VoiceError::Protocol(err.to_string()));
                return;
            }
        }
    }
}

fn write_loop(outgoing: &Queue<ClientCommand>, incoming: &Queue<Incoming>, writer: &WsWriter) {
    loop {
        // Answers to pings are written here, so the reader thread never waits on the network.
        writer.flush_pong();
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
                    fail(incoming, writer, VoiceError::Protocol(err.to_string()));
                }
                return;
            }
        }
    }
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

/// Build the `session.update` payload configuring audio, VAD, transcription, and `run_task`.
pub fn build_session_update(config: &VoiceConfig) -> Value {
    json!({
        "type": "session.update",
        "session": {
            "type": "realtime",
            "output_modalities": ["audio"],
            "instructions": config.instructions,
            "audio": {
                "input": {
                    "format": { "type": "audio/pcm", "rate": 24000 },
                    "transcription": {
                        "model": config.transcription_model
                    },
                    "turn_detection": {
                        "type": "server_vad",
                        "threshold": 0.5,
                        "prefix_padding_ms": 300,
                        "silence_duration_ms": 500
                    }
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
    }
}

fn field_str<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or("")
}

fn parse_function_call_done(value: &Value) -> Option<ProviderEvent> {
    if field_str(value, "name") != RUN_TASK_TOOL_NAME {
        return None;
    }
    let call_id = field_str(value, "call_id").to_string();
    let args_raw = value
        .get("arguments")
        .and_then(Value::as_str)
        .unwrap_or("{}");
    let args: Value = serde_json::from_str(args_raw).unwrap_or(Value::Null);
    let task = field_str(&args, "task").trim().to_string();
    if call_id.is_empty() || task.is_empty() {
        return None;
    }
    Some(ProviderEvent::TaskRequested { call_id, task })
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
                .unwrap_or("")
                .to_string();
            Ok(Some(ProviderEvent::SessionReady { session_id }))
        }
        "input_audio_buffer.speech_started" => Ok(Some(ProviderEvent::UserSpeechStarted)),
        "input_audio_buffer.speech_stopped" => Ok(Some(ProviderEvent::UserSpeechStopped)),
        "conversation.item.input_audio_transcription.completed" => {
            let text = field_str(&value, "transcript").trim().to_string();
            if text.is_empty() {
                Ok(None)
            } else {
                Ok(Some(ProviderEvent::UserTranscript {
                    item_id: field_str(&value, "item_id").to_string(),
                    text,
                }))
            }
        }
        "response.audio_transcript.delta" | "response.output_audio_transcript.delta" => {
            let delta = field_str(&value, "delta").to_string();
            if delta.is_empty() {
                Ok(None)
            } else {
                Ok(Some(ProviderEvent::AssistantTextDelta {
                    response_id: field_str(&value, "response_id").to_string(),
                    delta,
                }))
            }
        }
        "response.audio_transcript.done" | "response.output_audio_transcript.done" => {
            let text = field_str(&value, "transcript").trim().to_string();
            if text.is_empty() {
                Ok(None)
            } else {
                Ok(Some(ProviderEvent::AssistantTextDone {
                    response_id: field_str(&value, "response_id").to_string(),
                    text,
                }))
            }
        }
        "response.audio.delta" | "response.output_audio.delta" => {
            let Some(b64) = value.get("delta").and_then(Value::as_str) else {
                return Ok(None);
            };
            let samples = decode_pcm16_base64(b64)?;
            Ok((!samples.is_empty()).then_some(ProviderEvent::AssistantAudioDelta(samples)))
        }
        "response.audio.done" | "response.output_audio.done" => {
            Ok(Some(ProviderEvent::AssistantAudioDone))
        }
        "response.function_call_arguments.done" => Ok(parse_function_call_done(&value)),
        "response.done" => Ok(Some(ProviderEvent::ResponseDone)),
        "error" => {
            let message = value
                .pointer("/error/message")
                .and_then(Value::as_str)
                .unwrap_or("unknown realtime API error")
                .to_string();
            Ok(Some(ProviderEvent::Error(message)))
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
            Some(ProviderEvent::AssistantAudioDelta(vec![10, -20, 30]))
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
        let mut provider = OpenAiRealtime::over(ws);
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
            matches!(&outcome, Some(VoiceError::Protocol(msg)) if msg.contains("timed out")),
            "expected the write timeout, got {outcome:?}"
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
