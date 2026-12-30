// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! Each screen's state as the platform sees it, converted from the presenter's own. Each value is
//! a copy of the presenter's, with nothing added or decided here: text crosses as the segments the
//! presenter marked, and each state as the value the app says in its own words.

#![expect(
    clippy::needless_pass_by_value,
    reason = "UniFFI passes each argument of an exported function across the boundary as an owned value"
)]

use bravebot_session_client as core;
use bravebot_session_presenter::{cards, local, questions, rows, screens, stopped, text};
use local::PromptAnswer as Drafted;

use super::{EndReason, LinkState, RowKind, Status};

/// A run of text: as it is, or a mark that stands for one character, which the platform draws in
/// a style content cannot take.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Segment {
    pub text: String,
    pub escaped: bool,
}

pub(super) fn runs(segments: Vec<text::Segment>) -> Vec<Segment> {
    segments
        .into_iter()
        .map(|segment| Segment {
            text: segment.text,
            escaped: segment.escaped,
        })
        .collect()
}

fn each(lines: Vec<Vec<text::Segment>>) -> Vec<Vec<Segment>> {
    lines.into_iter().map(runs).collect()
}

fn maybe(segments: Option<Vec<text::Segment>>) -> Option<Vec<Segment>> {
    segments.map(runs)
}

/// Which way a label's integrity points.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum Integrity {
    Trusted,
    Untrusted,
}

/// Which way a label's confidentiality points.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum Confidentiality {
    Public,
    Private,
}

/// A label's two axes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct LabelAxes {
    pub integrity: Integrity,
    pub confidentiality: Confidentiality,
}

impl From<questions::LabelAxes> for LabelAxes {
    fn from(axes: questions::LabelAxes) -> Self {
        Self {
            integrity: match axes.integrity {
                questions::Integrity::Trusted => Integrity::Trusted,
                questions::Integrity::Untrusted => Integrity::Untrusted,
            },
            confidentiality: match axes.confidentiality {
                questions::Confidentiality::Public => Confidentiality::Public,
                questions::Confidentiality::Private => Confidentiality::Private,
            },
        }
    }
}

/// What reaches released content.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum Reach {
    NotThePlanner,
    NoModel,
}

/// The kind of question a row or a card is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum AskedKind {
    Write,
    Run,
    Fetch,
    Ask,
    Other,
}

impl From<screens::AskedKind> for AskedKind {
    fn from(kind: screens::AskedKind) -> Self {
        match kind {
            screens::AskedKind::Write => Self::Write,
            screens::AskedKind::Run => Self::Run,
            screens::AskedKind::Fetch => Self::Fetch,
            screens::AskedKind::Ask => Self::Ask,
            screens::AskedKind::Other => Self::Other,
        }
    }
}

/// Where a question a row summarises stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ApprovalState {
    Waiting,
    Approved,
    Rejected,
    Answered,
    Resolved,
}

/// Where a call stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum CallState {
    Running,
    Unfinished,
    Done,
    Failed,
}

/// A call the turn made.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ScreenCall {
    pub verb: Vec<Segment>,
    pub target: Vec<Segment>,
    pub note: Option<Vec<Segment>>,
    pub why: Option<Vec<Segment>>,
    pub untrusted: bool,
    pub state: CallState,
}

impl From<screens::Call> for ScreenCall {
    fn from(call: screens::Call) -> Self {
        Self {
            verb: runs(call.verb),
            target: runs(call.target),
            note: maybe(call.note),
            why: maybe(call.why),
            untrusted: call.untrusted,
            state: match call.state {
                screens::CallState::Running => CallState::Running,
                screens::CallState::Unfinished => CallState::Unfinished,
                screens::CallState::Done => CallState::Done,
                screens::CallState::Failed => CallState::Failed,
            },
        }
    }
}

/// What started a turn.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum PromptShown {
    Said {
        text: Vec<Segment>,
        address: Option<Vec<Segment>>,
    },
    Attached {
        path: Vec<Segment>,
    },
    Watch {
        number: u64,
        path: Vec<Segment>,
    },
    Consolidation,
    Vetted {
        reference: Vec<Segment>,
    },
    Message {
        heading: Vec<Segment>,
        label: Vec<Segment>,
        text: Option<Vec<Segment>>,
        kept: Option<Vec<Segment>>,
    },
}

