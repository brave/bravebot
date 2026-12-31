//! Asking a turn to stop.
//!
//! A turn can spend a long time waiting on a model, and a user who has changed their mind should
//! not have to wait it out. So a turn carries a token it checks between steps, and setting the
//! token asks it to stop at the next check.
//!
//! Cooperative rather than pre-emptive, and deliberately so. Killing a turn mid-effect could
//! leave a file half written, so cancellation happens only at points where nothing is in
//! progress: between rounds, before each tool call, and between the chunks of a streamed reply.
//!
//! A streamed reply is the exception that proves the rule rather than a hole in it. Reading a
//! response body applies nothing and writes nothing, so stopping part way leaves nothing part
//! done, and the reply was going to be discarded whatever happened. Read to the end regardless,
//! stopping a turn took exactly as long as not stopping it, which is the case a person reaches
//! for the key in. A request that is not streamed still runs to completion.
//!
//! The flag only ever goes from unset to set. Reusing a token for a second turn would risk
//! cancelling it before it began, so each turn gets a fresh one.

use crate::label::{Confidentiality, Integrity};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// A one-way flag asking a turn to stop.
///
/// Cheap to clone: every clone refers to the same flag, which is how the interface signals a turn
/// running on another thread.
#[derive(Debug, Clone, Default)]
pub struct Cancel {
    flag: Arc<AtomicBool>,
    /// The token this one answers to, which is how a request that may be cut short on its own
    /// still stops when the whole turn does.
    parent: Option<Box<Cancel>>,
}

impl Cancel {
    /// A token that has not been cancelled.
    pub fn new() -> Self {
        Self::default()
    }

    /// A token of its own that also reads as cancelled once `self` is.
    ///
    /// Cancelling the child leaves `self` alone. That is what a step that can be stopped without
    /// ending the turn needs: the step holds the child and the turn holds the parent, and a check
    /// of the child answers for both while a check of the parent answers for the turn alone.
    #[must_use]
    pub fn within(&self) -> Self {
        Self {
            flag: Arc::default(),
            parent: Some(Box::new(self.clone())),
        }
    }

    /// Ask the turn to stop at its next check.
    ///
    /// Safe to call more than once, and from any thread. `Release` pairs with the `Acquire` in
    /// [`Cancel::is_cancelled`] so a turn that sees the flag also sees everything written before
    /// it was set.
    pub fn cancel(&self) {
        self.flag.store(true, Ordering::Release);
    }

    /// Whether a stop has been requested, of this token or of the one it answers to.
    pub fn is_cancelled(&self) -> bool {
        self.flag.load(Ordering::Acquire)
            || self
                .parent
                .as_ref()
                .is_some_and(|parent| parent.is_cancelled())
    }

    /// Whether this token was cancelled itself, whatever its parent says.
    ///
    /// What tells a step that was cut short from a turn that was stopped, once both read as
    /// cancelled.
    pub fn was_cancelled_itself(&self) -> bool {
        self.flag.load(Ordering::Acquire)
    }
}

/// A one-way flag asking a waited-for command to go on running in the background.
///
/// The same shape as [`Cancel`], for the same reason: the person presses the key on the interface
/// thread and the run reading it is on the turn's. Each run gets a fresh one, so a press meant for
/// one command can never reach the next.
#[derive(Debug, Clone, Default)]
pub struct Handoff {
    flag: Arc<AtomicBool>,
}

impl Handoff {
    /// A token nobody has pressed.
    pub fn new() -> Self {
        Self::default()
    }

    /// Ask the run to stop waiting and keep the command as a job.
    pub fn request(&self) {
        self.flag.store(true, Ordering::Release);
    }

    /// Whether the move has been asked for.
    pub fn is_requested(&self) -> bool {
        self.flag.load(Ordering::Acquire)
    }
}

/// A one-way flag asking one background job to stop.
///
/// The same shape as [`Handoff`]: the person asks on the interface thread, and the turn holding the
/// job reads it on its own and stops the job itself. Each job gets a fresh one, so asking about one
/// job reaches no other.
///
/// Equal only to its own clones, because what two handles have to agree on is which job they reach.
#[derive(Debug, Clone, Default)]
pub struct JobStop {
    flag: Arc<AtomicBool>,
}

impl JobStop {
    /// A token nobody has asked with.
    pub fn new() -> Self {
        Self::default()
    }

    /// Ask the turn to stop the job at its next step.
    pub fn request(&self) {
        self.flag.store(true, Ordering::Release);
    }

    /// Whether the stop has been asked for.
    pub fn is_requested(&self) -> bool {
        self.flag.load(Ordering::Acquire)
    }
}

impl PartialEq for JobStop {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.flag, &other.flag)
    }
}

impl Eq for JobStop {}

/// A one-way flag asking one delegate to stop, leaving the turn and every other delegate going.
///
/// The same shape as [`JobStop`]: the person asks on the interface thread, and the delegate reads
/// it at its own next round. Each delegate gets a fresh one, so asking about one reaches no other.
///
/// It also records whether the delegate acted on the ask. A press that arrives after the delegate
/// has answered changes nothing about how it ended, and the sentence the turn is told about the
/// delegate has to say what happened and not what was asked.
///
/// Equal only to its own clones, because what two handles have to agree on is which delegate they
/// reach.
#[derive(Debug, Clone, Default)]
pub struct DelegateStop {
    /// Who asked first: [`NOBODY`], [`THE_PERSON`] or [`THE_PLANNER`] (DELEGATE-67). One value,
    /// so a delegate that reads the ask reads whose it was with it.
    asked: Arc<AtomicU8>,
    /// Another delegate's ask, which stops this one too: the reviewer of validated work follows
    /// the delegate it reviews (DELEGATE-77).
    follows: Option<Arc<AtomicU8>>,
    honoured: Arc<AtomicBool>,
    guidance: Arc<std::sync::Mutex<GuidanceInbox>>,
    progress: Arc<Progress>,
    questions: Arc<Questions>,
}

/// The most questions one delegate may put to the planner that started it.
pub const MOST_QUESTIONS: usize = 3;
/// The most characters in one question a delegate puts to the planner.
pub const MOST_QUESTION_CHARACTERS: usize = 1_000;
/// The most characters in the planner's answer to a delegate's question.
pub const MOST_ANSWER_CHARACTERS: usize = 4_000;

