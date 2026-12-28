// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! What each screen shows, from a session's view and the app's own state.
//!
//! The screens are the chat screen (its transcript, the card of the question waiting, the composer
//! and the calls the session made), the sessions list and the connection. Each is a value the
//! platform draws as it is: whether a control is offered, enabled or neither is decided here, and
//! the platform maps each state to its own words. Text from a session reaches the platform as
//! segments, with every character that could hide, reorder or forge what is shown marked.

use std::sync::Arc;

pub use bravebot_view_wire::{Pending, Row, RowKind, Status};
use serde_json::Value;

use crate::cards::{AskCard, FetchCard, RunCard, TrustCard, WriteCard};

use crate::local::{Decision, Local, Problem, PromptAnswer};
use crate::questions::{self, Ask, Asked, LabelAxes, Question};
use crate::rows::{self, Reach, Said, Shows};
use crate::stopped::Stopped;
use crate::text::{self, Layout, Segment};

/// Why a session's view ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndReason {
    /// The session was closed.
    Detached,
    /// The connection was lost.
    ConnectionLost,
    /// An update was missed.
    SequenceGap,
    /// The host sent what the client cannot read.
    ProtocolError,
}

/// A session's view, as the presenter reads it.
#[derive(Debug, Clone, Copy)]
pub struct View<'a> {
    pub status: Status,
    pub pending: Option<&'a Pending>,
    /// In the order each row first appeared.
    pub rows: &'a [Arc<Row>],
    /// How many rows before the first in `rows` the view no longer keeps.
    pub omitted: u64,
    /// The client that acted last, by the name the person gave it.
    pub actor: Option<&'a str>,
    pub ended: Option<EndReason>,
    /// What went past this connection's ceiling, in the host's words, where the host stopped the
    /// connection for this session. Nothing more comes from the session until the host sends its
    /// view again.
    pub stopped: Option<&'a [String]>,
}

/// What the screen knows besides the view and the app's own state.
#[derive(Debug, Clone, Copy, Default)]
pub struct Context<'a> {
    /// The kinds of answer the connection may give: empty for a connection with a `read` grant,
    /// which is then offered no control at all.
    pub answers: &'a [String],
    /// The startup question about trust, where the host sent it to this connection.
    pub trust: Option<&'a Value>,
    /// The session's first prompt, as the sessions list gives it.
    pub first_prompt: Option<&'a str>,
    /// The workspace the session was opened in.
    pub workspace: Option<&'a str>,
    /// The session's id, which the person types on the computer to approve a stopped phone.
    pub session: Option<&'a str>,
}

impl Context<'_> {
    fn may(&self, kind: &str) -> bool {
        self.answers.iter().any(|answer| answer == kind)
    }

    /// Whether the connection may act at all: a `read` grant is given no answers.
    fn controls(&self) -> bool {
        !self.answers.is_empty()
    }
}

/// The chat screen.
#[derive(Debug, Clone, PartialEq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is a separate fact of the screen that the platform draws on its own"
)]
pub struct Chat {
    /// The session's title, from its first prompt; none for a session with no prompt yet.
    pub title: Option<Vec<Segment>>,
    pub workspace: Option<Vec<Segment>>,
    /// How many earlier rows the view no longer keeps, said above the first row kept.
    pub omitted: u64,
    pub rows: Vec<RowModel>,
    /// No row has been made and none was left out: the session's empty state.
    pub empty: bool,
    /// Whether suggested prompts are offered: an empty session that is idle and may be sent to.
    pub suggestions: bool,
    /// A turn is running, which the working row says.
    pub working: bool,
    pub card: Option<Card>,
    pub composer: Composer,
    /// Whether Close is offered, which closes the session on the host.
    pub close: bool,
    /// The client that acted last.
    pub actor: Option<Vec<Segment>>,
    pub calls: Vec<Call>,
    /// The session has nothing in it yet, so New session on it only goes back to it.
    pub fresh: bool,
    /// The host stopped this phone for the session: what went past what was approved, and what to
    /// type on the computer.
    pub stopped: Option<crate::stopped::Stopped>,
}

/// One row of the transcript, by its stable id.
#[derive(Debug, Clone, PartialEq)]
pub struct RowModel {
    pub id: u64,
    pub turn: u64,
    pub body: RowBody,
}

