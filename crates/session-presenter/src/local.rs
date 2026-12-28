// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! The app's own state for one open session, which the view does not carry: what is being sent,
//! answered or cancelled, the person's own answer to each question, the last problem, and whether
//! the app is in the foreground.
//!
//! Nothing here decides whether a turn is busy or a question is valid: those are the view's. This
//! holds what the person did and how each of their actions ended.

use std::collections::BTreeMap;

use crate::text::{self, Layout, Segment};

/// What the person answered a question with, held against its row, because the view says a
/// question was resolved and not how.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Approved,
    Rejected,
}

/// Why the person's last action did not do what they asked, as the screen says it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// The question the action answered is no longer the one waiting.
    NotWaiting,
    /// A turn is already running, so a send was refused.
    TurnRunning,
    /// The host refused the request, with the code it gave, as one line of text with a mark for
    /// each character that could hide or reorder it.
    Refused { code: Vec<Segment> },
    /// The client would not send the request, with its reason, drawn the same way.
    NotSent { detail: Vec<Segment> },
    /// A cancel found the turn already ended, so nothing was stopped.
    NothingStopped,
    /// The host stopped this phone for the session, which the person ends on the computer, naming
    /// the session by its id.
    Stopped { session: Vec<Segment> },
    /// A grant for one turn, approved in the session, keeps this phone out of it until it closes.
    KeptOut,
    /// The host would not start a session whose scope goes past what was approved for this phone.
    PastCeilingAtStart,
    /// Anything else went wrong.
    Failed,
}

impl Problem {
    /// A refusal by the host, which gave `code`.
    pub fn refused(code: &str) -> Self {
        Self::Refused {
            code: text::segments(code, Layout::OneLine),
        }
    }

    /// The host stopped this phone for `session`.
    pub fn stopped(session: &str) -> Self {
        Self::Stopped {
            session: text::segments(session, Layout::OneLine),
        }
    }

    /// A request the client would not send, for `detail`.
    pub fn not_sent(detail: &str) -> Self {
        Self::NotSent {
            detail: text::segments(detail, Layout::OneLine),
        }
    }
}

/// The person's answer so far to one of the agent's questions, as the card shows it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum PromptAnswer {
    #[default]
    None,
    /// The choices taken, by the index each names, in the order they were taken.
    Chosen(Vec<u64>),
    /// Text the person typed in place of a choice.
    Typed(String),
}

/// How a request the person made ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ended {
    /// It was accepted.
    Done,
    /// It was refused, or never sent, so it took no effect.
    Refused(Problem),
    /// It failed in a way that leaves unknown whether it took effect.
    Unknown(Problem),
}

impl Ended {
    fn problem(self) -> Option<Problem> {
        match self {
            Self::Done => None,
            Self::Refused(problem) | Self::Unknown(problem) => Some(problem),
        }
    }
}

/// How the person's answer to one question stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Answer {
    /// None was given here.
    #[default]
    None,
    InFlight,
    /// The host took it.
    Done,
    /// The host refused it, or it was never sent.
    Refused,
    /// It failed with its outcome unknown. `resolved` is whether the view showed the question
    /// resolved as the outcome came back.
    Unknown {
        resolved: bool,
    },
    /// The platform gave up the call, so the client may still send it and its outcome never comes
    /// back to the app.
    GivenUp,
}

/// What the app knows of the person's answer to one question, and of a cancel that met it. What
/// the transcript says of the question is worked out from these facts alone, so the order the
/// replies come back in decides nothing.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is a separate fact of a question that the one reading of it combines"
)]
struct Asked {
    /// What the person tapped. None for the agent's questions, which are answered with text.
    tapped: Option<Decision>,
    answer: Answer,
    /// Every one of the agent's questions was declined.
    declined: bool,
    /// A cancel stopped the turn while the question waited.
    stopped: bool,
    /// A cancel sent while the question waited ended with its outcome unknown, so it may have
    /// stopped the turn.
    cancel_unknown: bool,
    /// The answer ended while a cancel was in flight, which has not ended yet.
    met_a_cancel: bool,
    /// The answer began while a cancel was in flight, which has not ended yet.
    began_in_cancel: bool,
}

