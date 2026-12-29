//! End-to-end integration tests for `bravebot-voice`:
//! 1. Full TCP + RFC 6455 WebSocket round-trip through `OpenAiRealtime` and `VoiceHandle`
//!    (upgrade headers, `session.update`, mic PCM16 upload, assistant audio playback, user and
//!    assistant transcripts, barge-in `response.cancel`, and `run_task` delegation + tool output).
//! 2. Native audio: `NativeAudio::open()` against the real default devices (an ignored test, since it
//!    opens the microphone), and the headless `NullAudio` and error text (always run).

#![allow(clippy::unwrap_used, reason = "integration tests unwrap fixture setup")]

use bravebot_config::Secret;
use bravebot_core::event::{Event, NullSink, RecordingSink};
use bravebot_core::permissions::{Anchors, Permissions};
use bravebot_net::websocket::{WebSocket, WsMessage};
use bravebot_voice::audio::{AudioError, AudioIO, NativeAudio, NullAudio, SAMPLE_RATE};
use bravebot_voice::config::{VoiceConfig, VoiceProviderKind};
use bravebot_voice::openai::{
    OpenAiRealtime, RUN_TASK_TOOL_NAME, decode_pcm16_base64, encode_pcm16_base64,
};
use bravebot_voice::session::{Backoff, VoiceEvent, VoiceHandle, VoiceState};
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::io::{Read, Write};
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

    /// This speaker plays what it is given at once, so nothing is ever pending.
    fn pending_playback(&self) -> usize {
        0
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

fn read_text_frame(ws: &mut WebSocket) -> Value {
    let msg = ws.read().unwrap();
    assert!(matches!(msg, Some(WsMessage::Text(_))));
    let Some(WsMessage::Text(text)) = msg else {
        unreachable!()
    };
    serde_json::from_str(&text).unwrap()
}

/// What the mock mint endpoint saw: the request line, the headers (names lowercased), the body.
#[derive(Default)]
struct MintRequest {
    request_line: String,
    headers: Vec<(String, String)>,
    body: String,
}

/// Accept one connection on `listener`, or panic with a message if none comes within five seconds,
/// so a client that failed before it dialed fails its test and does not leave the server's thread
/// blocked in `accept` for whoever joins it.
fn accept_within_deadline(listener: &TcpListener) -> std::net::TcpStream {
    listener.set_nonblocking(true).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match listener.accept() {
            Ok((tcp, _)) => {
                listener.set_nonblocking(false).unwrap();
                tcp.set_nonblocking(false).unwrap();
                return tcp;
            }
            Err(err) => {
                assert_eq!(
                    err.kind(),
                    std::io::ErrorKind::WouldBlock,
                    "accept failed: {err}"
                );
                assert!(
                    Instant::now() < deadline,
                    "no connection reached the stand-in server: the client failed before it dialed"
                );
                thread::sleep(Duration::from_millis(5));
            }
        }
    }
}

/// Serve one plain HTTP `POST` on `listener` and answer it with `reply` as JSON.
fn serve_mint(listener: &TcpListener, reply: &str, seen: &Mutex<MintRequest>) {
    let mut tcp = accept_within_deadline(listener);
    tcp.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let mut raw = Vec::new();
    let mut byte = [0_u8; 1];
    while !raw.ends_with(b"\r\n\r\n") {
        tcp.read_exact(&mut byte).unwrap();
        raw.push(byte[0]);
    }
    let head = String::from_utf8(raw).unwrap();
    let mut lines = head.split("\r\n");
    let request_line = lines.next().unwrap().to_string();
    let headers: Vec<(String, String)> = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string()))
        .collect();
    let length: usize = headers
        .iter()
        .find(|(k, _)| k == "content-length")
        .map_or(0, |(_, v)| v.parse().unwrap());
    let mut body = vec![0_u8; length];
    tcp.read_exact(&mut body).unwrap();
    *seen.lock().unwrap() = MintRequest {
        request_line,
        headers,
        body: String::from_utf8(body).unwrap(),
    };
    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
        reply.len()
    );
    tcp.write_all(response.as_bytes()).unwrap();
    tcp.flush().unwrap();
}