/// How a delegate's question ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Asked {
    /// The planner answered, with this text and the label of the planner's context.
    Answered(String, crate::label::Label),
    /// No answer came and the question is closed: the delegate was stopped, its turn was cancelled,
    /// the turn closed its questions (`close_questions`), or the planner replied without answering
    /// a question it was shown (`decline_seen_question`).
    Released,
    /// The delegate had already asked [`MOST_QUESTIONS`] questions, so nothing was put to anyone.
    PastLimit,
}

/// Why the planner's answer was not taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnswerRefused {
    /// The answer held no text.
    Empty,
    /// The answer held more than [`MOST_ANSWER_CHARACTERS`] characters.
    TooLong,
    /// The delegate has no open question, because it asked none, was answered already, or ended.
    NoOpenQuestion,
}

#[derive(Debug, Default)]
struct QuestionSlot {
    /// How many questions have been accepted, which the bound counts.
    asked: usize,
    /// The open question's text and whether the planner has been shown it.
    open: Option<(String, bool)>,
    answer: Option<(String, crate::label::Label)>,
    /// Set where the planner declined the open question; the delegate's wait reads and clears it.
    released: bool,
    /// Set when the turn will not answer any more, so every question is closed at once.
    closed: bool,
}

#[derive(Debug, Default)]
struct Questions {
    slot: std::sync::Mutex<QuestionSlot>,
    changed: std::sync::Condvar,
}

const NOBODY: u8 = 0;
const THE_PERSON: u8 = 1;
const THE_PLANNER: u8 = 2;

/// The counts the driver keeps of one running delegate, written by the delegate's own turn and read
/// by the turn that started it (DELEGATE-67).
///
/// Every field is a count, a clock reading or one of the driver's own tool names. None is a byte a
/// delegate read or wrote, so the planner that is shown them is shown nothing a delegate chose
/// beyond how far it has got.
#[derive(Debug)]
struct Progress {
    started: std::time::Instant,
    rounds: AtomicUsize,
    commands: AtomicUsize,
    writes: AtomicUsize,
    tool: std::sync::Mutex<Option<&'static str>>,
}

impl Default for Progress {
    fn default() -> Self {
        Self {
            started: std::time::Instant::now(),
            rounds: AtomicUsize::new(0),
            commands: AtomicUsize::new(0),
            writes: AtomicUsize::new(0),
            tool: std::sync::Mutex::new(None),
        }
    }
}

/// How far a running delegate has got, as the driver counted it (DELEGATE-67).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DelegateProgress {
    /// How long it has run, on the monotonic clock.
    pub running: std::time::Duration,
    /// The rounds of tool calls it has begun, the figure its round limit counts.
    pub rounds: usize,
    /// The calls that ran a program.
    pub commands: usize,
    /// The calls that changed a file.
    pub writes: usize,
    /// The built-in tool a call is inside right now, where one is.
    pub tool: Option<&'static str>,
}

/// A line of guidance for a delegate. No attachment, reference or routing fields. The person's
/// lines are entered one key at a time; the planner's are built whole from a string.
///
/// A line is the person's unless the planner that started the delegate sent it (DELEGATE-71), and
/// that is a flag the driver sets, never one the text can carry.
#[derive(Default, Clone)]
pub struct GuidanceLine(Vec<char>, bool, bool);

impl GuidanceLine {
    /// Refuse another key once the draft holds 4,000 characters.
    pub fn type_char(&mut self, key: char) -> bool {
        if self.0.len() >= 4_000 {
            return false;
        }
        self.0.push(key);
        true
    }

    pub fn backspace(&mut self) {
        self.0.pop();
    }

    pub fn characters(&self) -> usize {
        self.0.len()
    }

    pub fn text(&self) -> String {
        self.0.iter().collect()
    }

    /// Whether the planner that started the delegate sent the line and not the person.
    pub fn by_planner(&self) -> bool {
        self.1
    }

    /// Whether the planner held private content when it sent the line (DELEGATE-71).
    pub fn from_a_private_planner(&self) -> bool {
        self.2
    }
}

/// The most messages one planner may send one delegate over its run (DELEGATE-71), the figure
/// DELEGATE-45 gives the messages of a team.
pub const MOST_PLANNER_MESSAGES: usize = 10;

/// Whether a line of the planner's advice is held (DELEGATE-71): text that is not blank and is at
/// most 4,000 characters, for a run that has not ended, that the planner has sent fewer than
/// `most` lines over the run, and that has fewer than eight lines waiting unread.
///
/// [`DelegateStop::send_by_planner`] asks this under the inbox's lock and holds the line only on
/// `true`.
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r ==> !blank,
        r ==> characters <= 4000,
        r ==> !ended,
        r ==> sent < most,
        r ==> waiting < 8,
        (!blank && characters <= 4000 && !ended && sent < most && waiting < 8) ==> r,
))]
fn a_planner_line_is_held(
    blank: bool,
    characters: usize,
    ended: bool,
    sent: usize,
    waiting: usize,
    most: usize,
) -> bool {
    // A line of its own, so the mutations in verify/mutations.txt can rewrite it.
    !blank && characters <= 4_000 && !ended && sent < most && waiting < 8
}

/// Whether a line of the planner's advice is marked as from a private planner (DELEGATE-71):
/// exactly when the planner's context held private content when it sent it.
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r == (holds == Confidentiality::Private),
))]
fn a_planners_line_is_private(holds: Confidentiality) -> bool {
    // A line of its own, so the mutations in verify/mutations.txt can rewrite it.
    holds == Confidentiality::Private
}

/// Whether a delegate's context may put a question to the planner (DELEGATE-72): it has met nothing
/// untrusted, holds nothing private, and the question is not blank and is at most 1,000 characters
/// ([`MOST_QUESTION_CHARACTERS`]).
///
/// `need_input` in `bravebot-agent` asks this before anything is opened. It reads the context's
/// label and two facts of the question's shape, and no word of it.
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r ==> integrity == Integrity::Trusted,
        r ==> confidentiality == Confidentiality::Public,
        r ==> !blank,
        r ==> characters <= 1000,
        (integrity == Integrity::Trusted && confidentiality == Confidentiality::Public && !blank
            && characters <= 1000) ==> r,
))]
pub fn a_question_may_be_put(
    integrity: Integrity,
    confidentiality: Confidentiality,
    blank: bool,
    characters: usize,
) -> bool {
    // A line of each condition, so the mutations in verify/mutations.txt can rewrite one.
    let has_met_only_trusted = integrity == Integrity::Trusted;
    let holds_only_public = confidentiality == Confidentiality::Public;
    let fits_the_question_bound = characters <= 1_000;
    has_met_only_trusted && holds_only_public && !blank && fits_the_question_bound
}