/// What a row shows.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum ScreenRowBody {
    Prompt {
        prompt: PromptShown,
    },
    Narration {
        text: Vec<Segment>,
    },
    Quarantined {
        label: Vec<Segment>,
        axes: LabelAxes,
        origin: Vec<Segment>,
        reach: Reach,
        preview: Vec<Vec<Segment>>,
        lines: u64,
    },
    Approval {
        kind: AskedKind,
        detail: Option<Vec<Segment>>,
        state: ApprovalState,
    },
    Reply {
        text: Vec<Segment>,
    },
    /// Not `message`, which a generated class may hold already.
    Failed {
        cancelled: bool,
        sentence: Option<Vec<Segment>>,
        account: Option<Vec<Segment>>,
        account_command: Option<Vec<Segment>>,
    },
    Activity {
        call: ScreenCall,
    },
    Withheld,
    /// A payload this client cannot read, by the kind of row it is.
    Unreadable {
        kind: RowKind,
    },
}

/// One row of the transcript, by its stable id.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ScreenRow {
    pub id: u64,
    pub turn: u64,
    pub body: ScreenRowBody,
}

impl From<screens::RowModel> for ScreenRow {
    fn from(row: screens::RowModel) -> Self {
        let body = match row.body {
            screens::RowBody::Prompt(prompt) => ScreenRowBody::Prompt {
                prompt: match prompt {
                    screens::PromptModel::Said { text, address } => PromptShown::Said {
                        text: runs(text),
                        address: maybe(address),
                    },
                    screens::PromptModel::Attached { path } => {
                        PromptShown::Attached { path: runs(path) }
                    }
                    screens::PromptModel::Watch { number, path } => PromptShown::Watch {
                        number,
                        path: runs(path),
                    },
                    screens::PromptModel::Consolidation => PromptShown::Consolidation,
                    screens::PromptModel::Vetted { reference } => PromptShown::Vetted {
                        reference: runs(reference),
                    },
                    screens::PromptModel::Message {
                        heading,
                        label,
                        text,
                        kept,
                    } => PromptShown::Message {
                        heading: runs(heading),
                        label: runs(label),
                        text: maybe(text),
                        kept: maybe(kept),
                    },
                },
            },
            screens::RowBody::Narration { text } => ScreenRowBody::Narration { text: runs(text) },
            screens::RowBody::Quarantined {
                label,
                axes,
                origin,
                reach,
                preview,
                lines,
            } => ScreenRowBody::Quarantined {
                label: runs(label),
                axes: axes.into(),
                origin: runs(origin),
                reach: match reach {
                    rows::Reach::NotThePlanner => Reach::NotThePlanner,
                    rows::Reach::NoModel => Reach::NoModel,
                },
                preview: each(preview),
                lines,
            },
            screens::RowBody::Approval {
                kind,
                detail,
                state,
            } => ScreenRowBody::Approval {
                kind: kind.into(),
                detail: maybe(detail),
                state: match state {
                    screens::ApprovalState::Waiting => ApprovalState::Waiting,
                    screens::ApprovalState::Approved => ApprovalState::Approved,
                    screens::ApprovalState::Rejected => ApprovalState::Rejected,
                    screens::ApprovalState::Answered => ApprovalState::Answered,
                    screens::ApprovalState::Resolved => ApprovalState::Resolved,
                },
            },
            screens::RowBody::Reply { text } => ScreenRowBody::Reply { text: runs(text) },
            screens::RowBody::Error {
                cancelled,
                message,
                account,
                account_command,
            } => ScreenRowBody::Failed {
                cancelled,
                sentence: maybe(message),
                account: maybe(account),
                account_command: maybe(account_command),
            },
            screens::RowBody::Activity(call) => ScreenRowBody::Activity { call: call.into() },
            screens::RowBody::Withheld => ScreenRowBody::Withheld,
            screens::RowBody::Unreadable { kind } => {
                ScreenRowBody::Unreadable { kind: kind.into() }
            }
        };
        Self {
            id: row.id,
            turn: row.turn,
            body,
        }
    }
}