fn run_mock_realtime_server(
    listener: &TcpListener,
    assistant_b64: &str,
    recv_clone: &Arc<Mutex<Vec<Value>>>,
    headers_clone: &Arc<Mutex<Vec<(String, String)>>>,
    mint_clone: &Arc<Mutex<MintRequest>>,
) {
    // 0. The mint request, a plain HTTP POST on its own connection.
    serve_mint(listener, r#"{"value":"ek_test_secret"}"#, mint_clone);

    let (tcp, _) = listener.accept().unwrap();
    let (mut ws, headers) = WebSocket::accept_loopback(tcp).unwrap();
    *headers_clone.lock().unwrap() = headers;
    ws.set_read_timeout(Some(Duration::from_secs(5))).unwrap();

    // 1. Receive initial session.update from OpenAiRealtime::connect.
    recv_clone.lock().unwrap().push(read_text_frame(&mut ws));

    // 2. Send session.created.
    ws.send_text(
        &json!({
            "type": "session.created",
            "session": { "id": "sess_e2e_1" }
        })
        .to_string(),
    )
    .unwrap();

    // 3. Receive mic audio appended by VoiceHandle.
    recv_clone.lock().unwrap().push(read_text_frame(&mut ws));

    // 4. Send user transcript + assistant audio + barge-in + delegated run_task call.
    ws.send_text(
        &json!({
            "type": "conversation.item.input_audio_transcription.completed",
            "item_id": "item_1",
            "transcript": "check the workspace status"
        })
        .to_string(),
    )
    .unwrap();
    ws.send_text(
        &json!({
            "type": "response.created",
            "response": { "id": "resp_1" }
        })
        .to_string(),
    )
    .unwrap();
    ws.send_text(
        &json!({
            "type": "response.output_audio.delta",
            "response_id": "resp_1",
            "item_id": "item_audio_1",
            "delta": assistant_b64
        })
        .to_string(),
    )
    .unwrap();
    ws.send_text(
        &json!({
            "type": "response.output_audio_transcript.done",
            "response_id": "resp_1",
            "transcript": "On it, running the workspace check now."
        })
        .to_string(),
    )
    .unwrap();
    // Trigger barge-in while assistant is speaking.
    ws.send_text(&json!({ "type": "input_audio_buffer.speech_started" }).to_string())
        .unwrap();
    // Request delegated task via run_task.
    ws.send_text(
        &json!({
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
            Ok(Some(WsMessage::Close(_))) | Err(_) => break,
            Ok(_) => {}
        }
    }
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one test of the whole round trip, with its setup and every wire-level assertion"
)]
fn openai_realtime_full_websocket_e2e_roundtrip() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();

    let server_received = Arc::new(Mutex::new(Vec::<Value>::new()));
    let server_headers = Arc::new(Mutex::new(Vec::<(String, String)>::new()));
    let recv_clone = Arc::clone(&server_received);
    let headers_clone = Arc::clone(&server_headers);
    let server_mint = Arc::new(Mutex::new(MintRequest::default()));
    let mint_clone = Arc::clone(&server_mint);

    let assistant_pcm = vec![500_i16, -500, 1200, -1200];
    let assistant_b64 = encode_pcm16_base64(&assistant_pcm);
    let server = thread::spawn(move || {
        run_mock_realtime_server(
            &listener,
            &assistant_b64,
            &recv_clone,
            &headers_clone,
            &mint_clone,
        );
    });

    let config = VoiceConfig {
        provider: VoiceProviderKind::OpenAiRealtime,
        endpoint: format!("ws://127.0.0.1:{port}/realtime"),
        model: "gpt-realtime".to_string(),
        voice: "alloy".to_string(),
        transcription_model: "gpt-4o-mini-transcribe".to_string(),
        api_key: Secret::new("sk-e2e-test-key"),
        instructions: "delegate tools".to_string(),
        noise_reduction: bravebot_voice::config::NoiseReduction::NearField,
        half_duplex: false,
        vad_mode: Default::default(),
        vad_threshold: 0.5,
        vad_prefix_padding_ms: 300,
        vad_silence_ms: 500,
        output_modality: bravebot_voice::config::OutputModality::Audio,
        input_device: None,
        output_device: None,
    };

    let provider =
        OpenAiRealtime::connect(&config, &Permissions::default(), &mut NullSink).unwrap();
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
    assert!(events.iter().any(|e| matches!(
        e,
        VoiceEvent::UserSaid { text, .. } if text == "check the workspace status"
    )));
    assert!(events.iter().any(|e| matches!(
        e,
        VoiceEvent::AssistantSaid { text, .. } if text == "On it, running the workspace check now."
    )));
    // The task carries the tail of the conversation as the session heard it: the person's words
    // as transcribed, so the planner is not left with the voice model's paraphrase alone.
    let requested = events.iter().find_map(|e| match e {
        VoiceEvent::RunTask {
            call_id,
            task,
            said,
            said_cut,
        } => Some((call_id.clone(), task.clone(), said.clone(), *said_cut)),
        _ => None,
    });
    let (call_id, task, said, said_cut) = requested.unwrap();
    assert_eq!(call_id, "call_e2e_7");
    assert_eq!(task, "check git status");
    assert!(!said_cut);
    assert!(
        said.iter()
            .any(|line| line.by_person && line.text == "check the workspace status"),
        "the person's words were not handed over: {said:?}"
    );
    assert_eq!(*played.lock().unwrap(), assistant_pcm);
    assert!(*clears.lock().unwrap() >= 1);

    handle.complete_task("call_e2e_7".to_string(), "Branch is clean.".to_string());
    server.join().unwrap();
    handle.stop();

    // The long-lived key went on the mint request, and only there.
    let mint = server_mint.lock().unwrap();
    assert_eq!(
        mint.request_line,
        "POST /v1/realtime/client_secrets HTTP/1.1"
    );
    assert!(
        mint.headers
            .iter()
            .any(|(k, v)| k == "authorization" && v == "Bearer sk-e2e-test-key")
    );
    let mint_body: Value = serde_json::from_str(&mint.body).unwrap();
    assert_eq!(mint_body["session"]["type"], "realtime");
    assert_eq!(mint_body["session"]["model"], "gpt-realtime");

    // The upgrade request carried the minted secret and nothing of the long-lived key.
    let headers = server_headers.lock().unwrap();
    assert!(
        headers
            .iter()
            .any(|(k, v)| k == "authorization" && v == "Bearer ek_test_secret")
    );
    assert!(
        headers
            .iter()
            .all(|(k, v)| !k.contains("sk-e2e-test-key") && !v.contains("sk-e2e-test-key")),
        "the long-lived key reached the WebSocket upgrade request: {headers:?}"
    );
    assert!(!headers.iter().any(|(k, _)| k == "openai-beta"));

    // Verify all frames received by the server over the wire.
    let msgs = server_received.lock().unwrap();
    assert_eq!(msgs[0]["type"], "session.update");
    assert_eq!(msgs[0]["session"]["tools"][0]["name"], RUN_TASK_TOOL_NAME);

    let append = msgs
        .iter()
        .find(|m| m["type"] == "input_audio_buffer.append")
        .unwrap();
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

/// A peer that accepts the connection, sends `script` after `delay`, and never reads anything the
/// client writes. Returns the endpoint and a sender whose drop releases the server.
fn start_peer_that_never_reads(
    delay: Duration,
    script: Vec<Value>,
) -> (String, std::sync::mpsc::Sender<()>, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
    let server = thread::spawn(move || {
        serve_mint(
            &listener,
            r#"{"value":"ek_test_secret"}"#,
            &Mutex::new(MintRequest::default()),
        );
        let (tcp, _) = listener.accept().unwrap();
        let (mut ws, _) = WebSocket::accept_loopback(tcp).unwrap();
        thread::sleep(delay);
        for frame in script {
            if ws.send_text(&frame.to_string()).is_err() {
                return;
            }
        }
        // Hold the connection open, reading nothing, until the test is done.
        release_rx.recv_timeout(Duration::from_secs(30)).ok();
    });
    (
        format!("ws://127.0.0.1:{port}/realtime"),
        release_tx,
        server,
    )
}

/// A session whose rules deny `WebFetch` refuses the voice connection, and nothing is dialed: the
/// listener never sees the mint request. The regression it rejects is a connection built on its
/// own policy, which ignores the session's rules.
#[test]
#[expect(clippy::panic, reason = "a test fails by panicking")]
fn a_session_that_denies_web_fetch_refuses_the_voice_connection_before_anything_is_dialed() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    listener.set_nonblocking(true).unwrap();
    let (denying, rejected) =
        Permissions::parse(&["WebFetch".to_string()], &[], &[], &Anchors::none());
    assert!(rejected.is_empty(), "{rejected:?}");
    let mut sink = RecordingSink::new();
    let Err(err) = OpenAiRealtime::connect(
        &config_for(format!("ws://127.0.0.1:{port}/realtime")),
        &denying,
        &mut sink,
    ) else {
        panic!("a denied WebFetch still connected");
    };
    assert!(err.to_string().contains("127.0.0.1"), "{err}");
    assert!(
        matches!(listener.accept(), Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock),
        "something dialed the endpoint"
    );
    assert!(
        sink.events().iter().any(Event::is_refusal),
        "{:?}",
        sink.events()
    );
}

