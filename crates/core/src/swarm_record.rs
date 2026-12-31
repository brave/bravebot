//! The lines of a swarm run's record.
//!
//! A swarm run keeps one file of JSON lines, written as the run goes, so an experiment can be
//! read back, compared and replayed. This module only builds the lines. Opening the file, its
//! mode and appending belong to `bravebot-agent`, since this crate does no I/O.
//!
//! # Format, version 1
//!
//! One JSON object per line, in the order things happened. Every object has `"v":1`, a
//! `"kind"` and `"at_ms"`. Numbers are unsigned integers. `at_ms` is the whole milliseconds from
//! the start of the turn that ran the swarm to the moment the line was written, read from a
//! monotonic clock, so two lines of one record can be subtracted and a figure can be cut at a
//! time. The one exception is `workers`, whose `at_ms` is the moment the count rose, which can be
//! before the lines written ahead of it, so `at_ms` does not rise from one line to the next across
//! the whole file. `delegate` is the delegate's number as the kernel
//! minted it (`d1`, `d2.1`). `round` counts the rounds of tool calls the delegate had completed
//! before the request, so a request sent again after a failure carries the same round.
//!
//! ```text
//! {"v":1,"kind":"organization","at_ms":N,"organization":"name"}
//! {"v":1,"kind":"workers","at_ms":N,"workers":N}
//! {"v":1,"kind":"delegate","at_ms":N,"delegate":"d1","definition":"reader","model":"m"|null,"effort":"high"|null}
//! {"v":1,"kind":"context","at_ms":N,"delegate":"d1","round":0,"label":"(T,pub)","messages":3}
//! {"v":1,"kind":"request","at_ms":N,"delegate":"d1","round":0,"purpose":"planner","provider":"p","model":"m","outcome":"answered"|"failed","tokens":N,"input_tokens":N,"output_tokens":N}
//! {"v":1,"kind":"request","at_ms":N,"delegate":"d1","round":0,"purpose":"compaction"|"processor"|"check"|"server"|"advisor"|"image"|"goal","outcome":"answered"|"failed","tokens":N,"input_tokens":N,"output_tokens":N}
//! {"v":1,"kind":"answer","at_ms":N,"delegate":"d1","round":0,"label":"(U,priv)","text":"..."|null,"reference":"ref:3"|null,"calls":N,"tool_calls":[{"id":"c1"|null,"name":"read_file","arguments":"{...}"|null}]}
//! ```
//!
//! A reader ignores a key it does not know. `tool_calls` is present only on a trusted answer, by
//! the rule below, and an answer line without it holds no calls.
//!
//! * `workers` is the most delegates the driver has seen running at once so far, counted from the
//!   start of a delegate's thread to its end, nested delegates included. It is written before a
//!   delegate's request whenever that number has risen since the last such line, so the run's
//!   worker count is the largest `workers` and the time a size was reached is its `at_ms`. That is
//!   when the count rose, which is earlier than the moment the line was written. It holds a
//!   number the driver counted and no byte of anything a model wrote.
//! * `delegate` is written once per delegate, before its first request, with the definition and
//!   the model and effort that run actually used, after the spawning turn's own were applied. The
//!   `at_ms` of the first one is the run's setup time: the time from the start of the turn to the
//!   first delegate.
//! * `context` is written before each request. Its `label` is the label of everything in the
//!   delegate's context at that moment: the meet of the integrity and the join of the
//!   confidentiality of every item put there so far. The conversation keeps no label for each
//!   message, so this is the running label and not one per item. A context only ever gets worse
//!   for integrity and more private, so the running label is an upper bound on each item's.
//!   `messages` is how many messages the request carries.
//! * `request` holds the counts the backend reported for one request, as `Served` does for a
//!   turn's own requests, written when the reply was counted, so the sum of `tokens` over the
//!   lines whose `at_ms` is no later than a time is the usage up to it. A request that failed
//!   after the backend measured it is written with `"outcome":"failed"`. The three counts are
//!   written only where the service stated the request's usage. A request whose service stated none
//!   has no `tokens`, `input_tokens` or `output_tokens` key, and a reader reads it as a request it
//!   did not measure, not as one of zero tokens or one of an estimated size. `purpose` is `planner` for
//!   a round reply, which pairs with the `answer` line of its round, and one of the other words
//!   for a request the delegate's context made besides its round replies: a compaction, a
//!   processor, a check, a check of a server's tool list, an advisor or an image. Those lines have no `provider` or `model`, pair
//!   with no answer, and count toward the same sum. A request a delegate's own child made is in
//!   the child's lines and in none of the parent's. A line with no `purpose` is a planner request.
//! * A replayed run writes its own `at_ms` and does not read them: the time a recorded run took is
//!   not replayed.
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

/// The line that says how many delegates the driver has seen running at once, and when.
pub fn workers_line(at_ms: u64, workers: usize) -> String {
    format!("{{\"v\":{VERSION},\"kind\":\"workers\",\"at_ms\":{at_ms},\"workers\":{workers}}}")
}

