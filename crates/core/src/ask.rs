//! A question the planner puts to the person.
//!
//! A planning step often turns on something only the user knows: which of two approaches, which
//! of three candidate files, whether a migration is in scope. Without a way to ask, the model
//! either guesses or spends its final reply asking, and the turn ends before the answer can be
//! used.
//!
//! The question is **routing**, not content. It decides what the person is shown and therefore
//! what they can answer, so it must be `(T,pub)` like any other address. What makes that
//! workable is that the routing field here is approved by being read: the bytes gated are
//! exactly the bytes drawn, and nothing re-parses them afterwards. There is no effect to endorse
//! beyond the display itself.
//!
//! The consequence is that a planner which has been shown something untrusted cannot ask. That
//! is the correct reading rather than a limitation to route around: a person choosing among
//! strings an attacker wrote does not make those strings trusted, and treating a selection as
//! though it did would launder untrusted bytes into the planner's context through a keypress.
//! A quarantined read is not such a showing, since the planner met a reference and not the
//! bytes, and it leaves the planner free to ask.
//!
//! Rendering lives here rather than in the interface for the same reason it does in
//! [`crate::todo`]: shaping a question means looking at it, and the driver may not. Formatting
//! the answer lives here too, so the driver never has to branch on what the person said.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// One option the person may pick.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    /// The option itself, as the model wrote it.
    pub label: String,
    /// An optional line of explanation shown beneath it.
    pub detail: Option<String>,
}

impl Choice {
    pub fn new(label: impl Into<String>, detail: Option<String>) -> Self {
        Self {
            label: label.into(),
            detail,
        }
    }
}

/// A question, as the model asked it.
///
/// A question with no choices is not an error: it is a question that can only be answered in the
/// person's own words. Rejecting one would be a decision made from content, and the reading that
/// hides nothing is to ask it anyway.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Question {
    /// A few words naming what this asks about, drawn as a tag beside the question.
    ///
    /// Its job is to be recognisable at a glance when several questions arrive together: the
    /// sentence says what is being asked, the tag says which of the pending decisions it is.
    pub header: String,
    pub prompt: String,
    pub choices: Vec<Choice>,
    /// Whether more than one choice may be picked.
    pub multiple: bool,
}

impl Question {
    pub fn new(
        header: impl Into<String>,
        prompt: impl Into<String>,
        choices: Vec<Choice>,
        multiple: bool,
    ) -> Self {
        Self {
            header: header.into(),
            prompt: prompt.into(),
            choices,
            multiple,
        }
    }
}

/// The most questions one call may put to a person.
///
/// A limit rather than a target. Past a handful the person is being interviewed rather than
/// consulted, and a planner that needs more than this has not finished thinking.
pub const MOST_AT_ONCE: usize = 4;

/// The questions, as the model asked them.
///
/// A series rather than a loose vector so there is one value to gate, one value to shape, and
/// one value to report against. Nothing may ask half of it: see [`canonical_series`].
#[derive(Debug, Default, PartialEq, Eq)]
#[cfg_attr(verus_keep_ghost, verus_verify, verifier::external_body)]
pub struct Series {
    pub questions: Vec<Question>,
}

// Written out rather than derived, because Verus refuses a derived `Clone` on a type whose fields
// it does not read.
impl Clone for Series {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn clone(&self) -> Self {
        Self {
            questions: self.questions.clone(),
        }
    }
}

impl Series {
    pub fn new(questions: Vec<Question>) -> Self {
        Self { questions }
    }

    pub fn len(&self) -> usize {
        self.questions.len()
    }

    pub fn is_empty(&self) -> bool {
        self.questions.is_empty()
    }
}

/// A whole series, released for display.
///
/// One value rather than loose prompts, for the reason [`Prompt`] is one value: the interface
/// receives everything it needs to draw in a single declassification.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Asking {
    pub prompts: Vec<Prompt>,
    /// Whether an interface may close these questions with [`Answer::TimedOut`] when nobody
    /// answers within the time the person's settings allow (ASK-9).
    ///
    /// False unless the driver says otherwise, and it says otherwise for the questions the planner
    /// puts with `ask_user` and for nothing else. A plan to approve, a spend limit and a repeated
    /// call are asked of a person who has to be there, and closing one on a clock would answer it
    /// for them. A driver-set fact, so nothing in a question decides it.
    pub closes_when_idle: bool,
    /// Set for the questions that are not the planner's or the system's: a request for input an
    /// MCP server made while a call waits (SERVERS-28), and a permission an external worker asked
    /// for (WORKER-11). It names the server or the worker, which the person gave the alias for,
    /// and the time after which an interface closes the form with
    /// [`Answer::TimedOut`] whatever the person's settings say about idling. Set by the driver, so
    /// nothing in a question decides it, and `None` for every other question. An answer to one is
    /// never remembered, never recorded and never reaches the planner.
    pub server: Option<ServerForm>,
}

/// A request for input an MCP server made, as an interface is told it is one (SERVERS-28).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerForm {
    /// The alias the person gave the server.
    pub alias: String,
    /// How long the form may stay unanswered before it is closed with [`Answer::TimedOut`].
    pub closes_after: std::time::Duration,
    /// For each question of the form, in order, the server's default for it as display text (a
    /// typed field starts with it, a list says it), or `None` where the server gave none. Released
    /// for the screen by the driver; nothing reads it but the interface that draws it.
    pub defaults: Vec<Option<String>>,
    /// For each question of the form, in order, whether the server requires an answer to it, read
    /// from the request's `required` list and never from its words. An interface does not take an
    /// empty answer to a required question.
    pub required: Vec<bool>,
    /// For each question of the form, in order, whether its field is a number, read from the
    /// field's type and never from its words. The protocol takes a number typed as only spaces as
    /// no answer, so an interface reads it as empty. Text is kept as it was entered.
    pub numbers: Vec<bool>,
    /// The server's message where the form has no field to carry it, drawn behind the margin above
    /// the question that sends. `None` where the form has fields, which each show the message
    /// themselves. Released for the screen by the driver; nothing reads it but the interface that
    /// draws it.
    pub opening: Option<String>,
    /// Whether the last question is this program's own, asking whether to send what was answered.
    /// Where it is, that question is drawn outside the margin. False for a form whose every
    /// question is in the server's words, each answer taking effect as it is given. A driver-set
    /// fact, so nothing in a question decides it.
    pub confirms: bool,
}