/// A change to the transcript the platform applies, in order, to the rows it holds.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum RowChange {
    Inserted { at: u64, row: ScreenRow },
    Replaced { at: u64, row: ScreenRow },
    Removed { at: u64 },
}

fn index(at: usize) -> u64 {
    u64::try_from(at).unwrap_or(u64::MAX)
}

impl From<screens::RowChange> for RowChange {
    fn from(change: screens::RowChange) -> Self {
        match change {
            screens::RowChange::Inserted { at, row } => Self::Inserted {
                at: index(at),
                row: row.into(),
            },
            screens::RowChange::Replaced { at, row } => Self::Replaced {
                at: index(at),
                row: row.into(),
            },
            screens::RowChange::Removed { at } => Self::Removed { at: index(at) },
        }
    }
}

/// What a write does to the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum Intent {
    Create,
    Overwrite,
    Edit,
    Remove,
}

/// One line of a write's diff.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum ChangeLine {
    Kept { text: Vec<Segment> },
    Added { text: Vec<Segment> },
    Removed { text: Vec<Segment> },
    Elided { lines: u64 },
}

/// An isolated reader's remark on a write.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct RemarkCard {
    pub preview: Vec<Vec<Segment>>,
    pub lines: u64,
    pub label: Vec<Segment>,
    pub axes: LabelAxes,
}

/// A write to a file.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is a field of the write that the card draws on its own"
)]
pub struct WriteCard {
    pub intent: Intent,
    pub path: Vec<Segment>,
    pub existing: bool,
    pub added: u64,
    pub removed: u64,
    pub exact: bool,
    pub changes: Vec<ChangeLine>,
    pub credentials: Vec<Vec<Segment>>,
    pub line_endings: Option<Vec<Segment>>,
    pub written_since_checkout: bool,
    pub remark: Option<RemarkCard>,
    pub untrusted: bool,
    pub hidden: u64,
    pub hidden_note: Option<Vec<Segment>>,
}

impl From<cards::WriteCard> for WriteCard {
    fn from(card: cards::WriteCard) -> Self {
        Self {
            intent: match card.intent {
                questions::Intent::Create => Intent::Create,
                questions::Intent::Overwrite => Intent::Overwrite,
                questions::Intent::Edit => Intent::Edit,
                questions::Intent::Remove => Intent::Remove,
            },
            path: runs(card.path),
            existing: card.existing,
            added: card.added,
            removed: card.removed,
            exact: card.exact,
            changes: card
                .changes
                .into_iter()
                .map(|change| match change {
                    cards::ChangeLine::Kept(text) => ChangeLine::Kept { text: runs(text) },
                    cards::ChangeLine::Added(text) => ChangeLine::Added { text: runs(text) },
                    cards::ChangeLine::Removed(text) => ChangeLine::Removed { text: runs(text) },
                    cards::ChangeLine::Elided(lines) => ChangeLine::Elided { lines },
                })
                .collect(),
            credentials: each(card.credentials),
            line_endings: maybe(card.line_endings),
            written_since_checkout: card.written_since_checkout,
            remark: card.remark.map(|remark| RemarkCard {
                preview: each(remark.preview),
                lines: remark.lines,
                label: runs(remark.label),
                axes: remark.axes.into(),
            }),
            untrusted: card.untrusted,
            hidden: card.hidden,
            hidden_note: maybe(card.hidden_note),
        }
    }
}

/// One step of a command line.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct StageCard {
    pub display: Vec<Segment>,
    pub program: Vec<Segment>,
    pub runs: Vec<Segment>,
}

/// What a command reaches that nothing holds.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AmbientCard {
    pub authority: Vec<Segment>,
    pub named: Vec<Segment>,
}

fn ambient(ambient: Vec<cards::AmbientCard>) -> Vec<AmbientCard> {
    ambient
        .into_iter()
        .map(|spent| AmbientCard {
            authority: runs(spent.authority),
            named: runs(spent.named),
        })
        .collect()
}

/// What confines a command, or the sentence saying nothing does.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum RunConfinement {
    Confined {
        heading: Vec<Segment>,
        directories: Vec<Vec<Segment>>,
        sentences: Vec<Vec<Segment>>,
    },
    NotConfined {
        sentence: Vec<Segment>,
    },
}

