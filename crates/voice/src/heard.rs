//! What the session keeps to hand over with a task, and what it holds back until it can be said.
//!
//! [`Heard`] is the tail of the conversation, bounded in characters, that goes to the planner with
//! a task so the planner receives the person's own words and not only the voice model's
//! paraphrase. [`Announcements`] holds status sentences until no response is being generated,
//! since the API refuses a response asked for while another is active.
//!
//! Nothing here reads the words it carries: they are counted in characters and passed on.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// Most characters of the conversation tail handed to the planner with a task.
pub const HEARD_MAX_CHARS: usize = 4096;

/// Most status sentences held at once. The oldest is dropped beyond this.
const MOST_ANNOUNCEMENTS: usize = 8;

/// Least time between two announcements, so a second `response.create` is not asked for before the
/// first has started a response.
pub(crate) const ANNOUNCE_GAP: Duration = Duration::from_secs(2);

/// One line of the conversation as the session heard it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Said {
    /// Whether the person said it, as transcribed from the microphone. Otherwise the voice model
    /// said it.
    pub by_person: bool,
    pub text: String,
}

/// The last [`HEARD_MAX_CHARS`] characters of the conversation, whole lines newest last.
#[derive(Debug, Default)]
pub(crate) struct Heard {
    lines: VecDeque<Said>,
    chars: usize,
    /// Whether anything earlier than the lines held was dropped, so the planner is told the tail
    /// is not the whole conversation.
    cut: bool,
}

impl Heard {
    /// Keep one more line. A line longer than the bound keeps its last characters, and the oldest
    /// lines go until what is held fits.
    pub(crate) fn push(&mut self, by_person: bool, text: &str) {
        let count = text.chars().count();
        if count > HEARD_MAX_CHARS {
            self.cut = true;
        }
        let text: String = text
            .chars()
            .skip(count.saturating_sub(HEARD_MAX_CHARS))
            .collect();
        if text.is_empty() {
            return;
        }
        self.chars += text.chars().count();
        self.lines.push_back(Said { by_person, text });
        while self.chars > HEARD_MAX_CHARS {
            match self.lines.pop_front() {
                Some(dropped) => {
                    self.chars -= dropped.text.chars().count();
                    self.cut = true;
                }
                None => break,
            }
        }
    }

    pub(crate) fn tail(&self) -> Vec<Said> {
        self.lines.iter().cloned().collect()
    }

    pub(crate) fn cut(&self) -> bool {
        self.cut
    }
}

/// What the session loop keeps about the conversation beside the provider's state.
#[derive(Debug, Default)]
pub(crate) struct Talk {
    pub(crate) heard: Heard,
    pub(crate) announcements: Announcements,
    /// Whether the provider's voice activity detection says the person is speaking now.
    pub(crate) person_speaking: bool,
    /// Whether the session answers in text only, so no audio is queued for playback.
    pub(crate) text_only: bool,
}

/// Something waiting for a moment when no response is being generated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Due {
    /// The answer to a tool call the voice model made, which also asks for a response.
    Result { call_id: String, output: String },
    /// Status sentences the program wrote, said together.
    Say(String),
    /// Lines the person typed, one per line of text.
    Typed(String),
}

/// The answer to a tool call, held until it can be sent.
#[derive(Debug)]
struct Held {
    call_id: String,
    output: String,
    /// Whether it is the result of a delegated task and not the answer to another call.
    of_task: bool,
}

/// Tool results and status sentences waiting to be sent.
#[derive(Debug, Default)]
pub(crate) struct Announcements {
    results: VecDeque<Held>,
    waiting: VecDeque<String>,
    typed: VecDeque<String>,
    last: Option<Instant>,
}

impl Announcements {
    /// Hold a line the person typed until a response is not being generated. The oldest line goes
    /// first when more than the bound wait.
    pub(crate) fn push_typed(&mut self, text: String) {
        if self.typed.len() >= MOST_ANNOUNCEMENTS {
            self.typed.pop_front();
        }
        self.typed.push_back(text);
    }

    pub(crate) fn push(&mut self, text: String) {
        if self.waiting.len() >= MOST_ANNOUNCEMENTS {
            self.waiting.pop_front();
        }
        self.waiting.push_back(text);
    }

    /// Hold the answer to a call other than a task's until a response is not being generated.
    /// Every call is answered, so none is dropped.
    pub(crate) fn push_result(&mut self, call_id: String, output: String) {
        self.results.push_back(Held {
            call_id,
            output,
            of_task: false,
        });
    }