impl Asking {
    /// Whether settling the question at `at` (counted from zero) ends the series.
    ///
    /// One place decides the series is over, and it decides on how many questions there are and
    /// never on what any of them was answered with. That is what makes skipping and finishing the
    /// same operation: an answer the person declined is still an answer to the question they were
    /// on. The picker, and the window by way of the bridge, both ask this rather than count.
    pub fn ends_at(&self, at: usize) -> bool {
        at + 1 >= self.prompts.len()
    }

    /// The answers of a series closed because nobody answered in time (ASK-9, SERVERS-28): what was
    /// already settled stays, and every question not settled is [`Answer::TimedOut`], so there is
    /// one answer for each question. A client gives what it had settled and takes this back.
    pub fn closed_on_the_clock(&self, mut settled: Vec<Answer>) -> Vec<Answer> {
        settled.resize(self.prompts.len(), Answer::TimedOut);
        settled
    }
}

/// Whether the question at `at` of `total` is the one [`ServerForm::asks_to_send`] names: the last
/// question of a form that confirms. Every other question is drawn as the server's or worker's
/// words.
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r <==> confirms && at + 1 == total,
))]
fn is_the_question_that_sends(confirms: bool, at: usize, total: usize) -> bool {
    confirms && total > 0 && at == total - 1
}

/// What a server's question becomes where the person gave it no answer (SERVERS-28).
#[derive(Debug, PartialEq, Eq)]
pub enum LeftEmpty {
    /// The server required an answer, so the question is put again.
    AskAgain,
    /// The question is settled as this one.
    Answered(Answer),
}

impl ServerForm {
    /// Whether the server requires an answer to the question at `at`, from its `required` list. A
    /// question the form holds no entry for is not required.
    pub fn is_required(&self, at: usize) -> bool {
        self.required.get(at).copied().unwrap_or(false)
    }

    /// The server's default for the question at `at` as display text, where it gave one.
    pub fn default_for(&self, at: usize) -> Option<&str> {
        self.defaults.get(at)?.as_deref()
    }

    /// Whether the question at `at` (counted from zero) is this program's question of whether to
    /// send. Both clients call this rather than count, since what is drawn behind the margin turns
    /// on it.
    pub fn asks_to_send(&self, at: usize, total: usize) -> bool {
        is_the_question_that_sends(self.confirms, at, total)
    }

    /// The server's message to draw behind the margin above the question that sends, for a form
    /// that has no field of its own to show it with.
    pub fn opening(&self) -> Option<&str> {
        self.opening.as_deref()
    }

    /// Whether the text typed for the question at `at` is no answer: nothing at all for a text
    /// field, whose spaces are its answer, and nothing but spaces for a number, which the protocol
    /// reads as left empty. A question the form holds no entry for is read as text.
    pub fn is_left_empty(&self, at: usize, typed: &str) -> bool {
        match self.numbers.get(at).copied().unwrap_or(false) {
            true => typed.trim().is_empty(),
            false => typed.is_empty(),
        }
    }

    /// What the question at `at` becomes when it is left empty: put again where the server
    /// required it, and a skipped question where it did not. Decided by the form's list and by
    /// nothing the person or the server wrote. Both clients call this rather than decide.
    pub fn settle_empty(&self, at: usize) -> LeftEmpty {
        match self.is_required(at) {
            true => LeftEmpty::AskAgain,
            false => LeftEmpty::Answered(Answer::Declined),
        }
    }
}

/// What the person did.
///
/// Not a label and not a gate, just the shape of a reply. Declining is a first-class answer
/// rather than an error: a question nobody wants to answer is still answered, and the turn
/// continues.
#[derive(Debug, PartialEq, Eq)]
#[cfg_attr(verus_keep_ghost, verus_verify, verifier::external_body)]
pub enum Answer {
    /// Indices into the question's choices, in the order the person confirmed them.
    Chosen(Vec<usize>),
    /// Something the person typed instead.
    Typed(String),
    /// No answer. The default wherever nobody can be asked.
    Declined,
    /// The question sat on the screen for as long as the person's settings allow with no key
    /// pressed, and was closed without an answer (ASK-9).
    ///
    /// Apart from [`Answer::Declined`] because nobody refused: a person who is away has said
    /// nothing, and the planner reads the two differently.
    TimedOut,
}

// Written out rather than derived, for the reason `Series`' is.
impl Clone for Answer {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn clone(&self) -> Self {
        match self {
            Self::Chosen(indices) => Self::Chosen(indices.clone()),
            Self::Typed(text) => Self::Typed(text.clone()),
            Self::Declined => Self::Declined,
            Self::TimedOut => Self::TimedOut,
        }
    }
}

/// One option, shaped for a screen.
///
/// Carries the index as data so the interface can report a selection back without matching on
/// the label text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub index: usize,
    pub label: String,
    pub detail: Option<String>,
}

/// A whole question, released for display.
///
/// One value rather than a question plus loose rows, so the interface receives everything it
/// needs to draw in a single declassification.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Prompt {
    pub header: String,
    pub question: String,
    pub rows: Vec<Row>,
    pub multiple: bool,
    /// [`canonical`] for this question, carried so the interface can tell two questions apart
    /// without reimplementing the rule for what makes them different.
    pub key: String,
}

/// Shape a question for display.
///
/// Meant to be called inside [`crate::policy::Policy::render_in_place`], which is what lets the
/// question be looked at at all. Every choice produces exactly one row, in order: nothing is
/// filtered, reordered, or truncated, so what the model wrote cannot change which options exist,
/// only how they look.
pub fn prompt(question: &Question) -> Prompt {
    Prompt {
        header: question.header.clone(),
        question: question.prompt.clone(),
        rows: question
            .choices
            .iter()
            .enumerate()
            .map(|(index, choice)| Row {
                index,
                label: choice.label.clone(),
                detail: choice.detail.clone(),
            })
            .collect(),
        multiple: question.multiple,
        key: canonical(question),
    }
}

/// One field, written so its own bytes cannot be read as the structure around them.
///
/// The length is the whole of what makes the encoding injective. A reader takes exactly that
/// many bytes, so a `: ` inside a label is text rather than a boundary, and no arrangement of
/// fields can spell the string another arrangement spells. Written in bytes rather than
/// characters because bytes are what a reader would count.
fn field(out: &mut String, name: &str, value: &str) {
    out.push_str(name);
    out.push(' ');
    out.push_str(&value.len().to_string());
    out.push(':');
    out.push_str(value);
}