/// The app's own state for one open session.
#[derive(Debug, Clone, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is a separate action in flight, or the app's place, which change on their own"
)]
pub struct Local {
    sending: bool,
    replying: bool,
    cancelling: bool,
    /// What is known of each question the person answered or a cancel met, by its row.
    questions: BTreeMap<u64, Asked>,
    problem: Option<Problem>,
    /// Whether the last problem is the refusal of a send, whose text is still in the field.
    of_send: bool,
    foreground: bool,
    /// The request whose card the person has read to its end.
    read: Option<u64>,
    /// The answers so far to the agent's questions of one request, by each question's place.
    draft: Option<(u64, Vec<PromptAnswer>)>,
    /// The request whose answer's call the platform gave up, which the client may still hold
    /// until its reply or its deadline.
    given_up: Option<u64>,
    /// Whether the host stopped this phone for the session, as the screen last said.
    stopped: bool,
}

impl Default for Local {
    fn default() -> Self {
        Self::new()
    }
}

impl Local {
    /// A session just opened, with the app in the foreground.
    pub fn new() -> Self {
        Self {
            sending: false,
            replying: false,
            cancelling: false,
            questions: BTreeMap::new(),
            problem: None,
            of_send: false,
            foreground: true,
            read: None,
            draft: None,
            given_up: None,
            stopped: false,
        }
    }

    /// The platform gave up the call of an answer to `request`, in `row` where it is numbered,
    /// before it returned. The client may still hold that answer until its reply or its deadline,
    /// so another answer to it waits on the client letting it go, and its question reads as neither
    /// approved nor rejected.
    pub fn gave_up(&mut self, row: Option<u64>, request: u64) {
        self.given_up = Some(request);
        if let Some(asked) = row.and_then(|row| self.questions.get_mut(&row)) {
            asked.answer = Answer::GivenUp;
        }
    }

    /// Whether an answer to `request` was given up, which the client may still hold.
    pub fn answer_given_up(&self, request: u64) -> bool {
        self.given_up == Some(request)
    }

    /// The request whose answer was given up and may still be held by the client, if any.
    pub fn given_up(&self) -> Option<u64> {
        self.given_up
    }

    /// The client has let the given-up answer go, so the person may answer again.
    pub fn let_go(&mut self) {
        self.given_up = None;
    }

    /// Whether the person has read the card of `request` to its end, which the platform measures.
    pub fn has_read(&self, request: u64) -> bool {
        self.read == Some(request)
    }

    /// The person has read the card of `request` to its end. A card of another request has not
    /// been read.
    pub fn read_to_end(&mut self, request: u64) {
        self.read = Some(request);
    }

    /// The answers so far to the agent's questions of `request`, by each question's place, with
    /// `prompts` of them. Every one is unanswered for a request the person has not answered here.
    pub fn draft(&self, request: u64, prompts: usize) -> Vec<PromptAnswer> {
        let mut answers = match &self.draft {
            Some((drafted, answers)) if *drafted == request => answers.clone(),
            _ => Vec::new(),
        };
        answers.resize(prompts, PromptAnswer::None);
        answers
    }

    fn drafting(&mut self, request: u64, prompts: usize) -> &mut Vec<PromptAnswer> {
        if self
            .draft
            .as_ref()
            .is_none_or(|(drafted, _)| *drafted != request)
        {
            self.draft = Some((request, Vec::new()));
        }
        let answers = &mut self.draft.get_or_insert_with(|| (request, Vec::new())).1;
        if answers.len() < prompts {
            answers.resize(prompts, PromptAnswer::None);
        }
        answers
    }

