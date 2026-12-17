//! Events an MCP server handed over, held as quarantined slots until a person asks for them
//! (SERVERS-29).
//!
//! The transport (`bravebot-mcp`) has already compared each event's sender with the list the
//! person wrote and kept or dropped it. What it hands over is two labelled values, the sender and
//! the text, both untrusted and private. This module holds them and counts them. It never reads a
//! byte of either: the text goes into a slot of a [`SlotStore`] that only a processor gate reads,
//! the sender is carried beside it still labelled, and every decision here is taken from how many
//! events there are and from the alias the person gave the server, never from an event.
//!
//! Nothing here starts a turn. An event waiting is a count and an alias, which a front end may
//! draw, and a person or a written rule that names the server decides when one is read
//! ([`AskedBy`]). Nothing is written to the session's record: a process that ends loses what it
//! holds.

use bravebot_aichat::protocol::{Message, Usage};
use bravebot_core::event::Sink;
use bravebot_core::label::Label;
use bravebot_core::policy::Policy;
use bravebot_core::processor::EventQuestion;
use bravebot_core::slot::{SlotId, SlotStore};
use bravebot_core::value::Labelled;
use bravebot_i18n::t;
use bravebot_mcp::{HeldEvent, MAX_HELD_EVENTS};
use std::collections::VecDeque;
use std::fmt;

/// Who asked for an event to be read. An event is read only on the word of a person, or of a rule
/// a person wrote that names the server and the fixed question (SERVERS-29). No value says that
/// nobody asked, so a run that has neither a person nor such a rule has nothing to pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AskedBy {
    /// A person asked for this event to be read.
    Person,
    /// A rule the person wrote names this server and the question.
    Rule,
}

impl AskedBy {
    /// The words the trail records for it.
    fn words(self) -> &'static str {
        match self {
            Self::Person => "a person asked",
            Self::Rule => "a rule the person wrote names the server",
        }
    }
}

/// An event taken to be read. `store` holds its text under `slot` and nothing else, still
/// labelled; `sender` is what the server named, carried beside the text and in no label.
///
/// The caller reads neither except through a gate of the policy (`before_processor` or
/// `before_vetting`, with `store` and `slot`), and whatever a reader writes beside the event goes
/// when this does.
#[derive(Debug)]
pub struct TakenEvent {
    pub store: SlotStore,
    pub slot: SlotId,
    pub sender: Labelled<String>,
}

/// One event waiting.
struct Waited {
    store: SlotStore,
    slot: SlotId,
    sender: Labelled<String>,
}

/// The events held for one server, for as long as the session holds the server.
///
/// At most [`MAX_HELD_EVENTS`] wait. One that arrives past that is dropped and counted, the same
/// bound the transport keeps.
#[derive(Default)]
pub(crate) struct Waiting {
    queue: VecDeque<Waited>,
    /// The next number for a slot's name.
    minted: u64,
    /// Every event dropped since the session began, as a count and nothing else of it.
    dropped: u64,
    /// The events kept that the trail has not recorded yet, each as its label and its length in
    /// bytes.
    unrecorded: Vec<(Label, usize)>,
    /// The events dropped that the trail has not recorded yet.
    unrecorded_dropped: u64,
}

/// What one look at a server's pipe gave: how many events were kept and how many were dropped.
/// Numbers, and nothing an event holds.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Gathered {
    pub held: usize,
    pub dropped: u64,
}

impl Waiting {
    /// Hold what the transport handed over, and count what it dropped.
    pub(crate) fn keep(&mut self, events: Vec<HeldEvent>, mut dropped: u64) -> Gathered {
        let mut held = 0;
        for event in events {
            if self.queue.len() >= MAX_HELD_EVENTS {
                dropped = dropped.saturating_add(1);
                continue;
            }
            let (sender, text) = event.into_parts();
            // The text's own label, which is the capability's. A writer is given that label, and a
            // slot can only take a worse one.
            let label = text.label();
            let slot = SlotId::new(format!("event:{}", self.minted));
            self.minted = self.minted.saturating_add(1);
            let mut store = SlotStore::new();
            let written = store
                .writer_for(slot.clone(), label)
                .and_then(|writer| writer.write_measured(text));
            match written {
                Ok(measured) => {
                    self.queue.push_back(Waited {
                        store,
                        slot,
                        sender,
                    });
                    self.unrecorded.push((label, measured.bytes));
                    held += 1;
                }
                Err(_) => dropped = dropped.saturating_add(1),
            }
        }
        self.dropped = self.dropped.saturating_add(dropped);
        self.unrecorded_dropped = self.unrecorded_dropped.saturating_add(dropped);
        Gathered { held, dropped }
    }