/// One stable string standing for the whole question.
///
/// Used as the value the routing gate checks and, through [`Prompt::key`], as the key for
/// remembering an answer. Includes every field that changes what the person is asked, the tag
/// among them, so two questions that differ anywhere are different keys and the second is put to
/// them rather than answered from memory.
///
/// Every field is length-prefixed, and the choices are counted before they are listed, so the
/// question can be read back out of the string and only one question can produce it. A plain
/// concatenation could not: a tag of `Deploy` with a sentence of `Region: which one?` spelled
/// exactly what a tag of `Deploy: Region` with a sentence of `which one?` spelled, and the
/// second question was then answered from the first's memory without ever being shown. The
/// text of each field is still there in the clear, which is what keeps the gated value legible
/// in the trail.
pub fn canonical(question: &Question) -> String {
    let mut out = String::new();
    out.push_str(if question.multiple {
        "pick any"
    } else {
        "pick one"
    });
    out.push('\n');
    field(&mut out, "tag", &question.header);
    out.push('\n');
    field(&mut out, "ask", &question.prompt);
    out.push_str(&format!("\nchoices {}", question.choices.len()));
    for choice in &question.choices {
        out.push('\n');
        field(&mut out, "choice", &choice.label);
        // Absent and empty are different answers to "is there a detail", and a key that
        // confused them would be two questions again.
        if let Some(detail) = &choice.detail {
            out.push(' ');
            field(&mut out, "detail", detail);
        }
    }
    out
}

/// Shape a whole series for display.
///
/// Every question produces exactly one prompt, in order, for the same reason every choice
/// produces exactly one row: what the model wrote must not be able to decide which questions
/// the person is shown the existence of.
pub fn asking(series: &Series) -> Asking {
    Asking {
        prompts: series.questions.iter().map(prompt).collect(),
        closes_when_idle: false,
        server: None,
    }
}

/// One stable string standing for the whole series.
///
/// This is the value the routing gate checks, and it covers every question, because the gate
/// runs once for the call. Gating question by question would mean deciding, per question,
/// whether that one is put to the person, and which half of a series survives is exactly the
/// sort of decision that must not be derived from what is in it. A series is asked whole or
/// refused whole.
///
/// The count is part of the string, so two different ways of splitting the same questions are
/// two different series and neither can be answered from the other's memory. The position is
/// there to make the gated value legible in the audit trail and does no such work: the questions
/// are already concatenated in order, so a reordering changes the string with or without it.
pub fn canonical_series(series: &Series) -> String {
    let mut out = format!("asking {} questions", series.len());
    for (at, question) in series.questions.iter().enumerate() {
        out.push_str(&format!("\nquestion {} of {}\n", at + 1, series.len()));
        out.push_str(&canonical(question));
    }
    out
}

/// Put the replies to a whole series into words for the planner.
///
/// Walks the questions, never the answers, so the report has one paragraph per question the
/// model asked and the interface cannot add one. Pairing is by position, and it is total:
///
/// - a question with no answer at its index reads as a decline, which is the honest report of
///   an interface that did not answer it
/// - an answer past the last question is dropped, since there is no question it could be about
///   and attributing it to one would report the person as having said something about a
///   question nobody asked
///
/// With more than one answer in one result the planner cannot tell which question each settled,
/// so each is named. A series of one needs no such heading and gets none.
pub fn describe_series(series: &Series, answers: &[Answer]) -> String {
    let lone = series.len() == 1;
    series
        .questions
        .iter()
        .enumerate()
        .map(|(at, question)| {
            let answer = answers.get(at).unwrap_or(&Answer::Declined);
            let said = describe(question, answer);
            if lone {
                said
            } else {
                format!("{}\n{said}", question.prompt)
            }
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// Put a reply into words for the planner.
///
/// Lives here so the driver never branches on what the person said. An index that names no
/// choice is dropped rather than guessed at: the alternative is reporting an answer nobody gave.
/// A selection that ends up empty reads as a decline, since that is what it is.
fn describe(question: &Question, answer: &Answer) -> String {
    match answer {
        Answer::Chosen(indices) => {
            let picked: Vec<&str> = indices
                .iter()
                .filter_map(|i| question.choices.get(*i))
                .map(|c| c.label.as_str())
                .collect();
            match picked.len() {
                0 => declined(),
                1 => format!("The user chose: {}", picked[0]),
                _ => format!(
                    "The user chose:\n{}",
                    picked
                        .iter()
                        .map(|label| format!("- {label}"))
                        .collect::<Vec<_>>()
                        .join("\n")
                ),
            }
        }
        Answer::Typed(text) => format!("The user answered: {text}"),
        Answer::Declined => declined(),
        Answer::TimedOut => timed_out(),
    }
}

fn declined() -> String {
    "The user declined to answer. Proceed without it, or say what you need to continue.".to_string()
}

/// What a person has answered in one session, by the key of the question ([`Prompt::key`]).
///
/// A planner that loops back over a decision the person settled does not make them restate it
/// (ASK-8). The terminal, the session in lines and the desktop application each keep one for the
/// session and read a series through [`AnswerMemo::read`], so the rule for what makes two
/// questions the same, what a skipped one counts as and which answers are remembered is written
/// once.
///
/// Holds answers and compares keys, and nothing here reads what an answer says: a typed one is
/// carried and handed back whole.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AnswerMemo {
    answers: Vec<(String, Answer)>,
}

impl AnswerMemo {
    /// What the person answered the last time this exact question was put to them, if it was.
    pub fn recall(&self, key: &str) -> Option<Answer> {
        self.answers
            .iter()
            .find(|(asked, _)| asked == key)
            .map(|(_, answer)| answer.clone())
    }

    /// Remember an answer, replacing any earlier one for the same question.
    pub fn remember(&mut self, key: String, answer: Answer) {
        match self.answers.iter_mut().find(|(asked, _)| *asked == key) {
            Some(slot) => slot.1 = answer,
            None => self.answers.push((key, answer)),
        }
    }

    /// Forget everything, as a conversation that begins another session does.
    pub fn forget(&mut self) {
        self.answers.clear();
    }

    /// Read a series against what was answered before: which of its questions are settled, and
    /// which are left to put.
    pub fn read<'a>(&self, asking: &'a Asking) -> Settled<'a> {
        let known: Vec<Option<Answer>> = asking
            .prompts
            .iter()
            .map(|prompt| self.recall(&prompt.key))
            .collect();
        let outstanding = Asking {
            prompts: asking
                .prompts
                .iter()
                .zip(&known)
                .filter(|(_, earlier)| earlier.is_none())
                .map(|(prompt, _)| prompt.clone())
                .collect(),
            closes_when_idle: asking.closes_when_idle,
            server: asking.server.clone(),
        };
        Settled {
            asking,
            known,
            outstanding,
        }
    }
}