/// Whether a delegate that has put `asked` questions may put another (DELEGATE-72): exactly while
/// it has put fewer than `most`.
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r == (asked < most),
))]
fn a_question_is_within_the_limit(asked: usize, most: usize) -> bool {
    // The one comparison of the count, so the mutation in verify/mutations.txt can rewrite it.
    most > asked
}

/// Whether the planner's answer is taken (DELEGATE-72): it is not blank, is at most 4,000
/// characters ([`MOST_ANSWER_CHARACTERS`]), and a question is open that has no answer yet.
///
/// [`DelegateStop::answer`] asks this under the slot's lock and takes the answer only on `true`.
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r ==> !blank,
        r ==> characters <= 4000,
        r ==> open,
        r ==> !answered,
        (!blank && characters <= 4000 && open && !answered) ==> r,
))]
fn an_answer_is_taken(blank: bool, characters: usize, open: bool, answered: bool) -> bool {
    // A line of its own, so the mutations in verify/mutations.txt can rewrite it.
    !blank && characters <= 4_000 && open && !answered
}

/// Why the planner's message was not held (DELEGATE-71).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotHeld {
    Blank,
    TooLong,
    Ended,
    TooMany,
    Full,
}

impl std::fmt::Debug for GuidanceLine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("GuidanceLine(..)")
    }
}

#[derive(Default, Debug)]
struct GuidanceInbox {
    waiting: Vec<GuidanceLine>,
    returned: Option<Vec<GuidanceLine>>,
    /// Messages the planner has had held for this delegate, read or not.
    sent_by_planner: usize,
    /// Planner messages unread when the run ended. Dropped, and only counted (DELEGATE-71).
    unread_from_planner: usize,
}

impl DelegateStop {
    fn inbox(&self) -> std::sync::MutexGuard<'_, GuidanceInbox> {
        self.guidance
            .lock()
            .unwrap_or_else(|error| error.into_inner())
    }

    /// Only the interface submits a line. A full or closed inbox returns the draft intact.
    pub fn guide(&self, line: GuidanceLine) -> Result<(), GuidanceLine> {
        let mut inbox = self.inbox();
        if inbox.returned.is_some() || inbox.waiting.len() >= 8 {
            return Err(line);
        }
        inbox.waiting.push(line);
        Ok(())
    }

    /// Hold one line of advice from the planner that started this delegate (DELEGATE-71).
    ///
    /// Held only while the run is open, for text that is not blank and fits 4,000 characters, at
    /// most [`MOST_PLANNER_MESSAGES`] times over the run, and while fewer than eight lines wait
    /// unread, the bound the person's lines share. Anything else is refused whole and nothing is
    /// held.
    pub fn send_by_planner(
        &self,
        text: &str,
        planner_holds: Confidentiality,
    ) -> Result<(), NotHeld> {
        let blank = text.trim().is_empty();
        let keys: Vec<char> = text.chars().collect();
        let mut inbox = self.inbox();
        let ended = inbox.returned.is_some();
        let (sent, waiting) = (inbox.sent_by_planner, inbox.waiting.len());
        if !a_planner_line_is_held(
            blank,
            keys.len(),
            ended,
            sent,
            waiting,
            MOST_PLANNER_MESSAGES,
        ) {
            // Which bound refused it, for the planner's answer. Whether it is held is decided
            // above and nowhere else.
            return Err(if blank {
                NotHeld::Blank
            } else if keys.len() > 4_000 {
                NotHeld::TooLong
            } else if ended {
                NotHeld::Ended
            } else if sent >= MOST_PLANNER_MESSAGES {
                NotHeld::TooMany
            } else {
                NotHeld::Full
            });
        }
        inbox.sent_by_planner += 1;
        inbox.waiting.push(GuidanceLine(
            keys,
            true,
            a_planners_line_is_private(planner_holds),
        ));
        Ok(())
    }

    /// How many of the planner's messages were unread when the run ended.
    pub fn planner_messages_unread(&self) -> usize {
        self.inbox().unread_from_planner
    }

    /// Take exactly the lines waiting at this boundary, in the order they arrived.
    pub fn take_guidance(&self) -> Vec<GuidanceLine> {
        std::mem::take(&mut self.inbox().waiting)
    }

    /// Close under the send lock. The audit trail takes lengths once, while the interface
    /// takes the lines when it receives the report, which may be much later.
    pub fn finish_guidance(&self) -> Vec<usize> {
        let mut inbox = self.inbox();
        if inbox.returned.is_some() {
            return Vec::new();
        }
        let (from_planner, unread): (Vec<_>, Vec<_>) = std::mem::take(&mut inbox.waiting)
            .into_iter()
            .partition(GuidanceLine::by_planner);
        inbox.unread_from_planner = from_planner.len();
        let lengths = unread.iter().map(GuidanceLine::characters).collect();
        inbox.returned = Some(unread);
        lengths
    }

    pub fn guidance_ended(&self) -> bool {
        self.inbox().returned.is_some()
    }

    pub fn returned_guidance(&self) -> Vec<GuidanceLine> {
        self.inbox()
            .returned
            .as_mut()
            .map(std::mem::take)
            .unwrap_or_default()
    }
}