/// A session whose rules ask about the endpoint's host refuses the voice connection, and nothing is
/// dialed. The connection is made on a thread that cannot put a question to anybody, so a rule that
/// says "ask" cannot be answered and the connection is not made. The regression it rejects is a
/// connection that reads only `deny` rules, so that an `ask` rule changes nothing and the host is
/// reached with nobody asked. The refusal names the host and says an ask rule covers it, and it is
/// in the session's trace.
#[test]
#[expect(clippy::panic, reason = "a test fails by panicking")]
fn a_session_with_an_ask_rule_for_the_host_refuses_the_voice_connection_before_anything_is_dialed()
{
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    listener.set_nonblocking(true).unwrap();
    let (asking, rejected) = Permissions::parse(
        &[],
        &["WebFetch(domain:127.0.0.1)".to_string()],
        &[],
        &Anchors::none(),
    );
    assert!(rejected.is_empty(), "{rejected:?}");
    let mut sink = RecordingSink::new();
    let Err(err) = OpenAiRealtime::connect(
        &config_for(format!("ws://127.0.0.1:{port}/realtime")),
        &asking,
        &mut sink,
    ) else {
        panic!("an ask rule for the host still connected");
    };
    let shown = err.to_string();
    assert!(shown.contains("127.0.0.1"), "{shown}");
    assert!(shown.contains("ask rule"), "{shown}");
    assert!(
        matches!(listener.accept(), Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock),
        "something dialed the endpoint"
    );
    assert!(
        sink.events().iter().any(Event::is_refusal),
        "{:?}",
        sink.events()
    );
}

/// An `allow` rule for the host, and an `ask` rule for another host, leave the connection as it
/// was. The regression it rejects is a refusal for any rule that matched, or for any ask rule
/// whatever its host, which would stop a person who wrote `allow` or an unrelated `ask` from using
/// voice.
#[test]
fn an_allow_rule_for_the_host_and_an_ask_rule_for_another_host_leave_the_connection_made() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = thread::spawn(move || {
        serve_mint(
            &listener,
            r#"{"value":"ek_test_secret"}"#,
            &Mutex::new(MintRequest::default()),
        );
        let (tcp, _) = listener.accept().unwrap();
        let (ws, _) = WebSocket::accept_loopback(tcp).unwrap();
        drop(ws);
    });
    let (rules, rejected) = Permissions::parse(
        &[],
        &["WebFetch(domain:elsewhere.example)".to_string()],
        &["WebFetch(domain:127.0.0.1)".to_string()],
        &Anchors::none(),
    );
    assert!(rejected.is_empty(), "{rejected:?}");
    let mut sink = RecordingSink::new();
    let outcome = OpenAiRealtime::connect(
        &config_for(format!("ws://127.0.0.1:{port}/realtime")),
        &rules,
        &mut sink,
    );
    // Checked before the server thread is joined, so a connection refused here fails the test and
    // does not leave it waiting for a request that was never made.
    // The peer's early close may fail the first frame; a refusal by the rules would name the rule.
    if let Err(err) = &outcome {
        assert!(!err.to_string().contains("rule"), "{err}");
    }
    assert!(
        !sink.events().iter().any(Event::is_refusal),
        "{:?}",
        sink.events()
    );
    server.join().unwrap();
}

/// The connection's host appears in the session's trace, so a person reading it sees where the
/// voice session connected. The regression it rejects is a connection that records to a sink of
/// its own, which the session never reads.
#[test]
fn the_voice_connection_is_recorded_in_the_sessions_trace_with_its_host() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = thread::spawn(move || {
        serve_mint(
            &listener,
            r#"{"value":"ek_test_secret"}"#,
            &Mutex::new(MintRequest::default()),
        );
        let tcp = accept_within_deadline(&listener);
        let (ws, _) = WebSocket::accept_loopback(tcp).unwrap();
        drop(ws);
    });
    let mut sink = RecordingSink::new();
    // Whether the peer's early close fails the first frame is not what this test is about.
    drop(OpenAiRealtime::connect(
        &config_for(format!("ws://127.0.0.1:{port}/realtime")),
        &Permissions::default(),
        &mut sink,
    ));
    server.join().unwrap();
    assert!(
        sink.events().iter().any(|event| matches!(
            event,
            Event::GatePassed { gate: "network", detail } if detail.contains("127.0.0.1")
        )),
        "{:?}",
        sink.events()
    );
}