/// A series read against the memo by [`AnswerMemo::read`].
///
/// What the person is shown is [`Settled::outstanding`], so the count they see is the number of
/// questions they have to answer. [`Settled::finish`] puts what they answered back beside what was
/// remembered, in the order the questions were asked, and remembers it.
#[derive(Debug)]
pub struct Settled<'a> {
    asking: &'a Asking,
    /// What each question of `asking` was answered earlier, by position.
    known: Vec<Option<Answer>>,
    outstanding: Asking,
}

impl<'a> Settled<'a> {
    /// The questions nobody has settled, in the order they were asked.
    pub fn outstanding(&self) -> &Asking {
        &self.outstanding
    }

    /// The questions the person answered earlier, which a front end says it did not put again.
    pub fn reused(&self) -> impl Iterator<Item = &'a Prompt> + '_ {
        self.asking
            .prompts
            .iter()
            .zip(&self.known)
            .filter(|(_, earlier)| earlier.is_some())
            .map(|(prompt, _)| prompt)
    }

    /// Whether the person's earlier answers decide any part of the series.
    ///
    /// When nobody could be asked the rest, a series that reuses an answer still reports what
    /// the person said, and one that reuses none reports nothing. [`Settled::is_settled`] cannot
    /// tell the two apart: it is false for a series that is only partly settled.
    pub fn reuses_any(&self) -> bool {
        self.known.iter().any(Option::is_some)
    }

    /// Whether every question was answered earlier, so there is nothing to put.
    pub fn is_settled(&self) -> bool {
        self.outstanding.prompts.is_empty()
    }

    /// The answer to each question of the series, in order, given `fresh`, what the person
    /// answered to [`Settled::outstanding`].
    ///
    /// Only what `fresh` carries is remembered. A question the person was not asked, or that the
    /// interface left unanswered, stays unsettled and is put again. In the series it is a decline,
    /// since that is how the planner is told a question went unanswered.
    ///
    /// A question closed on the clock ([`Answer::TimedOut`], ASK-9) is not remembered either. A
    /// person who was away has said nothing, so putting it again is putting it to them for the
    /// first time. The planner is still told it closed.
    pub fn finish(self, memo: &mut AnswerMemo, fresh: Vec<Answer>) -> Vec<Answer> {
        for (prompt, answer) in self.outstanding.prompts.iter().zip(&fresh) {
            if !matches!(answer, Answer::TimedOut) {
                memo.remember(prompt.key.clone(), answer.clone());
            }
        }
        in_order(self.known, fresh)
    }
}

/// Put remembered answers back beside the fresh ones, in the order the questions were asked.
///
/// The person is only shown the questions nobody has settled yet, so what they hand back is
/// shorter than the series and lines up with nothing. This is where the two are woven together.
///
/// A fresh answer that never arrived leaves a decline rather than pulling the next one forward.
/// Shifting answers up would report the person as having said, about one question, what they
/// said about another.
fn in_order(known: Vec<Option<Answer>>, fresh: Vec<Answer>) -> Vec<Answer> {
    let mut fresh = fresh.into_iter();
    known
        .into_iter()
        .map(|earlier| earlier.or_else(|| fresh.next()).unwrap_or(Answer::Declined))
        .collect()
}

/// What became of one question, for the person to read back on their screen.
///
/// Built by [`settled_rows`] from the question that was shown and the answer the interface
/// returned. It is for a screen only: nothing here is given to the planner, and the planner's own
/// report of the answers is [`describe_series`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// The labels of the options picked, in the order they were confirmed.
    Chose(Vec<String>),
    /// The person's own words.
    Typed(String),
    /// No answer: declined, a selection that named no option, or no answer returned at all.
    Skipped,
    /// The question sat unanswered for as long as the settings allow (ASK-9).
    ClosedOnTheClock,
}

/// One question of a settled series with what became of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettledRow {
    /// The tag the question was shown under, possibly empty.
    pub header: String,
    /// The sentence the question was shown as.
    pub question: String,
    pub outcome: Outcome,
}

/// Pair each question that was put with what became of it, for the person's screen.
///
/// Walks the questions and never the answers, for the reason [`describe_series`] does: one row
/// per question shown, in order, and an interface cannot add one. Pairing is by position and is
/// total. A question with no answer at its index is skipped, an index that names no option is
/// dropped, and a selection left empty is skipped. Nothing here branches on the text of a
/// question or an answer, only on the shape of the [`Answer`].
pub fn settled_rows(asking: &Asking, answers: &[Answer]) -> Vec<SettledRow> {
    asking
        .prompts
        .iter()
        .enumerate()
        .map(|(at, prompt)| {
            let outcome = match answers.get(at).unwrap_or(&Answer::Declined) {
                Answer::Chosen(indices) => {
                    let labels: Vec<String> = indices
                        .iter()
                        .filter_map(|i| prompt.rows.iter().find(|row| row.index == *i))
                        .map(|row| row.label.clone())
                        .collect();
                    if labels.is_empty() {
                        Outcome::Skipped
                    } else {
                        Outcome::Chose(labels)
                    }
                }
                Answer::Typed(text) => Outcome::Typed(text.clone()),
                Answer::Declined => Outcome::Skipped,
                Answer::TimedOut => Outcome::ClosedOnTheClock,
            };
            SettledRow {
                header: prompt.header.clone(),
                question: prompt.question.clone(),
                outcome,
            }
        })
        .collect()
}

