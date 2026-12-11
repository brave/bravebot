//! Client for OpenAI-style `/images/generations` endpoints (`docs/specs/tools/image-generate.md`).
//!
//! Runs outside the driver: decodes the HTTP JSON envelope through [`Policy::decode_transport`],
//! extracts only the first `data[0].b64_json` image bytes and numeric `usage` counters (ignoring
//! `revised_prompt` and any server prose), and returns the decoded image bytes re-labelled with
//! the stream's label so the driver can write them without inspecting or branching on response
//! bytes.

use crate::call::Pace;
use crate::protocol::Usage;
use crate::{Arrived, read_in_background};
use base64::Engine as _;
use bravebot_core::cancel::Cancel;
use bravebot_core::event::Sink;
use bravebot_core::label::Label;
use bravebot_core::policy::Policy;
use bravebot_core::value::Labelled;
use bravebot_net::{Egress, EgressError, Request};
use serde_json::Value;

/// The last path segment of a model name, lowercased: the part a family is recognised by.
fn slug_of(model: &str) -> String {
    model
        .rsplit('/')
        .next()
        .unwrap_or(model)
        .to_ascii_lowercase()
}

/// Whether a request for this model has to ask for the image as base64 (`response_format`).
///
/// These families reply with a URL unless asked, and accept the parameter. The `gpt-image` family
/// always replies with base64 and refuses the parameter, so it is not here.
pub fn needs_b64_json_response_format(model: &str) -> bool {
    let slug = slug_of(model);
    slug.starts_with("dall-e")
        || slug.starts_with("grok-imagine-image")
        || (slug.starts_with("grok-") && slug.contains("-image"))
}

/// Whether `image_generate` gets the image as base64 from this model: the families that always
/// reply with it, and the ones its request asks it of ([`needs_b64_json_response_format`]).
///
/// The one list the `/image-model` picker and the request builder both read, so a model is offered
/// only where the request it is sent can be decoded. A family served by hosts that reply with a URL
/// unless asked otherwise (FLUX, Imagen, Recraft, Ideogram, Stable Diffusion) is not on it: the host
/// would bill the call and the reply would be unusable.
pub fn returns_base64_image(model: &str) -> bool {
    let slug = slug_of(model);
    slug.starts_with("gpt-image")
        || slug.starts_with("chatgpt-image")
        || needs_b64_json_response_format(model)
}

/// Extra room above the base64-encoded image cap for the JSON envelope (`data`, `usage`, etc.).
const JSON_ENVELOPE_OVERHEAD: usize = 64 * 1024;

/// A decoded generated image, carrying the label of the HTTP stream it arrived on.
#[derive(Debug)]
pub struct GeneratedImage {
    /// Decoded image bytes, labelled as the HTTP stream was (`Label::untrusted_public()`).
    pub bytes: Labelled<Vec<u8>>,
    /// Exact length of the decoded image in bytes.
    pub byte_count: usize,
    /// Optional token usage counters reported by the endpoint.
    pub usage: Usage,
}

/// Why an `/images/generations` call failed before producing usable image bytes.
#[derive(Debug)]
pub enum ImageError {
    Egress(EgressError),
    Cancelled { usage: Option<Usage> },
    TooLarge { usage: Option<Usage> },
    Malformed { usage: Option<Usage> },
    Failed,
}

impl ImageError {
    /// Any token usage reported by the endpoint before the failure occurred.
    pub fn completed_usage(&self) -> Option<Usage> {
        match self {
            Self::Cancelled { usage } | Self::TooLarge { usage } | Self::Malformed { usage } => {
                *usage
            }
            Self::Egress(_) | Self::Failed => None,
        }
    }
}

/// Maximum raw JSON response bytes accepted for a given decoded image byte cap.
///
/// Clamped at `usize::MAX - 1` so [`bravebot_net::Streamed::next_chunk`]'s one-byte lookahead
/// cannot overflow.
pub fn json_response_cap(image_cap: usize) -> usize {
    image_cap
        .saturating_div(3)
        .saturating_add(1)
        .saturating_mul(4)
        .saturating_add(JSON_ENVELOPE_OVERHEAD)
        .min(usize::MAX - 1)
}

