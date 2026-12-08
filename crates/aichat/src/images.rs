//! Client for OpenAI-style `/images/generations` endpoints (`docs/specs/tools/image-generate.md`).
//!
//! Runs outside the driver: decodes the HTTP JSON envelope through [`Policy::decode_transport`],
//! extracts only the first `data[0].b64_json` image bytes and numeric `usage` counters (ignoring
//! `revised_prompt` and any server prose), and returns the decoded image bytes re-labelled with
//! the stream's label so the driver can write them without inspecting or branching on response
//! bytes.

use crate::protocol::Usage;
use bravebot_core::cancel::Cancel;
use bravebot_core::event::Sink;
use bravebot_core::label::Label;
use bravebot_core::policy::Policy;
use bravebot_core::value::Labelled;
use bravebot_net::{Egress, EgressError, Request};
use serde_json::Value;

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
    Cancelled,
    TooLarge,
    Malformed,
    Failed,
}

/// Maximum raw JSON response bytes accepted for a given decoded image byte cap.
pub fn json_response_cap(image_cap: usize) -> usize {
    image_cap
        .saturating_div(3)
        .saturating_add(1)
        .saturating_mul(4)
        .saturating_add(JSON_ENVELOPE_OVERHEAD)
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
    let mut stream = egress
        .fetch_streaming(policy, request, Label::untrusted_public(), cancel)
        .map_err(ImageError::Egress)?
        .capped_at(json_response_cap(image_cap));
    let label = stream.label();
    let decoding = policy.decode_transport("images", label);

    let mut raw = Vec::new();
    loop {
        if cancel.is_some_and(Cancel::is_cancelled) {
            return Err(ImageError::Cancelled);
        }
        match stream.next_chunk() {
            Ok(Some(piece)) => {
                let (bytes, _) = decoding.decode(piece);
                raw.extend_from_slice(&bytes);
            }
            Ok(None) => break,
            Err(_) => return Err(ImageError::Failed),
        }
    }
    if stream.truncated() {
        return Err(ImageError::TooLarge);
    }

    let (decoded, usage) = decode_image_response(&raw, image_cap)?;
    if cancel.is_some_and(Cancel::is_cancelled) {
        return Err(ImageError::Cancelled);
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
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let output = usage
        .get("output_tokens")
        .or_else(|| usage.get("completion_tokens"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let total = usage
        .get("total_tokens")
        .and_then(Value::as_u64)
        .unwrap_or_else(|| input.saturating_add(output));
    let (prompt_tokens, completion_tokens) = if input == 0 && output == 0 && total > 0 {
        (0, total)
    } else {
        (input, output)
    };
    Usage {
        prompt_tokens,
        completion_tokens,
        ..Usage::default()
    }
}

/// Decode standard RFC 4648 base64, ignoring ASCII whitespace and rejecting invalid characters,
/// mis-sized inputs, bad padding, or non-zero trailing bits.
fn decode_base64(input: &str) -> Option<Vec<u8>> {
    let cleaned: Vec<u8> = input
        .bytes()
        .filter(|byte| !byte.is_ascii_whitespace())
        .collect();
    if cleaned.is_empty() || !cleaned.len().is_multiple_of(4) {
        return None;
    }

    let value_of = |byte: u8| -> Option<u8> {
        match byte {
            b'A'..=b'Z' => Some(byte - b'A'),
            b'a'..=b'z' => Some(byte - b'a' + 26),
            b'0'..=b'9' => Some(byte - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    };

    let mut out = Vec::with_capacity((cleaned.len() / 4) * 3);
    let total_chunks = cleaned.len() / 4;
    for (index, chunk) in cleaned.as_chunks::<4>().0.iter().enumerate() {
        let is_last = index + 1 == total_chunks;
        let a = value_of(chunk[0])?;
        let b = value_of(chunk[1])?;
        match (chunk[2], chunk[3]) {
            (b'=', b'=') if is_last => {
                if (b & 0x0f) != 0 {
                    return None;
                }
                out.push((a << 2) | (b >> 4));
            }
            (c, b'=') if is_last => {
                let c = value_of(c)?;
                if (c & 0x03) != 0 {
                    return None;
                }
                out.push((a << 2) | (b >> 4));
                out.push((b << 4) | (c >> 2));
            }
            (c, d) => {
                let c = value_of(c)?;
                let d = value_of(d)?;
                out.push((a << 2) | (b >> 4));
                out.push((b << 4) | (c >> 2));
                out.push((c << 6) | d);
            }
        }
    }
    Some(out)
}

/// Decode the first base64 image payload and optional usage from an `/images/generations` JSON
/// response body. Never reads `revised_prompt` or any error prose.
fn decode_image_response(body: &[u8], image_cap: usize) -> Result<(Vec<u8>, Usage), ImageError> {
    let root: Value = serde_json::from_slice(body).map_err(|_| ImageError::Malformed)?;
    let b64 = root
        .get("data")
        .and_then(Value::as_array)
        .and_then(|items| items.first())
        .and_then(|item| item.get("b64_json"))
        .and_then(Value::as_str)
        .ok_or(ImageError::Malformed)?;
    let decoded = decode_base64(b64).ok_or(ImageError::Malformed)?;
    if decoded.is_empty() {
        return Err(ImageError::Malformed);
    }
    if decoded.len() > image_cap {
        return Err(ImageError::TooLarge);
    }
    let usage = extract_usage(&root);
    Ok((decoded, usage))
}

#[cfg(test)]
mod tests {
    use super::*;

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

        assert!(matches!(
            decode_image_response(body.as_bytes(), 4),
            Err(ImageError::TooLarge)
        ));
        assert!(matches!(
            decode_image_response(br#"{"data":[{"url":"https://example.invalid/a.png"}]}"#, 64),
            Err(ImageError::Malformed)
        ));
    }
}
