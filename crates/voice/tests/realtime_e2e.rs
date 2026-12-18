//! End-to-end integration tests for `bravebot-voice`:
//! 1. Full TCP + RFC 6455 WebSocket round-trip through `OpenAiRealtime` and `VoiceHandle`
//!    (upgrade headers, `session.update`, mic PCM16 upload, assistant audio playback, user and
//!    assistant transcripts, barge-in `response.cancel`, and `run_task` delegation + tool output).
//! 2. Native `CpalAudio::open()` device lifecycle smoke test (runs when audio devices are present).

#![allow(clippy::unwrap_used, reason = "integration tests unwrap fixture setup")]

use bravebot_config::Secret;
use bravebot_net::websocket::{WebSocket, WsMessage};
use bravebot_voice::audio::{AudioIO, CpalAudio, NullAudio};
use bravebot_voice::config::{VoiceConfig, VoiceProviderKind};
use bravebot_voice::openai::{
    OpenAiRealtime, RUN_TASK_TOOL_NAME, decode_pcm16_base64, encode_pcm16_base64,
};
use bravebot_voice::session::{VoiceEvent, VoiceHandle, VoiceState};
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

/// Shared handle to inspect audio played and inject mic samples while `VoiceHandle` owns the audio.
struct SharedAudio {
    mic_queue: Arc<Mutex<VecDeque<i16>>>,
    played: Arc<Mutex<Vec<i16>>>,
    clears: Arc<Mutex<usize>>,
}

impl AudioIO for SharedAudio {
    fn drain_mic(&mut self, out: &mut Vec<i16>) {
        let mut q = self.mic_queue.lock().unwrap();
        out.extend(q.drain(..));
    }

    fn queue_playback(&mut self, samples: &[i16]) {
        self.played.lock().unwrap().extend_from_slice(samples);
    }

    fn clear_playback(&mut self) {
        *self.clears.lock().unwrap() += 1;
    }

    fn set_muted(&mut self, muted: bool) {
        if muted {
            self.mic_queue.lock().unwrap().clear();
        }
    }
}

fn wait_for_event<F>(handle: &VoiceHandle, mut pred: F) -> Vec<VoiceEvent>
where
    F: FnMut(&VoiceEvent) -> bool,
{
    let mut seen = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if let Some(ev) = handle.try_recv() {
            let matched = pred(&ev);
            seen.push(ev);
            if matched {
                return seen;
            }
        } else {
            thread::sleep(Duration::from_millis(5));
        }
    }
    seen
}