/// What the planner is told when a question closed on the clock.
///
/// Written here, from nothing the person or the question said, so the planner is not told the
/// person declined and is not handed a reply nobody gave.
fn timed_out() -> String {
    "No answer was given in the time allowed, and the user may be away. Proceed on your own \
     judgment where you can, and ask again later if you still need it."
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn question() -> Question {
        Question::new(
            "Cache layer",
            "Which cache layer?",
            vec![
                Choice::new("HTTP", Some("in front of the handler".into())),
                Choice::new("Query", None),
            ],
            false,
        )
    }

    /// A question the model could not supply options for is still worth asking: the person can
    /// answer in their own words. Refusing it would be a decision made from content.
    #[test]
    fn a_question_with_no_options_is_still_a_question() {
        let bare = Question::new("Branch", "Which branch?", Vec::new(), false);
        let shaped = prompt(&bare);
        assert_eq!(shaped.question, "Which branch?");
        assert!(shaped.rows.is_empty());
    }

    /// Rendering must not be able to hide an option. If it could, what the model wrote would be
    /// deciding what the person is allowed to see, which is exactly the decision this design
    /// keeps out of content.
    #[test]
    fn rendering_never_drops_an_option() {
        let many = Question::new(
            "Many",
            "?",
            (0..50).map(|i| Choice::new(format!("{i}"), None)).collect(),
            true,
        );
        let shaped = prompt(&many);
        assert_eq!(shaped.rows.len(), 50);
        assert!(shaped.rows.iter().enumerate().all(|(i, r)| r.index == i));
    }

    /// The tag is drawn, so it has to survive shaping. A question shaped without it would be
    /// drawn without the one thing that tells it apart from its siblings.
    #[test]
    fn a_shaped_question_carries_the_tag_it_is_shown_under() {
        assert_eq!(prompt(&question()).header, "Cache layer");
    }

    /// The series ends on the last question however it was settled, and not before it. An end
    /// decided from the answer would let a skip, or a particular reply, close the series early.
    #[test]
    fn a_series_ends_at_its_last_question_and_not_before() {
        let series = asking(&Series::new(vec![question(), question(), question()]));
        assert!(!series.ends_at(0), "the first of three ended the series");
        assert!(!series.ends_at(1), "the second of three ended the series");
        assert!(
            series.ends_at(2),
            "the last of three did not end the series"
        );
        assert!(asking(&Series::new(vec![question()])).ends_at(0));
    }

    fn a_form(required: Vec<bool>, defaults: Vec<Option<String>>) -> ServerForm {
        ServerForm {
            alias: "weather".into(),
            closes_after: std::time::Duration::from_secs(300),
            numbers: vec![false; required.len()],
            opening: None,
            confirms: true,
            defaults,
            required,
        }
    }

    /// SERVERS-28: a text field is left empty by nothing at all, so a line of spaces is its answer,
    /// and a number is left empty by spaces as well, which the protocol reads as no number. The
    /// form's list decides, by position. Rejects: spaces read as an answer for a number, so a
    /// required number is sent as missing and a default is skipped, spaces read as empty for text,
    /// which discards what was typed, and the kind taken from another position.
    #[test]
    fn only_a_number_is_left_empty_by_spaces() {
        let mut form = a_form(vec![true; 3], vec![None; 3]);
        form.numbers = vec![false, true, false];
        for (at, typed, empty) in [
            (0, "", true),
            (0, "   ", false),
            (0, " a ", false),
            (1, "", true),
            (1, "   ", true),
            (1, " 4 ", false),
            (2, "  ", false),
            // A question the form holds no entry for is text.
            (3, "  ", false),
            (3, "", true),
        ] {
            assert_eq!(form.is_left_empty(at, typed), empty, "{at} {typed:?}");
        }
    }

    /// SERVERS-28: a question left empty is asked again where the server required it and is a
    /// skipped one where it did not. The form's own list decides, by position. Rejects: deciding
    /// from the position of the question in some other way (the last one, the first one), treating
    /// every empty answer as a skip so a required field is sent empty, and treating every one as
    /// asked again so an optional field can never be left.
    #[test]
    fn a_question_left_empty_is_asked_again_only_where_the_server_required_it() {
        let form = a_form(vec![true, false, true], vec![None; 3]);
        assert_eq!(form.settle_empty(0), LeftEmpty::AskAgain);
        assert_eq!(form.settle_empty(1), LeftEmpty::Answered(Answer::Declined));
        assert_eq!(form.settle_empty(2), LeftEmpty::AskAgain);
        assert!(form.is_required(0) && !form.is_required(1) && form.is_required(2));
        // A question the form holds no entry for was not required by the server.
        assert_eq!(form.settle_empty(3), LeftEmpty::Answered(Answer::Declined));
        assert!(!form.is_required(3));
    }

    /// SERVERS-28: the default of a question is the one at its position, and none where the server
    /// gave none or the form holds no entry. Rejects: a default read from the wrong position.
    #[test]
    fn a_default_is_the_one_at_the_questions_position() {
        let form = a_form(
            vec![false; 3],
            vec![Some("alice".into()), None, Some("bob".into())],
        );
        assert_eq!(form.default_for(0), Some("alice"));
        assert_eq!(form.default_for(1), None);
        assert_eq!(form.default_for(2), Some("bob"));
        assert_eq!(form.default_for(3), None);
    }

    /// ASK-9, SERVERS-28: closing a series on the clock keeps what was settled and closes every
    /// other question as timed out, so a client that closes a form gives one answer for each
    /// question. Rejects: dropping the settled answers, leaving the series short, and closing a
    /// settled answer again.
    #[test]
    fn a_series_closed_on_the_clock_keeps_what_was_settled_and_times_out_the_rest() {
        let series = asking(&Series::new(vec![question(), question(), question()]));
        assert_eq!(
            series.closed_on_the_clock(Vec::new()),
            vec![Answer::TimedOut, Answer::TimedOut, Answer::TimedOut]
        );
        assert_eq!(
            series.closed_on_the_clock(vec![Answer::Chosen(vec![1]), Answer::Declined]),
            vec![Answer::Chosen(vec![1]), Answer::Declined, Answer::TimedOut]
        );
    }

    #[test]
    fn a_single_choice_is_reported_by_its_label() {
        assert_eq!(
            describe(&question(), &Answer::Chosen(vec![0])),
            "The user chose: HTTP"
        );
    }

    #[test]
    fn several_choices_are_listed() {
        let text = describe(&question(), &Answer::Chosen(vec![1, 0]));
        assert_eq!(text, "The user chose:\n- Query\n- HTTP");
    }

    /// An index naming no option cannot be resolved, and inventing one would report an answer
    /// nobody gave.
    #[test]
    fn a_choice_outside_the_option_list_is_dropped_rather_than_guessed() {
        let text = describe(&question(), &Answer::Chosen(vec![0, 7]));
        assert_eq!(text, "The user chose: HTTP");
    }

    /// And if dropping leaves nothing, the honest report is that no answer was given.
    #[test]
    fn a_selection_that_resolves_to_nothing_reads_as_a_decline() {
        assert_eq!(
            describe(&question(), &Answer::Chosen(vec![9])),
            describe(&question(), &Answer::Declined)
        );
    }

    #[test]
    fn typed_text_is_reported_as_the_users_own_words() {
        assert_eq!(
            describe(&question(), &Answer::Typed("neither".into())),
            "The user answered: neither"
        );
    }

    /// A decline has to leave the planner somewhere to go, or the model will simply ask again.
    #[test]
    fn declining_says_what_to_do_next() {
        assert!(describe(&question(), &Answer::Declined).contains("Proceed without it"));
    }

    fn rows_for(answers: &[Answer]) -> Vec<SettledRow> {
        settled_rows(&asking(&Series::new(vec![question(), question()])), answers)
    }

    /// Each outcome is its own variant. The regressions it rejects: a typed answer reported as a
    /// pick, a close on the clock reported as a skip, an index outside the options reported as a
    /// pick of something, and an answer attached to the wrong question.
    #[test]
    fn each_question_is_paired_with_what_became_of_it() {
        let rows = rows_for(&[
            Answer::Chosen(vec![1, 0, 9]),
            Answer::Typed("neither".into()),
        ]);
        assert_eq!(rows[0].header, "Cache layer");
        assert_eq!(rows[0].question, "Which cache layer?");
        assert_eq!(
            rows[0].outcome,
            Outcome::Chose(vec!["Query".into(), "HTTP".into()])
        );
        assert_eq!(rows[1].outcome, Outcome::Typed("neither".into()));

        let rows = rows_for(&[Answer::Declined, Answer::TimedOut]);
        assert_eq!(rows[0].outcome, Outcome::Skipped);
        assert_eq!(rows[1].outcome, Outcome::ClosedOnTheClock);
    }

    /// One row per question shown, however many answers came back. The regression it rejects:
    /// a row per answer, which would let an interface add a question nobody was shown, or a
    /// missing answer that drops its question or shifts the next one up.
    #[test]
    fn a_row_is_made_for_each_question_shown_whatever_came_back() {
        let rows = rows_for(&[Answer::Chosen(vec![9])]);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].outcome, Outcome::Skipped, "no option named");
        assert_eq!(rows[1].outcome, Outcome::Skipped, "no answer returned");
        let rows = rows_for(&[
            Answer::Declined,
            Answer::Declined,
            Answer::Typed("x".into()),
        ]);
        assert_eq!(rows.len(), 2, "an answer past the last question got a row");
    }

    /// The key has to separate questions that read the same but ask something different, or the
    /// second would be answered from memory with the first person's answer.
    #[test]
    fn the_key_distinguishes_questions_that_differ_anywhere() {
        let one = question();
        let mut other = question();
        other.multiple = true;
        assert_ne!(canonical(&one), canonical(&other));

        let mut relabelled = question();
        relabelled.choices[0].label = "HTTPS".into();
        assert_ne!(canonical(&one), canonical(&relabelled));

        let mut detailed = question();
        detailed.choices[1].detail = Some("at the database".into());
        assert_ne!(canonical(&one), canonical(&detailed));
    }

    /// The tag is part of what the person is shown, so two questions that differ only there are
    /// still two questions and the second must be put to them.
    #[test]
    fn the_key_distinguishes_questions_that_differ_in_their_tag() {
        let one = question();
        let mut retagged = question();
        retagged.header = "Caching".into();
        assert_ne!(canonical(&one), canonical(&retagged));
    }

    /// A remembered `Chosen(1)` names the second option. The same options in another order are a
    /// different question, or the memo would hand back an index that now names another option.
    #[test]
    fn a_question_with_its_choices_reordered_is_a_different_question() {
        let one = question();
        let mut reordered = question();
        reordered.choices.reverse();
        assert_ne!(canonical(&one), canonical(&reordered));
    }

    /// The bug the length prefixes exist for. Two questions that differ in their tag and their
    /// sentence used to spell the same key, and the second was then filtered out of the
    /// outstanding set and reported to the planner as answered with the first's answer, without
    /// the person ever seeing it. Nothing a question can contain may spell another question.
    #[test]
    fn no_question_can_spell_the_key_of_another() {
        let split_early = Question::new(
            "Deploy",
            "Region: which one?",
            vec![Choice::new("us-east", None)],
            false,
        );
        let split_late = Question::new(
            "Deploy: Region",
            "which one?",
            vec![Choice::new("us-east", None)],
            false,
        );
        assert_ne!(
            canonical(&split_early),
            canonical(&split_late),
            "the tag and the sentence ran together"
        );

        let separator_in_label = Question::new(
            "Deploy",
            "Which?",
            vec![Choice::new("us-east: the eastern one", None)],
            false,
        );
        let label_and_detail = Question::new(
            "Deploy",
            "Which?",
            vec![Choice::new("us-east", Some("the eastern one".into()))],
            false,
        );
        assert_ne!(
            canonical(&separator_in_label),
            canonical(&label_and_detail),
            "a label carrying a separator read as a label plus a detail"
        );

        let newline_in_label = Question::new(
            "Deploy",
            "Which?",
            vec![Choice::new("us-east\n- us-west", None)],
            false,
        );
        let two_choices = Question::new(
            "Deploy",
            "Which?",
            vec![Choice::new("us-east", None), Choice::new("us-west", None)],
            false,
        );
        assert_ne!(
            canonical(&newline_in_label),
            canonical(&two_choices),
            "one label read as two choices"
        );
    }

    /// A detail nobody wrote and a detail written empty are different questions, and the one
    /// place an encoding of an optional field usually loses the difference.
    #[test]
    fn a_choice_with_no_detail_differs_from_one_with_an_empty_detail() {
        let bare = Question::new(
            "Deploy",
            "Which?",
            vec![Choice::new("us-east", None)],
            false,
        );
        let empty = Question::new(
            "Deploy",
            "Which?",
            vec![Choice::new("us-east", Some(String::new()))],
            false,
        );
        assert_ne!(canonical(&bare), canonical(&empty));
    }

    #[test]
    fn the_key_is_stable_for_the_same_question() {
        assert_eq!(canonical(&question()), canonical(&question()));
    }

    /// The interface tells questions apart by the key it was handed, so it has to be the same
    /// rule the gate checked rather than a second one that could drift from it.
    #[test]
    fn a_shaped_question_carries_its_own_key() {
        assert_eq!(prompt(&question()).key, canonical(&question()));
    }

    fn platforms() -> Question {
        Question::new(
            "Platforms",
            "Which platforms?",
            vec![Choice::new("Linux", None), Choice::new("macOS", None)],
            true,
        )
    }

    fn series() -> Series {
        Series::new(vec![question(), platforms()])
    }

    /// The same rule as an option list, one level up. A series that could lose a question on the
    /// way to the screen would let what the model wrote decide what the person is asked.
    #[test]
    fn shaping_a_series_never_drops_a_question() {
        let many = Series::new(
            (0..20)
                .map(|i| Question::new(format!("{i}"), format!("question {i}?"), Vec::new(), false))
                .collect(),
        );
        let shaped = asking(&many);
        assert_eq!(shaped.prompts.len(), 20);
        assert!(
            shaped
                .prompts
                .iter()
                .enumerate()
                .all(|(i, p)| p.question == format!("question {i}?")),
            "the questions did not keep their order"
        );
    }

    /// Each prompt keeps its own key beside the series key, because the two answer different
    /// questions: the series key is what the gate checks, and the per-question key is what an
    /// interface remembers an answer under.
    #[test]
    fn every_shaped_question_keeps_its_own_key() {
        let shaped = asking(&series());
        assert_eq!(shaped.prompts[0].key, canonical(&question()));
        assert_eq!(shaped.prompts[1].key, canonical(&platforms()));
    }

    /// The gate runs once, so the value it checks has to cover everything the person will be
    /// shown. A key that missed a question would let that question through ungated.
    #[test]
    fn a_series_key_covers_every_question_in_it() {
        let key = canonical_series(&series());
        assert!(key.contains("Which cache layer?"), "{key}");
        assert!(key.contains("Which platforms?"), "{key}");
        assert!(key.contains("macOS"), "{key}");
    }

    /// Order is part of what the person is asked, since they answer one question at a time and
    /// each answer is given knowing the ones before it.
    #[test]
    fn two_series_holding_the_same_questions_in_a_different_order_have_different_keys() {
        let forwards = Series::new(vec![question(), platforms()]);
        let backwards = Series::new(vec![platforms(), question()]);
        assert_ne!(
            canonical_series(&forwards),
            canonical_series(&backwards),
            "reordering a series left it looking like the same series"
        );
    }

    /// Splitting three questions into two calls must not produce a key one of them already has,
    /// or the second would be answered from the first's memory.
    #[test]
    fn a_series_key_says_how_many_questions_are_in_it() {
        let alone = Series::new(vec![question()]);
        assert!(!canonical_series(&alone).contains(&canonical_series(&series())));
        assert_ne!(canonical_series(&alone), canonical(&question()));
    }

    /// With several answers in one result, an unlabelled reply leaves the planner to guess which
    /// question it settled.
    #[test]
    fn a_series_is_reported_question_by_question() {
        let text = describe_series(
            &series(),
            &[Answer::Chosen(vec![1]), Answer::Chosen(vec![0, 1])],
        );
        assert_eq!(
            text,
            "Which cache layer?\nThe user chose: Query\n\n\
             Which platforms?\nThe user chose:\n- Linux\n- macOS"
        );
    }

    /// A lone question cannot be confused with another, so naming it is noise.
    #[test]
    fn a_lone_question_is_reported_without_repeating_itself() {
        let alone = Series::new(vec![question()]);
        assert_eq!(
            describe_series(&alone, &[Answer::Chosen(vec![0])]),
            "The user chose: HTTP"
        );
    }

    /// The property skipping rests on. A question the person passed over must not cost them the
    /// answers they did give.
    #[test]
    fn a_skipped_question_is_reported_as_declined_beside_its_answered_siblings() {
        let text = describe_series(&series(), &[Answer::Declined, Answer::Chosen(vec![0])]);
        assert!(
            text.contains("Which cache layer?\nThe user declined"),
            "{text}"
        );
        assert!(
            text.contains("Which platforms?\nThe user chose: Linux"),
            "{text}"
        );
    }

    /// ASK-9: a question closed on the clock is no answer, and it is reported as that. The planner
    /// must not be told the person declined, since nobody did: they may simply be away, and a
    /// planner told they refused would not ask again later. The answer given before it is kept.
    #[test]
    fn a_question_that_timed_out_is_reported_as_no_answer_and_not_as_a_decline() {
        let text = describe_series(&series(), &[Answer::Chosen(vec![0]), Answer::TimedOut]);
        assert!(
            text.contains("Which cache layer?\nThe user chose: HTTP"),
            "{text}"
        );
        assert!(
            text.contains("Which platforms?\nNo answer was given in the time allowed"),
            "{text}"
        );
        assert!(text.contains("may be away"), "{text}");
        assert!(!text.contains("declined"), "{text}");
    }

    /// An interface that answered fewer questions than were asked did not answer the rest, and
    /// saying so is better than shifting the answers it did give onto the wrong questions.
    #[test]
    fn a_question_with_no_answer_at_all_reads_as_a_decline() {
        let text = describe_series(&series(), &[Answer::Chosen(vec![0])]);
        assert!(
            text.contains("Which cache layer?\nThe user chose: HTTP"),
            "{text}"
        );
        assert!(
            text.contains("Which platforms?\nThe user declined"),
            "{text}"
        );
    }

    /// And an answer past the end names no question, so reporting it would attribute words to
    /// the person about something nobody asked.
    #[test]
    fn an_answer_with_no_question_is_dropped_rather_than_attributed_to_one() {
        let alone = Series::new(vec![question()]);
        assert_eq!(
            describe_series(
                &alone,
                &[Answer::Chosen(vec![0]), Answer::Typed("hello".into())]
            ),
            "The user chose: HTTP"
        );
    }

    /// A question nobody has been asked has no answer to recall, which is what makes the memo
    /// safe to consult for every question in a series.
    #[test]
    fn a_question_never_asked_has_no_remembered_answer() {
        assert_eq!(
            AnswerMemo::default().recall("pick one: Cache: Which?"),
            None
        );
    }

    /// The key is the whole question, so two that differ anywhere are two questions and the
    /// second is put to the person rather than answered with the first one's reply.
    #[test]
    fn a_different_question_is_not_answered_from_an_earlier_one() {
        let mut memo = AnswerMemo::default();
        memo.remember("pick one: Cache: Which?".into(), Answer::Chosen(vec![0]));
        assert_eq!(memo.recall("pick one: Branch: Which?"), None);
    }

    /// Answering again replaces rather than accumulates, or the memo would grow a second entry
    /// for the same question and recall would keep returning the stale one.
    #[test]
    fn answering_the_same_question_again_replaces_what_was_remembered() {
        let mut twice = AnswerMemo::default();
        twice.remember("q".into(), Answer::Chosen(vec![0]));
        twice.remember("q".into(), Answer::Chosen(vec![1]));
        let mut once = AnswerMemo::default();
        once.remember("q".into(), Answer::Chosen(vec![1]));
        assert_eq!(twice, once);
        assert_eq!(twice.recall("q"), Some(Answer::Chosen(vec![1])));
    }

    /// A decline is an answer, so it is remembered as one. Treating it as absence would put a
    /// question the person deliberately passed over back in front of them.
    #[test]
    fn a_skipped_question_is_remembered_as_skipped() {
        let mut memo = AnswerMemo::default();
        memo.remember("q".into(), Answer::Declined);
        assert_eq!(memo.recall("q"), Some(Answer::Declined));
    }

    /// A session that begins another does not carry what was answered into it.
    #[test]
    fn a_forgotten_memo_answers_nothing() {
        let mut memo = AnswerMemo::default();
        memo.remember("q".into(), Answer::Typed("later".into()));
        memo.forget();
        assert_eq!(memo, AnswerMemo::default());
        assert_eq!(memo.recall("q"), None);
    }

    /// A series is read against the memo by each question's own key, so settling one question
    /// leaves its sibling to be asked, and a series put again finds the same question where it is.
    #[test]
    fn a_series_is_settled_question_by_question() {
        let both = asking(&series());
        let mut memo = AnswerMemo::default();
        let first = memo.read(&both);
        assert_eq!(first.outstanding(), &both, "nothing was settled yet");
        let given = first.finish(&mut memo, vec![Answer::Chosen(vec![1]), Answer::Declined]);
        assert_eq!(given, vec![Answer::Chosen(vec![1]), Answer::Declined]);

        let swapped = asking(&Series::new(vec![platforms(), question()]));
        let again = memo.read(&swapped);
        assert!(again.is_settled());
        assert_eq!(
            again.finish(&mut memo, Vec::new()),
            vec![Answer::Declined, Answer::Chosen(vec![1])],
            "the answer followed its question to another position"
        );
    }

    /// Only the questions nobody has settled are put, in their own order, so a person sees a
    /// count of what they have to answer.
    #[test]
    fn a_series_with_some_questions_settled_puts_only_the_rest() {
        let both = asking(&series());
        let mut memo = AnswerMemo::default();
        memo.remember(both.prompts[0].key.clone(), Answer::Declined);
        let read = memo.read(&both);
        assert_eq!(read.outstanding().prompts, vec![both.prompts[1].clone()]);
        assert_eq!(read.reused().collect::<Vec<_>>(), vec![&both.prompts[0]]);
        assert!(read.reuses_any() && !read.is_settled());

        let mut memo = AnswerMemo::default();
        memo.remember(both.prompts[1].key.clone(), Answer::Declined);
        let read = memo.read(&both);
        assert_eq!(read.outstanding().prompts, vec![both.prompts[0].clone()]);
    }

    /// A series every question of which is settled puts nothing.
    #[test]
    fn a_series_settled_throughout_has_nothing_outstanding() {
        let both = asking(&series());
        let mut memo = AnswerMemo::default();
        memo.remember(both.prompts[0].key.clone(), Answer::Chosen(vec![0]));
        memo.remember(both.prompts[1].key.clone(), Answer::Declined);
        let read = memo.read(&both);
        assert!(read.is_settled());
        assert!(read.outstanding().prompts.is_empty());
        assert_eq!(read.reused().count(), 2);
    }

    /// A series with nothing remembered reuses nothing, which is what tells a front end there is
    /// nothing to say about it.
    #[test]
    fn a_series_nothing_was_answered_to_reuses_nothing() {
        let both = asking(&series());
        let read = AnswerMemo::default().read(&both);
        assert!(!read.reuses_any());
        assert_eq!(read.reused().count(), 0);
    }

    /// The person answered one question and the interface left the other alone. The one it left is
    /// put again, where remembering a decline for it would claim the person chose to skip it.
    #[test]
    fn a_question_the_interface_left_unanswered_is_put_again() {
        let both = asking(&series());
        let mut memo = AnswerMemo::default();
        let read = memo.read(&both);
        let given = read.finish(&mut memo, vec![Answer::Chosen(vec![0])]);
        assert_eq!(given, vec![Answer::Chosen(vec![0]), Answer::Declined]);

        let again = memo.read(&both);
        assert_eq!(again.outstanding().prompts, vec![both.prompts[1].clone()]);
        assert_eq!(memo.recall(&both.prompts[1].key), None);
    }

    /// ASK-8, ASK-9: a question closed on the clock is told to the planner as it was and is not
    /// remembered, where the answer beside it is. Rejects: a remembered `TimedOut` handed back in
    /// place of the person the next time the planner asks.
    #[test]
    fn a_question_closed_on_the_clock_is_not_remembered_and_the_one_beside_it_is() {
        let both = asking(&series());
        let mut memo = AnswerMemo::default();
        let read = memo.read(&both);
        let given = read.finish(&mut memo, vec![Answer::Chosen(vec![0]), Answer::TimedOut]);
        assert_eq!(given, vec![Answer::Chosen(vec![0]), Answer::TimedOut]);

        assert_eq!(
            memo.recall(&both.prompts[0].key),
            Some(Answer::Chosen(vec![0]))
        );
        assert_eq!(memo.recall(&both.prompts[1].key), None);
        let again = memo.read(&both);
        assert_eq!(again.outstanding().prompts, vec![both.prompts[1].clone()]);
    }

    /// A series the clock closed carries the flag the driver set on it into what is put for the
    /// questions left, so the interface still closes those on the clock.
    #[test]
    fn what_is_left_to_put_keeps_the_flag_that_lets_it_close_on_the_clock() {
        let planners = Asking {
            closes_when_idle: true,
            ..asking(&series())
        };
        let mut memo = AnswerMemo::default();
        memo.remember(planners.prompts[0].key.clone(), Answer::Declined);
        assert!(memo.read(&planners).outstanding().closes_when_idle);
        assert!(!memo.read(&asking(&series())).outstanding().closes_when_idle);
    }

    /// The weave the clients depend on. Fresh answers fill the gaps the remembered ones left,
    /// and every question keeps its own place.
    #[test]
    fn remembered_answers_keep_their_places_beside_the_fresh_ones() {
        let known = vec![
            Some(Answer::Chosen(vec![1])),
            None,
            Some(Answer::Declined),
            None,
        ];
        let fresh = vec![Answer::Typed("second".into()), Answer::Chosen(vec![0])];
        assert_eq!(
            in_order(known, fresh),
            vec![
                Answer::Chosen(vec![1]),
                Answer::Typed("second".into()),
                Answer::Declined,
                Answer::Chosen(vec![0]),
            ]
        );
    }

    /// A series everyone has already answered asks nothing, and still reports every answer.
    #[test]
    fn a_series_answered_entirely_from_memory_asks_nothing() {
        let known = vec![Some(Answer::Chosen(vec![0])), Some(Answer::Declined)];
        assert_eq!(
            in_order(known, Vec::new()),
            vec![Answer::Chosen(vec![0]), Answer::Declined]
        );
    }

    /// An interface that answered fewer than it was shown leaves the rest declined. Pulling the
    /// next answer forward would report the person as having said, about one question, what they
    /// said about another.
    #[test]
    fn an_interface_that_answered_fewer_leaves_the_rest_declined() {
        let known = vec![None, None, None];
        let fresh = vec![Answer::Chosen(vec![0])];
        assert_eq!(
            in_order(known, fresh),
            vec![Answer::Chosen(vec![0]), Answer::Declined, Answer::Declined]
        );
    }
}