/// The line that says which organization the run was held to (DELEGATE-77). `organization` is the
/// name the person's own settings wrote.
pub fn organization_line(at_ms: u64, organization: &str) -> String {
    format!(
        "{{\"v\":{VERSION},\"kind\":\"organization\",\"at_ms\":{at_ms},\"organization\":{}}}",
        quoted(organization)
    )
}

/// The line that says which delegate this is, with the definition it was started from and the
/// model and effort it runs on.
pub fn delegate_line(
    at_ms: u64,
    delegate: &str,
    definition: &str,
    model: Option<&str>,
    effort: Option<&str>,
) -> String {
    format!(
        "{{\"v\":{VERSION},\"kind\":\"delegate\",\"at_ms\":{at_ms},\"delegate\":{},\"definition\":{},\"model\":{},\"effort\":{}}}",
        quoted(delegate),
        quoted(definition),
        optional(model),
        optional(effort),
    )
}

/// The line for the context a request is about to carry: its running label and how many messages.
pub fn context_line(
    at_ms: u64,
    delegate: &str,
    round: usize,
    label: Label,
    messages: usize,
) -> String {
    format!(
        "{{\"v\":{VERSION},\"kind\":\"context\",\"at_ms\":{at_ms},\"delegate\":{},\"round\":{round},\"label\":{},\"messages\":{messages}}}",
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
    /// Whether the service stated the usage the three counts come from. Where it did not, the
    /// line holds no count, so a default or an estimate is never written as a figure the service
    /// gave.
    pub stated: bool,
    /// Whether the request failed after the backend measured what it cost.
    pub failed: bool,
}

/// The `,"tokens":N,"input_tokens":N,"output_tokens":N` tail of a request line, or nothing where
/// the service stated no usage.
fn counts_tail(stated: bool, tokens: u64, input: u64, output: u64) -> String {
    if stated {
        format!(",\"tokens\":{tokens},\"input_tokens\":{input},\"output_tokens\":{output}")
    } else {
        String::new()
    }
}

/// The line for one round reply of the delegate's planner and what it cost.
pub fn request_line(at_ms: u64, delegate: &str, round: usize, counts: &Counts<'_>) -> String {
    let outcome = if counts.failed { "failed" } else { "answered" };
    format!(
        "{{\"v\":{VERSION},\"kind\":\"request\",\"at_ms\":{at_ms},\"delegate\":{},\"round\":{round},\"purpose\":\"planner\",\"provider\":{},\"model\":{},\"outcome\":\"{outcome}\"{}}}",
        quoted(delegate),
        quoted(counts.provider),
        quoted(counts.model),
        counts_tail(
            counts.stated,
            counts.tokens,
            counts.input_tokens,
            counts.output_tokens
        ),
    )
}

/// What a delegate's request other than a round reply was made for: the closed set the driver
/// assigns at each place it charges one, never from a reply or a tool result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spending {
    /// A summary that shortened the delegate's conversation.
    Compaction,
    /// A processor reading content nobody vouched for.
    Processor,
    /// A check over content nobody vouched for, before it is released.
    Check,
    /// The check on the tool list of a server the delegate was given.
    Server,
    /// An advisor's answer.
    Advisor,
    /// An image generated for the delegate.
    Image,
    /// The judge's request about the delegate's goal.
    Goal,
}

impl Spending {
    /// The word the line carries in `purpose`.
    pub fn word(self) -> &'static str {
        match self {
            Self::Compaction => "compaction",
            Self::Processor => "processor",
            Self::Check => "check",
            Self::Server => "server",
            Self::Advisor => "advisor",
            Self::Image => "image",
            Self::Goal => "goal",
        }
    }
}

/// The tokens one request that is not a round reply came to, as the backend counted them.
pub struct Spend {
    pub tokens: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    /// Whether the service stated the usage the three counts come from, as [`Counts::stated`].
    pub stated: bool,
    /// Whether the request did not complete after the backend measured what it cost.
    pub failed: bool,
}