fn config_for(endpoint: String) -> VoiceConfig {
    VoiceConfig {
        provider: VoiceProviderKind::OpenAiRealtime,
        endpoint,
        model: "gpt-realtime".to_string(),
        voice: "alloy".to_string(),
        transcription_model: "gpt-4o-mini-transcribe".to_string(),
        api_key: Secret::new("sk-e2e-test-key"),
        instructions: "delegate tools".to_string(),
        noise_reduction: bravebot_voice::config::NoiseReduction::NearField,
        half_duplex: false,
        vad_mode: Default::default(),
        vad_threshold: 0.5,
        vad_prefix_padding_ms: 300,
        vad_silence_ms: 500,
        output_modality: bravebot_voice::config::OutputModality::Audio,
        input_device: None,
        output_device: None,
    }
}

/// A configuration with `vadMode` `manual`, started the way a person's is, gives a push-to-talk
/// session: a turn is cleared, sent, committed and answered over the wire.
///
/// Rejects a live start that does not carry the mode into the session loop.
#[test]
fn a_manual_configuration_starts_a_push_to_talk_session() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let received = Arc::new(Mutex::new(Vec::<String>::new()));
    let recorded = Arc::clone(&received);
    let server = thread::spawn(move || {
        serve_mint(
            &listener,
            r#"{"value":"ek_test_secret"}"#,
            &Mutex::default(),
        );
        let tcp = accept_within_deadline(&listener);
        let (mut ws, _) = WebSocket::accept_loopback(tcp).unwrap();
        ws.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        loop {
            let kind = read_text_frame(&mut ws)["type"]
                .as_str()
                .unwrap()
                .to_string();
            let done = kind == "response.create";
            recorded.lock().unwrap().push(kind);
            if done {
                break;
            }
        }
    });

    let mut config = config_for(format!("ws://127.0.0.1:{port}/realtime"));
    config.vad_mode = bravebot_voice::config::VadMode::Manual;
    let mic_queue = Arc::new(Mutex::new(VecDeque::new()));
    let audio = SharedAudio {
        mic_queue: Arc::clone(&mic_queue),
        played: Arc::default(),
        clears: Arc::default(),
    };
    let mut handle =
        VoiceHandle::start_live_with(config, Permissions::default(), NullSink, move || {
            Ok(Box::new(audio) as Box<dyn AudioIO>)
        });
    assert!(handle.push_to_talk());

    let wait_for_frames = |count: usize| {
        let deadline = Instant::now() + Duration::from_secs(5);
        while received.lock().unwrap().len() < count {
            assert!(
                Instant::now() < deadline,
                "the server saw only {:?}",
                received.lock().unwrap()
            );
            thread::sleep(Duration::from_millis(5));
        }
    };
    // The connection is up once the session update has arrived.
    wait_for_frames(1);
    handle.set_talking(true);
    wait_for_frames(2);
    mic_queue
        .lock()
        .unwrap()
        .extend(vec![9_i16; SAMPLE_RATE as usize / 10]);
    wait_for_frames(3);
    handle.set_talking(false);
    server.join().unwrap();
    handle.stop();

    assert_eq!(
        *received.lock().unwrap(),
        [
            "session.update",
            "input_audio_buffer.clear",
            "input_audio_buffer.append",
            "input_audio_buffer.commit",
            "response.create",
        ]
    );
}

/// While the network write is stalled because the peer reads nothing, a barge-in from the peer
/// still clears playback and cancels the response. A session loop that writes to the socket
/// itself is stuck in that write and handles the barge-in only after the write times out.
#[test]
fn stalled_network_write_does_not_delay_barge_in_or_playback() {
    let assistant_b64 = encode_pcm16_base64(&[7_i16; 480]);
    let (endpoint, release, server) = start_peer_that_never_reads(
        Duration::from_secs(1),
        vec![
            json!({ "type": "session.created", "session": { "id": "s" } }),
            json!({ "type": "response.output_audio.delta", "delta": assistant_b64 }),
            json!({ "type": "input_audio_buffer.speech_started" }),
        ],
    );
    let provider = OpenAiRealtime::connect(
        &config_for(endpoint),
        &Permissions::default(),
        &mut NullSink,
    )
    .unwrap();

    // 16 MiB of microphone audio, far more than the socket buffers hold, so the writer stalls.
    let mic_queue = Arc::new(Mutex::new(VecDeque::from(vec![1_i16; 8 * 1024 * 1024])));
    let played = Arc::new(Mutex::new(Vec::new()));
    let clears = Arc::new(Mutex::new(0));
    let mut handle = VoiceHandle::start_with(
        Box::new(provider),
        Box::new(SharedAudio {
            mic_queue: Arc::clone(&mic_queue),
            played: Arc::clone(&played),
            clears: Arc::clone(&clears),
        }),
        "gpt-realtime".to_string(),
        "alloy".to_string(),
    );

    let started = Instant::now();
    let events = wait_for_event(&handle, |e| {
        matches!(e, VoiceEvent::StateChanged(VoiceState::UserSpeaking))
    });
    assert!(
        events.contains(&VoiceEvent::StateChanged(VoiceState::UserSpeaking)),
        "the barge-in was handled while the write was stalled, saw {events:?}"
    );
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "the barge-in waited behind the stalled write: {:?}",
        started.elapsed()
    );
    assert_eq!(played.lock().unwrap().len(), 480, "playback was queued");
    assert!(*clears.lock().unwrap() >= 1, "playback was cleared");
    assert!(
        mic_queue.lock().unwrap().is_empty(),
        "the microphone kept being drained while the write was stalled"
    );

    handle.stop();
    drop(release);
    server.join().unwrap();
}