/// What a row shows.
#[derive(Debug, Clone, PartialEq)]
pub enum RowBody {
    Prompt(PromptModel),
    Narration {
        text: Vec<Segment>,
    },
    /// Content released for a screen and stopping there, with its label, origin and reach.
    Quarantined {
        label: Vec<Segment>,
        axes: LabelAxes,
        origin: Vec<Segment>,
        reach: Reach,
        preview: Vec<Vec<Segment>>,
        lines: u64,
    },
    /// A question the turn asked, as a summary: a row is never answered.
    Approval {
        kind: AskedKind,
        detail: Option<Vec<Segment>>,
        state: ApprovalState,
    },
    Reply {
        text: Vec<Segment>,
    },
    Error {
        cancelled: bool,
        message: Option<Vec<Segment>>,
        account: Option<Vec<Segment>>,
        account_command: Option<Vec<Segment>>,
    },
    Activity(Call),
    /// Content the host does not send this device.
    Withheld,
    /// A payload this client cannot read, by the kind of row it is.
    Unreadable {
        kind: bravebot_view_wire::RowKind,
    },
}

/// What started a turn.
#[derive(Debug, Clone, PartialEq)]
pub enum PromptModel {
    /// The person's words, and the definition they were addressed to where they were.
    Said {
        text: Vec<Segment>,
        address: Option<Vec<Segment>>,
    },
    /// A file the person attached.
    Attached { path: Vec<Segment> },
    /// A watch that fired.
    Watch { number: u64, path: Vec<Segment> },
    /// The agent's prompt to consolidate what it learned.
    Consolidation,
    /// A vetted file the person promoted.
    Vetted { reference: Vec<Segment> },
    /// A message between sessions, with the label its words arrived under.
    Message {
        heading: Vec<Segment>,
        label: Vec<Segment>,
        text: Option<Vec<Segment>>,
        kept: Option<Vec<Segment>>,
    },
}

/// The kind of question a row or a card is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AskedKind {
    Write,
    Run,
    Fetch,
    Ask,
    /// Any other kind.
    Other,
}

impl AskedKind {
    fn of(kind: &str) -> Self {
        match kind {
            "confirm" => Self::Write,
            "run" => Self::Run,
            "fetch" => Self::Fetch,
            "ask" => Self::Ask,
            _ => Self::Other,
        }
    }
}

/// Where a question a row summarises stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApprovalState {
    Waiting,
    /// Resolved with the person's yes on this device.
    Approved,
    /// Resolved with the person's no, or refused by a cancel.
    Rejected,
    /// The agent's question, resolved with answers this device did not record.
    Answered,
    /// Resolved, with no answer this device recorded.
    Resolved,
}

/// A call the turn made, as a row and in the calls made.
#[derive(Debug, Clone, PartialEq)]
pub struct Call {
    pub verb: Vec<Segment>,
    pub target: Vec<Segment>,
    pub note: Option<Vec<Segment>>,
    pub why: Option<Vec<Segment>>,
    /// The call was on content from outside.
    pub untrusted: bool,
    pub state: CallState,
}

/// Where a call stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallState {
    Running,
    /// It started and never finished: its turn ended, or the view did.
    Unfinished,
    Done,
    Failed,
}

/// The card above the composer.
#[derive(Debug, Clone, PartialEq)]
pub struct Card {
    /// The row and request the card answers. None for the startup question about trust.
    pub row: Option<u64>,
    pub request: Option<u64>,
    pub body: CardBody,
    /// Whether the card's answers are offered, and enabled.
    pub answers: Answers,
}

/// What a card shows.
#[derive(Debug, Clone, PartialEq)]
pub enum CardBody {
    Trust(TrustCard),
    Write(Box<WriteCard>),
    Run(Box<RunCard>),
    Fetch(Box<FetchCard>),
    Ask(Box<AskCard>),
    /// A question this device does not answer, the reason, and what the person can do instead.
    NotHere {
        kind: AskedKind,
        why: NotHere,
        way_out: WayOut,
    },
}

/// Why a card offers no answer here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotHere {
    /// The question did not read completely.
    Unreadable,
    /// The startup question did not read completely.
    TrustUnreadable,
    /// This connection may not answer a question of this kind.
    NotThisDevice,
    /// The question is answered on the computer, which keeps it from this device.
    OnTheComputer,
}

/// What a person can do about a card that offers no answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WayOut {
    /// Cancel the turn, which refuses the question.
    CancelTheTurn,
    /// No turn has started, so open the menu and start a new session.
    NewSession,
    /// Answer it on another device, which this connection cannot cancel for.
    AnotherDevice,
}

/// What the pairing screen says, other than the values it draws: the address and the start of the
/// key hash of the host an invitation names, and the code the phone shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PairingNote {
    InvitationLabel,
    InvitationHint,
    InvitationUnreadable,
    HostAddress,
    HostKey,
    Pair,
    CodeInstruction,
    Waiting,
    Paired,
    Refused,
    KeyDiffers,
    NoSecureLock,
    NoRoute,
    NotAccepted,
    ClosedBeforeHandshake,
    LocalNetworkDenied,
    KeyUnavailable,
    Failed,
    WorkspaceLabel,
    WorkspaceHint,
    ReplaceQuestion,
    ReplaceConfirm,
    ReplaceCancel,
}