#[test]
fn openai_realtime_full_websocket_e2e_roundtrip() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();

    let server_received = Arc::new(Mutex::new(Vec::<Value>::new()));
    let server_headers = Arc::new(Mutex::new(Vec::<(String, String)>::new()));
    let recv_clone = Arc::clone(&server_received);
    let headers_clone = Arc::clone(&server_headers);

    let assistant_pcm = vec![500_i16, -500, 1200, -1200];
    let assistant_b64 = encode_pcm16_base64(&assistant_pcm);

    let server = thread::spawn(move || {
        let (tcp, _) = listener.accept().unwrap();
        let (mut ws, headers) = WebSocket::accept_loopback(tcp).unwrap();
        *headers_clone.lock().unwrap() = headers;
        ws.set_read_timeout(Some(Duration::from_secs(5))).unwrap();

        // 1. Receive initial session.update from OpenAiRealtime::connect.
        let Some(WsMessage::Text(first)) = ws.read().unwrap() else {
            panic!("expected session.update text frame");
        };
        recv_clone
            .lock()
            .unwrap()
            .push(serde_json::from_str(&first).unwrap());

        // 2. Send session.created.
        ws.send_text(
            json!({
                "type": "session.created",
                "session": { "id": "sess_e2e_1" }
            })
            .to_string(),
        )
        .unwrap();

        // 3. Receive mic audio appended by VoiceHandle.
        let Some(WsMessage::Text(audio_msg)) = ws.read().unwrap() else {
            panic!("expected input_audio_buffer.append frame");
        };
        recv_clone
            .lock()
            .unwrap()
            .push(serde_json::from_str(&audio_msg).unwrap());

        // 4. Send user transcript + assistant audio + barge-in + delegated run_task call.
        ws.send_text(
            json!({
                "type": "conversation.item.input_audio_transcription.completed",
                "item_id": "item_1",
                "transcript": "check the workspace status"
            })
            .to_string(),
        )
        .unwrap();
        ws.send_text(
            json!({
                "type": "response.output_audio.delta",
                "delta": assistant_b64
            })
            .to_string(),
        )
        .unwrap();
        ws.send_text(
            json!({
                "type": "response.output_audio_transcript.done",
                "response_id": "resp_1",
                "transcript": "On it, running the workspace check now."
            })
            .to_string(),
        )
        .unwrap();
        // Trigger barge-in while assistant is speaking.
        ws.send_text(json!({ "type": "input_audio_buffer.speech_started" }).to_string())
            .unwrap();
        // Request delegated task via run_task.
        ws.send_text(
            json!({
                "type": "response.function_call_arguments.done",
                "name": RUN_TASK_TOOL_NAME,
                "call_id": "call_e2e_7",
                "arguments": "{\"task\":\"check git status\"}"
            })
            .to_string(),
        )
        .unwrap();

        // 5. Read response.cancel (from barge-in), function_call_output, and response.create.
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            match ws.read() {
                Ok(Some(WsMessage::Text(text))) => {
                    let val: Value = serde_json::from_str(&text).unwrap();
                    let is_resp_create = val["type"] == "response.create";
                    recv_clone.lock().unwrap().push(val);
                    if is_resp_create {
                        break;
                    }
                }
                Ok(Some(WsMessage::Close)) => break,
                Ok(_) => {}
                Err(_) => break,
            }
        }
    });

    let config = VoiceConfig {
        provider: VoiceProviderKind::OpenAiRealtime,
        endpoint: format!("ws://127.0.0.1:{port}/realtime"),
        model: "gpt-realtime".to_string(),
        voice: "alloy".to_string(),
        transcription_model: "gpt-4o-mini-transcribe".to_string(),
        api_key: Secret::new("sk-e2e-test-key"),
        instructions: "delegate tools".to_string(),
    };

    let provider = OpenAiRealtime::connect(&config).unwrap();
    let mic_samples = vec![111_i16, -222, 333, -444];
    let mic_queue = Arc::new(Mutex::new(VecDeque::from(mic_samples.clone())));
    let played = Arc::new(Mutex::new(Vec::new()));
    let clears = Arc::new(Mutex::new(0));

    let audio = SharedAudio {
        mic_queue: Arc::clone(&mic_queue),
        played: Arc::clone(&played),
        clears: Arc::clone(&clears),
    };

    let mut handle = VoiceHandle::start_with(
        Box::new(provider),
        Box::new(audio),
        config.model.clone(),
        config.voice.clone(),
    );

    let events = wait_for_event(&handle, |e| matches!(e, VoiceEvent::RunTask { .. }));
    assert!(events.contains(&VoiceEvent::StateChanged(VoiceState::Listening)));
    assert!(events.contains(&VoiceEvent::UserSaid(
        "check the workspace status".to_string()
    )));
    assert!(events.contains(&VoiceEvent::AssistantSaid(
        "On it, running the workspace check now.".to_string()
    )));
    assert!(events.contains(&VoiceEvent::RunTask {
        call_id: "call_e2e_7".to_string(),
        task: "check git status".to_string(),
    }));
    assert_eq!(*played.lock().unwrap(), assistant_pcm);
    assert!(*clears.lock().unwrap() >= 1);

    handle.complete_task("call_e2e_7".to_string(), "Branch is clean.".to_string());
    server.join().unwrap();
    handle.stop();

    // Verify upgrade headers.
    let headers = server_headers.lock().unwrap();
    assert!(
        headers
            .iter()
            .any(|(k, v)| k == "authorization" && v == "Bearer sk-e2e-test-key")
    );
    assert!(
        headers
            .iter()
            .any(|(k, v)| k == "openai-beta" && v == "realtime=v1")
    );

    // Verify all frames received by the server over the wire.
    let msgs = server_received.lock().unwrap();
    assert_eq!(msgs[0]["type"], "session.update");
    assert_eq!(msgs[0]["session"]["tools"][0]["name"], RUN_TASK_TOOL_NAME);

    let append = msgs
        .iter()
        .find(|m| m["type"] == "input_audio_buffer.append")
        .expect("server should receive mic audio append");
    let decoded_mic = decode_pcm16_base64(append["audio"].as_str().unwrap()).unwrap();
    assert_eq!(decoded_mic, mic_samples);

    assert!(msgs.iter().any(|m| m["type"] == "response.cancel"));
    assert!(msgs.iter().any(|m| {
        m["type"] == "conversation.item.create"
            && m["item"]["type"] == "function_call_output"
            && m["item"]["call_id"] == "call_e2e_7"
            && m["item"]["output"] == "Branch is clean."
    }));
    assert!(msgs.iter().any(|m| m["type"] == "response.create"));
}

#[test]
fn cpal_audio_smoke_or_graceful_no_device() {
    match CpalAudio::open() {
        Ok(mut audio) => {
            let mut captured = Vec::new();
            audio.drain_mic(&mut captured);
            audio.queue_playback(&[0_i16; 240]);
            audio.set_muted(true);
            audio.clear_playback();
            drop(audio);
        }
        Err(err) => {
            // Headless CI machines without audio hardware return a clean AudioError.
            let msg = err.to_string();
            assert!(!msg.is_empty());
        }
    }
    // NullAudio is always available as the headless fallback.
    let mut null = NullAudio::default();
    null.queue_playback(&[1, 2, 3]);
    assert_eq!(null.played, vec![1, 2, 3]);
}