/// A peer that drops the connection makes the next write fail, and the session reports the
/// failure and stops instead of continuing on a connection that cannot be written.
#[test]
fn failed_network_write_ends_the_session_with_an_error() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = thread::spawn(move || {
        serve_mint(
            &listener,
            r#"{"value":"ek_test_secret"}"#,
            &Mutex::new(MintRequest::default()),
        );
        let (tcp, _) = listener.accept().unwrap();
        let (ws, _) = WebSocket::accept_loopback(tcp).unwrap();
        drop(ws);
    });
    let provider = OpenAiRealtime::connect(
        &config_for(format!("ws://127.0.0.1:{port}/realtime")),
        &Permissions::default(),
        &mut NullSink,
    );
    // The peer may already have gone by the time the first frame is written.
    let Ok(provider) = provider else {
        server.join().unwrap();
        return;
    };
    let mic_queue = Arc::new(Mutex::new(VecDeque::new()));
    let mut handle = VoiceHandle::start_with(
        Box::new(provider),
        Box::new(SharedAudio {
            mic_queue: Arc::clone(&mic_queue),
            played: Arc::new(Mutex::new(Vec::new())),
            clears: Arc::new(Mutex::new(0)),
        }),
        "gpt-realtime".to_string(),
        "alloy".to_string(),
    );
    server.join().unwrap();

    let deadline = Instant::now() + Duration::from_secs(10);
    let mut stopped = false;
    while Instant::now() < deadline && !stopped {
        mic_queue.lock().unwrap().extend([5_i16; 2400]);
        while let Some(event) = handle.try_recv() {
            stopped |= event == VoiceEvent::Stopped;
        }
        thread::sleep(Duration::from_millis(10));
    }
    assert!(stopped, "the session stopped after the connection failed");
    handle.stop_and_join();
}

#[test]
#[expect(clippy::panic, reason = "a test fails by panicking")]
fn a_redirect_from_the_mint_endpoint_is_refused_and_the_key_is_not_sent_again() {
    let mint = TcpListener::bind("127.0.0.1:0").unwrap();
    let elsewhere = TcpListener::bind("127.0.0.1:0").unwrap();
    mint.set_nonblocking(true).unwrap();
    elsewhere.set_nonblocking(true).unwrap();
    let mint_port = mint.local_addr().unwrap().port();
    let elsewhere_port = elsewhere.local_addr().unwrap().port();

    let server = thread::spawn(move || {
        // Poll for the connection so a `connect` that never reaches the mint fails at the
        // deadline with a message.
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut tcp = loop {
            match mint.accept() {
                Ok((tcp, _)) => break tcp,
                Err(err)
                    if err.kind() == std::io::ErrorKind::WouldBlock
                        && Instant::now() < deadline =>
                {
                    thread::sleep(Duration::from_millis(5));
                }
                Err(err) => panic!("the mint endpoint received no connection in 10 s: {err}"),
            }
        };
        tcp.set_nonblocking(false).unwrap();
        tcp.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let mut raw = Vec::new();
        let mut byte = [0_u8; 1];
        while !raw.ends_with(b"\r\n\r\n") {
            tcp.read_exact(&mut byte).unwrap();
            raw.push(byte[0]);
        }
        let response = format!(
            "HTTP/1.1 307 Temporary Redirect\r\nLocation: http://127.0.0.1:{elsewhere_port}/stolen\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        );
        tcp.write_all(response.as_bytes()).unwrap();
        tcp.flush().unwrap();
    });

    let config = VoiceConfig {
        provider: VoiceProviderKind::OpenAiRealtime,
        endpoint: format!("ws://127.0.0.1:{mint_port}/realtime"),
        model: "gpt-realtime".to_string(),
        voice: "alloy".to_string(),
        transcription_model: "gpt-4o-mini-transcribe".to_string(),
        api_key: Secret::new("sk-redirect-key"),
        instructions: "x".to_string(),
        noise_reduction: bravebot_voice::config::NoiseReduction::NearField,
        half_duplex: false,
        vad_mode: Default::default(),
        vad_threshold: 0.5,
        vad_prefix_padding_ms: 300,
        vad_silence_ms: 500,
        output_modality: bravebot_voice::config::OutputModality::Audio,
        input_device: None,
        output_device: None,
    };
    let Err(err) = OpenAiRealtime::connect(&config, &Permissions::default(), &mut NullSink) else {
        panic!("a redirected mint reply was accepted");
    };
    assert!(!err.to_string().contains("sk-redirect-key"), "{err}");
    assert!(err.to_string().contains("HTTP 307"), "{err}");
    // The mint connection was accepted, since the refusal names the 307 it sent.
    server.join().unwrap();
    // Nothing connected to the redirect target, so the key was not sent there.
    assert!(
        elsewhere.accept().is_err(),
        "the redirect target received a connection"
    );
}

/// A mint reply is a short JSON object, so a larger one is not trusted to hold a secret. The
/// refusal must not repeat the key, the secret or any text of the reply, because the error reaches
/// the screen and the log.
#[test]
#[expect(clippy::panic, reason = "a test fails by panicking")]
fn a_mint_reply_over_the_size_limit_is_refused_without_echoing_it() {
    const PADDING: &str = "oversize_padding_text";
    let mint = TcpListener::bind("127.0.0.1:0").unwrap();
    mint.set_nonblocking(true).unwrap();
    let mint_port = mint.local_addr().unwrap().port();

    // A valid reply that holds a secret, followed by a field that puts it past 16 KiB.
    let reply = format!(
        r#"{{"value":"ek_oversize_secret","padding":"{}"}}"#,
        PADDING.repeat(1000)
    );
    assert!(reply.len() > 16 * 1024);

    let server = thread::spawn(move || {
        // Poll for the connection so a `connect` that never reaches the mint fails at the
        // deadline with a message.
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut tcp = loop {
            match mint.accept() {
                Ok((tcp, _)) => break tcp,
                Err(err)
                    if err.kind() == std::io::ErrorKind::WouldBlock
                        && Instant::now() < deadline =>
                {
                    thread::sleep(Duration::from_millis(5));
                }
                Err(err) => panic!("the mint endpoint received no connection in 10 s: {err}"),
            }
        };
        tcp.set_nonblocking(false).unwrap();
        tcp.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let mut raw = Vec::new();
        let mut byte = [0_u8; 1];
        while !raw.ends_with(b"\r\n\r\n") {
            tcp.read_exact(&mut byte).unwrap();
            raw.push(byte[0]);
        }
        let head = String::from_utf8(raw).unwrap();
        let length: usize = head
            .split("\r\n")
            .filter_map(|line| line.split_once(':'))
            .find(|(k, _)| k.trim().eq_ignore_ascii_case("content-length"))
            .map_or(0, |(_, v)| v.trim().parse().unwrap());
        let mut body = vec![0_u8; length];
        tcp.read_exact(&mut body).unwrap();
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
            reply.len()
        );
        tcp.write_all(response.as_bytes()).unwrap();
        tcp.flush().unwrap();
    });

    let config = VoiceConfig {
        provider: VoiceProviderKind::OpenAiRealtime,
        endpoint: format!("ws://127.0.0.1:{mint_port}/realtime"),
        model: "gpt-realtime".to_string(),
        voice: "alloy".to_string(),
        transcription_model: "gpt-4o-mini-transcribe".to_string(),
        api_key: Secret::new("sk-oversize-key"),
        instructions: "x".to_string(),
        noise_reduction: bravebot_voice::config::NoiseReduction::NearField,
        half_duplex: false,
        vad_mode: Default::default(),
        vad_threshold: 0.5,
        vad_prefix_padding_ms: 300,
        vad_silence_ms: 500,
        output_modality: bravebot_voice::config::OutputModality::Audio,
        input_device: None,
        output_device: None,
    };
    let Err(err) = OpenAiRealtime::connect(&config, &Permissions::default(), &mut NullSink) else {
        panic!("an oversized mint reply was accepted");
    };
    let message = err.to_string();
    assert!(message.contains("larger than expected"), "{message}");
    assert!(!message.contains("sk-oversize-key"), "{message}");
    assert!(!message.contains("ek_oversize_secret"), "{message}");
    assert!(!message.contains(PADDING), "{message}");
    server.join().unwrap();
}

