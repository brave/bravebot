//! What the session knows about the assistant's reply, so a barge-in says how much of it the
//! person heard.
//!
//! The model finishes generating a reply well before the speaker finishes playing it, so the
//! reply's transcript arrives while its audio is still queued. A transcript recorded then holds
//! words the person may never hear. [`Replies`] holds the transcript until the audio has played,
//! and cuts it to the heard part when the person speaks first.
//!
//! Nothing here reads the words of a transcript: it is counted in characters and carried.

use crate::audio::SAMPLE_RATE;
use crate::openai::MOST_LINE_CHARS;
use std::collections::VecDeque;

/// Responses remembered after they ended or were cut off, so audio and transcripts that are still
/// in flight for one are recognised.
const REMEMBERED: usize = 16;

/// What a barge-in asks the session to send to the provider.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct BargeIn {
    /// Whether a response was being generated, so a cancel is sent. A cancel with no response
    /// active makes the API answer with an error.
    pub(crate) cancel: bool,
    /// The audio item to truncate and how many milliseconds of it were heard, when some of its
    /// audio was queued and never played.
    pub(crate) truncate: Option<(String, u64)>,
}

/// A reply's transcript, ready to be recorded, with the provider's id for the reply's item. The id
/// is empty where the reply had no audio item, as a text-only reply has none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Spoken {
    pub(crate) text: String,
    pub(crate) item_id: String,
}

/// One reply's audio, and the transcript that goes with it.
#[derive(Debug)]
struct Reply {
    response_id: String,
    item_id: String,
    /// Samples handed to the speaker for this reply.
    queued: usize,
    /// The finished transcript, held until the audio has played.
    text: Option<String>,
    /// The model has finished generating this reply's audio.
    generated: bool,
}

impl Reply {
    fn answers(&self, response_id: &str) -> bool {
        response_id.is_empty() || self.response_id.is_empty() || self.response_id == response_id
    }
}

/// A response the person spoke over, and how much of its audio they heard.
#[derive(Debug)]
struct Cut {
    response_id: String,
    item_id: String,
    heard: usize,
    queued: usize,
}

/// The assistant's current reply and the responses the session has finished with.
#[derive(Debug, Default)]
pub(crate) struct Replies {
    /// The response being generated, from `response.created` until it is done or cancelled.
    active: Option<String>,
    /// Responses that are over. Audio that arrives for one is not played.
    ended: VecDeque<String>,
    /// Responses the person spoke over. A transcript that arrives for one is cut.
    cut: VecDeque<Cut>,
    current: Option<Reply>,
    /// Transcripts ready to be recorded, in order.
    said: Vec<Spoken>,
    /// The session answers in text only, so no audio is queued and nothing is cut by what was
    /// heard: a reply is recorded as it was received.
    text_only: bool,
    /// The text received so far for the response being generated, in a text-only session. It is
    /// recorded when the person speaks over the response before its text is complete.
    received: Option<(String, String)>,
    /// Responses whose received text was recorded at a barge-in. Their complete text, if it still
    /// arrives, is not recorded again.
    recorded: VecDeque<String>,
}

impl Replies {
    /// The replies of a session that answers in text only.
    pub(crate) fn text_only() -> Self {
        Self {
            text_only: true,
            ..Self::default()
        }
    }

    /// A piece of the text of `response_id` arrived. Kept only in a text-only session, for a
    /// barge-in before the text is complete.
    pub(crate) fn text_delta(&mut self, response_id: &str, delta: &str) {
        if !self.text_only {
            return;
        }
        match &mut self.received {
            // A server can send deltas without end, so what is held stops at a line's length.
            Some((id, text)) if id == response_id => {
                let room = MOST_LINE_CHARS.saturating_sub(text.chars().count());
                text.extend(delta.chars().take(room));
            }
            _ => self.received = Some((response_id.to_string(), delta.to_string())),
        }
    }

    /// Whether a response is being generated, from `response.created` until it is done or
    /// cancelled. A new response asked for now would be refused by the API.
    pub(crate) fn is_active(&self) -> bool {
        self.active.is_some()
    }