/// A command line.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct RunCard {
    pub summary: Vec<Segment>,
    pub line: Vec<Segment>,
    pub plan: Option<Vec<Segment>>,
    pub stages: Vec<StageCard>,
    pub directory: Vec<Segment>,
    pub writes: Vec<Vec<Segment>>,
    pub protected: bool,
    pub stdin: Option<Vec<Segment>>,
    pub releases_private: bool,
    pub private_value: bool,
    pub requested_scopes: Vec<Vec<Segment>>,
    pub ambient: Vec<AmbientCard>,
    pub confinement: RunConfinement,
    pub unconfined: Option<Vec<Segment>>,
}

impl From<cards::RunCard> for RunCard {
    fn from(card: cards::RunCard) -> Self {
        Self {
            summary: runs(card.summary),
            line: runs(card.line),
            plan: maybe(card.plan),
            stages: card
                .stages
                .into_iter()
                .map(|stage| StageCard {
                    display: runs(stage.display),
                    program: runs(stage.program),
                    runs: runs(stage.runs),
                })
                .collect(),
            directory: runs(card.directory),
            writes: each(card.writes),
            protected: card.protected,
            stdin: maybe(card.stdin),
            releases_private: card.releases_private,
            private_value: card.private_value,
            requested_scopes: each(card.requested_scopes),
            ambient: ambient(card.ambient),
            confinement: match card.confinement {
                Ok(confined) => RunConfinement::Confined {
                    heading: runs(confined.heading),
                    directories: each(confined.directories),
                    sentences: each(confined.sentences),
                },
                Err(sentence) => RunConfinement::NotConfined {
                    sentence: runs(sentence),
                },
            },
            unconfined: maybe(card.unconfined),
        }
    }
}

/// An address to fetch.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FetchCard {
    pub summary: Vec<Segment>,
    pub host: Vec<Segment>,
    pub url: Vec<Segment>,
    pub redirected_from: Option<Vec<Segment>>,
    pub ambient: Vec<AmbientCard>,
    pub may_session: bool,
    pub private_value: bool,
}

/// One choice of the agent's question.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ChoiceCard {
    pub index: u64,
    pub label: Vec<Segment>,
    pub detail: Option<Vec<Segment>>,
}

/// The person's answer so far to one of the agent's questions.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum PromptAnswer {
    Unanswered,
    Chosen { indices: Vec<u64> },
    Typed { text: String },
}

/// One of the agent's questions.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PromptCard {
    pub header: Vec<Segment>,
    pub question: Vec<Segment>,
    pub multiple: bool,
    pub place: Option<Vec<Segment>>,
    pub last: bool,
    pub choices: Vec<ChoiceCard>,
    pub answer: PromptAnswer,
}

/// The question a session opens with.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct TrustCard {
    pub directory: Vec<Segment>,
    pub keeping: Option<Vec<Segment>>,
    pub confined_lines: Option<Vec<Segment>>,
}

/// Why a card offers no answer here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum NotHereReason {
    Unreadable,
    TrustUnreadable,
    NotThisDevice,
    OnTheComputer,
}

/// What a person can do about a card that offers no answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum WayOut {
    CancelTheTurn,
    NewSession,
    AnotherDevice,
}

/// What the pairing screen says, other than the values it draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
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
    WorkspaceLabel,
    WorkspaceHint,
    LocalNetworkDenied,
    KeyUnavailable,
    Failed,
    ReplaceQuestion,
    ReplaceConfirm,
    ReplaceCancel,
}

/// What a card shows.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum CardBody {
    Trust {
        card: TrustCard,
    },
    Write {
        card: WriteCard,
    },
    Run {
        card: RunCard,
    },
    Fetch {
        card: FetchCard,
    },
    Ask {
        prompts: Vec<PromptCard>,
        /// Some question has an answer, so the answers may be sent.
        answered: bool,
    },
    NotHere {
        kind: AskedKind,
        why: NotHereReason,
        way_out: WayOut,
    },
}

/// A card's answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is a separate fact about the card's answers that the platform draws"
)]
pub struct CardAnswers {
    pub offered: bool,
    pub enabled: bool,
    pub after_reading: bool,
    pub yes_enabled: bool,
}

