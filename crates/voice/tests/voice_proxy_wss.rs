//! NET-13 for the voice connection's mint request to a `wss://` endpoint: it is an `https://`
//! request, so it keeps the session's proxy (NET-8) and is not held to the loopback rule.
//!
//! This is its own test file, so its own process: the proxy is stated once for the process
//! (`Transport::settle`), and no other test of the crate shares it.

#![allow(clippy::unwrap_used, reason = "integration tests unwrap fixture setup")]

mod common;

use bravebot_config::Secret;
use bravebot_core::event::NullSink;
use bravebot_core::permissions::Permissions;
use bravebot_net::Transport;
use bravebot_voice::config::{VoiceConfig, VoiceProviderKind};
use bravebot_voice::openai::OpenAiRealtime;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::thread;
use std::time::{Duration, Instant};

/// The mint request to a `wss` endpoint goes to the configured proxy, as a `CONNECT` to the
/// endpoint's host, and is not refused as a host off loopback. The regression it rejects is a mint
/// sent on the direct, loopback-only egress whatever the scheme: the default `wss://api.openai.com`
/// endpoint is then refused before anything is sent, and the proxy is never dialed. The proxy
/// listener is the assertion: it receives the `CONNECT` and answers it with a refusal.
#[test]
fn a_wss_voice_mint_goes_to_the_configured_proxy_and_is_not_held_to_loopback() {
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

    let server = thread::spawn(move || {
        let give_up = Instant::now() + Duration::from_secs(5);
        loop {
            match proxy.accept() {
                Ok((mut tcp, _)) => {
                    tcp.set_nonblocking(false).unwrap();
                    tcp.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                    let mut raw = Vec::new();
                    let mut byte = [0_u8; 1];
                    while !raw.ends_with(b"\r\n\r\n") {
                        tcp.read_exact(&mut byte).unwrap();
                        raw.push(byte[0]);
                    }
                    drop(tcp.write_all(b"HTTP/1.1 403 Forbidden\r\n\r\n"));
                    return Some(String::from_utf8(raw).unwrap());
                }
                Err(_) if Instant::now() < give_up => thread::sleep(Duration::from_millis(10)),
                Err(_) => return None,
            }
        }
    });

    let config = VoiceConfig {
        provider: VoiceProviderKind::OpenAiRealtime,
        endpoint: "wss://voice.example.test/v1/realtime".to_string(),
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
    let outcome = OpenAiRealtime::connect(&config, &Permissions::default(), &mut sink);
    let refusal = outcome.err().map(|err| err.to_string());
    assert!(
        refusal.is_some(),
        "the proxy refused the tunnel, so the connection must fail"
    );
    let shown = refusal.unwrap_or_default();
    assert!(
        !shown.contains("does not resolve to this machine") && !shown.contains("plain ws"),
        "the https mint was held to the loopback rule: {shown}"
    );

    let head = server.join().unwrap();
    assert!(
        head.as_deref()
            .is_some_and(|h| h.starts_with("CONNECT voice.example.test:443 ")),
        "the mint did not go to the proxy: {head:?}"
    );
}