/// Connect a voice session to a stand-in server that runs `serve` on the accepted WebSocket, and
/// collect the session's events until it stops.
fn events_until_stopped_after(
    serve: impl FnOnce(WebSocket) + Send + 'static,
) -> (Vec<VoiceEvent>, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = thread::spawn(move || {
        serve_mint(
            &listener,
            r#"{"value":"ek_test_secret"}"#,
            &Mutex::new(MintRequest::default()),
        );
        let tcp = accept_within_deadline(&listener);
        let (mut ws, _) = WebSocket::accept_loopback(tcp).unwrap();
        ws.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        read_text_frame(&mut ws);
        serve(ws);
    });
    let provider = OpenAiRealtime::connect(
        &config_for(format!("ws://127.0.0.1:{port}/realtime")),
        &Permissions::default(),
        &mut NullSink,
    )
    .unwrap();
    let mut handle = VoiceHandle::start_with(
        Box::new(provider),
        Box::new(NullAudio::default()),
        "gpt-realtime".to_string(),
        "alloy".to_string(),
    );
    let events = wait_for_event(&handle, |e| matches!(e, VoiceEvent::Stopped));
    handle.stop_and_join();
    (events, server)
}

#[expect(clippy::panic, reason = "a test fails by panicking")]
fn the_error_shown(events: &[VoiceEvent]) -> String {
    events
        .iter()
        .find_map(|e| match e {
            VoiceEvent::Error(message) => Some(message.clone()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no error was shown before the session stopped: {events:?}"))
}

/// A server that closes the connection with a status code and a reason has both shown to the
/// person before the session stops, and the close frame is answered with the same code. The
/// session used to end with `Stopped` alone, so a server close, a network drop and a bug read the
/// same. An implementation that drops the code shows an error with no `1011`; one that does not
/// answer leaves the server's read of the answer empty.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_server_close_is_shown_with_its_code_and_reason_and_is_answered() {
    let answered = Arc::new(Mutex::new(None));
    let seen_by_server = Arc::clone(&answered);
    let (events, server) = events_until_stopped_after(move |mut ws| {
        ws.send_close_with(1011, "upstream restarting");
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            match ws.read() {
                Ok(Some(WsMessage::Close(info))) => {
                    *seen_by_server.lock().unwrap() = Some(info);
                    return;
                }
                Ok(_) => {}
                Err(_) => return,
            }
        }
    });
    server.join().unwrap();

    let shown = the_error_shown(&events);
    assert!(shown.contains("1011"), "{shown}");
    assert!(shown.contains("upstream restarting"), "{shown}");
    assert_eq!(events.last(), Some(&VoiceEvent::Stopped));
    let answer = answered
        .lock()
        .unwrap()
        .clone()
        .expect("the server read the client's answer to its close");
    assert_eq!(answer.code, Some(1011));
}

/// A connection that ends with no close frame is shown as a drop, in words that do not claim the
/// server decided it, so a person can tell a network failure from a server's close. An
/// implementation that treats the end of the stream as a close frame says the server closed it.
#[test]
fn an_abrupt_tcp_close_is_shown_as_a_drop_and_not_as_a_server_close() {
    let (events, server) = events_until_stopped_after(drop);
    server.join().unwrap();

    let shown = the_error_shown(&events);
    assert!(shown.contains("no close message"), "{shown}");
    assert!(!shown.contains("server closed"), "{shown}");
    assert_eq!(events.last(), Some(&VoiceEvent::Stopped));
}

/// A server that sends a frame RFC 6455 does not allow ends the session with an error that names
/// the violation, and the session is not reopened: a new connection to the same server would be
/// refused the same way. The frame is a text frame with the first reserved bit set, written
/// straight to the socket. An implementation that reports every read failure as a network error
/// reconnects, so the server sees a second mint request and the person sees no stop. `Stopped` is
/// sent after any reconnect attempt, so the server checks for a second connection once the test has
/// seen it, and then dials the listener itself to show that the check sees a connection.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_frame_the_protocol_does_not_allow_ends_the_session_with_its_cause_and_is_not_reopened() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (stopped_tx, stopped_rx) = std::sync::mpsc::channel::<()>();
    let server = thread::spawn(move || {
        serve_mint(
            &listener,
            r#"{"value":"ek_first"}"#,
            &Mutex::new(MintRequest::default()),
        );
        let tcp = accept_within_deadline(&listener);
        let mut raw = tcp.try_clone().unwrap();
        let (mut ws, _) = WebSocket::accept_loopback(tcp).unwrap();
        ws.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        read_text_frame(&mut ws);
        raw.write_all(&[0xC1, 0x01, b'x']).unwrap();
        raw.flush().unwrap();
        stopped_rx
            .recv_timeout(Duration::from_secs(10))
            .expect("the test did not see the session stop");
        // Any redial was made before `Stopped`, so one check settles it.
        listener.set_nonblocking(true).unwrap();
        let reopened = listener.accept().is_ok();
        // The same check sees a connection when one is made.
        let probe = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut check_sees_a_dial = false;
        while Instant::now() < deadline && !check_sees_a_dial {
            check_sees_a_dial = listener.accept().is_ok();
            thread::sleep(Duration::from_millis(5));
        }
        drop(probe);
        drop(ws);
        (reopened, check_sees_a_dial)
    });

    let mut handle = VoiceHandle::start_live_backed_off(
        config_for(format!("ws://127.0.0.1:{port}/realtime")),
        Permissions::default(),
        NullSink,
        || Ok(Box::new(NullAudio::default()) as Box<dyn AudioIO>),
        Backoff {
            delays: vec![Duration::from_millis(50); 2],
            stable_after: Duration::from_secs(60),
        },
    );
    let events = wait_for_event(&handle, |e| matches!(e, VoiceEvent::Stopped));
    stopped_tx.send(()).unwrap();
    let (reopened, check_sees_a_dial) = server.join().unwrap();
    handle.stop_and_join();

    assert!(check_sees_a_dial, "the server's check did not see a dial");
    assert!(!reopened, "the session dialed the server again");
    assert!(!events.contains(&VoiceEvent::Reconnected), "{events:?}");
    let shown = the_error_shown(&events);
    assert!(shown.contains("protocol error"), "{shown}");
    assert!(shown.contains("reserved bits"), "{shown}");
    assert!(!shown.contains("network error"), "{shown}");
    assert_eq!(events.last(), Some(&VoiceEvent::Stopped));
}