/// A card's answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is a separate fact about the card's answers that the platform draws"
)]
pub struct Answers {
    /// The card has answers at all.
    pub offered: bool,
    /// They can be pressed now: no answer is in flight and the app is in the foreground.
    pub enabled: bool,
    /// The yes waits until the person has read the card to its end, which the platform measures
    /// and reports. A no never waits.
    pub after_reading: bool,
    /// Whether the yes works now: the answers work, and the card needs no reading or has been read
    /// to its end.
    pub yes_enabled: bool,
}

/// The composer and the line above it.
#[derive(Debug, Clone, PartialEq)]
pub struct Composer {
    pub control: Control,
    /// Whether the field takes text.
    pub editable: bool,
    /// Whether Send works now, once the field holds text.
    pub can_send: bool,
    /// What the line above the composer says.
    pub note: Option<Note>,
}

/// The round control at the composer's corner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Control {
    Send,
    /// A turn is running: the control stops it, and refuses any question it waits on.
    Cancel,
    /// This connection may not send or cancel.
    NotOffered,
}

/// What the line above the composer says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Note {
    Ended(EndReason),
    /// The trust question waits on this device.
    AnswerTrust,
    /// The trust question waits on the computer the host runs on.
    TrustOnTheComputer,
    /// This connection watches only.
    WatchOnly,
    /// The last action's problem, in the error's tone.
    Problem(Problem),
    /// The host stopped this phone for the session.
    Stopped,
}

/// Whether a turn is running in `view`.
fn turn_active(view: &View<'_>) -> bool {
    view.ended.is_none() && matches!(view.status, Status::Running | Status::Waiting)
}

/// The stop the host told, where the view is still live.
fn stopped_of(view: &View<'_>, context: &Context<'_>) -> Option<Stopped> {
    let names = view.stopped.filter(|_| view.ended.is_none())?;
    Some(Stopped::of(names, context.session))
}

/// The chat screen for `view`.
pub fn chat(view: &View<'_>, local: &Local, context: &Context<'_>) -> Chat {
    let empty = view.rows.is_empty() && view.omitted == 0;
    let controls = context.controls();
    let rows: Vec<RowModel> = view
        .rows
        .iter()
        .map(|row| row_model(row, view, local))
        .collect();
    let calls = rows
        .iter()
        .zip(view.rows)
        .filter(|(_, row)| is_call(row))
        .filter_map(|(model, _)| match &model.body {
            RowBody::Activity(call) => Some(call.clone()),
            _ => None,
        })
        .collect();
    let first_prompt = context
        .first_prompt
        .map(str::to_owned)
        .or_else(|| first_prompt_in(view));
    Chat {
        title: first_prompt.map(|prompt| text::segments(&text::one_line(&prompt), Layout::OneLine)),
        workspace: context
            .workspace
            .map(|name| text::segments(name, Layout::OneLine)),
        omitted: view.omitted,
        rows,
        empty,
        suggestions: empty
            && controls
            && view.ended.is_none()
            && view.stopped.is_none()
            && view.status == Status::Idle
            && !local.sending(),
        working: view.ended.is_none() && view.stopped.is_none() && view.status == Status::Running,
        card: card(view, local, context),
        composer: composer(view, local, context),
        close: controls && view.ended.is_none() && view.stopped.is_none(),
        actor: view
            .actor
            .map(|actor| text::segments(actor, Layout::OneLine)),
        calls,
        fresh: empty && view.ended.is_none() && view.status != Status::AwaitingTrust,
        stopped: stopped_of(view, context),
    }
}

fn composer(view: &View<'_>, local: &Local, context: &Context<'_>) -> Composer {
    let active = turn_active(view);
    let (editable, reason) = match (view.ended, view.status) {
        (Some(reason), _) => (false, Some(Note::Ended(reason))),
        (None, _) if view.stopped.is_some() => (false, Some(Note::Stopped)),
        (None, Status::AwaitingTrust) if context.trust.is_some() => {
            (false, Some(Note::AnswerTrust))
        }
        (None, Status::AwaitingTrust) => (false, Some(Note::TrustOnTheComputer)),
        (None, Status::Detached) => (false, Some(Note::Ended(EndReason::Detached))),
        _ => (true, None),
    };
    if !context.controls() {
        return Composer {
            control: Control::NotOffered,
            editable: false,
            can_send: false,
            note: reason.or(Some(Note::WatchOnly)),
        };
    }
    // The reason the field takes no text comes first, and the last problem is said otherwise. An
    // ended view says why, never an earlier problem.
    let note = match view.ended {
        Some(_) => reason,
        None => reason.or(local.problem().cloned().map(Note::Problem)),
    };
    Composer {
        control: if active && view.stopped.is_none() {
            Control::Cancel
        } else {
            Control::Send
        },
        editable,
        can_send: editable && !active && !local.sending(),
        note,
    }
}