    /// A response started. A reply still waiting on its audio is recorded as it stands, since
    /// the new response follows it.
    pub(crate) fn created(&mut self, response_id: String) {
        self.finish_current();
        self.active = Some(response_id);
    }

    /// Audio of `item_id` of `response_id` arrived. Returns whether to play it: audio of a
    /// response that already ended is not played, so a cancelled reply does not resume.
    pub(crate) fn audio(&mut self, response_id: &str, item_id: &str, samples: usize) -> bool {
        if self.has_ended(response_id) {
            return false;
        }
        let continues = self
            .current
            .as_ref()
            .is_some_and(|reply| reply.response_id == response_id && reply.item_id == item_id);
        if !continues {
            self.finish_current();
            self.current = Some(Reply {
                response_id: response_id.to_string(),
                item_id: item_id.to_string(),
                queued: 0,
                text: None,
                generated: false,
            });
        }
        if let Some(reply) = &mut self.current {
            reply.queued = reply.queued.saturating_add(samples);
        }
        true
    }

    /// The model finished generating the audio of the current reply.
    pub(crate) fn audio_generated(&mut self) {
        if let Some(reply) = &mut self.current {
            reply.generated = true;
        }
    }

    /// The transcript of `response_id` is complete.
    pub(crate) fn text_done(&mut self, response_id: &str, text: String) {
        if self
            .received
            .as_ref()
            .is_some_and(|(id, _)| id == response_id)
        {
            self.received = None;
        }
        if let Some(at) = self
            .recorded
            .iter()
            .position(|id| !response_id.is_empty() && id == response_id)
        {
            self.recorded.remove(at);
            return;
        }
        if let Some(at) = self
            .cut
            .iter()
            .position(|cut| !response_id.is_empty() && cut.response_id == response_id)
            && let Some(cut) = self.cut.remove(at)
        {
            let item_id = cut.item_id;
            self.said.extend(
                heard_part(text, cut.heard, cut.queued).map(|text| Spoken { text, item_id }),
            );
            return;
        }
        match &mut self.current {
            Some(reply) if reply.answers(response_id) => reply.text = Some(text),
            _ => self.said.push(Spoken {
                text,
                item_id: String::new(),
            }),
        }
    }

    /// `response_id` finished or was cancelled.
    pub(crate) fn response_ended(&mut self, response_id: &str) {
        if self.active.as_deref() == Some(response_id) {
            self.active = None;
        }
        remember(&mut self.ended, response_id.to_string());
        if let Some(reply) = &mut self.current
            && reply.answers(response_id)
        {
            reply.generated = true;
        }
    }

    /// The person started speaking. `pending` is how many samples of queued audio the speaker has
    /// not played. Records the heard part of the reply and says what to send the provider.
    pub(crate) fn barge_in(&mut self, pending: usize) -> BargeIn {
        let cancelled = self.active.take();
        if self.text_only {
            self.record_received(cancelled.as_deref());
        }
        let mut truncate = None;
        let mut spoken_over = None;
        if let Some(reply) = self.current.take() {
            let heard = reply.queued.saturating_sub(pending);
            if pending > 0 && heard < reply.queued && !reply.item_id.is_empty() {
                truncate = Some((reply.item_id.clone(), milliseconds(heard)));
            }
            if let Some(text) = reply.text {
                let item_id = reply.item_id.clone();
                self.said.extend(
                    heard_part(text, heard, reply.queued).map(|text| Spoken { text, item_id }),
                );
            } else {
                remember(
                    &mut self.cut,
                    Cut {
                        response_id: reply.response_id.clone(),
                        item_id: reply.item_id.clone(),
                        heard,
                        queued: reply.queued,
                    },
                );
            }
            remember(&mut self.ended, reply.response_id.clone());
            spoken_over = Some(reply.response_id);
        }
        if let Some(response_id) = &cancelled {
            remember(&mut self.ended, response_id.clone());
            if !self.text_only && spoken_over.as_ref() != Some(response_id) {
                // Cancelled before any of its audio was queued: none of it was heard.
                remember(
                    &mut self.cut,
                    Cut {
                        response_id: response_id.clone(),
                        item_id: String::new(),
                        heard: 0,
                        queued: 0,
                    },
                );
            }
        }
        BargeIn {
            cancel: cancelled.is_some(),
            truncate,
        }
    }