/// The line for one request a delegate made besides its round replies, and what it cost.
///
/// It holds no provider and no model, because the driver does not hold them where these requests
/// are charged, and it is never paired with an answer: a replay reads only lines whose `purpose` is
/// `planner` or absent.
pub fn spend_line(
    at_ms: u64,
    delegate: &str,
    round: usize,
    purpose: Spending,
    spend: &Spend,
) -> String {
    let outcome = if spend.failed { "failed" } else { "answered" };
    format!(
        "{{\"v\":{VERSION},\"kind\":\"request\",\"at_ms\":{at_ms},\"delegate\":{},\"round\":{round},\"purpose\":\"{}\",\"outcome\":\"{outcome}\"{}}}",
        quoted(delegate),
        purpose.word(),
        counts_tail(
            spend.stated,
            spend.tokens,
            spend.input_tokens,
            spend.output_tokens
        ),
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
    at_ms: u64,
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
        "{{\"v\":{VERSION},\"kind\":\"answer\",\"at_ms\":{at_ms},\"delegate\":{},\"round\":{round},\"label\":{},\"text\":{},\"reference\":{},\"calls\":{}{tool_calls}}}",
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
        let line = answer_line(0, "d1", 0, Label::trusted_public(), Some(words), None, &[]);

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
            let line = answer_line(
                0,
                "d1",
                2,
                label,
                Some("SECRET-WORDS"),
                Some("ref:4"),
                &secret,
            );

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
            0,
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
            1500,
            "d1",
            1,
            &Counts {
                provider: "p",
                model: "m",
                tokens: 30,
                input_tokens: 20,
                output_tokens: 10,
                stated: true,
                failed: false,
            },
        );

        assert_eq!(
            line,
            r#"{"v":1,"kind":"request","at_ms":1500,"delegate":"d1","round":1,"purpose":"planner","provider":"p","model":"m","outcome":"answered","tokens":30,"input_tokens":20,"output_tokens":10}"#
        );
    }

    /// Rejects a writer that puts a zero or an estimate where the service stated no usage: the
    /// line has no count key at all, on a round reply and on every other purpose, so a reader
    /// cannot take it for a measured request.
    #[test]
    fn a_request_the_service_stated_no_usage_for_holds_no_count() {
        let round = request_line(
            1500,
            "d1",
            1,
            &Counts {
                provider: "p",
                model: "m",
                tokens: 7,
                input_tokens: 0,
                output_tokens: 7,
                stated: false,
                failed: false,
            },
        );
        let other = spend_line(
            7,
            "d1",
            3,
            Spending::Processor,
            &Spend {
                tokens: 7,
                input_tokens: 0,
                output_tokens: 7,
                stated: false,
                failed: true,
            },
        );

        assert_eq!(
            round,
            r#"{"v":1,"kind":"request","at_ms":1500,"delegate":"d1","round":1,"purpose":"planner","provider":"p","model":"m","outcome":"answered"}"#
        );
        assert_eq!(
            other,
            r#"{"v":1,"kind":"request","at_ms":7,"delegate":"d1","round":3,"purpose":"processor","outcome":"failed"}"#
        );
    }

    /// Rejects a spend line that writes a different word for a purpose, leaves a count out, writes
    /// a provider or a model it does not hold, or marks a failed request as answered.
    #[test]
    fn a_spend_line_holds_its_purpose_word_and_each_count() {
        let spend = |failed| Spend {
            tokens: 30,
            input_tokens: 20,
            output_tokens: 10,
            stated: true,
            failed,
        };

        assert_eq!(
            spend_line(7, "d1.2", 3, Spending::Compaction, &spend(false)),
            r#"{"v":1,"kind":"request","at_ms":7,"delegate":"d1.2","round":3,"purpose":"compaction","outcome":"answered","tokens":30,"input_tokens":20,"output_tokens":10}"#
        );
        assert!(
            spend_line(7, "d1", 0, Spending::Check, &spend(true))
                .contains(r#""purpose":"check","outcome":"failed""#)
        );
        for (purpose, word) in [
            (Spending::Processor, "processor"),
            (Spending::Server, "server"),
            (Spending::Advisor, "advisor"),
            (Spending::Image, "image"),
            (Spending::Goal, "goal"),
        ] {
            let line = spend_line(0, "d1", 0, purpose, &spend(false));
            assert!(line.contains(&format!(r#""purpose":"{word}""#)), "{line}");
            assert!(
                !line.contains("provider") && !line.contains("\"model\""),
                "{line}"
            );
        }
    }

    /// Rejects a line that leaves the time out, or writes the same time for every kind of line, or
    /// writes the worker count where the time belongs: a reader subtracts these figures and cuts a
    /// request's tokens at a time.
    #[test]
    fn every_line_carries_the_time_it_was_written_at() {
        let label = Label::trusted_public();
        assert_eq!(
            workers_line(42, 3),
            r#"{"v":1,"kind":"workers","at_ms":42,"workers":3}"#
        );
        let delegate = delegate_line(7, "d1", "reader", Some("m"), None);
        let context = context_line(8, "d1", 0, label, 2);
        let answer = answer_line(9, "d1", 0, label, Some("w"), None, &[]);
        assert!(
            delegate.contains(r#""kind":"delegate","at_ms":7,"#),
            "{delegate}"
        );
        assert!(
            context.contains(r#""kind":"context","at_ms":8,"#),
            "{context}"
        );
        assert!(answer.contains(r#""kind":"answer","at_ms":9,"#), "{answer}");
        for line in [&delegate, &context, &answer] {
            assert!(line.starts_with('{') && line.ends_with('}'), "{line}");
            assert!(!line.contains('\n'), "{line}");
        }
    }
}