fn card(view: &View<'_>, local: &Local, context: &Context<'_>) -> Option<Card> {
    // The host sends nothing of a session it stopped this phone for, so a question left in the
    // view is not one this phone can answer, and a tap on it would be refused.
    if view.ended.is_some() || view.stopped.is_some() {
        return None;
    }
    let enabled = !local.replying() && local.foreground();
    if view.status == Status::AwaitingTrust {
        let payload = context.trust?;
        let body = match questions::trust(payload) {
            Some(trust) if context.may("trust") => CardBody::Trust(TrustCard::from(&trust)),
            Some(_) => CardBody::NotHere {
                kind: AskedKind::Other,
                why: NotHere::NotThisDevice,
                way_out: WayOut::AnotherDevice,
            },
            None => CardBody::NotHere {
                kind: AskedKind::Other,
                why: NotHere::TrustUnreadable,
                way_out: WayOut::NewSession,
            },
        };
        let offered = matches!(body, CardBody::Trust(_));
        return Some(Card {
            row: None,
            request: None,
            body,
            answers: Answers {
                offered,
                enabled: offered && enabled,
                after_reading: false,
                yes_enabled: offered && enabled,
            },
        });
    }
    let pending = view.pending?;
    let kind = AskedKind::of(&pending.kind);
    // A connection that may not cancel is told the question is answered on another device.
    let way_out = if context.controls() {
        WayOut::CancelTheTurn
    } else {
        WayOut::AnotherDevice
    };
    let body = match questions::waiting(pending) {
        Asked::Card(question) if context.may(&pending.kind) => {
            match card_of(&question, pending.request, local) {
                Some(body) => body,
                None => CardBody::NotHere {
                    kind,
                    why: NotHere::NotThisDevice,
                    way_out,
                },
            }
        }
        Asked::Card(_) => CardBody::NotHere {
            kind,
            why: NotHere::NotThisDevice,
            way_out: WayOut::AnotherDevice,
        },
        Asked::AnsweredElsewhere => CardBody::NotHere {
            kind,
            why: NotHere::OnTheComputer,
            way_out: WayOut::AnotherDevice,
        },
        Asked::Unanswerable if !pending.supported => CardBody::NotHere {
            kind,
            why: NotHere::NotThisDevice,
            way_out,
        },
        Asked::Unanswerable => CardBody::NotHere {
            kind,
            why: NotHere::Unreadable,
            way_out,
        },
    };
    let offered = !matches!(body, CardBody::NotHere { .. });
    let after_reading = offered && kind != AskedKind::Ask;
    // An answer the platform gave up may still be held by the client, which refuses another to the
    // question until its reply or its deadline, so the card is pending until then.
    let enabled = enabled && !local.answer_given_up(pending.request);
    // The agent's questions are sent once some question has an answer; declining needs none, so
    // only the yes waits for it.
    let answered = !matches!(&body, CardBody::Ask(ask) if !ask.answered);
    Some(Card {
        row: Some(pending.row),
        request: Some(pending.request),
        body,
        answers: Answers {
            offered,
            enabled: offered && enabled,
            after_reading,
            yes_enabled: offered
                && enabled
                && answered
                && (!after_reading || local.has_read(pending.request)),
        },
    })
}

/// The card of a question a phone answers. Only a write, a command, a fetch and the agent's
/// questions have one: a phone is offered no other kind to answer.
fn card_of(question: &Question, request: u64, local: &Local) -> Option<CardBody> {
    Some(match question {
        Question::Write(write) => CardBody::Write(Box::new(WriteCard::from(write))),
        Question::Run(run) => CardBody::Run(Box::new(RunCard::from(run))),
        Question::Fetch(fetch) => CardBody::Fetch(Box::new(FetchCard::from(fetch))),
        Question::Ask(ask) => {
            let mut card = AskCard::from(ask);
            for (prompt, answer) in card
                .prompts
                .iter_mut()
                .zip(local.draft(request, ask.prompts.len()))
            {
                prompt.answer = answer;
            }
            card.answered = card
                .prompts
                .iter()
                .any(|prompt| prompt.answer != PromptAnswer::None);
            CardBody::Ask(Box::new(card))
        }
        _ => return None,
    })
}

/// Whether an answer may be sent now, as the card on screen says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answering {
    /// The card is of that request and its answer works.
    May,
    /// No card of that request is on screen: the question is no longer the one waiting, which the
    /// screen says.
    NotWaiting,
    /// The card is on screen and its answer does not work now, as its buttons show: the app is in
    /// the background, another answer is in flight, the card is not read to its end, or this
    /// connection may not answer it.
    HeldBack,
}