    /// Release the transcript of a reply whose audio has all played. `pending` is how many
    /// samples the speaker has not played.
    pub(crate) fn played_out(&mut self, pending: usize) {
        let Some(reply) = &mut self.current else {
            return;
        };
        if reply.generated
            && pending == 0
            && let Some(text) = reply.text.take()
        {
            self.said.push(Spoken {
                text,
                item_id: reply.item_id.clone(),
            });
        }
    }

    /// The transcripts ready to be recorded.
    pub(crate) fn take_said(&mut self) -> Vec<Spoken> {
        std::mem::take(&mut self.said)
    }

    /// Record the text received for the cancelled response, since the person spoke before its
    /// text was complete and nothing was played to cut it by.
    fn record_received(&mut self, cancelled: Option<&str>) {
        let Some((id, text)) = self.received.take() else {
            return;
        };
        if cancelled != Some(id.as_str()) {
            self.received = Some((id, text));
            return;
        }
        if !text.is_empty() {
            self.said.push(Spoken {
                text,
                item_id: String::new(),
            });
            remember(&mut self.recorded, id);
        }
    }

    fn finish_current(&mut self) {
        if let Some(reply) = self.current.take()
            && let Some(text) = reply.text
        {
            self.said.push(Spoken {
                text,
                item_id: reply.item_id,
            });
        }
    }

    fn has_ended(&self, response_id: &str) -> bool {
        !response_id.is_empty() && self.ended.iter().any(|id| id == response_id)
    }
}

/// Keep `item` among the last [`REMEMBERED`] of `kept`.
fn remember<T>(kept: &mut VecDeque<T>, item: T) {
    if kept.len() >= REMEMBERED {
        kept.pop_front();
    }
    kept.push_back(item);
}

/// How long `samples` of 24 kHz audio last, in milliseconds.
fn milliseconds(samples: usize) -> u64 {
    u64::try_from(samples)
        .unwrap_or(u64::MAX)
        .saturating_mul(1000)
        / u64::from(SAMPLE_RATE)
}

