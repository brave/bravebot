//! NET-13 for the voice connection: with a proxy configured and `NO_PROXY` empty, a `ws://`
//! connection sends nothing to the proxy, and its mint request reaches the endpoint on this machine.
//!
//! This is its own test file, so its own process: the proxy is stated once for the process
//! (`Transport::settle`), and no other test of the crate shares it.

#![allow(clippy::unwrap_used, reason = "integration tests unwrap fixture setup")]

mod common;

use bravebot_config::Secret;
use bravebot_core::event::NullSink;
use bravebot_core::permissions::Permissions;
use bravebot_net::Transport;
use bravebot_net::websocket::WebSocket;
use bravebot_voice::config::{VoiceConfig, VoiceProviderKind};
use bravebot_voice::openai::OpenAiRealtime;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::thread;
use std::time::Duration;

/// A proxy is configured for every host and `NO_PROXY` names none, so the request that carries the
/// long-lived key reaches the endpoint only if it is made direct. The regression it rejects is a mint
/// request sent with the egress as the environment configures it: the request, key included, goes to
/// the proxy, which `NO_PROXY` would have to list the host to avoid. The proxy listener is the
/// assertion: it is never dialed, while the endpoint received the key on a request of its own.
#[test]
fn a_ws_voice_connection_sends_nothing_to_a_configured_proxy() {
    common::without_proxy_variables();
    let proxy = TcpListener::bind("127.0.0.1:0").unwrap();
    proxy.set_nonblocking(true).unwrap();
    let proxy_uri = format!("http://127.0.0.1:{}", proxy.local_addr().unwrap().port());
    assert!(
        Transport::settle([("ALL_PROXY".to_string(), proxy_uri.clone())]),
        "the proxy must be stated before anything resolves the transport"
    );
    assert_eq!(
        Transport::shared().proxy_summary().as_deref(),
        Some(proxy_uri.as_str()),
        "the fixture must configure the stand-in as the proxy; a proxy variable in the environment of the test replaces it"
    );
    assert!(
        Transport::shared().no_proxy().is_none(),
        "the fixture must leave NO_PROXY empty"
    );

    let endpoint = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = endpoint.local_addr().unwrap().port();
    let server = thread::spawn(move || {
        let (mut tcp, _) = endpoint.accept().unwrap();
        tcp.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let mut raw = Vec::new();
        let mut byte = [0_u8; 1];
        while !raw.ends_with(b"\r\n\r\n") {
            tcp.read_exact(&mut byte).unwrap();
            raw.push(byte[0]);
        }
        let head = String::from_utf8(raw).unwrap().to_ascii_lowercase();
        let length: usize = head
            .lines()
            .find_map(|line| line.strip_prefix("content-length:"))
            .map_or(0, |value| value.trim().parse().unwrap());
        let mut body = vec![0_u8; length];
        tcp.read_exact(&mut body).unwrap();
        let reply = r#"{"value":"ek_test_secret"}"#;
        write!(
            tcp,
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
            reply.len()
        )
        .unwrap();
        tcp.flush().unwrap();
        drop(tcp);

        let (tcp, _) = endpoint.accept().unwrap();
        let (_ws, _) = WebSocket::accept_loopback(tcp).unwrap();
        head
    });

    let config = VoiceConfig {
        provider: VoiceProviderKind::OpenAiRealtime,
        endpoint: format!("ws://127.0.0.1:{port}/realtime"),
        model: "gpt-realtime".to_string(),
        voice: "alloy".to_string(),
        transcription_model: "gpt-4o-mini-transcribe".to_string(),
        api_key: Secret::new("sk-proxy-test-key"),
        instructions: "none".to_string(),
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
    let mut sink = NullSink;
    let connected = OpenAiRealtime::connect(&config, &Permissions::default(), &mut sink);
    assert!(connected.is_ok(), "{:?}", connected.err());

    let head = server.join().unwrap();
    assert!(
        head.starts_with("post /v1/realtime/client_secrets "),
        "{head}"
    );
    assert!(
        head.contains("authorization: bearer sk-proxy-test-key"),
        "the endpoint did not receive the key itself: {head}"
    );
    assert_eq!(
        proxy.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock,
        "the proxy was dialed for a ws:// voice connection"
    );
}