    /// Put into the trail what was kept and dropped since it was last recorded: the alias, the
    /// label and the length of each event, and the count dropped. No text and no sender.
    pub(crate) fn record<S: Sink>(&mut self, policy: &mut Policy<'_, S>, alias: &str) {
        for (label, bytes) in self.unrecorded.drain(..) {
            policy.record_server_event_held(alias, label, bytes);
        }
        let dropped = std::mem::take(&mut self.unrecorded_dropped);
        if dropped > 0 {
            policy.record_server_events_dropped(alias, dropped);
        }
    }

    /// How many events wait.
    pub(crate) fn waiting(&self) -> usize {
        self.queue.len()
    }

    /// How many events were dropped since the session began.
    pub(crate) fn dropped(&self) -> u64 {
        self.dropped
    }

    /// Take the oldest event to be read, on the word of `asked`.
    pub(crate) fn take<S: Sink>(
        &mut self,
        policy: &mut Policy<'_, S>,
        alias: &str,
        asked: AskedBy,
    ) -> Option<TakenEvent> {
        // Recorded before anything is taken, so the trail says it was held before it says it was
        // taken.
        self.record(policy, alias);
        let first = self.queue.pop_front()?;
        policy.record_server_event_taken(alias, asked.words());
        Some(TakenEvent {
            store: first.store,
            slot: first.slot,
            sender: first.sender,
        })
    }

    /// Put an event that was taken back at the front of the queue, because reading it did not
    /// happen. At the bound it is dropped and counted as any event past it is.
    pub(crate) fn put_back(&mut self, taken: TakenEvent) {
        if self.queue.len() >= MAX_HELD_EVENTS {
            self.dropped = self.dropped.saturating_add(1);
            self.unrecorded_dropped = self.unrecorded_dropped.saturating_add(1);
            return;
        }
        self.queue.push_front(Waited {
            store: taken.store,
            slot: taken.slot,
            sender: taken.sender,
        });
    }
}

/// Why an event was not read.
#[derive(Debug)]
pub enum EventReadError {
    /// A rule or the gate refused it, in the driver's words, which name the server and the
    /// question and nothing an event holds.
    Refused(bravebot_core::policy::Denial),
    /// No event waits for the server, or the run may not take one.
    NothingWaiting(String),
    /// The processor did not run or failed. The event is back in the queue. `substituted` is the
    /// model the person wrote, where a question that completed before the failure was answered by
    /// another model (PROC-13).
    Processor {
        error: Box<crate::processor::ProcessorError>,
        substituted: Option<String>,
    },
}

impl fmt::Display for EventReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused(denial) => write!(f, "{denial}"),
            Self::NothingWaiting(alias) => {
                write!(
                    f,
                    "{}",
                    t!(mcp_event_nothing_waiting, alias = alias.as_str())
                )
            }
            Self::Processor { error, .. } => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for EventReadError {}

/// What a processor answered about one event, for one question. The number is carried and nothing
/// in the driver reads it: it goes to [`tell_the_planner`] as it is.
#[derive(Debug)]
pub struct EventRead {
    pub question: EventQuestion,
    /// The answer read for one whole number by `bravebot-choice`, labelled as the answer was.
    pub number: Labelled<u8>,
    /// What the call cost.
    pub usage: Usage,
    /// The processor model the person wrote, where a different model answered (PROC-13).
    pub substituted: Option<String>,
}