/// The share of `text` that `heard` of `queued` samples stand for, counted in characters. The
/// words are not read, so a cut can fall inside one. Nothing when no audio was queued or none of
/// it was heard.
fn heard_part(text: String, heard: usize, queued: usize) -> Option<String> {
    if queued == 0 {
        return None;
    }
    if heard >= queued {
        return (!text.is_empty()).then_some(text);
    }
    let keep = text.chars().count().saturating_mul(heard) / queued;
    (keep > 0).then(|| text.chars().take(keep).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The deltas held for a barge-in stop at a line's length. Rejects a buffer that appends
    /// every delta the server sends.
    #[test]
    fn the_text_held_from_deltas_stops_at_a_line() {
        let mut replies = Replies::text_only();
        replies.created("r".to_string());
        for _ in 0..3 {
            replies.text_delta("r", &"€".repeat(MOST_LINE_CHARS - 1));
        }
        let held = replies
            .received
            .as_ref()
            .map(|(_, text)| text.chars().count());
        assert_eq!(held, Some(MOST_LINE_CHARS));
    }

    /// The transcripts ready to be recorded, without their item ids.
    fn texts(replies: &mut Replies) -> Vec<String> {
        replies
            .take_said()
            .into_iter()
            .map(|said| said.text)
            .collect()
    }

    /// The reply is cut by characters, so a multi-byte character is never split and the cut does
    /// not panic. Rejects a cut that slices the string by byte offset.
    #[test]
    fn the_heard_part_is_counted_in_characters_and_not_bytes() {
        assert_eq!(
            heard_part("héllo wörld".to_string(), 1, 2),
            Some("héllo".to_string())
        );
        assert_eq!(
            heard_part("ééééé".to_string(), 3, 5),
            Some("ééé".to_string())
        );
    }

    /// Nothing heard records nothing, and everything heard records the whole transcript.
    /// Rejects a cut that records an empty reply, or that drops the last character of a reply
    /// that played in full.
    #[test]
    fn nothing_heard_records_nothing_and_all_heard_records_everything() {
        assert_eq!(heard_part("hello".to_string(), 0, 10), None);
        assert_eq!(
            heard_part("hello".to_string(), 10, 10),
            Some("hello".to_string())
        );
        assert_eq!(heard_part("hello".to_string(), 3, 0), None);
    }

    /// A reply is recorded only once the model has finished it and the speaker has played it all.
    /// Rejects recording the transcript when it arrives, while its audio is still queued.
    #[test]
    fn a_transcript_waits_for_the_audio_to_play() {
        let mut replies = Replies::default();
        replies.created("r1".to_string());
        assert!(replies.audio("r1", "i1", 4800));
        replies.text_done("r1", "hello there".to_string());
        replies.played_out(4800);
        assert!(
            texts(&mut replies).is_empty(),
            "recorded before the model finished"
        );

        replies.response_ended("r1");
        replies.played_out(2400);
        assert!(
            texts(&mut replies).is_empty(),
            "recorded while audio was queued"
        );

        replies.played_out(0);
        assert_eq!(texts(&mut replies), ["hello there"]);
        replies.played_out(0);
        assert!(texts(&mut replies).is_empty(), "recorded twice");
    }

    /// A reply is recorded with the id of the audio item it was spoken as, whether it played in
    /// full or was cut off. Rejects dropping the id where the transcript is taken.
    #[test]
    fn a_recorded_reply_keeps_the_item_id_of_its_audio() {
        let mut replies = Replies::default();
        replies.created("r1".to_string());
        replies.audio("r1", "i1", 4800);
        replies.text_done("r1", "abcd".to_string());
        replies.response_ended("r1");
        replies.played_out(0);
        assert_eq!(
            replies.take_said(),
            [Spoken {
                text: "abcd".to_string(),
                item_id: "i1".to_string()
            }]
        );

        replies.created("r2".to_string());
        replies.audio("r2", "i2", 4800);
        replies.barge_in(2400);
        replies.text_done("r2", "abcd".to_string());
        assert_eq!(
            replies.take_said(),
            [Spoken {
                text: "ab".to_string(),
                item_id: "i2".to_string()
            }]
        );
    }

    /// A text-only reply interrupted before its text is complete is recorded as received, and
    /// the complete text that may still arrive is not recorded again. Rejects a barge-in that
    /// cuts a reply by audio heard when none was queued, which drops the whole reply.
    #[test]
    fn a_text_reply_interrupted_before_it_is_complete_is_recorded_as_received() {
        let mut replies = Replies::text_only();
        replies.created("r1".to_string());
        replies.text_delta("r1", "hello ");
        replies.text_delta("r1", "wor");

        let barge = replies.barge_in(0);

        assert_eq!(
            barge,
            BargeIn {
                cancel: true,
                truncate: None,
            }
        );
        assert_eq!(texts(&mut replies), ["hello wor"]);
        replies.text_done("r1", "hello world".to_string());
        assert!(replies.take_said().is_empty(), "recorded twice");
    }

    /// A text-only reply that is complete is recorded whole, and a barge-in afterwards records
    /// nothing more. Rejects keeping the deltas of a finished reply and recording them again.
    #[test]
    fn a_complete_text_reply_is_not_recorded_again_by_a_barge_in() {
        let mut replies = Replies::text_only();
        replies.created("r1".to_string());
        replies.text_delta("r1", "hello");
        replies.text_done("r1", "hello".to_string());
        assert_eq!(texts(&mut replies), ["hello"]);
        replies.barge_in(0);
        assert!(replies.take_said().is_empty());
    }

    /// A text-only response cancelled before any text arrived records nothing at the cancel, and
    /// its complete text is recorded when it arrives. Rejects treating it like a spoken reply
    /// cancelled before any audio, which is marked unheard and drops the text from the transcript.
    #[test]
    fn a_text_reply_cancelled_before_any_text_is_recorded_when_its_text_arrives() {
        let mut replies = Replies::text_only();
        replies.created("r1".to_string());
        replies.barge_in(0);
        assert!(replies.take_said().is_empty());
        replies.text_done("r1", "whole".to_string());
        assert_eq!(texts(&mut replies), ["whole"]);
    }

    /// A reply with no audio is recorded at once. Rejects holding a text-only reply forever.
    #[test]
    fn a_reply_with_no_audio_is_recorded_at_once() {
        let mut replies = Replies::default();
        replies.created("r1".to_string());
        replies.text_done("r1", "written reply".to_string());
        assert_eq!(texts(&mut replies), ["written reply"]);
    }

    /// A barge-in truncates at the samples that played, records that share of the transcript, and
    /// cancels the response that was being generated. A second one cancels nothing.
    #[test]
    fn a_barge_in_truncates_at_the_heard_duration_and_records_the_heard_share() {
        let mut replies = Replies::default();
        replies.created("r1".to_string());
        assert!(replies.audio("r1", "i1", 4800));
        replies.text_done("r1", "abcdefghijklmnopqrst".to_string());

        let barge = replies.barge_in(2400);

        assert_eq!(
            barge,
            BargeIn {
                cancel: true,
                truncate: Some(("i1".to_string(), 100)),
            }
        );
        assert_eq!(texts(&mut replies), ["abcdefghij"]);
        assert_eq!(replies.barge_in(0), BargeIn::default());
    }

    /// A transcript that arrives after the barge-in is cut to the same heard share, and one for a
    /// response cancelled before any audio was queued is not recorded.
    #[test]
    fn a_transcript_that_arrives_after_the_barge_in_is_cut_the_same_way() {
        let mut replies = Replies::default();
        replies.created("r1".to_string());
        replies.audio("r1", "i1", 4800);
        replies.barge_in(3600);
        replies.text_done("r1", "abcdefgh".to_string());
        assert_eq!(texts(&mut replies), ["ab"]);

        replies.created("r2".to_string());
        replies.barge_in(0);
        replies.text_done("r2", "never heard".to_string());
        assert!(texts(&mut replies).is_empty());
    }

    /// A reply that played in full is not truncated, and a barge-in has no response to cancel.
    #[test]
    fn a_barge_in_after_the_reply_played_in_full_truncates_and_cancels_nothing() {
        let mut replies = Replies::default();
        replies.created("r1".to_string());
        replies.audio("r1", "i1", 4800);
        replies.response_ended("r1");
        assert_eq!(replies.barge_in(0), BargeIn::default());
    }

    /// A reply still playing after the model finished it is truncated but not cancelled: the
    /// response is over, and the API answers a cancel for it with an error.
    #[test]
    fn a_reply_still_playing_after_its_response_ended_is_truncated_and_not_cancelled() {
        let mut replies = Replies::default();
        replies.created("r1".to_string());
        replies.audio("r1", "i1", 4800);
        replies.response_ended("r1");
        assert_eq!(
            replies.barge_in(2400),
            BargeIn {
                cancel: false,
                truncate: Some(("i1".to_string(), 100)),
            }
        );
    }

    /// Audio of a cancelled or finished response is not played, and the next response's is.
    #[test]
    fn audio_of_an_ended_response_is_dropped_and_the_next_responses_is_played() {
        let mut replies = Replies::default();
        replies.created("r1".to_string());
        assert!(replies.audio("r1", "i1", 100));
        replies.barge_in(50);
        assert!(
            !replies.audio("r1", "i1", 100),
            "a cancelled response resumed"
        );
        replies.created("r2".to_string());
        assert!(replies.audio("r2", "i2", 100));
        replies.response_ended("r2");
        assert!(
            !replies.audio("r2", "i2", 100),
            "a finished response resumed"
        );
    }

    /// The memory of ended responses is bounded.
    #[test]
    fn the_ended_responses_remembered_are_bounded() {
        let mut replies = Replies::default();
        for n in 0..(REMEMBERED * 4) {
            replies.response_ended(&format!("r{n}"));
        }
        assert_eq!(replies.ended.len(), REMEMBERED);
    }
}
