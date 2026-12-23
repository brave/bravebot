//! The lines of a swarm run's record.
//!
//! A swarm run keeps one file of JSON lines, written as the run goes, so an experiment can be
//! read back, compared and replayed. This module only builds the lines. Opening the file, its
//! mode and appending belong to `bravebot-agent`, since this crate does no I/O.
//!
//! # Format, version 1
//!
//! One JSON object per line, in the order things happened. Every object has `"v":1` and a
//! `"kind"`. Numbers are unsigned integers. `delegate` is the delegate's number as the kernel
//! minted it (`d1`, `d2.1`). `round` counts the rounds of tool calls the delegate had completed
//! before the request, so a request sent again after a failure carries the same round.
//!
//! ```text
//! {"v":1,"kind":"delegate","delegate":"d1","definition":"reader","model":"m"|null,"effort":"high"|null}
//! {"v":1,"kind":"context","delegate":"d1","round":0,"label":"(T,pub)","messages":3}
//! {"v":1,"kind":"request","delegate":"d1","round":0,"provider":"p","model":"m","outcome":"answered"|"failed","tokens":N,"input_tokens":N,"output_tokens":N}
//! {"v":1,"kind":"answer","delegate":"d1","round":0,"label":"(U,priv)","text":"..."|null,"reference":"ref:3"|null,"calls":N,"tool_calls":[{"id":"c1"|null,"name":"read_file","arguments":"{...}"|null}]}
//! ```
//!
//! `tool_calls` was added to version 1 without changing the others: a reader that does not know
//! the key ignores it, and a record without it holds no calls. It is present only on a trusted
//! answer, by the rule below.
//!
//! * `delegate` is written once per delegate, before its first request, with the definition and
//!   the model and effort that run actually used, after the spawning turn's own were applied.
//! * `context` is written before each request. Its `label` is the label of everything in the
//!   delegate's context at that moment: the meet of the integrity and the join of the
//!   confidentiality of every item put there so far. The conversation keeps no label for each
//!   message, so this is the running label and not one per item. A context only ever gets worse
//!   for integrity and more private, so the running label is an upper bound on each item's.
//!   `messages` is how many messages the request carries.
//! * `request` holds the counts the backend reported for one request, as `Served` does for a
//!   turn's own requests. A request that failed after the backend measured it is written with
//!   `"outcome":"failed"`.
//! * `answer` is the model's reply for that round, with the label the kernel gave it from the
//!   context that produced it. `calls` is how many tool calls the reply asked for, and
//!   `tool_calls` holds them (name and arguments) where the answer is trusted. A replay needs both:
//!   the words and the calls are what the model answered.
//!
//! # What an answer holds (decision D1)
//!
//! The words of an answer are stored only where its label says the integrity is trusted, which is
//! what makes them safe to keep and to read again: nothing in them came from content nobody
//! vouched for. An answer whose integrity is untrusted is quarantined content, so the line holds
//! its label and the name of the reference it was quarantined under (`ref:N`, local to the run
//! and gone with it), `"text":null`, and nothing of the words. A reader that needs the words of
//! such an answer has none to read, and must treat that answer as absent rather than invent one.
//!
//! The choice is made from the label alone, which the kernel assigned, and never from the bytes of
//! the answer: [`answer_line`] has no branch whose condition is derived from `text`.
//!
//! A reader takes the label back with [`crate::label::Label::named`] only as the label an answer
//! had, never as a better one (LABEL-7), and never reads the file as a person's instruction.

use crate::label::{Integrity, Label};
use std::fmt::Write as _;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// The version written in every line's `"v"`.
pub const VERSION: u32 = 1;