/// Whether an answer to `request`, or to the trust question where `request` is none, may be sent
/// now, as the card on screen says. A yes also needs the card read to its end where it waits for
/// that. The platform's buttons follow the card, and each answer is checked against it again when
/// it is made, so a tap that arrives after the card changed, the app left the foreground or an
/// answer went sends nothing.
pub fn answering(
    view: &View<'_>,
    local: &Local,
    context: &Context<'_>,
    request: Option<u64>,
    yes: bool,
) -> Answering {
    match card(view, local, context) {
        Some(card) if card.request == request => {
            let works = if yes {
                card.answers.yes_enabled
            } else {
                card.answers.enabled
            };
            if works {
                Answering::May
            } else {
                Answering::HeldBack
            }
        }
        _ => Answering::NotWaiting,
    }
}

/// The agent's questions waiting in `view` as `request`, where those are what waits.
fn waiting_ask(view: &View<'_>, request: u64) -> Option<Ask> {
    let pending = view.pending.filter(|pending| pending.request == request)?;
    match questions::waiting(pending) {
        Asked::Card(question) => match *question {
            Question::Ask(ask) => Some(ask),
            _ => None,
        },
        _ => None,
    }
}

/// The person took or dropped choice `index` of the question at `prompt` of the agent's questions
/// waiting as `request`. Nothing changes for a request that is not the one waiting, a question it
/// does not have, or a choice the question does not offer.
pub fn choose(view: &View<'_>, local: &mut Local, request: u64, prompt: usize, index: u64) {
    let Some(ask) = waiting_ask(view, request) else {
        return;
    };
    let Some(asked) = ask.prompts.get(prompt) else {
        return;
    };
    if asked.rows.iter().any(|row| row.index == index) {
        local.choose(request, ask.prompts.len(), prompt, index, asked.multiple);
    }
}

/// The person's typed text for the question at `prompt` of the agent's questions waiting as
/// `request` is now `text`.
pub fn type_answer(view: &View<'_>, local: &mut Local, request: u64, prompt: usize, text: String) {
    if let Some(ask) = waiting_ask(view, request) {
        local.type_answer(request, ask.prompts.len(), prompt, text);
    }
}

/// The answers to send for the agent's questions waiting as `request`, one for each question in
/// its place: typed text, trimmed, the choices taken, or `null` for one not answered. None where
/// those questions are not what waits or none is answered.
pub fn answers_to_send(view: &View<'_>, local: &Local, request: u64) -> Option<Vec<Value>> {
    let ask = waiting_ask(view, request)?;
    let answers: Vec<Value> = local
        .draft(request, ask.prompts.len())
        .into_iter()
        .map(|answer| match answer {
            PromptAnswer::Typed(text) => serde_json::json!({"typed": text.trim()}),
            PromptAnswer::Chosen(chosen) => serde_json::json!({"chosen": chosen}),
            PromptAnswer::None => Value::Null,
        })
        .collect();
    answers
        .iter()
        .any(|answer| !answer.is_null())
        .then_some(answers)
}

/// The answers that decline the agent's questions waiting as `request`: `null` for each.
pub fn declined(view: &View<'_>, request: u64) -> Option<Vec<Value>> {
    waiting_ask(view, request).map(|ask| vec![Value::Null; ask.prompts.len()])
}

fn is_call(row: &Row) -> bool {
    row.kind == bravebot_view_wire::RowKind::Activity
        && matches!(row.event.as_deref(), Some("tool.started" | "tool.finished"))
}

fn one(text_: &str) -> Vec<Segment> {
    text::segments(text_, Layout::OneLine)
}

fn lines(text_: &str) -> Vec<Segment> {
    text::segments(text_, Layout::Lines)
}

fn row_model(row: &Row, view: &View<'_>, local: &Local) -> RowModel {
    let body = match rows::shows(row) {
        Shows::Prompt(said) => RowBody::Prompt(prompt(said)),
        Shows::Narration(narration) => RowBody::Narration {
            text: lines(&narration.text),
        },
        Shows::Quarantined(shown) => RowBody::Quarantined {
            label: one(&shown.label),
            axes: shown.label_axes,
            origin: one(&shown.origin),
            reach: shown.reach,
            preview: shown.preview.iter().map(|line| one(line)).collect(),
            lines: shown.lines,
        },
        Shows::Approval(asked) => approval(row, &asked, local),
        Shows::Reply(reply) => RowBody::Reply {
            text: lines(&reply.reply),
        },
        Shows::Error(failure) => RowBody::Error {
            cancelled: failure.kind == "cancelled",
            message: failure.failure_message.as_deref().map(lines),
            account: failure.account_message.as_deref().map(lines),
            account_command: failure.account_command.as_deref().map(one),
        },
        Shows::Activity(activity) => RowBody::Activity(Call {
            verb: one(&activity.verb),
            target: one(&activity.shown_target),
            note: activity.note.as_deref().map(one),
            why: Some(activity.why.as_str())
                .filter(|why| !why.is_empty())
                .map(lines),
            untrusted: activity.untrusted,
            state: call_state(row, activity.failed, view),
        }),
        Shows::Withheld => RowBody::Withheld,
        Shows::Unreadable => RowBody::Unreadable { kind: row.kind },
    };
    RowModel {
        id: row.id,
        turn: row.turn,
        body,
    }
}