/// The card above the composer.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ScreenCard {
    pub row: Option<u64>,
    pub request: Option<u64>,
    pub body: CardBody,
    pub answers: CardAnswers,
}

impl From<screens::Card> for ScreenCard {
    fn from(card: screens::Card) -> Self {
        let body = match card.body {
            screens::CardBody::Trust(trust) => CardBody::Trust {
                card: TrustCard {
                    directory: runs(trust.directory),
                    keeping: maybe(trust.keeping),
                    confined_lines: maybe(trust.confined_lines),
                },
            },
            screens::CardBody::Write(write) => CardBody::Write {
                card: (*write).into(),
            },
            screens::CardBody::Run(run) => CardBody::Run {
                card: (*run).into(),
            },
            screens::CardBody::Fetch(fetch) => CardBody::Fetch {
                card: FetchCard {
                    summary: runs(fetch.summary),
                    host: runs(fetch.host),
                    url: runs(fetch.url),
                    redirected_from: maybe(fetch.redirected_from),
                    ambient: ambient(fetch.ambient),
                    may_session: fetch.may_session,
                    private_value: fetch.private_value,
                },
            },
            screens::CardBody::Ask(ask) => CardBody::Ask {
                prompts: ask
                    .prompts
                    .into_iter()
                    .map(|prompt| PromptCard {
                        header: runs(prompt.header),
                        question: runs(prompt.question),
                        multiple: prompt.multiple,
                        place: maybe(prompt.place),
                        last: prompt.last,
                        choices: prompt
                            .choices
                            .into_iter()
                            .map(|choice| ChoiceCard {
                                index: choice.index,
                                label: runs(choice.label),
                                detail: maybe(choice.detail),
                            })
                            .collect(),
                        answer: match prompt.answer {
                            Drafted::None => PromptAnswer::Unanswered,
                            Drafted::Chosen(indices) => PromptAnswer::Chosen { indices },
                            Drafted::Typed(text) => PromptAnswer::Typed { text },
                        },
                    })
                    .collect(),
                answered: ask.answered,
            },
            screens::CardBody::NotHere { kind, why, way_out } => CardBody::NotHere {
                kind: kind.into(),
                why: match why {
                    screens::NotHere::Unreadable => NotHereReason::Unreadable,
                    screens::NotHere::TrustUnreadable => NotHereReason::TrustUnreadable,
                    screens::NotHere::NotThisDevice => NotHereReason::NotThisDevice,
                    screens::NotHere::OnTheComputer => NotHereReason::OnTheComputer,
                },
                way_out: match way_out {
                    screens::WayOut::CancelTheTurn => WayOut::CancelTheTurn,
                    screens::WayOut::NewSession => WayOut::NewSession,
                    screens::WayOut::AnotherDevice => WayOut::AnotherDevice,
                },
            },
        };
        Self {
            row: card.row,
            request: card.request,
            body,
            answers: CardAnswers {
                offered: card.answers.offered,
                enabled: card.answers.enabled,
                after_reading: card.answers.after_reading,
                yes_enabled: card.answers.yes_enabled,
            },
        }
    }
}

/// Why the person's last action did not do what they asked.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum Problem {
    NotWaiting,
    TurnRunning,
    /// The host's own code for its refusal, as text a person may read: a mark stands for each
    /// character that could hide or reorder it.
    Refused {
        code: Vec<Segment>,
    },
    /// Why the client would not send, which names a kind of question the host sent, drawn the same
    /// way.
    NotSent {
        detail: Vec<Segment>,
    },
    NothingStopped,
    /// The host stopped this phone for a session, which the person ends on the computer by
    /// naming it.
    Stopped {
        session: Vec<Segment>,
    },
    /// A grant for one turn keeps this phone out of the session until it closes.
    KeptOut,
    /// The host would not start a session that reaches past what was approved for this phone.
    PastCeilingAtStart,
    Failed,
}

impl From<local::Problem> for Problem {
    fn from(problem: local::Problem) -> Self {
        match problem {
            local::Problem::NotWaiting => Self::NotWaiting,
            local::Problem::TurnRunning => Self::TurnRunning,
            local::Problem::Refused { code } => Self::Refused { code: runs(code) },
            local::Problem::NotSent { detail } => Self::NotSent {
                detail: runs(detail),
            },
            local::Problem::NothingStopped => Self::NothingStopped,
            local::Problem::Stopped { session } => Self::Stopped {
                session: runs(session),
            },
            local::Problem::KeptOut => Self::KeptOut,
            local::Problem::PastCeilingAtStart => Self::PastCeilingAtStart,
            local::Problem::Failed => Self::Failed,
        }
    }
}