    /// Hold the result of a delegated task, as [`Announcements::push_result`] holds an answer.
    pub(crate) fn push_task_result(&mut self, call_id: String, output: String) {
        self.results.push_back(Held {
            call_id,
            output,
            of_task: true,
        });
    }

    /// Drop every held answer, because the session whose calls they answer has been replaced and
    /// the new one never made them, and every held typed line, which is dropped as one still in
    /// the command queue is (CMD-40). Returns how many answers were a task's result, which the
    /// person is told was not spoken.
    pub(crate) fn drop_for_a_replaced_session(&mut self) -> usize {
        let tasks = self.results.iter().filter(|held| held.of_task).count();
        self.results.clear();
        self.typed.clear();
        tasks
    }

    /// The next thing to send, if a response is not being generated and the last send was long
    /// enough ago. A tool result goes before a status sentence, and every waiting sentence goes as
    /// one. A sentence also waits while the person is speaking; a result does not, since it answers
    /// a call and a speech-stopped event that never arrives must not leave the call unanswered.
    pub(crate) fn take_due(
        &mut self,
        response_active: bool,
        person_speaking: bool,
        now: Instant,
    ) -> Option<Due> {
        if response_active {
            return None;
        }
        let sentence_may_go = !self.waiting.is_empty() && !person_speaking;
        if self.results.is_empty() && self.typed.is_empty() && !sentence_may_go {
            return None;
        }
        if self
            .last
            .is_some_and(|last| now.saturating_duration_since(last) < ANNOUNCE_GAP)
        {
            return None;
        }
        self.last = Some(now);
        if let Some(Held {
            call_id, output, ..
        }) = self.results.pop_front()
        {
            return Some(Due::Result { call_id, output });
        }
        if !self.typed.is_empty() {
            return Some(Due::Typed(
                self.typed.drain(..).collect::<Vec<_>>().join("\n"),
            ));
        }
        Some(Due::Say(
            self.waiting.drain(..).collect::<Vec<_>>().join(" "),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The tail never holds more than the bound, drops the oldest lines first, and keeps the
    /// newest, so the person's latest words are the last to go.
    ///
    /// Rejects a tail that grows without bound, one that drops the newest line, and one that
    /// keeps a single oversized line whole.
    #[test]
    fn the_tail_is_bounded_in_characters_and_keeps_the_newest_lines() {
        let mut heard = Heard::default();
        let third = HEARD_MAX_CHARS / 3 + 1;
        heard.push(true, &"a".repeat(third));
        heard.push(false, &"b".repeat(third));
        heard.push(true, &"c".repeat(third));
        let tail = heard.tail();
        assert!(tail.iter().map(|s| s.text.chars().count()).sum::<usize>() <= HEARD_MAX_CHARS);
        assert_eq!(tail.len(), 2, "{tail:?}");
        assert!(heard.cut(), "the dropped line was not reported");
        assert!(tail[0].text.starts_with('b') && !tail[0].by_person);
        assert!(tail[1].text.starts_with('c') && tail[1].by_person);

        let mut long = Heard::default();
        long.push(true, &format!("{}tail", "é".repeat(HEARD_MAX_CHARS)));
        let kept = long.tail();
        assert_eq!(kept[0].text.chars().count(), HEARD_MAX_CHARS);
        assert!(kept[0].text.ends_with("tail"));
    }

    /// A sentence waits while a response is active or the person speaks, and goes once neither
    /// holds, all waiting sentences together; a second one waits out the gap.
    ///
    /// Rejects announcing during a response, which the API refuses, and announcing twice at once.
    #[test]
    fn an_announcement_waits_for_a_quiet_moment_and_the_gap() {
        let mut announcements = Announcements::default();
        let now = Instant::now();
        announcements.push("one".to_string());
        announcements.push("two".to_string());
        assert_eq!(announcements.take_due(true, false, now), None);
        assert_eq!(announcements.take_due(false, true, now), None);
        assert_eq!(
            announcements.take_due(false, false, now),
            Some(Due::Say("one two".to_string()))
        );
        announcements.push("three".to_string());
        assert_eq!(announcements.take_due(false, false, now), None);
        assert_eq!(
            announcements.take_due(false, false, now + ANNOUNCE_GAP),
            Some(Due::Say("three".to_string()))
        );
    }

    /// Typed lines wait while a response is active and the gap, go together once, and go while the
    /// person is marked as speaking.
    ///
    /// Rejects typed text sent during a response, which the API refuses, and typed text dropped.
    #[test]
    fn typed_lines_wait_for_a_quiet_response_and_go_together() {
        let mut announcements = Announcements::default();
        let now = Instant::now();
        announcements.push_typed("one".to_string());
        announcements.push_typed("two".to_string());
        assert_eq!(announcements.take_due(true, false, now), None);
        assert_eq!(
            announcements.take_due(false, true, now),
            Some(Due::Typed("one\ntwo".to_string()))
        );
        assert_eq!(
            announcements.take_due(false, false, now + ANNOUNCE_GAP),
            None
        );
    }

    /// At most `MOST_ANNOUNCEMENTS` typed lines wait, and the oldest are the ones dropped, so the
    /// person's latest lines are the ones sent.
    ///
    /// Rejects a typed queue that grows without bound, and one that drops the newest line.
    #[test]
    fn the_typed_queue_is_bounded_and_drops_the_oldest_lines() {
        let mut announcements = Announcements::default();
        for n in 0..(MOST_ANNOUNCEMENTS + 3) {
            announcements.push_typed(format!("t{n}"));
        }
        let expected = (3..MOST_ANNOUNCEMENTS + 3)
            .map(|n| format!("t{n}"))
            .collect::<Vec<_>>()
            .join("\n");
        assert_eq!(
            announcements.take_due(false, false, Instant::now()),
            Some(Due::Typed(expected))
        );
    }

    /// A tool result is sent while the person is marked as speaking, and a status sentence is not.
    /// Only an active response holds a result.
    ///
    /// Rejects a queue that holds a result for the person's silence, which leaves a call unanswered
    /// when the speech-stopped event never arrives.
    #[test]
    fn a_result_goes_while_the_person_is_speaking_and_a_sentence_does_not() {
        let mut announcements = Announcements::default();
        let now = Instant::now();
        announcements.push("working".to_string());
        assert_eq!(announcements.take_due(false, true, now), None);
        announcements.push_result("call_1".to_string(), "done".to_string());
        assert_eq!(announcements.take_due(true, true, now), None);
        assert_eq!(
            announcements.take_due(false, true, now),
            Some(Due::Result {
                call_id: "call_1".to_string(),
                output: "done".to_string()
            })
        );
    }

    /// A tool result goes before a status sentence and is never dropped, however many sentences
    /// are waiting.
    ///
    /// Rejects a queue that sends the sentence first, or one that loses the answer to a call, which
    /// leaves the voice model waiting for it.
    #[test]
    fn a_tool_result_goes_before_a_sentence_and_is_never_dropped() {
        let mut announcements = Announcements::default();
        for n in 0..(MOST_ANNOUNCEMENTS * 2) {
            announcements.push(format!("s{n}"));
        }
        announcements.push_result("call_1".to_string(), "stopped".to_string());
        let now = Instant::now();
        assert_eq!(
            announcements.take_due(false, false, now),
            Some(Due::Result {
                call_id: "call_1".to_string(),
                output: "stopped".to_string()
            })
        );
        assert!(matches!(
            announcements.take_due(false, false, now + ANNOUNCE_GAP),
            Some(Due::Say(_))
        ));
    }

    /// Answers held for a session that was replaced are dropped, and only a task's result is
    /// counted, since that is the one the person is told was not spoken. Sentences are kept.
    ///
    /// Rejects a queue that keeps an answer for the new session, and one that counts an answer to
    /// `cancel_task` as a lost task result.
    #[test]
    fn answers_held_for_a_replaced_session_are_dropped_and_task_results_counted() {
        let mut announcements = Announcements::default();
        announcements.push_result("call_c".to_string(), "stopped".to_string());
        announcements.push_task_result("call_t".to_string(), "done".to_string());
        announcements.push("working".to_string());

        assert_eq!(announcements.drop_for_a_replaced_session(), 1);

        assert_eq!(
            announcements.take_due(false, false, Instant::now()),
            Some(Due::Say("working".to_string()))
        );
    }

    /// The queue is bounded, so a long task that is announced about every interval does not have
    /// the voice model read a backlog of stale sentences at once, and the newest ones are the ones
    /// kept.
    ///
    /// Rejects a queue that grows without bound, and one that drops the newest sentence.
    #[test]
    fn the_announcement_queue_is_bounded() {
        let mut announcements = Announcements::default();
        for n in 0..(MOST_ANNOUNCEMENTS + 3) {
            announcements.push(format!("s{n}"));
        }
        let expected = (3..MOST_ANNOUNCEMENTS + 3)
            .map(|n| format!("s{n}"))
            .collect::<Vec<_>>()
            .join(" ");
        assert_eq!(
            announcements.take_due(false, false, Instant::now()),
            Some(Due::Say(expected))
        );
    }
}