/// Read the oldest event held for the server `alias` for each of `questions`, on the word of
/// `asked`, and give back the answers as numbers (SERVERS-29, PROC-16).
///
/// The event is taken once and every question is put to a processor that holds no capability and
/// reads that one event and nothing else. Which questions there are, and what is asked, is
/// [`EventQuestion`]'s: nothing the event holds, no sender and no word the planner wrote chooses
/// either. For a person's request `questions` holds the one they named, and a `deny` rule that
/// covers it refuses first. For a rule, `questions` is [`questions_a_rule_allows`]: a rule names
/// the server and the question, so none of them naming this server means nothing is taken and
/// nothing is read. A request that fails puts the event back.
///
/// Nobody is asked here. The caller is the session's own run: a delegate or a plan run holds no
/// call of this, and a run without the grant to call the server is refused by
/// [`crate::mcp::Session::take_event`].
///
/// What each request that completed cost is added to `account` when it completes, as a processor's
/// usage is and never to a budgeted figure, so a later question that fails does not lose the cost
/// of the earlier ones whose answers go unused with the event put back.
pub fn read_an_event<S: Sink>(
    session: &crate::mcp::Session,
    policy: &mut Policy<'_, S>,
    chat: &mut crate::processor::Chat<'_>,
    account: &mut crate::outcome::Spent,
    alias: &str,
    questions: &[EventQuestion],
    asked: AskedBy,
) -> Result<Vec<EventRead>, EventReadError> {
    if questions.is_empty() {
        return Ok(Vec::new());
    }
    for question in questions {
        policy
            .may_read_an_event(alias, *question, asked == AskedBy::Rule)
            .map_err(EventReadError::Refused)?;
    }
    let taken = session
        .take_event(policy, alias, asked)
        .ok_or_else(|| EventReadError::NothingWaiting(alias.to_string()))?;
    let mut answers = Vec::with_capacity(questions.len());
    for question in questions {
        let spec = match policy.before_event_question(alias, *question, &taken.slot, &taken.store) {
            Ok(spec) => spec,
            Err(denial) => {
                session.put_back_event(alias, taken);
                return Err(EventReadError::Refused(denial));
            }
        };
        match crate::processor::choose(policy, chat, &taken.store, &spec) {
            Ok(done) => {
                account.add_unbudgeted_call(crate::outcome::Purpose::Processor, done.usage, true);
                answers.push(EventRead {
                    question: *question,
                    number: done.number,
                    usage: done.usage,
                    substituted: done.substituted,
                });
            }
            Err(error) => {
                session.put_back_event(alias, taken);
                return Err(EventReadError::Processor {
                    error: Box::new(error),
                    substituted: answers
                        .iter()
                        .find_map(|read: &EventRead| read.substituted.clone()),
                });
            }
        }
    }
    Ok(answers)
}

/// The questions an `allow` rule the person wrote names for the server `alias`, in the order of
/// [`EventQuestion::ALL`], where no `deny` rule covers the pair. A rule that names another server
/// adds none (PERM-1, PERM-2).
pub fn questions_a_rule_allows<S: Sink>(policy: &Policy<'_, S>, alias: &str) -> Vec<EventQuestion> {
    EventQuestion::ALL
        .into_iter()
        .filter(|question| policy.an_allow_rule_names_an_event_read(alias, *question))
        .collect()
}

/// Tell the planner that an event was read, holding the answer as a choice it is not shown.
///
/// The planner gets one sentence the driver wrote and a reference to a choice, which states the
/// limit the question fixed and the label and no number: the same words for every answer of the
/// processor, 0 and a request that said nothing useful included. The number is stored apart from
/// text by `Policy::store_a_choice` and is never read here. Returns the words the planner was
/// told, for the person's screen to say too.
pub fn tell_the_planner<S: Sink>(
    policy: &mut Policy<'_, S>,
    conversation: &mut crate::conversation::Conversation,
    alias: &str,
    read: EventRead,
) -> Result<String, bravebot_core::policy::Denial> {
    let question = read.question;
    let slot = conversation.next_reference();
    let origin = format!(
        "an isolated processor's answer about an event of the MCP server {alias}, asked {}",
        question.name()
    );
    let reference = policy.store_a_choice(
        "event",
        slot.clone(),
        &origin,
        read.number,
        question.upto(),
        conversation.quarantine(),
    )?;
    let told = t!(
        mcp_event_read_told,
        alias = alias,
        question = question.name()
    );
    conversation.push_composed_from(
        Message::user(format!("{told}\n\n{}", reference.describe())),
        crate::conversation::Composed::Written,
        crate::request_view::Provenance::Reference(slot.to_string()),
    );
    Ok(told)
}