/// The round control at the composer's corner.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ComposerControl {
    Send,
    Cancel,
    NotOffered,
}

/// What the line above the composer says.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum ComposerNote {
    Ended { reason: EndReason },
    AnswerTrust,
    TrustOnTheComputer,
    WatchOnly,
    Stopped,
    Problem { problem: Problem },
}

/// The composer and the line above it.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ComposerScreen {
    pub control: ComposerControl,
    pub editable: bool,
    pub can_send: bool,
    pub note: Option<ComposerNote>,
}

impl From<screens::EndReason> for EndReason {
    fn from(reason: screens::EndReason) -> Self {
        match reason {
            screens::EndReason::Detached => Self::Detached,
            screens::EndReason::ConnectionLost => Self::ConnectionLost,
            screens::EndReason::SequenceGap => Self::SequenceGap,
            screens::EndReason::ProtocolError => Self::ProtocolError,
        }
    }
}

impl From<screens::Composer> for ComposerScreen {
    fn from(composer: screens::Composer) -> Self {
        Self {
            control: match composer.control {
                screens::Control::Send => ComposerControl::Send,
                screens::Control::Cancel => ComposerControl::Cancel,
                screens::Control::NotOffered => ComposerControl::NotOffered,
            },
            editable: composer.editable,
            can_send: composer.can_send,
            note: composer.note.map(|note| match note {
                screens::Note::Ended(reason) => ComposerNote::Ended {
                    reason: reason.into(),
                },
                screens::Note::AnswerTrust => ComposerNote::AnswerTrust,
                screens::Note::TrustOnTheComputer => ComposerNote::TrustOnTheComputer,
                screens::Note::WatchOnly => ComposerNote::WatchOnly,
                screens::Note::Stopped => ComposerNote::Stopped,
                screens::Note::Problem(problem) => ComposerNote::Problem {
                    problem: problem.into(),
                },
            }),
        }
    }
}

/// The chat screen, apart from its rows, which reach the platform as changes.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is a separate fact of the screen that the platform draws on its own"
)]
pub struct ChatScreen {
    pub title: Option<Vec<Segment>>,
    pub workspace: Option<Vec<Segment>>,
    pub omitted: u64,
    pub empty: bool,
    pub suggestions: bool,
    pub working: bool,
    pub card: Option<ScreenCard>,
    pub composer: ComposerScreen,
    pub close: bool,
    pub actor: Option<Vec<Segment>>,
    pub calls: Vec<ScreenCall>,
    pub fresh: bool,
    /// The host stopped this phone for the session.
    pub stopped: Option<StoppedScreen>,
}

/// What went past what the person approved for this phone, as the stop says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum Went {
    ProjectDirectory,
    OpenDirectories,
    TrustedPaths,
    DistrustedPaths,
    UndecidedPaths,
    Programs,
    ExposedFiles,
    McpServers,
    References,
    SkillDirectories,
    Checkouts,
    LanguageServers,
    StandingAnswers,
    AllowRules,
    AskRules,
    DenyRules,
    SandboxMode,
    PermissionMode,
    ReadsOutsideTheWorkspace,
    AutomaticVetting,
    ConfinedLines,
    Unknown,
}