#[cfg(test)]
std::thread_local! {
    static AFTER_DECODE_HOOK: std::cell::RefCell<Option<Box<dyn FnOnce()>>> =
        const { std::cell::RefCell::new(None) };
    static BEFORE_BODY_HOOK: std::cell::RefCell<Option<Box<dyn FnOnce()>>> =
        const { std::cell::RefCell::new(None) };
}

/// Runs once the headers have arrived and before the body is waited on, so a test can stop the turn
/// while a body that never arrives is being waited for.
#[cfg(test)]
fn run_before_body_hook() {
    let hook = BEFORE_BODY_HOOK.with(|cell| cell.borrow_mut().take());
    if let Some(hook) = hook {
        hook();
    }
}

#[cfg(test)]
fn run_after_decode_hook() {
    let hook = AFTER_DECODE_HOOK.with(|cell| cell.borrow_mut().take());
    if let Some(hook) = hook {
        hook();
    }
}

/// Send an `/images/generations` request through `egress` and decode the JSON + base64 response
/// through [`Policy::decode_transport`].
pub fn generate<S: Sink>(
    policy: &mut Policy<'_, S>,
    egress: &Egress,
    request: Request,
    image_cap: usize,
    cancel: Option<&Cancel>,
) -> Result<GeneratedImage, ImageError> {
    let stream = egress
        .fetch_streaming(policy, request, Label::untrusted_public(), cancel)
        .map_err(ImageError::Egress)?
        .capped_at(json_response_cap(image_cap));
    let label = stream.label();
    let decoding = policy.decode_transport("images", label);

    let mut pace = Pace::new(std::time::Duration::ZERO);
    pace.cancel = cancel.cloned();
    let mut arriving = read_in_background(stream);
    #[cfg(test)]
    run_before_body_hook();

    let mut raw = Vec::new();
    let truncated = loop {
        match arriving.next(&pace) {
            Arrived::Piece(piece) => {
                let (bytes, _) = decoding.decode(piece);
                raw.extend_from_slice(&bytes);
            }
            Arrived::Ended { cut } => break cut,
            // A body that reaches its deadline keeps its own category, so the caller words it as a
            // timeout. A connection that ends part way has no category of its own.
            Arrived::Failed(error) => return Err(ImageError::Egress(error)),
            Arrived::StoppedPartWay(_) => return Err(ImageError::Failed),
            Arrived::Cancelled => return Err(ImageError::Cancelled { usage: None }),
        }
    };
    if truncated {
        return Err(ImageError::TooLarge { usage: None });
    }

    let (decoded, usage) = decode_image_response(&raw, image_cap)?;
    #[cfg(test)]
    run_after_decode_hook();
    if cancel.is_some_and(Cancel::is_cancelled) {
        return Err(ImageError::Cancelled {
            usage: (usage.total() > 0).then_some(usage),
        });
    }
    let byte_count = decoded.len();
    Ok(GeneratedImage {
        bytes: Labelled::new(decoded, label),
        byte_count,
        usage,
    })
}

/// Extract the optional token usage counters from an OpenAI-style `/images/generations` JSON
/// response, reading only non-negative integers and never any text field.
fn extract_usage(root: &Value) -> Usage {
    let Some(usage) = root.get("usage").and_then(Value::as_object) else {
        return Usage::default();
    };
    let input = usage
        .get("input_tokens")
        .or_else(|| usage.get("prompt_tokens"))
        .and_then(Value::as_u64);
    let output = usage
        .get("output_tokens")
        .or_else(|| usage.get("completion_tokens"))
        .and_then(Value::as_u64);
    let total = usage.get("total_tokens").and_then(Value::as_u64);
    let (prompt_tokens, completion_tokens) = match (input, output, total) {
        (Some(i), Some(o), _) => (i, o),
        (Some(i), None, Some(t)) => (i, t.saturating_sub(i)),
        (None, Some(o), Some(t)) => (t.saturating_sub(o), o),
        (None, None, Some(t)) => (0, t),
        (i, o, None) => (i.unwrap_or(0), o.unwrap_or(0)),
    };
    Usage {
        prompt_tokens,
        completion_tokens,
        ..Usage::default()
    }
}