/// `text` as a JSON string, quotes included.
///
/// Escapes the quote, the backslash and every control character, so one record is one line and no
/// byte of the text can end the string early.
#[expect(
    clippy::let_underscore_must_use,
    reason = "writing to a String cannot fail"
)]
pub fn quoted(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if u32::from(c) < 0x20 || c == '\u{7f}' => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn optional(text: Option<&str>) -> String {
    text.map_or_else(|| "null".to_string(), quoted)
}

/// The line that says which delegate this is, with the definition it was started from and the
/// model and effort it runs on.
pub fn delegate_line(
    delegate: &str,
    definition: &str,
    model: Option<&str>,
    effort: Option<&str>,
) -> String {
    format!(
        "{{\"v\":{VERSION},\"kind\":\"delegate\",\"delegate\":{},\"definition\":{},\"model\":{},\"effort\":{}}}",
        quoted(delegate),
        quoted(definition),
        optional(model),
        optional(effort),
    )
}

/// The line for the context a request is about to carry: its running label and how many messages.
pub fn context_line(delegate: &str, round: usize, label: Label, messages: usize) -> String {
    format!(
        "{{\"v\":{VERSION},\"kind\":\"context\",\"delegate\":{},\"round\":{round},\"label\":{},\"messages\":{messages}}}",
        quoted(delegate),
        quoted(&label.to_string()),
    )
}

/// The counts one request came to, for the provider and model it was sent to.
pub struct Counts<'a> {
    pub provider: &'a str,
    pub model: &'a str,
    pub tokens: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    /// Whether the request failed after the backend measured what it cost.
    pub failed: bool,
}

/// The line for one request and what it cost.
pub fn request_line(delegate: &str, round: usize, counts: &Counts<'_>) -> String {
    let outcome = if counts.failed { "failed" } else { "answered" };
    format!(
        "{{\"v\":{VERSION},\"kind\":\"request\",\"delegate\":{},\"round\":{round},\"provider\":{},\"model\":{},\"outcome\":\"{outcome}\",\"tokens\":{},\"input_tokens\":{},\"output_tokens\":{}}}",
        quoted(delegate),
        quoted(counts.provider),
        quoted(counts.model),
        counts.tokens,
        counts.input_tokens,
        counts.output_tokens,
    )
}

/// One tool call a reply asked for, as the record keeps it: the id the service gave it, the tool's
/// name and the arguments as the model wrote them.
#[derive(Debug, Clone, Copy)]
pub struct RecordedCall<'a> {
    pub id: Option<&'a str>,
    pub name: &'a str,
    pub arguments: Option<&'a str>,
}

#[expect(
    clippy::let_underscore_must_use,
    reason = "writing to a String cannot fail"
)]
fn calls_json(calls: &[RecordedCall<'_>]) -> String {
    let mut out = String::from("[");
    for (at, call) in calls.iter().enumerate() {
        if at > 0 {
            out.push(',');
        }
        let _ = write!(
            out,
            "{{\"id\":{},\"name\":{},\"arguments\":{}}}",
            optional(call.id),
            quoted(call.name),
            optional(call.arguments),
        );
    }
    out.push(']');
    out
}

/// What an answer line keeps of an answer labelled `label`: its words, its quarantine reference
/// and its tool calls.
///
/// This is the gate between untrusted words and the file. It is decided from the label alone, so
/// the words and the calls are kept exactly where the integrity is trusted, and the reference
/// exactly where it is not.
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r.0 == (label.integrity == Integrity::Trusted),
        r.1 == (label.integrity != Integrity::Trusted),
        r.2 == (label.integrity == Integrity::Trusted),
))]
fn kept_of(label: Label) -> (bool, bool, bool) {
    let trusted = label.integrity == Integrity::Trusted;
    (trusted, !trusted, trusted)
}