/// The words a person typed after the command that asks for an event to be read, as the server's
/// alias and the name of one question of the closed set: `alias question`. `None` for anything
/// else, whatever the words. Compared whole and as written (SERVERS-29).
pub fn parse_request(words: &str) -> Option<(String, EventQuestion)> {
    let mut parts = words.split_whitespace();
    let (alias, question) = (parts.next()?, parts.next()?);
    if parts.next().is_some() {
        return None;
    }
    Some((alias.to_string(), EventQuestion::parse(question)?))
}

/// What the words typed after the command that asks for an event to be read mean (SERVERS-29).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Asked {
    /// No words: say which servers have events waiting.
    List,
    /// The server's alias and one question of the closed set: read the oldest event of that server
    /// in the next turn.
    Read(String, EventQuestion),
    /// Words that name no request, with the sentence to say back, which is the driver's.
    Refused(String),
}

/// The word a person types to ask about events.
pub const COMMAND: &str = "/event";

/// Read the words after [`COMMAND`], as the person typed them. The one parse the terminal and the
/// plain interface share, so they cannot disagree about what a line asks (SERVERS-29).
pub fn parse_command(argument: &str) -> Asked {
    let argument = argument.trim();
    if argument.is_empty() {
        return Asked::List;
    }
    if let Some(request) = parse_request(argument) {
        return Asked::Read(request.0, request.1);
    }
    let mut words = argument.split_whitespace();
    let (Some(_), Some(question), None) = (words.next(), words.next(), words.next()) else {
        return Asked::Refused(t!(event_command_takes).to_string());
    };
    let questions = EventQuestion::ALL
        .iter()
        .map(|question| question.name())
        .collect::<Vec<_>>()
        .join(", ");
    Asked::Refused(t!(
        mcp_event_unknown_question,
        question = question,
        questions = questions.as_str()
    ))
}

/// What `/event` with no words says: the sentence for anything that was dropped, then each server
/// that has events waiting as its alias and a count, or that none do. Takes events in from the
/// servers' pipes first. An alias and numbers only: no sender and no text is read or shown.
pub fn listing(session: Option<&crate::mcp::Session>) -> Vec<String> {
    let Some(session) = session else {
        return vec![t!(event_command_nothing_waiting).to_string()];
    };
    // Taken in first so an event written since the last look is counted. What the look says is
    // not repeated: the rows below say the same from the totals.
    drop(session.look_for_events());
    let waiting = session.events_waiting();
    let mut said: Vec<String> = waiting
        .iter()
        .map(|(alias, count)| t!(mcp_events_waiting, alias = alias.as_str(), count = *count))
        .collect();
    said.extend(
        session
            .events_dropped()
            .into_iter()
            .filter(|(_, count)| *count > 0)
            .map(|(alias, count)| t!(mcp_events_dropped, alias = alias.as_str(), count = count)),
    );
    if waiting.is_empty() {
        said.insert(0, t!(event_command_nothing_waiting).to_string());
    }
    said
}

/// What a turn does about events at its start, once its servers are settled: read the oldest
/// event of the server the person named for the question they named, and then, where a rule the
/// person wrote names a server and a question, read the oldest event of that server for each
/// question the rules allow (SERVERS-29).
///
/// A person's request is read in any turn but a delegate's. A rule's read needs a run somebody can
/// be asked in, so a one-shot, a headless, a bypassing, an incognito and a delegate's run hold the
/// events and process none by rule. Nothing here compares a number a processor answered or reads a
/// byte of an event: each answer is stored as a choice and the planner is told the same sentence
/// whatever it was. What went wrong is said to the person and not to the planner. What the
/// processors cost is added to `account` as a processor's usage is, never to a budgeted figure.
#[expect(
    clippy::too_many_arguments,
    reason = "the turn's own parts, passed as they are"
)]
pub(crate) fn read_at_turn_start<S: Sink, R: crate::report::Reporter>(
    session: &crate::mcp::Session,
    policy: &mut Policy<'_, S>,
    chat: &mut crate::processor::Chat<'_>,
    conversation: &mut crate::conversation::Conversation,
    reporter: &mut R,
    account: &mut crate::outcome::Spent,
    request: Option<(String, EventQuestion)>,
    by_rule: bool,
) {
    if let Some((alias, question)) = request {
        read_and_tell(
            session,
            policy,
            chat,
            conversation,
            reporter,
            account,
            &alias,
            &[question],
            AskedBy::Person,
        );
    }
    if by_rule {
        // Listed after the person's read, so an event that read took is not counted as waiting.
        for (alias, _) in session.events_waiting() {
            let questions = questions_a_rule_allows(policy, &alias);
            if !questions.is_empty() {
                read_and_tell(
                    session,
                    policy,
                    chat,
                    conversation,
                    reporter,
                    account,
                    &alias,
                    &questions,
                    AskedBy::Rule,
                );
            }
        }
    }
}