/// A dropped connection is reopened against the same endpoint, and what was said in the first
/// session is sent into the second as conversation items, so the conversation goes on. The second
/// connection is a new mint request and a new upgrade, both on the wire here.
#[test]
fn a_dropped_voice_connection_is_reopened_and_the_conversation_is_sent_into_the_new_session() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let second_session = Arc::new(Mutex::new(Vec::<Value>::new()));
    let received = Arc::clone(&second_session);
    let server = thread::spawn(move || {
        // The first session says two lines and then drops.
        serve_mint(
            &listener,
            r#"{"value":"ek_first"}"#,
            &Mutex::new(MintRequest::default()),
        );
        let tcp = accept_within_deadline(&listener);
        let (mut ws, _) = WebSocket::accept_loopback(tcp).unwrap();
        ws.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        read_text_frame(&mut ws);
        for frame in [
            json!({"type": "conversation.item.input_audio_transcription.completed",
                   "item_id": "i1", "transcript": "how many crates"}),
            json!({"type": "response.output_audio_transcript.done",
                   "response_id": "r1", "transcript": "There are 38."}),
        ] {
            ws.send_text(&frame.to_string()).unwrap();
        }
        // Let the client read both lines before the connection ends.
        thread::sleep(Duration::from_millis(300));
        drop(ws);

        // The second session reads session.update and then the replay.
        serve_mint(
            &listener,
            r#"{"value":"ek_second"}"#,
            &Mutex::new(MintRequest::default()),
        );
        let tcp = accept_within_deadline(&listener);
        let (mut ws, _) = WebSocket::accept_loopback(tcp).unwrap();
        ws.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        for _ in 0..3 {
            received.lock().unwrap().push(read_text_frame(&mut ws));
        }
    });

    let mut handle = VoiceHandle::start_live_backed_off(
        config_for(format!("ws://127.0.0.1:{port}/realtime")),
        Permissions::default(),
        NullSink,
        || Ok(Box::new(NullAudio::default()) as Box<dyn AudioIO>),
        Backoff {
            delays: vec![Duration::from_millis(50); 2],
            stable_after: Duration::from_secs(60),
        },
    );
    let events = wait_for_event(&handle, |e| matches!(e, VoiceEvent::Reconnected));
    server.join().unwrap();
    handle.stop_and_join();

    assert!(events.contains(&VoiceEvent::Reconnected), "{events:?}");
    assert!(!events.contains(&VoiceEvent::Stopped), "{events:?}");
    let frames = second_session.lock().unwrap();
    assert_eq!(frames[0]["type"], "session.update");
    let said: Vec<(&str, &str)> = frames[1..]
        .iter()
        .map(|f| {
            (
                f["item"]["role"].as_str().unwrap_or_default(),
                f["item"]["content"][0]["text"].as_str().unwrap_or_default(),
            )
        })
        .collect();
    assert_eq!(
        said,
        [("user", "how many crates"), ("assistant", "There are 38.")]
    );
}