fn prompt(said: Said) -> PromptModel {
    match said {
        Said::User { text, address } => PromptModel::Said {
            text: lines(&text),
            address: address.map(|address| one(&address.definition)),
        },
        Said::Attached { path } => PromptModel::Attached { path: one(&path) },
        Said::Watch { number, path } => PromptModel::Watch {
            number,
            path: one(&path),
        },
        Said::Consolidation {} => PromptModel::Consolidation,
        Said::Vetted { reference, .. } => PromptModel::Vetted {
            reference: one(&reference),
        },
        Said::SessionMessage {
            heading,
            label,
            text,
            kept,
            ..
        } => PromptModel::Message {
            heading: one(&heading),
            label: one(&label),
            text: text.as_deref().map(lines),
            kept: kept.as_deref().map(lines),
        },
    }
}

fn approval(row: &Row, asked: &Asked, local: &Local) -> RowBody {
    let kind = AskedKind::of(
        row.event
            .as_deref()
            .and_then(|event| event.strip_suffix(".request"))
            .unwrap_or(""),
    );
    let detail = match asked {
        Asked::Card(question) => match question.as_ref() {
            Question::Write(write) => Some(one(&write.shown_path)),
            Question::Run(run) => Some(one(if run.line.is_empty() {
                run.stages
                    .first()
                    .map_or("", |stage| stage.display.as_str())
            } else {
                &run.line
            })),
            Question::Fetch(fetch) => Some(one(&fetch.host)),
            Question::Ask(ask) => ask.prompts.first().map(|prompt| one(&prompt.header)),
            _ => None,
        },
        _ => None,
    };
    let state = if !row.resolved {
        ApprovalState::Waiting
    } else {
        match local.decision(row.id) {
            Some(Decision::Approved) => ApprovalState::Approved,
            Some(Decision::Rejected) => ApprovalState::Rejected,
            None if kind == AskedKind::Ask => ApprovalState::Answered,
            None => ApprovalState::Resolved,
        }
    };
    RowBody::Approval {
        kind,
        detail,
        state,
    }
}

/// A finished call is done or failed. A started one runs only while a turn runs and it is in the
/// turn of the last row; otherwise it never finished.
fn call_state(row: &Row, failed: bool, view: &View<'_>) -> CallState {
    if row.event.as_deref() == Some("tool.finished") {
        return if failed {
            CallState::Failed
        } else {
            CallState::Done
        };
    }
    let last_turn = view.rows.last().map(|last| last.turn);
    if turn_active(view) && last_turn == Some(row.turn) {
        CallState::Running
    } else {
        CallState::Unfinished
    }
}

/// The facts the sessions list shows of a session: when one changes, the row is worked out again
/// and the drawer told, and a platform that wants the host's list asks for it itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    pub status: Status,
    pub waiting: Option<u64>,
    pub ended: bool,
    pub prompted: bool,
    /// The host stopped this phone for the session.
    pub stopped: bool,
}

/// The facts of `view` the sessions list shows.
pub fn listed(view: &View<'_>) -> Listed {
    Listed {
        status: view.status,
        waiting: view.pending.map(|pending| pending.request),
        ended: view.ended.is_some(),
        prompted: view
            .rows
            .iter()
            .any(|row| row.kind == bravebot_view_wire::RowKind::Prompt),
        stopped: view.ended.is_none() && view.stopped.is_some(),
    }
}

/// A change to the transcript the platform applies, in order, to the rows it holds.
///
/// The rows of a view keep the order each first appeared in: rows are dropped from the front,
/// replaced in place and added at the end, so the rows kept from one list to the next are in the
/// same order in both. The changes are worked out for lists of that kind.
#[derive(Debug, Clone, PartialEq)]
pub enum RowChange {
    /// A row is put in at `at`.
    Inserted { at: usize, row: RowModel },
    /// The row at `at` is replaced.
    Replaced { at: usize, row: RowModel },
    /// The row at `at` is taken out, as a row the view no longer keeps.
    Removed { at: usize },
}