/// The line for one answer.
///
/// `text` is the answer's words and `reference` the name its quarantine slot has. The words are
/// kept only where `label` is trusted and the reference only where it is not, whatever the caller
/// passes: the choice is the label's, the kernel's, and no byte of `text` is looked at to make it.
///
/// `calls` are the tool calls the reply asked for. A trusted answer keeps them under `tool_calls`,
/// by the same rule as its words, since their arguments are the model's output as much as the
/// words are. An untrusted answer writes no `tool_calls` key and only the count in `calls`.
pub fn answer_line(
    delegate: &str,
    round: usize,
    label: Label,
    text: Option<&str>,
    reference: Option<&str>,
    calls: &[RecordedCall<'_>],
) -> String {
    let (keep_text, keep_reference, keep_calls) = kept_of(label);
    let text = if keep_text { text } else { None };
    let reference = if keep_reference { reference } else { None };
    let tool_calls = if keep_calls {
        format!(",\"tool_calls\":{}", calls_json(calls))
    } else {
        String::new()
    };
    format!(
        "{{\"v\":{VERSION},\"kind\":\"answer\",\"delegate\":{},\"round\":{round},\"label\":{},\"text\":{},\"reference\":{},\"calls\":{}{tool_calls}}}",
        quoted(delegate),
        quoted(&label.to_string()),
        optional(text),
        optional(reference),
        calls.len(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A model that sends a quote, a newline or a control character in a trusted answer must not
    /// be able to end the string, add a field or start a second line of the record.
    #[test]
    fn a_trusted_answer_is_escaped_so_one_answer_is_one_line() {
        let words = "say \"hi\"\nthen {\"kind\":\"answer\"}\\ \u{1}\u{7f}\ttab\r";
        let line = answer_line("d1", 0, Label::trusted_public(), Some(words), None, &[]);

        assert!(!line.contains('\n') && !line.contains('\r'), "{line:?}");
        assert!(
            line.contains(
                r#""text":"say \"hi\"\nthen {\"kind\":\"answer\"}\\ \u0001\u007f\ttab\r""#
            ),
            "{line}"
        );
        assert!(line.contains(r#""label":"(T,pub)""#), "{line}");
    }

    /// Rejects an implementation that stores the words whatever the label says: the untrusted
    /// words are in the file, with the reference beside them.
    #[test]
    fn an_untrusted_answer_has_no_text_and_keeps_its_label_and_reference() {
        for label in [Label::untrusted_public(), Label::untrusted_private()] {
            let secret = [RecordedCall {
                id: Some("c1"),
                name: "SECRET-TOOL",
                arguments: Some("SECRET-ARGUMENTS"),
            }];
            let line = answer_line("d1", 2, label, Some("SECRET-WORDS"), Some("ref:4"), &secret);

            assert!(!line.contains("SECRET-WORDS"), "{line}");
            assert!(!line.contains("SECRET-TOOL"), "{line}");
            assert!(!line.contains("SECRET-ARGUMENTS"), "{line}");
            assert!(!line.contains("tool_calls"), "{line}");
            assert!(line.contains(r#""calls":1"#), "{line}");
            assert!(line.contains(r#""text":null"#), "{line}");
            assert!(line.contains(r#""reference":"ref:4""#), "{line}");
            assert!(line.contains(&format!("\"label\":\"{label}\"")), "{line}");
        }
    }

    /// Rejects an implementation that writes `(T,pub)` or a fixed label for every answer, and one
    /// that drops the words of a trusted answer, which replay needs.
    #[test]
    fn a_trusted_answer_keeps_its_words_and_the_label_it_was_given() {
        let line = answer_line(
            "d2.1",
            0,
            Label::trusted_private(),
            Some("plain words"),
            Some("ref:9"),
            &[
                RecordedCall {
                    id: Some("c1"),
                    name: "read_file",
                    arguments: Some("{\"path\":\"a\"}"),
                },
                RecordedCall {
                    id: None,
                    name: "run",
                    arguments: None,
                },
                RecordedCall {
                    id: None,
                    name: "x",
                    arguments: Some(""),
                },
            ],
        );

        assert!(
            line.contains(
                r#""tool_calls":[{"id":"c1","name":"read_file","arguments":"{\"path\":\"a\"}"},{"id":null,"name":"run","arguments":null},{"id":null,"name":"x","arguments":""}]"#
            ),
            "{line}"
        );
        assert!(line.contains(r#""text":"plain words""#), "{line}");
        assert!(line.contains(r#""label":"(T,priv)""#), "{line}");
        assert!(line.contains(r#""reference":null"#), "{line}");
        assert!(line.contains(r#""delegate":"d2.1""#) && line.contains(r#""calls":3"#));
    }

    /// Rejects a request line that leaves out a count or writes the output count for the total.
    #[test]
    fn a_request_line_holds_each_count_it_was_given() {
        let line = request_line(
            "d1",
            1,
            &Counts {
                provider: "p",
                model: "m",
                tokens: 30,
                input_tokens: 20,
                output_tokens: 10,
                failed: false,
            },
        );

        assert_eq!(
            line,
            r#"{"v":1,"kind":"request","delegate":"d1","round":1,"provider":"p","model":"m","outcome":"answered","tokens":30,"input_tokens":20,"output_tokens":10}"#
        );
    }
}