impl DelegateStop {
    fn question_slot(&self) -> std::sync::MutexGuard<'_, QuestionSlot> {
        self.questions
            .slot
            .lock()
            .unwrap_or_else(|error| error.into_inner())
    }

    /// Delegate side: put `question` to the planner and wait for the answer.
    ///
    /// Past [`MOST_QUESTIONS`] nothing is put to anyone. Otherwise the question is held open,
    /// `parked` is called with its number (1 for the first), and the call blocks on a condition
    /// variable until the planner answers, the stop is asked for, or `cancelled` says the turn is
    /// cancelled. A release closes the question, so a later answer is refused.
    pub fn ask(
        &self,
        question: String,
        cancelled: impl Fn() -> bool,
        parked: impl FnOnce(usize),
    ) -> Asked {
        let number = {
            let mut slot = self.question_slot();
            if slot.closed || cancelled() || self.is_requested() {
                return Asked::Released;
            }
            if !a_question_is_within_the_limit(slot.asked, MOST_QUESTIONS) {
                return Asked::PastLimit;
            }
            slot.asked += 1;
            slot.open = Some((question, false));
            slot.answer = None;
            slot.released = false;
            slot.asked
        };
        parked(number);
        let mut slot = self.question_slot();
        loop {
            if let Some((answer, label)) = slot.answer.take() {
                slot.open = None;
                return Asked::Answered(answer, label);
            }
            if cancelled() || self.is_requested() || slot.closed || slot.released {
                slot.open = None;
                slot.released = false;
                return Asked::Released;
            }
            // A cancel is a flag nobody signals this variable for, so the wait is short.
            slot = self
                .questions
                .changed
                .wait_timeout(slot, std::time::Duration::from_millis(50))
                .unwrap_or_else(|error| error.into_inner())
                .0;
        }
    }

    /// Planner side: the open question with its number, once, or `None` where there is none or the
    /// planner has been shown it already.
    pub fn open_question(&self) -> Option<(usize, String)> {
        let mut slot = self.question_slot();
        let number = slot.asked;
        match slot.open.as_mut() {
            Some((text, seen)) if !*seen => {
                *seen = true;
                Some((number, text.clone()))
            }
            _ => None,
        }
    }

    /// Planner side: whether a question is open that the planner has not been shown. Reads and
    /// changes nothing, so a wait can poll it.
    pub fn has_unseen_question(&self) -> bool {
        matches!(self.question_slot().open, Some((_, false)))
    }

    /// Planner side: whether a question the planner was shown is still open, with no answer and
    /// not released or closed, so the delegate is still waiting on the planner. Reads and changes
    /// nothing.
    pub fn has_shown_open_question(&self) -> bool {
        let slot = self.question_slot();
        matches!(slot.open, Some((_, true)))
            && slot.answer.is_none()
            && !slot.released
            && !slot.closed
    }

    /// Planner side: close the open question the planner was shown and left unanswered, so the
    /// delegate's wait ends. Returns whether one was closed. A question not yet shown is left.
    pub fn decline_seen_question(&self) -> bool {
        let mut slot = self.question_slot();
        let shown = matches!(slot.open, Some((_, true))) && slot.answer.is_none();
        if shown {
            slot.released = true;
            self.questions.changed.notify_all();
        }
        shown
    }

    /// Planner side: the turn will answer no more, so the open question and every later one end
    /// at once without an answer. Returns whether a question was open and unanswered.
    pub fn close_questions(&self) -> bool {
        let mut slot = self.question_slot();
        slot.closed = true;
        let was_open = slot.open.is_some() && slot.answer.is_none();
        self.questions.changed.notify_all();
        was_open
    }

    /// Planner side: answer the open question. Refused when the text is empty or past
    /// [`MOST_ANSWER_CHARACTERS`], and when no question is open. `label` is the planner's context
    /// label, which the answer carries to the delegate.
    pub fn answer(&self, text: &str, label: crate::label::Label) -> Result<(), AnswerRefused> {
        let blank = text.trim().is_empty();
        let characters = text.chars().count();
        let mut slot = self.question_slot();
        let open = slot.open.is_some();
        let answered = slot.answer.is_some();
        if !an_answer_is_taken(blank, characters, open, answered) {
            // Which bound refused it, for the planner's answer. Whether it is taken is decided
            // above and nowhere else.
            return Err(if blank {
                AnswerRefused::Empty
            } else if characters > MOST_ANSWER_CHARACTERS {
                AnswerRefused::TooLong
            } else {
                AnswerRefused::NoOpenQuestion
            });
        }
        slot.answer = Some((text.to_string(), label));
        self.questions.changed.notify_all();
        Ok(())
    }
}

impl DelegateStop {
    /// A token nobody has asked with.
    pub fn new() -> Self {
        Self::default()
    }

    /// Ask the delegate to stop at its next round, for the person.
    pub fn request(&self) {
        self.ask_as(THE_PERSON);
    }

    /// A token of its own that also reads as asked once this one is, so stopping a delegate stops
    /// its reviewer. Its guidance, questions and rounds are its own.
    pub fn following(&self) -> Self {
        Self {
            follows: Some(self.asked.clone()),
            ..Self::default()
        }
    }

    /// Who asked, from this token or the one it follows.
    fn asker(&self) -> u8 {
        match (self.asked.load(Ordering::Acquire), &self.follows) {
            (NOBODY, Some(followed)) => followed.load(Ordering::Acquire),
            (asked, _) => asked,
        }
    }

    /// Whether the stop has been asked for.
    pub fn is_requested(&self) -> bool {
        self.asker() != NOBODY
    }

    /// Record the ask unless somebody already made one, and say whether this one was recorded.
    fn ask_as(&self, who: u8) -> bool {
        self.asked
            .compare_exchange(NOBODY, who, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }

    /// Record that the delegate took its tools away because it was asked to.
    pub fn honour(&self) {
        self.honoured.store(true, Ordering::Release);
    }

    /// Whether the delegate stopped because it was asked, by a person or by the planner.
    pub fn was_honoured(&self) -> bool {
        self.honoured.load(Ordering::Acquire)
    }

    /// Ask the delegate to stop at its next round on behalf of the planner that started it.
    ///
    /// Returns whether this call made the ask. A delegate already asked to stop, by a person or by
    /// an earlier call, is left as it was, so a person who asked first is still the one the report
    /// names (DELEGATE-67).
    pub fn request_by_planner(&self) -> bool {
        self.ask_as(THE_PLANNER)
    }

    /// Whether the ask that stopped the delegate came from the planner and not from a person.
    pub fn was_asked_by_planner(&self) -> bool {
        self.asker() == THE_PLANNER
    }

    /// Record that the delegate has begun `rounds` rounds of tool calls.
    pub fn note_rounds(&self, rounds: usize) {
        self.progress.rounds.store(rounds, Ordering::Release);
    }

    /// Record how many calls have run a program and how many have changed a file.
    pub fn note_work(&self, commands: usize, writes: usize) {
        self.progress.commands.store(commands, Ordering::Release);
        self.progress.writes.store(writes, Ordering::Release);
    }

    /// Record the built-in tool a call is inside, or `None` once the call is over. The name is one
    /// of the driver's own constants.
    pub fn note_tool(&self, tool: Option<&'static str>) {
        *self
            .progress
            .tool
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = tool;
    }

    /// How far the delegate has got, read now.
    pub fn progress(&self) -> DelegateProgress {
        DelegateProgress {
            running: self.progress.started.elapsed(),
            rounds: self.progress.rounds.load(Ordering::Acquire),
            commands: self.progress.commands.load(Ordering::Acquire),
            writes: self.progress.writes.load(Ordering::Acquire),
            tool: *self
                .progress
                .tool
                .lock()
                .unwrap_or_else(|error| error.into_inner()),
        }
    }
}

impl PartialEq for DelegateStop {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.asked, &other.asked)
    }
}