/// Decode standard RFC 4648 base64, ignoring ASCII whitespace and rejecting empty or invalid
/// inputs.
fn decode_base64(input: &str) -> Option<Vec<u8>> {
    let cleaned: Vec<u8> = input
        .bytes()
        .filter(|byte| !byte.is_ascii_whitespace())
        .collect();
    if cleaned.is_empty() {
        return None;
    }
    base64::engine::general_purpose::STANDARD
        .decode(cleaned)
        .ok()
}

/// Decode the first base64 image payload and optional usage from an `/images/generations` JSON
/// response body. Never reads `revised_prompt` or any error prose.
fn decode_image_response(body: &[u8], image_cap: usize) -> Result<(Vec<u8>, Usage), ImageError> {
    let root: Value =
        serde_json::from_slice(body).map_err(|_| ImageError::Malformed { usage: None })?;
    let usage = extract_usage(&root);
    let reported = (usage.total() > 0).then_some(usage);
    let b64 = root
        .get("data")
        .and_then(Value::as_array)
        .and_then(|items| items.first())
        .and_then(|item| item.get("b64_json"))
        .and_then(Value::as_str)
        .ok_or(ImageError::Malformed { usage: reported })?;
    let decoded = decode_base64(b64).ok_or(ImageError::Malformed { usage: reported })?;
    if decoded.is_empty() {
        return Err(ImageError::Malformed { usage: reported });
    }
    if decoded.len() > image_cap {
        return Err(ImageError::TooLarge { usage: reported });
    }
    Ok((decoded, usage))
}

#[cfg(test)]
mod tests {
    use super::*;
    use bravebot_core::capability::{Capability, CapabilitySet};
    use bravebot_core::event::RecordingSink;
    use bravebot_core::policy::{ReleasePlan, Routing};
    use std::io::{Read as _, Write as _};
    use std::net::TcpListener;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    #[test]
    fn decode_base64_handles_padding_whitespace_and_rejects_invalid() {
        assert_eq!(decode_base64("Zg=="), Some(b"f".to_vec()));
        assert_eq!(decode_base64("Zm8="), Some(b"fo".to_vec()));
        assert_eq!(decode_base64("Zm9v"), Some(b"foo".to_vec()));
        assert_eq!(decode_base64("Zm9v\n YmFy\r\t"), Some(b"foobar".to_vec()));

        assert_eq!(decode_base64(""), None);
        assert_eq!(decode_base64("   "), None);
        assert_eq!(decode_base64("abc"), None);
        assert_eq!(decode_base64("!!!!"), None);
        // Padding in a non-final block is rejected.
        assert_eq!(decode_base64("Zg==Zm9v"), None);
        // Non-zero trailing bits in padded block are rejected.
        assert_eq!(decode_base64("Zh=="), None);
    }

    #[test]
    fn json_response_cap_leaves_room_for_stream_lookahead() {
        assert_eq!(json_response_cap(usize::MAX), usize::MAX - 1);
    }