/// The changes that make `before` into `after`, applied in order: removals first, each at the
/// index it has when it is applied, then each row of `after` in turn, replaced where it changed
/// and inserted where it is new. A row that did not change is not sent. The rows both lists hold
/// are in the same order in each, as a view's rows are.
pub fn changes(before: &[RowModel], after: &[RowModel]) -> Vec<RowChange> {
    let mut changes = Vec::new();
    let mut held: Vec<&RowModel> = before.iter().collect();
    let mut at = 0;
    while at < held.len() {
        if after.iter().any(|row| row.id == held[at].id) {
            at += 1;
        } else {
            held.remove(at);
            changes.push(RowChange::Removed { at });
        }
    }
    for (at, row) in after.iter().enumerate() {
        match held.get(at) {
            Some(old) if old.id == row.id => {
                if *old != row {
                    changes.push(RowChange::Replaced {
                        at,
                        row: row.clone(),
                    });
                    held[at] = row;
                }
            }
            _ => {
                changes.push(RowChange::Inserted {
                    at,
                    row: row.clone(),
                });
                held.insert(at, row);
            }
        }
    }
    changes
}

/// `rows` with `changes` applied in order, as the platform applies them.
pub fn applied(rows: &[RowModel], changes: &[RowChange]) -> Vec<RowModel> {
    let mut rows = rows.to_vec();
    for change in changes {
        match change {
            RowChange::Inserted { at, row } => rows.insert((*at).min(rows.len()), row.clone()),
            RowChange::Replaced { at, row } => {
                if let Some(slot) = rows.get_mut(*at) {
                    *slot = row.clone();
                }
            }
            RowChange::Removed { at } => {
                if *at < rows.len() {
                    rows.remove(*at);
                }
            }
        }
    }
    rows
}

/// A session as the sessions list gives it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Summary {
    pub id: String,
    pub first_prompt: Option<String>,
    pub workspace: Option<String>,
    pub status: Status,
    /// A question waits in it.
    pub waiting: bool,
    pub ended: bool,
    /// The host stopped this phone for the session.
    pub stopped: bool,
}

/// Where asking for the sessions list stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Listing {
    /// Not yet known whether the target lists sessions.
    Asking,
    /// The target keeps no list of sessions.
    NotKept,
    /// The last request answered with these.
    Listed(Vec<Summary>),
    /// The request failed. Where an earlier one answered, its list is kept.
    Failed(Option<Vec<Summary>>),
}

/// The sessions list.
#[derive(Debug, Clone, PartialEq)]
pub struct Sessions {
    pub status: ListStatus,
    pub rows: Vec<SessionRow>,
    /// Whether New session is offered.
    pub new_session: bool,
    /// The workspaces offered for a new session, where there is more than one.
    pub workspaces: Vec<Vec<Segment>>,
    /// What went wrong with the last pick, until the drawer is opened again or another is made.
    pub problem: Option<Problem>,
}

/// What the sessions list says above its rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListStatus {
    Asking,
    NotKept,
    Empty,
    /// Listed, with nothing to say.
    Listed,
    /// The list could not be had and none was had before.
    Failed,
    /// The list could not be refreshed, and shows the sessions last listed.
    Stale,
}

/// One session in the list.
#[derive(Debug, Clone, PartialEq)]
pub struct SessionRow {
    pub id: String,
    /// The start of its first prompt on one line; none for a session with no prompt yet.
    pub title: Option<Vec<Segment>>,
    pub workspace: Option<Vec<Segment>>,
    pub state: SessionState,
    /// A question waits in it.
    pub answer: bool,
    /// It is the session on screen.
    pub selected: bool,
}

/// The first prompt the person said in the rows the view keeps. The view keeps a bounded number
/// of rows, so a caller that wants the title to outlast them keeps the first one it sees.
pub fn first_prompt_in(view: &View<'_>) -> Option<String> {
    view.rows.iter().find_map(|row| match rows::shows(row) {
        Shows::Prompt(Said::User { text, .. }) => Some(text),
        _ => None,
    })
}

/// The first prompt of one session, which a caller keeps beside the session. It holds the first
/// prompt seen in the view, which outlasts the row that held it, and the title is the list's own
/// first prompt where there is one and otherwise that.
#[derive(Debug, Clone, Default)]
pub struct FirstPrompt {
    seen: Option<String>,
}

impl FirstPrompt {
    /// Keep the first prompt in `view` if none was seen yet.
    pub fn observe(&mut self, view: &View<'_>) {
        if self.seen.is_none() {
            self.seen = first_prompt_in(view);
        }
    }

    /// The first prompt to title the session with: the list's, or else the one seen.
    pub fn title<'a>(&'a self, listed: Option<&'a str>) -> Option<&'a str> {
        listed.or(self.seen.as_deref())
    }
}

/// A session's state, as the list says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionState {
    NeedsSetup,
    Ready,
    Working,
    NeedsYourAnswer,
    Done,
    Failed,
    Cancelled,
    Closed,
    /// The host stopped this phone for the session. It sends nothing more of the session, so
    /// the state its last view gave is no longer true and is not said.
    Stopped,
}