/// Read one server's oldest event for `questions` and tell the planner each answer, saying to the
/// person what went wrong.
#[expect(
    clippy::too_many_arguments,
    reason = "the turn's own parts, passed as they are"
)]
fn read_and_tell<S: Sink, R: crate::report::Reporter>(
    session: &crate::mcp::Session,
    policy: &mut Policy<'_, S>,
    chat: &mut crate::processor::Chat<'_>,
    conversation: &mut crate::conversation::Conversation,
    reporter: &mut R,
    account: &mut crate::outcome::Spent,
    alias: &str,
    questions: &[EventQuestion],
    asked: AskedBy,
) {
    match read_an_event(session, policy, chat, account, alias, questions, asked) {
        Ok(reads) => {
            // Said once for the server's reads: every question went to the same processor model.
            if let Some(written) = reads.iter().find_map(|read| read.substituted.as_deref()) {
                reporter.notice(t!(processor_model_substituted, model = written).to_string());
            }
            for read in reads {
                match tell_the_planner(policy, conversation, alias, read) {
                    Ok(told) => reporter.notice(told),
                    Err(denial) => reporter.notice(denial.to_string()),
                }
            }
        }
        Err(error) => {
            // A question that completed on another model before the failure is said too, once.
            if let EventReadError::Processor {
                substituted: Some(written),
                ..
            } = &error
            {
                reporter
                    .notice(t!(processor_model_substituted, model = written.as_str()).to_string());
            }
            reporter.notice(error.to_string());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An event of the kind `Waiting` holds, with a slot of its own.
    fn an_event(at: u64) -> (SlotStore, SlotId, Labelled<String>) {
        let slot = SlotId::new(format!("event:{at}"));
        (
            SlotStore::new(),
            slot,
            Labelled::new("a sender".to_string(), Label::untrusted_private()),
        )
    }

    /// SERVERS-29: an event put back into a queue that is already at the bound is dropped and
    /// counted, as one arriving at it is, and the queue does not grow. An event put back with room
    /// goes to the front and nothing is counted.
    /// Rejects: a `put_back` that always pushes, which grows the queue past the bound and counts
    /// nothing.
    #[test]
    fn an_event_put_back_into_a_full_queue_is_dropped_and_counted() {
        let mut waiting = Waiting::default();
        for at in 0..MAX_HELD_EVENTS as u64 {
            let (store, slot, sender) = an_event(at);
            waiting.queue.push_back(Waited {
                store,
                slot,
                sender,
            });
        }
        assert_eq!(waiting.waiting(), MAX_HELD_EVENTS);

        let (store, slot, sender) = an_event(100);
        waiting.put_back(TakenEvent {
            store,
            slot,
            sender,
        });
        assert_eq!(waiting.waiting(), MAX_HELD_EVENTS, "the queue grew");
        assert_eq!(waiting.dropped(), 1);
        assert_eq!(waiting.unrecorded_dropped, 1);

        waiting.queue.pop_front();
        let (store, slot, sender) = an_event(101);
        waiting.put_back(TakenEvent {
            store,
            slot,
            sender,
        });
        assert_eq!(waiting.waiting(), MAX_HELD_EVENTS);
        assert_eq!(
            waiting.dropped(),
            1,
            "an event put back with room was counted"
        );
        assert_eq!(
            waiting.queue.front().map(|waited| waited.slot.clone()),
            Some(SlotId::new("event:101".to_string()))
        );
    }
}
