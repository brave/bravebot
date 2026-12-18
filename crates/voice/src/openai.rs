//! OpenAI Realtime API (`wss://api.openai.com/v1/realtime`) provider implementation.
//!
//! Speaks JSON events over `bravebot_net::websocket::WebSocket` with 24 kHz mono PCM16 audio
//! base64-encoded in `input_audio_buffer.append` and `response.audio.delta` frames.
//! Exposes a single `run_task` tool to the voice model so all actual workspace/tool execution
//! remains in bravebot's existing planner and driver.

use crate::config::VoiceConfig;
use crate::provider::{ClientCommand, ProviderEvent, VoiceError, VoiceProvider};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use bravebot_core::capability::{Capability, CapabilitySet};
use bravebot_core::event::NullSink;
use bravebot_core::policy::{Policy, ReleasePlan, Routing};
use bravebot_net::websocket::{WebSocket, WsMessage};
use serde_json::{Value, json};
use std::time::Duration;

/// Name of the single handoff tool exposed to the voice model.
pub const RUN_TASK_TOOL_NAME: &str = "run_task";

/// Connection timeout for the initial WebSocket handshake.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);

/// Poll timeout so the session thread can service outgoing audio and shutdown signals promptly.
const POLL_TIMEOUT: Duration = Duration::from_millis(20);

/// OpenAI Realtime WebSocket provider.
pub struct OpenAiRealtime {
    ws: WebSocket,
}

impl OpenAiRealtime {
    /// Connect to the OpenAI Realtime API and send the initial `session.update` configuration.
    pub fn connect(config: &VoiceConfig) -> Result<Self, VoiceError> {
        let url = build_realtime_url(&config.endpoint, &config.model);
        let auth = format!("Bearer {}", config.api_key.expose());
        let headers = [
            ("Authorization", auth.as_str()),
            ("OpenAI-Beta", "realtime=v1"),
        ];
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
        ws.send_text(update.to_string())
            .map_err(|err| VoiceError::Protocol(err.to_string()))?;

        Ok(Self { ws })
    }
}

impl VoiceProvider for OpenAiRealtime {
    fn send(&mut self, cmd: ClientCommand) -> Result<(), VoiceError> {
        let payloads = encode_client_command(cmd);
        for payload in payloads {
            self.ws
                .send_text(payload.to_string())
                .map_err(|err| VoiceError::Protocol(err.to_string()))?;
        }
        Ok(())
    }

    fn poll(&mut self) -> Result<Option<ProviderEvent>, VoiceError> {
        loop {
            match self.ws.read() {
                Ok(None) => return Ok(None),
                Ok(Some(WsMessage::Close)) => return Err(VoiceError::Closed),
                Ok(Some(WsMessage::Binary(_))) => {
                    // OpenAI Realtime uses JSON text frames.
                }
                Ok(Some(WsMessage::Text(text))) => {
                    if let Some(event) = parse_server_event(&text)? {
                        return Ok(Some(event));
                    }
                }
                Err(err) => return Err(VoiceError::Protocol(err.to_string())),
            }
        }
    }

    fn close(&mut self) {
        let _ = self.ws.send_close();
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
            "modalities": ["text", "audio"],
            "instructions": config.instructions,
            "voice": config.voice,
            "input_audio_format": "pcm16",
            "output_audio_format": "pcm16",
            "input_audio_transcription": {
                "model": config.transcription_model
            },
            "turn_detection": {
                "type": "server_vad",
                "threshold": 0.5,
                "prefix_padding_ms": 300,
                "silence_duration_ms": 500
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
            let item_id = value
                .get("item_id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let text = value
                .get("transcript")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            if text.is_empty() {
                Ok(None)
            } else {
                Ok(Some(ProviderEvent::UserTranscript { item_id, text }))
            }
        }
        "response.audio_transcript.delta" | "response.output_audio_transcript.delta" => {
            let response_id = value
                .get("response_id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let delta = value
                .get("delta")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            if delta.is_empty() {
                Ok(None)
            } else {
                Ok(Some(ProviderEvent::AssistantTextDelta {
                    response_id,
                    delta,
                }))
            }
        }
        "response.audio_transcript.done" | "response.output_audio_transcript.done" => {
            let response_id = value
                .get("response_id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let text = value
                .get("transcript")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            if text.is_empty() {
                Ok(None)
            } else {
                Ok(Some(ProviderEvent::AssistantTextDone { response_id, text }))
            }
        }
        "response.audio.delta" | "response.output_audio.delta" => {
            let Some(b64) = value.get("delta").and_then(Value::as_str) else {
                return Ok(None);
            };
            let samples = decode_pcm16_base64(b64)?;
            if samples.is_empty() {
                Ok(None)
            } else {
                Ok(Some(ProviderEvent::AssistantAudioDelta(samples)))
            }
        }
        "response.audio.done" | "response.output_audio.done" => {
            Ok(Some(ProviderEvent::AssistantAudioDone))
        }
        "response.function_call_arguments.done" => {
            let name = value.get("name").and_then(Value::as_str).unwrap_or("");
            if name != RUN_TASK_TOOL_NAME {
                return Ok(None);
            }
            let call_id = value
                .get("call_id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let args_raw = value
                .get("arguments")
                .and_then(Value::as_str)
                .unwrap_or("{}");
            let args: Value = serde_json::from_str(args_raw).unwrap_or(Value::Null);
            let task = args
                .get("task")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            if call_id.is_empty() || task.is_empty() {
                return Ok(None);
            }
            Ok(Some(ProviderEvent::TaskRequested { call_id, task }))
        }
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
        assert_eq!(payload["session"]["input_audio_format"], "pcm16");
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