impl SessionState {
    fn of(summary: &Summary) -> Self {
        if summary.ended {
            return Self::Closed;
        }
        if summary.stopped {
            return Self::Stopped;
        }
        match summary.status {
            Status::AwaitingTrust => Self::NeedsSetup,
            Status::Idle => Self::Ready,
            Status::Running => Self::Working,
            Status::Waiting => Self::NeedsYourAnswer,
            Status::Completed => Self::Done,
            Status::Failed => Self::Failed,
            Status::Cancelled => Self::Cancelled,
            Status::Detached => Self::Closed,
        }
    }
}

/// The sessions list, with `current` the session on screen and `problem` what went wrong with
/// the last pick.
pub fn sessions(
    listing: &Listing,
    current: Option<&str>,
    problem: Option<&Problem>,
    workspaces: &[String],
    answers: &[String],
) -> Sessions {
    let (status, listed) = match listing {
        Listing::Asking => (ListStatus::Asking, &[][..]),
        Listing::NotKept => (ListStatus::NotKept, &[][..]),
        Listing::Listed(list) if list.is_empty() => (ListStatus::Empty, &[][..]),
        Listing::Listed(list) => (ListStatus::Listed, list.as_slice()),
        Listing::Failed(None) => (ListStatus::Failed, &[][..]),
        Listing::Failed(Some(list)) => (ListStatus::Stale, list.as_slice()),
    };
    Sessions {
        status,
        rows: listed
            .iter()
            .map(|summary| SessionRow {
                id: summary.id.clone(),
                title: summary
                    .first_prompt
                    .as_deref()
                    .map(|prompt| one(&text::one_line(prompt))),
                workspace: summary.workspace.as_deref().map(one),
                state: SessionState::of(summary),
                answer: summary.waiting && !summary.stopped,
                selected: current == Some(summary.id.as_str()),
            })
            .collect(),
        new_session: !answers.is_empty(),
        workspaces: if workspaces.len() > 1 {
            workspaces.iter().map(|name| one(name)).collect()
        } else {
            Vec::new()
        },
        problem: problem.cloned(),
    }
}

impl Summary {
    /// The session's row as its live view says it, for a session the phone holds: its status,
    /// whether a question waits in it, whether it was closed, and its first prompt where the
    /// list has none.
    pub fn follow(&mut self, view: &View<'_>) {
        // A view that ended keeps its last status, which the host's list has since replaced.
        if view.ended.is_none() {
            self.status = view.status;
        }
        // An ended view keeps its last question, which nothing waits on any more.
        // A stopped session offers no answer, so none waits in it.
        self.waiting = view.ended.is_none() && view.stopped.is_none() && view.pending.is_some();
        self.stopped = view.ended.is_none() && view.stopped.is_some();
        // Only a close ends the session; a view lost any other way leaves the host's list to say.
        self.ended = self.ended || view.ended == Some(EndReason::Detached);
        if self.first_prompt.is_none() {
            self.first_prompt = first_prompt_in(view);
        }
    }
}

/// Where the phone's link to its host is, as the connection screen reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Link {
    NotPaired,
    Background,
    Connecting,
    Connected,
    /// It waits to try again, and whether refusals have gone on past the bound.
    Waiting {
        past_bound: bool,
    },
    /// The host is not the paired one.
    NotThePairedHost,
    /// The host no longer accepts this phone.
    NoLongerAccepted,
}

/// The connection screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Connection {
    pub link: Link,
    /// Whether Try again is offered.
    pub retry: bool,
    /// Whether pairing is offered.
    pub pair: bool,
    /// Whether the kept sends whose answers never arrived may be discarded: the host may have
    /// restarted or revoked this phone, so it never learns their outcome.
    pub discard: bool,
}

/// The connection screen for `link`, with `kept` the sends kept with no answer and
/// `ended_before_handshake` whether the last attempt was ended by the host before the handshake.
///
/// A host that holds no phone and has no pairing open ends every connection before the
/// handshake, so the phone never sees its key and cannot tell a host that was restarted with a new
/// key, or that no longer holds this phone, from one that is off. A link that waits or is trying
/// again on such an end offers to pair again, which asks before it replaces the pairing, and to discard the sends that
/// will never be answered, as it does once the host is known to differ or to refuse this phone.
/// A host whose handshake completed is told apart by the link itself, so this changes nothing
/// there.
pub fn connection(link: Link, kept: usize, ended_before_handshake: bool) -> Connection {
    let early = ended_before_handshake && matches!(link, Link::Waiting { .. } | Link::Connecting);
    let lost = early
        || matches!(
            link,
            Link::Waiting { past_bound: true } | Link::NotThePairedHost | Link::NoLongerAccepted
        );
    Connection {
        link,
        retry: matches!(
            link,
            Link::Waiting { .. } | Link::NotThePairedHost | Link::NoLongerAccepted
        ),
        pair: early
            || matches!(
                link,
                Link::NotPaired | Link::NotThePairedHost | Link::NoLongerAccepted
            ),
        discard: lost && kept > 0,
    }
}