impl From<stopped::Went> for Went {
    fn from(went: stopped::Went) -> Self {
        match went {
            stopped::Went::ProjectDirectory => Self::ProjectDirectory,
            stopped::Went::OpenDirectories => Self::OpenDirectories,
            stopped::Went::TrustedPaths => Self::TrustedPaths,
            stopped::Went::DistrustedPaths => Self::DistrustedPaths,
            stopped::Went::UndecidedPaths => Self::UndecidedPaths,
            stopped::Went::Programs => Self::Programs,
            stopped::Went::ExposedFiles => Self::ExposedFiles,
            stopped::Went::McpServers => Self::McpServers,
            stopped::Went::References => Self::References,
            stopped::Went::SkillDirectories => Self::SkillDirectories,
            stopped::Went::Checkouts => Self::Checkouts,
            stopped::Went::LanguageServers => Self::LanguageServers,
            stopped::Went::StandingAnswers => Self::StandingAnswers,
            stopped::Went::AllowRules => Self::AllowRules,
            stopped::Went::AskRules => Self::AskRules,
            stopped::Went::DenyRules => Self::DenyRules,
            stopped::Went::SandboxMode => Self::SandboxMode,
            stopped::Went::PermissionMode => Self::PermissionMode,
            stopped::Went::ReadsOutsideTheWorkspace => Self::ReadsOutsideTheWorkspace,
            stopped::Went::AutomaticVetting => Self::AutomaticVetting,
            stopped::Went::ConfinedLines => Self::ConfinedLines,
            stopped::Went::Unknown => Self::Unknown,
        }
    }
}

/// A session the host stopped this phone for.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct StoppedScreen {
    /// What went past, each once, never empty.
    pub went: Vec<Went>,
    /// The session's id, as the person types it on the computer.
    pub session: Option<Vec<Segment>>,
}

impl From<stopped::Stopped> for StoppedScreen {
    fn from(stopped: stopped::Stopped) -> Self {
        Self {
            went: stopped.went.into_iter().map(Went::from).collect(),
            session: stopped.session.map(runs),
        }
    }
}

/// `chat` as the platform sees it, and its rows.
pub(crate) fn chat_screen(chat: screens::Chat) -> (ChatScreen, Vec<screens::RowModel>) {
    (
        ChatScreen {
            title: maybe(chat.title),
            workspace: maybe(chat.workspace),
            omitted: chat.omitted,
            empty: chat.empty,
            suggestions: chat.suggestions,
            working: chat.working,
            card: chat.card.map(ScreenCard::from),
            composer: chat.composer.into(),
            close: chat.close,
            actor: maybe(chat.actor),
            calls: chat.calls.into_iter().map(ScreenCall::from).collect(),
            fresh: chat.fresh,
            stopped: chat.stopped.map(StoppedScreen::from),
        },
        chat.rows,
    )
}

/// A session as the sessions list gives it.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SessionSummary {
    pub id: String,
    pub first_prompt: Option<String>,
    pub workspace: Option<String>,
    pub status: Status,
    pub waiting: bool,
    pub ended: bool,
    pub stopped: bool,
}

fn view_status(status: Status) -> core::Status {
    match status {
        Status::AwaitingTrust => core::Status::AwaitingTrust,
        Status::Idle => core::Status::Idle,
        Status::Running => core::Status::Running,
        Status::Waiting => core::Status::Waiting,
        Status::Completed => core::Status::Completed,
        Status::Failed => core::Status::Failed,
        Status::Cancelled => core::Status::Cancelled,
        Status::Detached => core::Status::Detached,
    }
}

fn summaries(list: Vec<SessionSummary>) -> Vec<screens::Summary> {
    list.into_iter()
        .map(|summary| screens::Summary {
            id: summary.id,
            first_prompt: summary.first_prompt,
            workspace: summary.workspace,
            status: view_status(summary.status),
            waiting: summary.waiting,
            ended: summary.ended,
            stopped: summary.stopped,
        })
        .collect()
}

/// Where asking for the sessions list stands.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum Listing {
    Asking,
    NotKept,
    Listed { sessions: Vec<SessionSummary> },
    Failed { last: Option<Vec<SessionSummary>> },
}

/// What the sessions list says above its rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ListStatus {
    Asking,
    NotKept,
    Empty,
    Listed,
    Failed,
    Stale,
}

/// A session's state, as the list says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SessionState {
    NeedsSetup,
    Ready,
    Working,
    NeedsYourAnswer,
    Done,
    Failed,
    Cancelled,
    Closed,
    /// The host stopped this phone for the session.
    Stopped,
}

/// One session in the list.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SessionRow {
    /// The host's name for the session, to pick it by. It is not drawn: the title is.
    pub id: String,
    pub title: Option<Vec<Segment>>,
    pub workspace: Option<Vec<Segment>>,
    pub state: SessionState,
    pub answer: bool,
    pub selected: bool,
}

