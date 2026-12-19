//! OpenAI Realtime API (`wss://api.openai.com/v1/realtime`) provider implementation.
//!
//! Speaks JSON events over `bravebot_net::websocket::WebSocket` with 24 kHz mono PCM16 audio
//! base64-encoded in `input_audio_buffer.append` and `response.audio.delta` frames.
//! Exposes a single `run_task` tool to the voice model so all actual workspace/tool execution
//! remains in bravebot's existing planner and driver.

use crate::config::{PLAIN_WS_PREFIX, VoiceConfig};
use crate::provider::{ClientCommand, ProviderEvent, VoiceError, VoiceProvider};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use bravebot_core::capability::{Capability, CapabilitySet};
use bravebot_core::event::NullSink;
use bravebot_core::label::Label;
use bravebot_core::policy::{Policy, ReleasePlan, Routing};
use bravebot_core::url::host_of;
use bravebot_net::websocket::{WebSocket, WsMessage};
use bravebot_net::{Egress, EgressError, Request, Zeroizing, names_this_machine};
use serde_json::{Value, json};
use std::time::Duration;

/// Name of the single handoff tool exposed to the voice model.
pub const RUN_TASK_TOOL_NAME: &str = "run_task";

/// Path, on the realtime endpoint's origin, that mints an ephemeral client secret.
pub const CLIENT_SECRETS_PATH: &str = "/v1/realtime/client_secrets";

/// Most bytes of a mint response that are parsed. A client secret reply is a few hundred bytes.
const MOST_MINT_REPLY_BYTES: usize = 16 * 1024;

/// Connection timeout for the initial WebSocket handshake.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);

/// Poll timeout so the session thread can service outgoing audio and shutdown signals promptly.
const POLL_TIMEOUT: Duration = Duration::from_millis(20);

/// OpenAI Realtime WebSocket provider.
pub struct OpenAiRealtime {
    ws: WebSocket,
}

impl OpenAiRealtime {
    /// Mint an ephemeral client secret with the long-lived key, then connect with only the secret.
    ///
    /// The long-lived key goes on one ordinary HTTP request to the endpoint's origin, which
    /// refuses redirects so the key is never re-sent. The WebSocket upgrade request carries the
    /// minted secret and never the key. The secret is carried to the upgrade request and is
    /// refused when absent or empty; nothing here branches on what else the reply says.
    pub fn connect(config: &VoiceConfig) -> Result<Self, VoiceError> {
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

        let secret = mint_client_secret(&mut policy, config)?;
        let url = build_realtime_url(&config.endpoint, &config.model);
        let auth = Zeroizing::new(format!("Bearer {}", secret.as_str()));
        let headers = [("Authorization", auth.as_str())];
        let mut ws = WebSocket::connect(&mut policy, &url, &headers, CONNECT_TIMEOUT)
            .map_err(|err| VoiceError::Connect(err.to_string()))?;
        ws.set_read_timeout(Some(POLL_TIMEOUT))
            .map_err(|err| VoiceError::Connect(err.to_string()))?;

        let update = build_session_update(config);
        ws.send_text(&update.to_string())
            .map_err(|err| VoiceError::Protocol(err.to_string()))?;

        Ok(Self { ws })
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
fn mint_client_secret<S: bravebot_core::event::Sink>(
    policy: &mut Policy<'_, S>,
    config: &VoiceConfig,
) -> Result<Zeroizing<String>, VoiceError> {
    let url = mint_url(&config.endpoint)?;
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
    let response = Egress::new()
        .fetch(policy, request, Label::untrusted_public())
        .map_err(|err| match err {
            // The status and URL only, so a reply body never reaches the screen.
            EgressError::Status { status, .. } => VoiceError::Connect(format!(
                "minting a client secret failed: the endpoint answered HTTP {status}"
            )),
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
    fn send(&mut self, cmd: ClientCommand) -> Result<(), VoiceError> {
        let payloads = encode_client_command(cmd);
        for payload in payloads {
            self.ws
                .send_text(&payload.to_string())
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
        drop(self.ws.send_close());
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
        };
        let Err(err) = OpenAiRealtime::connect(&cfg) else {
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