    #[test]
    fn extract_usage_reconciles_partial_components_with_total() {
        let cases = [
            (
                serde_json::json!({ "usage": { "input_tokens": 10, "output_tokens": 20, "total_tokens": 30 } }),
                10,
                20,
            ),
            (
                serde_json::json!({ "usage": { "input_tokens": 10, "total_tokens": 110 } }),
                10,
                100,
            ),
            (
                serde_json::json!({ "usage": { "output_tokens": 40, "total_tokens": 110 } }),
                70,
                40,
            ),
            (
                serde_json::json!({ "usage": { "prompt_tokens": 15, "total_tokens": 55 } }),
                15,
                40,
            ),
            (
                serde_json::json!({ "usage": { "completion_tokens": 25, "total_tokens": 55 } }),
                30,
                25,
            ),
            (
                serde_json::json!({ "usage": { "total_tokens": 50 } }),
                0,
                50,
            ),
            (
                serde_json::json!({ "usage": { "input_tokens": 12 } }),
                12,
                0,
            ),
            (
                serde_json::json!({ "usage": { "output_tokens": 18 } }),
                0,
                18,
            ),
            (
                serde_json::json!({ "usage": { "input_tokens": 50, "total_tokens": 30 } }),
                50,
                0,
            ),
            (serde_json::json!({}), 0, 0),
        ];
        for (value, expected_prompt, expected_completion) in cases {
            let usage = extract_usage(&value);
            assert_eq!(usage.prompt_tokens, expected_prompt, "{value}");
            assert_eq!(usage.completion_tokens, expected_completion, "{value}");
        }
    }

    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn decode_image_response_extracts_bytes_and_usage_and_enforces_cap() {
        let body = serde_json::json!({
            "data": [{
                "b64_json": "iVBORw0KGgo=",
                "revised_prompt": "secret upstream text that must be ignored"
            }],
            "usage": {
                "input_tokens": 12,
                "output_tokens": 34,
                "total_tokens": 46
            }
        })
        .to_string();

        let (bytes, usage) = decode_image_response(body.as_bytes(), 64).expect("decode");
        assert_eq!(bytes, b"\x89PNG\r\n\x1a\n");
        assert_eq!(usage.prompt_tokens, 12);
        assert_eq!(usage.completion_tokens, 34);
        assert_eq!(usage.total(), 46);

        let err = decode_image_response(body.as_bytes(), 4).expect_err("too large");
        assert!(matches!(err, ImageError::TooLarge { usage: Some(_) }));
        assert_eq!(err.completed_usage().map(|u| u.total()), Some(46));

        let malformed = decode_image_response(
            br#"{"data":[{"url":"https://example.invalid/a.png"}],"usage":{"total_tokens":19}}"#,
            64,
        )
        .expect_err("malformed");
        assert!(matches!(
            malformed,
            ImageError::Malformed { usage: Some(_) }
        ));
        assert_eq!(malformed.completed_usage().map(|u| u.total()), Some(19));
    }

    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn open_policy<'a>(sink: &'a mut RecordingSink) -> Policy<'a, RecordingSink> {
        let mut routing = Routing::new();
        routing.insert_trusted("task", "test images");
        Policy::begin(
            routing,
            ReleasePlan::new(),
            CapabilitySet::from_iter([Capability::WebFetch]),
            sink,
        )
        .expect("policy")
    }

    fn accept_with_stop(listener: &TcpListener, stop: &AtomicBool) -> Option<std::net::TcpStream> {
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while !stop.load(Ordering::SeqCst) && std::time::Instant::now() < deadline {
            match listener.accept() {
                Ok((stream, _)) => {
                    drop(stream.set_nonblocking(false));
                    drop(stream.set_read_timeout(Some(Duration::from_secs(2))));
                    drop(stream.set_write_timeout(Some(Duration::from_secs(2))));
                    return Some(stream);
                }
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(_) => return None,
            }
        }
        None
    }

    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn generate_cancels_promptly_when_body_stalls() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        listener.set_nonblocking(true).expect("nonblocking");
        let addr = listener.local_addr().expect("addr");
        let stop = Arc::new(AtomicBool::new(false));
        let stop_bg = Arc::clone(&stop);

        let server = std::thread::spawn(move || {
            let Some(mut stream) = accept_with_stop(&listener, &stop_bg) else {
                return;
            };
            let mut req = [0u8; 1024];
            drop(stream.read(&mut req));
            drop(stream.write_all(
                b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 1024\r\n\r\n",
            ));
            drop(stream.flush());
            let deadline = std::time::Instant::now() + Duration::from_secs(5);
            while !stop_bg.load(Ordering::SeqCst) && std::time::Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(10));
            }
        });

        // The stop is pressed from the hook `generate` runs after `fetch_streaming` has returned
        // with the headers and before the body is waited on. The body never arrives, so only the
        // cancel-aware read can end the call. The call runs on a thread of its own. The hook
        // records the instant it presses stop and `generate` is followed by the instant it
        // returns, both on that thread and both sent to the test, so the interval asserted on is
        // the one between the two and does not depend on when the test thread is scheduled. The
        // receive that waits for the result is bounded, so a call that never ends fails there.
        let (hook_fired, fired) = std::sync::mpsc::channel();
        let (finished, result) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || {
            let cancel = Cancel::new();
            let cancel_while_stalled = cancel.clone();
            BEFORE_BODY_HOOK.with(|cell| {
                *cell.borrow_mut() = Some(Box::new(move || {
                    let pressed = std::time::Instant::now();
                    cancel_while_stalled.cancel();
                    hook_fired.send(pressed).ok();
                }));
            });
            let egress = Egress::new();
            let mut sink = RecordingSink::new();
            let mut policy = open_policy(&mut sink);
            let req = Request::post(
                format!("http://{addr}/v1/images/generations"),
                b"{}".to_vec(),
            )
            .refusing_redirects()
            .stream_within(Duration::from_secs(30));
            let outcome = generate(&mut policy, &egress, req, 1024, Some(&cancel));
            let returned = std::time::Instant::now();
            drop(finished.send((outcome.err(), returned)));
        });

        let pressed = fired
            .recv_timeout(Duration::from_secs(20))
            .expect("the body hook never fired");
        let outcome = result.recv_timeout(Duration::from_secs(10));

        stop.store(true, Ordering::SeqCst);
        drop(server.join());
        let (err, returned) =
            outcome.expect("cancellation did not end the call within ten seconds");
        let err = err.expect("stalled body should cancel");
        let elapsed = returned.saturating_duration_since(pressed);
        drop(worker.join());

        assert!(
            matches!(err, ImageError::Cancelled { usage: None }),
            "expected Cancelled, got {err:?}"
        );
        assert!(
            elapsed < Duration::from_secs(3),
            "cancellation waited too long: {elapsed:?}"
        );
    }

    /// A reply whose headers arrive and whose body does not finish within the request's bound is
    /// an egress timeout, which the tool words as a timeout. Rejects: reporting it as the
    /// part-way failure a connection that ends mid-body gets.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn generate_reports_a_body_that_reaches_its_deadline_as_an_egress_timeout() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        listener.set_nonblocking(true).expect("nonblocking");
        let addr = listener.local_addr().expect("addr");
        let stop = Arc::new(AtomicBool::new(false));
        let stop_bg = Arc::clone(&stop);

        let server = std::thread::spawn(move || {
            let Some(mut stream) = accept_with_stop(&listener, &stop_bg) else {
                return;
            };
            let mut req = [0u8; 1024];
            drop(stream.read(&mut req));
            drop(stream.write_all(
                b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 1024\r\n\r\n",
            ));
            drop(stream.flush());
            let deadline = std::time::Instant::now() + Duration::from_secs(10);
            while !stop_bg.load(Ordering::SeqCst) && std::time::Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(10));
            }
        });

        let egress = Egress::new();
        let mut sink = RecordingSink::new();
        let mut policy = open_policy(&mut sink);
        let req = Request::post(
            format!("http://{addr}/v1/images/generations"),
            b"{}".to_vec(),
        )
        .refusing_redirects()
        .stream_within(Duration::from_millis(400));
        let outcome = generate(&mut policy, &egress, req, 1024, None);
        stop.store(true, Ordering::SeqCst);
        drop(server.join());

        let err = outcome.expect_err("a body that never finishes is a failure");
        assert!(
            matches!(err, ImageError::Egress(EgressError::OutOfTime { .. })),
            "expected an egress timeout, got {err:?}"
        );
    }

    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn generate_preserves_usage_when_cancelled_after_decode() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        listener.set_nonblocking(true).expect("nonblocking");
        let addr = listener.local_addr().expect("addr");
        let stop = Arc::new(AtomicBool::new(false));
        let stop_bg = Arc::clone(&stop);
        let body = serde_json::json!({
            "data": [{ "b64_json": "iVBORw0KGgo=" }],
            "usage": { "input_tokens": 11, "output_tokens": 29 }
        })
        .to_string();

        let server = std::thread::spawn(move || {
            let Some(mut stream) = accept_with_stop(&listener, &stop_bg) else {
                return;
            };
            let mut req = [0u8; 1024];
            drop(stream.read(&mut req));
            let reply = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: \
                 {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            drop(stream.write_all(reply.as_bytes()));
        });

        let cancel = Cancel::new();
        let cancel_after_decode = cancel.clone();
        AFTER_DECODE_HOOK.with(|cell| {
            *cell.borrow_mut() = Some(Box::new(move || {
                cancel_after_decode.cancel();
            }));
        });

        let egress = Egress::new();
        let mut sink = RecordingSink::new();
        let mut policy = open_policy(&mut sink);
        let req = Request::post(
            format!("http://{addr}/v1/images/generations"),
            b"{}".to_vec(),
        )
        .refusing_redirects()
        .stream_within(Duration::from_secs(10));

        let err = generate(&mut policy, &egress, req, 1024, Some(&cancel))
            .expect_err("post-decode cancel should fail");
        stop.store(true, Ordering::SeqCst);
        drop(server.join());

        assert!(
            matches!(err, ImageError::Cancelled { usage: Some(_) }),
            "expected Cancelled with usage, got {err:?}"
        );
        assert_eq!(err.completed_usage().map(|u| u.total()), Some(40));
    }

    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn generate_refuses_a_body_the_cap_cut_and_accepts_one_that_ends_at_it() {
        let image_cap = 3;
        let cap = json_response_cap(image_cap);
        let serve = |body: Vec<u8>| {
            let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
            listener.set_nonblocking(true).expect("nonblocking");
            let addr = listener.local_addr().expect("addr");
            let stop = Arc::new(AtomicBool::new(false));
            let stop_bg = Arc::clone(&stop);
            let server = std::thread::spawn(move || {
                let Some(mut stream) = accept_with_stop(&listener, &stop_bg) else {
                    return;
                };
                let mut req = [0u8; 1024];
                drop(stream.read(&mut req));
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: \
                     {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                drop(stream.write_all(head.as_bytes()));
                drop(stream.write_all(&body));
            });
            let egress = Egress::new();
            let mut sink = RecordingSink::new();
            let mut policy = open_policy(&mut sink);
            let req = Request::post(
                format!("http://{addr}/v1/images/generations"),
                b"{}".to_vec(),
            )
            .refusing_redirects()
            .stream_within(Duration::from_secs(10));
            let result = generate(&mut policy, &egress, req, image_cap, None);
            stop.store(true, Ordering::SeqCst);
            drop(server.join());
            result
        };

        // One byte past the cap is cut by it, whatever those bytes would have parsed as.
        let err = serve(vec![b' '; cap + 1]).expect_err("a cut body is refused");
        assert!(
            matches!(err, ImageError::TooLarge { usage: None }),
            "{err:?}"
        );

        // A body that ends exactly at the cap was not cut, so it is read as the JSON it is.
        let mut exact = br#"{"data":[{"b64_json":"Zm9v"}]}"#.to_vec();
        exact.resize(cap, b' ');
        let image = serve(exact).expect("a body ending at the cap is read");
        assert_eq!(image.byte_count, 3);
    }
}