impl Eq for DelegateStop {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::label::Label;
    use std::thread;

    /// A `cancelled` closure that gives up after ten seconds, so a test whose release never comes
    /// fails instead of hanging.
    fn after_ten_seconds() -> impl Fn() -> bool + Send + 'static {
        let began = std::time::Instant::now();
        move || began.elapsed() > std::time::Duration::from_secs(10)
    }

    /// Wait for the delegate's question and take it, panicking after ten seconds.
    fn wait_for_question(stop: &DelegateStop) -> (usize, String) {
        let began = std::time::Instant::now();
        loop {
            if let Some(seen) = stop.open_question() {
                return seen;
            }
            assert!(
                began.elapsed() < std::time::Duration::from_secs(10),
                "the delegate never put its question"
            );
            std::thread::yield_now();
        }
    }

    #[test]
    fn a_fresh_token_is_not_cancelled() {
        assert!(!Cancel::new().is_cancelled());
    }

    #[test]
    fn cancelling_is_observable() {
        let cancel = Cancel::new();
        cancel.cancel();
        assert!(cancel.is_cancelled());
    }

    /// The point of the type: one side sets the flag and the other sees it.
    #[test]
    fn a_clone_shares_the_flag() {
        let cancel = Cancel::new();
        let remote = cancel.clone();
        assert!(!remote.is_cancelled());
        cancel.cancel();
        assert!(remote.is_cancelled(), "the clone did not see the request");
    }

    /// A child answers for its parent: stopping the turn stops whatever was started under it.
    #[test]
    fn a_child_reads_as_cancelled_once_its_parent_is() {
        let turn = Cancel::new();
        let request = turn.within();
        assert!(!request.is_cancelled());
        turn.cancel();
        assert!(request.is_cancelled(), "the stop never reached the request");
        assert!(
            !request.was_cancelled_itself(),
            "the child claimed a cancel that was its parent's"
        );
    }

    /// The other direction does not hold, which is the point of having a child: cutting one request
    /// short leaves the turn that made it running.
    #[test]
    fn cancelling_a_child_leaves_its_parent_alone() {
        let turn = Cancel::new();
        let request = turn.within();
        request.cancel();
        assert!(request.is_cancelled());
        assert!(request.was_cancelled_itself());
        assert!(
            !turn.is_cancelled(),
            "cutting a request short stopped the turn"
        );
    }

    /// Cancellation crosses a thread boundary, which is the only way it is ever used.
    #[test]
    fn cancelling_crosses_threads() {
        let cancel = Cancel::new();
        let worker = cancel.clone();

        let handle = thread::spawn(move || {
            while !worker.is_cancelled() {
                std::hint::spin_loop();
            }
            "stopped"
        });

        cancel.cancel();
        assert_eq!(handle.join().expect("worker finished"), "stopped");
    }

    /// Asking twice is not an error: a user may press the key more than once.
    #[test]
    fn cancelling_twice_is_harmless() {
        let cancel = Cancel::new();
        cancel.cancel();
        cancel.cancel();
        assert!(cancel.is_cancelled());
    }

    /// The flag never clears, so a turn cannot be told to stop and then quietly continue.
    #[test]
    fn cancellation_does_not_reset() {
        let cancel = Cancel::new();
        cancel.cancel();
        for _ in 0..10 {
            assert!(cancel.is_cancelled());
        }
    }

    #[test]
    fn a_fresh_handoff_is_not_requested() {
        assert!(!Handoff::new().is_requested());
    }

    /// The interface holds one clone and the run reads another, so the press has to cross. The
    /// wait is bounded so a press that never arrives fails here instead of spinning forever.
    #[test]
    fn a_handoff_requested_on_one_thread_is_seen_on_another() {
        let handoff = Handoff::new();
        let run = handoff.clone();

        let handle = thread::spawn(move || {
            let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
            while !run.is_requested() {
                if std::time::Instant::now() >= until {
                    return false;
                }
                std::hint::spin_loop();
            }
            true
        });

        handoff.request();
        assert!(
            handle.join().expect("run finished"),
            "the press never reached the other thread"
        );
    }

    /// The interface holds one clone and the turn reads another, so the request has to cross, and
    /// it reaches only the job whose token it is.
    #[test]
    fn a_job_stop_reaches_the_turn_and_no_other_job() {
        let asked = JobStop::new();
        let other = JobStop::new();
        let turn = asked.clone();
        let other_in_the_turn = other.clone();

        let handle = thread::spawn(move || {
            let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
            while !turn.is_requested() {
                if std::time::Instant::now() >= until {
                    return (false, other_in_the_turn.is_requested());
                }
                std::hint::spin_loop();
            }
            (true, other_in_the_turn.is_requested())
        });

        asked.request();
        let (seen, other_seen) = handle.join().expect("turn finished");
        assert!(seen, "the request never reached the other thread");
        assert!(!other_seen, "asking to stop one job asked to stop another");
        assert_eq!(asked, asked.clone());
        assert_ne!(asked, other, "two jobs' tokens compare equal");
    }

    /// A rejected correction stays with the sender without displacing earlier lines.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn guidance_is_bounded_and_refused_whole_when_full() {
        let handle = DelegateStop::new();
        let mut long = GuidanceLine::default();
        for _ in 0..4_000 {
            assert!(long.type_char('é'));
        }
        assert!(!long.type_char('!'));
        for key in 'a'..='h' {
            let mut line = GuidanceLine::default();
            assert!(line.type_char(key));
            assert!(handle.guide(line).is_ok());
        }
        let refused = handle
            .guide(long)
            .expect_err("eight unread lines fill this inbox");
        assert_eq!(refused.text(), "é".repeat(4_000));
        let lines: Vec<_> = handle
            .take_guidance()
            .iter()
            .map(GuidanceLine::text)
            .collect();
        assert_eq!(lines, ["a", "b", "c", "d", "e", "f", "g", "h"]);
        assert!(handle.guide(refused).is_ok());
    }

    #[test]
    fn asking_one_delegate_to_stop_reaches_no_other() {
        let one = DelegateStop::new();
        let other = DelegateStop::new();
        one.request();
        assert!(one.is_requested());
        assert!(!other.is_requested());
        assert_ne!(one, other);
    }

    #[test]
    fn a_clone_of_a_delegates_stop_reaches_the_same_delegate() {
        let stop = DelegateStop::new();
        let remote = stop.clone();
        remote.request();
        assert!(stop.is_requested());
        assert!(!stop.was_honoured());
        stop.honour();
        assert!(remote.was_honoured());
        assert_eq!(stop, remote);
    }

    /// DELEGATE-67. A planner's ask is recorded as the planner's, a person's ask that came first is
    /// not taken over by a later planner's, and a planner's ask on a delegate nobody asked is the
    /// one that sets it.
    ///
    /// Rejects a planner's ask that never sets the flag the delegate reads, one that overwrites a
    /// person's earlier ask, and a person's ask that reads as the planner's.
    #[test]
    fn a_stop_names_whoever_asked_first() {
        let by_person = DelegateStop::new();
        by_person.request();
        assert!(
            !by_person.request_by_planner(),
            "a second ask took the first's place"
        );
        assert!(by_person.is_requested());
        assert!(!by_person.was_asked_by_planner());

        let by_planner = DelegateStop::new();
        assert!(by_planner.request_by_planner());
        assert!(by_planner.is_requested());
        assert!(by_planner.was_asked_by_planner());
        assert!(
            !by_planner.request_by_planner(),
            "the same ask was taken twice"
        );
        by_planner.request();
        assert!(
            by_planner.was_asked_by_planner(),
            "a person's later ask took the planner's place"
        );
    }

    /// DELEGATE-67. What the delegate's turn notes is what the planner's turn reads, through a clone,
    /// and a second delegate's token shares none of it.
    ///
    /// Rejects counts kept per handle instead of per delegate, and counts shared between delegates.
    #[test]
    fn the_counts_a_delegate_notes_reach_a_clone_and_no_other_delegate() {
        let stop = DelegateStop::new();
        let other = DelegateStop::new();
        let planners_view = stop.clone();
        stop.note_rounds(3);
        stop.note_work(2, 1);
        stop.note_tool(Some("run"));
        let seen = planners_view.progress();
        assert_eq!((seen.rounds, seen.commands, seen.writes), (3, 2, 1));
        assert_eq!(seen.tool, Some("run"));
        stop.note_tool(None);
        assert_eq!(planners_view.progress().tool, None);
        let untouched = other.progress();
        assert_eq!(
            (
                untouched.rounds,
                untouched.commands,
                untouched.writes,
                untouched.tool
            ),
            (0, 0, 0, None)
        );
    }

    /// DELEGATE-71, R5. Blank text and text over 4,000 characters are refused whole.
    ///
    /// Rejects a send that holds a blank line, one that holds 4,001 characters, and one that counts
    /// bytes and so refuses 4,000 multi-byte characters.
    #[test]
    fn a_blank_or_overlong_message_is_refused_and_holds_nothing() {
        let stop = DelegateStop::new();
        assert_eq!(
            stop.send_by_planner("  \n\t", Confidentiality::Public),
            Err(NotHeld::Blank)
        );
        assert_eq!(
            stop.send_by_planner("", Confidentiality::Public),
            Err(NotHeld::Blank)
        );
        assert_eq!(
            stop.send_by_planner(&"a".repeat(4_001), Confidentiality::Public),
            Err(NotHeld::TooLong)
        );
        assert!(stop.take_guidance().is_empty(), "a refused text was held");
        assert_eq!(
            stop.send_by_planner(&"é".repeat(4_000), Confidentiality::Public),
            Ok(())
        );
        assert_eq!(stop.take_guidance().len(), 1);
    }

    /// DELEGATE-71, R6. At most ten messages are sent to one delegate over its run, even when each
    /// was read before the next, and the refusal holds nothing.
    ///
    /// Rejects no count bound, and a bound counted over the unread lines only.
    #[test]
    fn the_eleventh_message_to_one_delegate_is_refused() {
        let stop = DelegateStop::new();
        for n in 0..MOST_PLANNER_MESSAGES {
            assert_eq!(
                stop.send_by_planner(&format!("advice {n}"), Confidentiality::Public),
                Ok(())
            );
            assert_eq!(stop.take_guidance().len(), 1);
        }
        assert_eq!(
            stop.send_by_planner("one more", Confidentiality::Public),
            Err(NotHeld::TooMany)
        );
        assert!(stop.take_guidance().is_empty(), "the eleventh was held");
        let other = DelegateStop::new();
        assert_eq!(
            other.send_by_planner("fresh", Confidentiality::Public),
            Ok(()),
            "the bound was shared"
        );
    }

    /// DELEGATE-71, R6. At most eight lines wait unread, counting the person's, and a refused
    /// message is not held.
    ///
    /// Rejects a planner queue beside the person's that lets sixteen wait, and a refusal that still
    /// holds the line.
    #[test]
    fn the_ninth_unread_line_is_refused_and_the_person_shares_the_bound() {
        let stop = DelegateStop::new();
        for n in 0..4 {
            assert_eq!(
                stop.send_by_planner(&format!("advice {n}"), Confidentiality::Public),
                Ok(())
            );
        }
        for _ in 0..4 {
            let mut line = GuidanceLine::default();
            line.type_char('x');
            assert!(stop.guide(line).is_ok());
        }
        assert_eq!(
            stop.send_by_planner("ninth", Confidentiality::Public),
            Err(NotHeld::Full)
        );
        assert_eq!(stop.take_guidance().len(), 8, "a ninth line was held");
    }

    /// DELEGATE-71, R4. Once the run has ended nothing is held, and the planner's unread lines are
    /// counted and never returned to the person.
    ///
    /// Rejects a send accepted after the run ended, and an unread planner line handed to the person
    /// as if they had typed it.
    #[test]
    fn nothing_is_held_for_an_ended_run_and_unread_advice_is_not_the_persons() {
        let stop = DelegateStop::new();
        assert_eq!(
            stop.send_by_planner("unread advice", Confidentiality::Public),
            Ok(())
        );
        let mut line = GuidanceLine::default();
        line.type_char('p');
        assert!(stop.guide(line).is_ok());
        assert_eq!(stop.finish_guidance(), vec![1], "only the person's line");
        assert_eq!(stop.planner_messages_unread(), 1);
        assert_eq!(
            stop.send_by_planner("late", Confidentiality::Public),
            Err(NotHeld::Ended)
        );
        let returned = stop.returned_guidance();
        assert_eq!(returned.len(), 1);
        assert!(!returned[0].by_planner(), "advice went back to the person");
    }

    /// DELEGATE-71. A line says whether the planner held private content when it sent it.
    ///
    /// Rejects a line that forgets what the planner held.
    #[test]
    fn a_planners_line_keeps_what_the_planner_held() {
        let stop = DelegateStop::new();
        assert_eq!(stop.send_by_planner("a", Confidentiality::Private), Ok(()));
        assert_eq!(stop.send_by_planner("b", Confidentiality::Public), Ok(()));
        let taken = stop.take_guidance();
        assert_eq!(
            taken
                .iter()
                .map(GuidanceLine::from_a_private_planner)
                .collect::<Vec<_>>(),
            vec![true, false]
        );
        assert!(!GuidanceLine::default().from_a_private_planner());
    }

    /// DELEGATE-71, R2. A line the planner sent says so, and one the person typed does not.
    ///
    /// Rejects a planner line framed as the person's words.
    #[test]
    fn a_planners_line_is_marked_as_the_planners() {
        let stop = DelegateStop::new();
        assert_eq!(
            stop.send_by_planner("go left", Confidentiality::Public),
            Ok(())
        );
        let mut line = GuidanceLine::default();
        line.type_char('y');
        assert!(stop.guide(line).is_ok());
        let taken = stop.take_guidance();
        assert_eq!(
            taken
                .iter()
                .map(GuidanceLine::by_planner)
                .collect::<Vec<_>>(),
            vec![true, false]
        );
    }

    /// DELEGATE-72: whether a question is put and whether an answer is taken are each decided in
    /// one place, and each bound refuses at its edge and not before it.
    ///
    /// Rejects a decision that drops or shifts one of the conditions of `a_question_may_be_put`,
    /// `a_question_is_within_the_limit` or `an_answer_is_taken`.
    #[test]
    fn each_bound_of_a_question_and_its_answer_refuses_at_its_edge() {
        let (trusted, public) = (Integrity::Trusted, Confidentiality::Public);
        assert!(a_question_may_be_put(trusted, public, false, 1_000));
        assert!(!a_question_may_be_put(trusted, public, false, 1_001));
        assert!(!a_question_may_be_put(trusted, public, true, 10));
        assert!(!a_question_may_be_put(
            Integrity::Untrusted,
            public,
            false,
            10
        ));
        assert!(!a_question_may_be_put(
            trusted,
            Confidentiality::Private,
            false,
            10
        ));
        assert!(a_question_is_within_the_limit(
            MOST_QUESTIONS - 1,
            MOST_QUESTIONS
        ));
        assert!(!a_question_is_within_the_limit(
            MOST_QUESTIONS,
            MOST_QUESTIONS
        ));
        assert!(an_answer_is_taken(false, 4_000, true, false));
        assert!(!an_answer_is_taken(false, 4_001, true, false));
        assert!(!an_answer_is_taken(true, 10, true, false));
        assert!(!an_answer_is_taken(false, 10, false, false));
        assert!(!an_answer_is_taken(false, 10, true, true));
    }

    /// DELEGATE-71: whether a line is held is decided in one place, and each bound refuses at its
    /// edge and not before it.
    ///
    /// Rejects a hold decision that drops or shifts one of the bounds of
    /// `a_planner_line_is_held`.
    #[test]
    fn each_bound_of_a_planners_line_refuses_at_its_edge() {
        let most = MOST_PLANNER_MESSAGES;
        assert!(a_planner_line_is_held(
            false,
            4_000,
            false,
            most - 1,
            7,
            most
        ));
        assert!(!a_planner_line_is_held(
            true,
            4_000,
            false,
            most - 1,
            7,
            most
        ));
        assert!(!a_planner_line_is_held(
            false,
            4_001,
            false,
            most - 1,
            7,
            most
        ));
        assert!(!a_planner_line_is_held(
            false,
            4_000,
            true,
            most - 1,
            7,
            most
        ));
        assert!(!a_planner_line_is_held(false, 4_000, false, most, 7, most));
        assert!(!a_planner_line_is_held(
            false,
            4_000,
            false,
            most - 1,
            8,
            most
        ));
    }

    /// DELEGATE-71: a line is marked private exactly when the planner held private content.
    ///
    /// Rejects advice from a private planner that the delegate takes as public.
    #[test]
    fn a_private_planners_line_is_marked_private_and_a_public_ones_is_not() {
        assert!(a_planners_line_is_private(Confidentiality::Private));
        assert!(!a_planners_line_is_private(Confidentiality::Public));
    }

    /// DELEGATE-72. A question nobody answers is released by the delegate's stop, and then no answer
    /// can be given to it.
    ///
    /// Rejects a wait that outlives the stop, and an answer accepted for a question already closed.
    #[test]
    fn an_unanswered_question_is_released_by_the_stop() {
        let stop = DelegateStop::new();
        let planner = stop.clone();
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            done_tx
                .send(stop.ask("which?".to_string(), after_ten_seconds(), |_| ()))
                .ok()
        });
        let seen = wait_for_question(&planner);
        assert_eq!(seen, (1, "which?".to_string()));
        assert_eq!(planner.open_question(), None, "a question was shown twice");
        planner.request_by_planner();
        assert_eq!(released_soon(&done_rx), Asked::Released);
        assert_eq!(
            planner.answer("late", Label::trusted_public()),
            Err(AnswerRefused::NoOpenQuestion)
        );
    }

    /// DELEGATE-72. A reply that leaves questions unanswered declines only one the planner was
    /// shown: a question put after the request went out stays open, and is declined once shown.
    ///
    /// Rejects declining a question the planner never saw.
    #[test]
    fn a_question_not_yet_shown_is_not_declined() {
        let stop = DelegateStop::new();
        let planner = stop.clone();
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            done_tx
                .send(stop.ask("which?".to_string(), after_ten_seconds(), |_| ()))
                .ok()
        });
        let began = std::time::Instant::now();
        while !planner.has_unseen_question() {
            assert!(
                began.elapsed() < std::time::Duration::from_secs(10),
                "the delegate never put its question"
            );
            std::thread::yield_now();
        }
        assert!(
            !planner.decline_seen_question(),
            "an unshown question was declined"
        );
        // A wrongful decline would show as `ask` returning within its 50 ms poll of the slot. Nothing
        // is signalled when a decline is refused, so the test waits two polls for a return that
        // must not come.
        assert!(
            done_rx
                .recv_timeout(std::time::Duration::from_millis(100))
                .is_err(),
            "the delegate stopped waiting on a question the planner never saw"
        );
        assert_eq!(planner.open_question(), Some((1, "which?".to_string())));
        assert!(
            planner.decline_seen_question(),
            "a shown question was not declined"
        );
        assert_eq!(released_soon(&done_rx), Asked::Released);
    }

    /// DELEGATE-72. A turn that is cancelled releases a parked question too.
    #[test]
    fn an_unanswered_question_is_released_by_a_cancel() {
        let stop = DelegateStop::new();
        let cancel = Cancel::new();
        let waiting = cancel.clone();
        let (parked_tx, parked_rx) = std::sync::mpsc::channel::<()>();
        let timeout = after_ten_seconds();
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let asked = stop.ask(
                "x".to_string(),
                || waiting.is_cancelled() || timeout(),
                |_| {
                    parked_tx.send(()).ok();
                },
            );
            done_tx.send(asked).ok()
        });
        assert!(
            parked_rx
                .recv_timeout(std::time::Duration::from_secs(10))
                .is_ok(),
            "the delegate never parked"
        );
        cancel.cancel();
        assert_eq!(released_soon(&done_rx), Asked::Released);
    }

    /// What `ask` returned, taken within three seconds: well under the ten second fallback of
    /// [`after_ten_seconds`], so a wait that ignores the release fails here instead of being
    /// released by the fallback.
    #[expect(clippy::panic, reason = "a test fails by panicking")]
    fn released_soon(done: &std::sync::mpsc::Receiver<Asked>) -> Asked {
        done.recv_timeout(std::time::Duration::from_secs(3))
            .unwrap_or_else(|_| panic!("the question was not released within three seconds"))
    }

    /// DELEGATE-72. A delegate that has already been asked to stop, or whose turn is already
    /// cancelled, opens no question: the planner is never woken for one that is released at once.
    ///
    /// Rejects a slot opened and `parked` called before the stop or cancel is looked at.
    #[test]
    fn a_delegate_already_stopped_or_cancelled_opens_no_question() {
        let stop = DelegateStop::new();
        stop.request_by_planner();
        let mut woken = false;
        assert_eq!(
            stop.ask("late".to_string(), after_ten_seconds(), |_| woken = true),
            Asked::Released
        );
        assert!(!woken, "the planner was woken for a stopped delegate");
        assert_eq!(stop.open_question(), None);

        let stop = DelegateStop::new();
        let mut woken = false;
        assert_eq!(
            stop.ask("late".to_string(), || true, |_| woken = true),
            Asked::Released
        );
        assert!(!woken, "the planner was woken for a cancelled turn");
        assert_eq!(stop.open_question(), None);
    }

    /// DELEGATE-72. A fourth question is refused and puts nothing to the planner.
    ///
    /// Rejects a bound that counts answered questions only, and one that opens the slot anyway.
    #[test]
    fn the_fourth_question_is_refused() {
        let stop = DelegateStop::new();
        let planner = stop.clone();
        for turn in 1..=MOST_QUESTIONS {
            let asking = {
                let stop = stop.clone();
                std::thread::spawn(move || {
                    stop.ask(format!("q{turn}"), after_ten_seconds(), |_| ())
                })
            };
            let seen = wait_for_question(&planner);
            assert_eq!(seen.0, turn);
            assert_eq!(planner.answer("a", Label::trusted_public()), Ok(()));
            assert_eq!(
                asking.join().unwrap(),
                Asked::Answered("a".to_string(), Label::trusted_public())
            );
        }
        assert_eq!(
            stop.ask("one more".to_string(), after_ten_seconds(), |_| ()),
            Asked::PastLimit
        );
        assert_eq!(planner.open_question(), None);
    }

    /// DELEGATE-72. An answer where no question is open is refused, as are an empty one and one past
    /// the bound.
    ///
    /// Rejects an answer stored for a question not yet asked, which a later question would read.
    #[test]
    fn an_answer_with_no_open_question_is_refused() {
        let stop = DelegateStop::new();
        assert_eq!(
            stop.answer("hello", Label::trusted_public()),
            Err(AnswerRefused::NoOpenQuestion)
        );
        assert_eq!(
            stop.answer("  ", Label::trusted_public()),
            Err(AnswerRefused::Empty)
        );
        let long = "x".repeat(MOST_ANSWER_CHARACTERS + 1);
        assert_eq!(
            stop.answer(&long, Label::trusted_public()),
            Err(AnswerRefused::TooLong)
        );
        let asking = {
            let stop = stop.clone();
            std::thread::spawn(move || stop.ask("q".to_string(), after_ten_seconds(), |_| ()))
        };
        let began = std::time::Instant::now();
        while !stop.has_unseen_question() {
            assert!(
                began.elapsed() < std::time::Duration::from_secs(10),
                "the delegate never put its question"
            );
            std::thread::yield_now();
        }
        assert_eq!(stop.answer("yes", Label::trusted_private()), Ok(()));
        assert_eq!(
            asking.join().unwrap(),
            Asked::Answered("yes".to_string(), Label::trusted_private())
        );
    }
}