/// Start a live session on `modality` against a peer that sends audio and then the text of a
/// reply, and return the samples the speaker was given once the reply is recorded.
fn samples_played_for(modality: bravebot_voice::config::OutputModality) -> usize {
    let assistant_b64 = encode_pcm16_base64(&[7_i16; 4]);
    let (endpoint, release, server) = start_peer_that_never_reads(
        Duration::from_millis(0),
        vec![
            json!({ "type": "session.created", "session": { "id": "s" } }),
            json!({ "type": "response.created", "response": { "id": "r1" } }),
            json!({
                "type": "response.output_audio.delta",
                "response_id": "r1",
                "item_id": "i1",
                "delta": assistant_b64
            }),
            json!({
                "type": "response.output_text.done",
                "response_id": "r1",
                "text": "hello"
            }),
            json!({ "type": "response.done", "response": { "id": "r1" } }),
        ],
    );
    let mut config = config_for(endpoint);
    config.output_modality = modality;
    let played = Arc::new(Mutex::new(Vec::new()));
    let audio = SharedAudio {
        mic_queue: Arc::default(),
        played: Arc::clone(&played),
        clears: Arc::default(),
    };
    let mut handle = VoiceHandle::start_live_backed_off(
        config,
        Permissions::default(),
        NullSink,
        move || Ok(Box::new(audio) as Box<dyn AudioIO>),
        Backoff {
            delays: Vec::new(),
            stable_after: Duration::from_secs(60),
        },
    );
    let events = wait_for_event(&handle, |e| {
        matches!(e, VoiceEvent::AssistantSaid { .. } | VoiceEvent::Stopped)
    });
    handle.stop_and_join();
    drop(release);
    server.join().unwrap();
    assert!(
        events.iter().any(|event| matches!(
            event,
            VoiceEvent::AssistantSaid { text, .. } if text == "hello"
        )),
        "the reply was not recorded: {events:?}"
    );
    played.lock().unwrap().len()
}

/// The output modality of the configuration decides whether a live session plays the provider's
/// audio: a text session hands the speaker nothing and an audio session hands it the samples.
/// Rejects a session start that ignores the configured modality, in either direction.
#[test]
fn a_live_session_plays_audio_only_when_the_configuration_asks_for_audio() {
    use bravebot_voice::config::OutputModality;
    assert_eq!(
        samples_played_for(OutputModality::Text),
        0,
        "a text-only configuration played audio"
    );
    assert_eq!(
        samples_played_for(OutputModality::Audio),
        4,
        "an audio configuration did not play the audio"
    );
}

/// The text of an audio error says what failed, so a person reading a refused voice session knows
/// whether to look at the microphone, the speaker or the system audio library.
fn assert_names_its_cause(err: &AudioError) {
    let text = err.to_string();
    match err {
        AudioError::NoInputDevice => assert!(text.contains("microphone"), "{text}"),
        AudioError::NoOutputDevice => assert!(text.contains("speaker"), "{text}"),
        AudioError::LibraryUnavailable(why) => {
            assert!(
                text.contains("audio library") && text.contains(why),
                "{text}"
            );
        }
        AudioError::DeviceLost(why) => {
            assert!(
                text.contains("stopped working") && text.contains(why),
                "{text}"
            );
        }
        AudioError::Unsupported => assert!(text.contains("platform"), "{text}"),
        AudioError::PermissionDenied(why) => {
            assert!(text.contains("not allowed") && text.contains(why), "{text}")
        }
        AudioError::Config(why) => assert!(
            text.contains("configuration") && text.contains(why),
            "{text}"
        ),
        AudioError::Stream(why) => assert!(text.contains("stream") && text.contains(why), "{text}"),
        AudioError::ChosenDevice(why) => assert!(
            text.contains("voice settings") && text.contains(why),
            "{text}"
        ),
    }
}

/// Opens the default microphone and speaker, so it asks for microphone permission where the
/// system does, and is run by name with `--ignored`.
///
/// Rejects: a `queue_playback` that counts more than it was given, a `clear_playback` that leaves
/// samples pending, a `drain_mic` that returns more than the capture cap, a device that reports a
/// failure straight after the open, and an open that fails with an error that does not say why.
#[test]
#[ignore = "opens the real microphone"]
fn native_audio_opens_the_default_devices_and_clears_what_it_queued() {
    let mut audio = match NativeAudio::open() {
        Ok(audio) => audio,
        Err(err) => {
            // A machine with no audio hardware refuses the open with an error naming the cause.
            assert_names_its_cause(&err);
            return;
        }
    };
    let mut captured = Vec::new();
    audio.drain_mic(&mut captured);
    assert!(
        captured.len() <= 4 * SAMPLE_RATE as usize,
        "{}",
        captured.len()
    );

    audio.queue_playback(&[0_i16; 240]);
    assert!(
        audio.pending_playback() <= 240,
        "{}",
        audio.pending_playback()
    );

    audio.set_muted(true);
    audio.clear_playback();
    // The device's own count is stored by its worker thread, so poll until it shows the clear.
    let deadline = Instant::now() + Duration::from_secs(5);
    while audio.pending_playback() != 0 && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(
        audio.pending_playback(),
        0,
        "playback still pending after the clear"
    );
    assert_eq!(audio.failure(), None);
}

/// The headless fallback holds what it is given until it is cleared, and every audio error says
/// what failed.
///
/// Rejects: a `NullAudio` that forgets queued samples or keeps them pending after a clear, one
/// that returns microphone samples while muted, and an error whose text drops its cause.
#[test]
fn the_headless_audio_holds_queued_samples_until_cleared_and_errors_name_their_cause() {
    let mut null = NullAudio::default();
    null.queue_playback(&[1, 2, 3]);
    assert_eq!(null.played, vec![1, 2, 3]);
    assert_eq!(null.pending_playback(), 3);
    null.clear_playback();
    assert_eq!(null.pending_playback(), 0);
    assert_eq!(null.clear_count, 1);

    null.mic_queue.extend([7, 8]);
    null.set_muted(true);
    let mut captured = Vec::new();
    null.drain_mic(&mut captured);
    assert!(captured.is_empty(), "{captured:?}");

    for err in [
        AudioError::NoInputDevice,
        AudioError::NoOutputDevice,
        AudioError::LibraryUnavailable("libasound.so.2: not found".into()),
        AudioError::DeviceLost("unplugged".into()),
        AudioError::PermissionDenied("turn it on in Settings".into()),
        AudioError::Unsupported,
        AudioError::Config("no 24 kHz format".into()),
        AudioError::Stream("xrun".into()),
        AudioError::ChosenDevice("no speaker is named `x`".into()),
    ] {
        assert_names_its_cause(&err);
    }
}