    /// The person took or dropped the choice `index` of the question at `prompt`, one of `prompts`
    /// questions of `request`. Taking a choice drops typed text. A question of one choice holds the
    /// last taken; one of several takes and drops each in turn.
    pub fn choose(
        &mut self,
        request: u64,
        prompts: usize,
        prompt: usize,
        index: u64,
        multiple: bool,
    ) {
        if prompt >= prompts {
            return;
        }
        let answer = &mut self.drafting(request, prompts)[prompt];
        *answer = match std::mem::take(answer) {
            PromptAnswer::Chosen(mut chosen) if multiple => {
                if let Some(at) = chosen.iter().position(|taken| *taken == index) {
                    chosen.remove(at);
                } else {
                    chosen.push(index);
                }
                if chosen.is_empty() {
                    PromptAnswer::None
                } else {
                    PromptAnswer::Chosen(chosen)
                }
            }
            _ => PromptAnswer::Chosen(vec![index]),
        };
    }

    /// The person's typed text for the question at `prompt` is now `text`. Text that is not blank
    /// drops the question's choices; blank text leaves them and drops typed text.
    pub fn type_answer(&mut self, request: u64, prompts: usize, prompt: usize, text: String) {
        if prompt >= prompts {
            return;
        }
        let answer = &mut self.drafting(request, prompts)[prompt];
        if !text.trim().is_empty() {
            *answer = PromptAnswer::Typed(text);
        } else if matches!(answer, PromptAnswer::Typed(_)) {
            *answer = PromptAnswer::None;
        }
    }

    pub fn sending(&self) -> bool {
        self.sending
    }

    pub fn replying(&self) -> bool {
        self.replying
    }

    pub fn foreground(&self) -> bool {
        self.foreground
    }

    pub fn problem(&self) -> Option<&Problem> {
        self.problem.as_ref()
    }

    /// What the transcript says the person answered the question in `row`, where it says one.
    ///
    /// - An answer in flight reads as what was tapped, which a cancel does not overwrite.
    /// - An answer the host took stands, and declining every one of the agent's questions is a
    ///   rejection.
    /// - An answer the host refused, or one of unknown outcome while the question still waited,
    ///   did not take effect, so what was tapped goes, and the question is rejected where a cancel
    ///   stopped the turn.
    /// - An answer of unknown outcome that the view showed the question resolved for stands as
    ///   what was tapped, unless a cancel may be what resolved it: one that stopped the turn, one
    ///   of unknown outcome, or one still in flight that the answer met. Then it is neither.
    /// - A question with no answer is rejected where a cancel stopped the turn.
    pub fn decision(&self, row: u64) -> Option<Decision> {
        let asked = self.questions.get(&row)?;
        let rejected = || asked.stopped.then_some(Decision::Rejected);
        match asked.answer {
            Answer::None | Answer::Refused | Answer::Unknown { resolved: false } => rejected(),
            Answer::InFlight => asked.tapped,
            // Its outcome is not known and will not come back, so the question reads as neither.
            Answer::GivenUp => None,
            Answer::Done if asked.declined => Some(Decision::Rejected),
            Answer::Done => asked.tapped,
            Answer::Unknown { resolved: true } => {
                if asked.stopped || asked.cancel_unknown || asked.met_a_cancel {
                    None
                } else {
                    asked.tapped
                }
            }
        }
    }

    /// The app has come to the foreground or left it. A question can be answered only while it is
    /// in the foreground.
    pub fn set_foreground(&mut self, foreground: bool) {
        self.foreground = foreground;
    }

    /// The screen says the phone is stopped, or no longer is. A line about an earlier action says
    /// what the phone could do before the stop changed, so it goes when the stop begins or ends.
    pub fn set_stopped(&mut self, stopped: bool) {
        if std::mem::replace(&mut self.stopped, stopped) != stopped {
            self.set_problem(None);
        }
    }

    /// A failure that did not come from one of the person's own actions here, such as a session
    /// that could not be opened, to say on the screen.
    pub fn report(&mut self, problem: Problem) {
        self.set_problem(Some(problem));
    }

    /// The person changed the text in the field. The refusal of a send was about the text it left
    /// there, so its line goes. A problem of another action is not about the field and stays.
    /// Whether the line went, which is whether the screen needs drawing again.
    pub fn edited(&mut self) -> bool {
        let of_send = self.of_send;
        if of_send {
            self.set_problem(None);
        }
        of_send
    }