/// The sessions list.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SessionsScreen {
    pub status: ListStatus,
    pub rows: Vec<SessionRow>,
    pub new_session: bool,
    pub workspaces: Vec<Vec<Segment>>,
    pub problem: Option<Problem>,
}

/// The sessions list, with `current` the session on screen and `answers` the kinds the connection
/// may answer, for the apps' screenshot tests. It says no problem: the drawer's own problem, a
/// session that could not be opened, comes from a `SessionsPresenter`.
#[uniffi::export]
pub fn sessions_screen(
    listing: Listing,
    current: Option<String>,
    workspaces: Vec<String>,
    answers: Vec<String>,
) -> SessionsScreen {
    let listing = match listing {
        Listing::Asking => screens::Listing::Asking,
        Listing::NotKept => screens::Listing::NotKept,
        Listing::Listed { sessions } => screens::Listing::Listed(summaries(sessions)),
        Listing::Failed { last } => screens::Listing::Failed(last.map(summaries)),
    };
    sessions_of(screens::sessions(
        &listing,
        current.as_deref(),
        None,
        &workspaces,
        &answers,
    ))
}

/// `screen` as the platform sees it.
pub(crate) fn sessions_of(screen: screens::Sessions) -> SessionsScreen {
    SessionsScreen {
        status: match screen.status {
            screens::ListStatus::Asking => ListStatus::Asking,
            screens::ListStatus::NotKept => ListStatus::NotKept,
            screens::ListStatus::Empty => ListStatus::Empty,
            screens::ListStatus::Listed => ListStatus::Listed,
            screens::ListStatus::Failed => ListStatus::Failed,
            screens::ListStatus::Stale => ListStatus::Stale,
        },
        rows: screen
            .rows
            .into_iter()
            .map(|row| SessionRow {
                id: row.id,
                title: maybe(row.title),
                workspace: maybe(row.workspace),
                state: match row.state {
                    screens::SessionState::NeedsSetup => SessionState::NeedsSetup,
                    screens::SessionState::Ready => SessionState::Ready,
                    screens::SessionState::Working => SessionState::Working,
                    screens::SessionState::NeedsYourAnswer => SessionState::NeedsYourAnswer,
                    screens::SessionState::Done => SessionState::Done,
                    screens::SessionState::Failed => SessionState::Failed,
                    screens::SessionState::Cancelled => SessionState::Cancelled,
                    screens::SessionState::Closed => SessionState::Closed,
                    screens::SessionState::Stopped => SessionState::Stopped,
                },
                answer: row.answer,
                selected: row.selected,
            })
            .collect(),
        new_session: screen.new_session,
        workspaces: each(screen.workspaces),
        problem: screen.problem.map(Problem::from),
    }
}

/// The connection screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct ConnectionScreen {
    pub link: LinkState,
    pub retry: bool,
    pub pair: bool,
    pub discard: bool,
}

/// The connection screen for `link`, with `kept` the sends kept with no answer and
/// `ended_before_handshake` whether the host ended the last attempt before the handshake.
#[uniffi::export]
pub fn connection_screen(
    link: LinkState,
    kept: u64,
    ended_before_handshake: bool,
) -> ConnectionScreen {
    let read = super::messages::link_of(link);
    let screen = screens::connection(
        read,
        usize::try_from(kept).unwrap_or(usize::MAX),
        ended_before_handshake,
    );
    ConnectionScreen {
        link,
        retry: screen.retry,
        pair: screen.pair,
        discard: screen.discard,
    }
}

/// The chat screen in one state its card and its composer can be in, for a screenshot test.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ChatFixture {
    pub name: String,
    pub screen: ChatScreen,
    pub rows: Vec<ScreenRow>,
}

/// The chat screen in each state its card and its composer can be in, worked out from views made
/// up for the purpose, which hold synthetic text only and reach no host.
#[uniffi::export]
pub fn chat_fixtures() -> Vec<ChatFixture> {
    bravebot_session_presenter::fixtures::fixtures()
        .into_iter()
        .map(|fixture| {
            let (screen, rows) = chat_screen(fixture.chat);
            ChatFixture {
                name: fixture.name.to_owned(),
                screen,
                rows: rows.into_iter().map(ScreenRow::from).collect(),
            }
        })
        .collect()
}