    fn set_problem(&mut self, problem: Option<Problem>) {
        self.problem = problem;
        self.of_send = false;
    }

    /// A send begins, unless one is already in flight. The last problem goes.
    pub fn start_send(&mut self) -> bool {
        if self.sending {
            return false;
        }
        self.sending = true;
        self.set_problem(None);
        true
    }

    /// A send ended.
    pub fn end_send(&mut self, ended: Ended) {
        self.sending = false;
        self.set_problem(ended.problem());
        self.of_send = self.problem.is_some();
    }

    /// An answer to the question in `row` begins, unless another is in flight. The answer is held
    /// against the row before the request goes, because the view may show the question resolved
    /// before the request returns. `decision` is none for answers to the agent's questions, which
    /// record nothing unless every one is declined.
    pub fn start_reply(&mut self, row: Option<u64>, decision: Option<Decision>) -> bool {
        if self.replying {
            return false;
        }
        self.replying = true;
        self.set_problem(None);
        if let Some(row) = row {
            let asked = self.questions.entry(row).or_default();
            asked.tapped = decision;
            asked.answer = Answer::InFlight;
            asked.declined = false;
            asked.met_a_cancel = false;
            asked.began_in_cancel = self.cancelling;
        }
        true
    }

    /// An answer ended. `still_waiting` is whether the view still shows the question waiting.
    pub fn end_reply(&mut self, row: Option<u64>, ended: Ended, still_waiting: bool) {
        self.replying = false;
        if let Some(row) = row {
            let cancelling = self.cancelling;
            let asked = self.questions.entry(row).or_default();
            asked.answer = match ended {
                Ended::Done => Answer::Done,
                Ended::Refused(_) => Answer::Refused,
                Ended::Unknown(_) => Answer::Unknown {
                    resolved: !still_waiting,
                },
            };
            asked.met_a_cancel = cancelling;
        }
        self.set_problem(ended.problem());
    }

    /// The agent's `questions` in `row` were all declined and the answer was taken, which is a
    /// rejection where there was at least one question. Declining none records nothing.
    pub fn declined(&mut self, row: u64, questions: usize) {
        if questions > 0 {
            let asked = self.questions.entry(row).or_default();
            asked.declined = true;
            asked.answer = Answer::Done;
        }
    }

    /// A cancel begins, unless one is already in flight. A reply in flight does not hold it back.
    pub fn start_cancel(&mut self) -> bool {
        if self.cancelling {
            return false;
        }
        self.cancelling = true;
        true
    }

    /// A cancel ended. `waiting_row` is the row of the question that was waiting when the cancel
    /// was sent, which a cancel that stopped the turn refuses, unless the person had answered it.
    /// `stopped` is whether it stopped a turn: a cancel that found the turn already ended says so.
    pub fn end_cancel(&mut self, waiting_row: Option<u64>, ended: Result<bool, Ended>) {
        self.cancelling = false;
        // The questions the cancel may have met: the one waiting when it was sent, and each one an
        // answer was begun for while it was out, which may have been given after the host took the
        // cancel. An answer begun before it was sent was for a question the cancel cannot have
        // resolved.
        let mut met: Vec<u64> = self
            .questions
            .iter()
            .filter(|(_, asked)| asked.began_in_cancel)
            .map(|(row, _)| *row)
            .collect();
        met.extend(waiting_row);
        // The answers that met this cancel met only it.
        for asked in self.questions.values_mut() {
            asked.met_a_cancel = false;
            asked.began_in_cancel = false;
        }
        match ended {
            Ok(true) => {
                for row in met {
                    self.questions.entry(row).or_default().stopped = true;
                }
                self.set_problem(None);
            }
            Ok(false) => self.set_problem(Some(Problem::NothingStopped)),
            Err(ended) => {
                if matches!(ended, Ended::Unknown(_)) {
                    for row in met {
                        self.questions.entry(row).or_default().cancel_unknown = true;
                    }
                }
                self.set_problem(ended.problem());
            }
        }
    }
}
