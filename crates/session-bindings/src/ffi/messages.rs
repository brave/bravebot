// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! The messages that say each state, as the platform sees them: the id of a message of the phone's
//! catalog and the values for its holes, as the presenter names them (`messages` of the session
//! presenter). Nothing is chosen here: each function gives the state to the presenter's own
//! function and converts what it returns, so an app draws its words from the resources written from
//! the catalogs and holds none of its own.

use bravebot_session_presenter::{local, messages as said, questions, rows, screens, text};

use super::screens::{
    ApprovalState, AskedKind, CallState, ComposerControl, ComposerNote, Intent, ListStatus,
    NotHereReason, Problem, Reach, Segment, SessionState, WayOut, runs,
};
use super::{EndReason, LinkState, NotAccepted, RowKind};

/// What fills a hole of a message.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum Fill {
    /// A number. A message that counts selects on it, and the app passes it as an `Int`.
    Count { value: u64 },
    /// Words from the agent or from outside, as the segments the presenter marked.
    Runs { segments: Vec<Segment> },
}

/// A message of the phone's catalog: its id, which names the string resource `phone_` followed by
/// the id with its dashes made underscores, and the values for its holes in the order the catalog
/// first reads them.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Message {
    pub id: String,
    pub fills: Vec<Fill>,
}

impl From<said::Message> for Message {
    fn from(message: said::Message) -> Self {
        Self {
            id: message.spec.id.to_owned(),
            fills: message
                .fills
                .into_iter()
                .map(|fill| match fill {
                    said::Fill::Count(value) => Fill::Count { value },
                    said::Fill::Runs(segments) => Fill::Runs {
                        segments: runs(segments),
                    },
                })
                .collect(),
        }
    }
}

fn segments(runs: Vec<Segment>) -> Vec<text::Segment> {
    runs.into_iter()
        .map(|segment| text::Segment {
            text: segment.text,
            escaped: segment.escaped,
        })
        .collect()
}

/// Gives a platform enum the presenter's own, variant for variant, so a variant either side adds
/// without the other does not compile.
macro_rules! reverse {
    ($ours:ident => $theirs:path { $($variant:ident),* $(,)? }) => {
        impl From<$ours> for $theirs {
            fn from(value: $ours) -> Self {
                match value {
                    $($ours::$variant => <$theirs>::$variant),*
                }
            }
        }
    };
}

reverse!(EndReason => screens::EndReason { Detached, ConnectionLost, SequenceGap, ProtocolError });
reverse!(ComposerControl => screens::Control { Send, Cancel, NotOffered });
reverse!(AskedKind => screens::AskedKind { Write, Run, Fetch, Ask, Other });
reverse!(ApprovalState => screens::ApprovalState { Waiting, Approved, Rejected, Answered, Resolved });
reverse!(CallState => screens::CallState { Running, Unfinished, Done, Failed });
reverse!(Reach => rows::Reach { NotThePlanner, NoModel });
reverse!(RowKind => bravebot_session_client::RowKind { Prompt, Narration, Quarantined, Approval, Reply, Error, Activity });
reverse!(SessionState => screens::SessionState {
    NeedsSetup, Ready, Working, NeedsYourAnswer, Done, Failed, Cancelled, Closed
});
reverse!(ListStatus => screens::ListStatus { Asking, NotKept, Empty, Listed, Failed, Stale });
reverse!(Intent => questions::Intent { Create, Overwrite, Edit });
reverse!(NotHereReason => screens::NotHere { Unreadable, TrustUnreadable, NotThisDevice, OnTheComputer });
reverse!(WayOut => screens::WayOut { CancelTheTurn, NewSession, AnotherDevice });

impl From<Problem> for local::Problem {
    fn from(problem: Problem) -> Self {
        match problem {
            Problem::NotWaiting => Self::NotWaiting,
            Problem::TurnRunning => Self::TurnRunning,
            Problem::Refused { code } => Self::Refused {
                code: segments(code),
            },
            Problem::NotSent { detail } => Self::NotSent {
                detail: segments(detail),
            },
            Problem::NothingStopped => Self::NothingStopped,
            Problem::Failed => Self::Failed,
        }
    }
}

impl From<ComposerNote> for screens::Note {
    fn from(note: ComposerNote) -> Self {
        match note {
            ComposerNote::Ended { reason } => Self::Ended(reason.into()),
            ComposerNote::AnswerTrust => Self::AnswerTrust,
            ComposerNote::TrustOnTheComputer => Self::TrustOnTheComputer,
            ComposerNote::WatchOnly => Self::WatchOnly,
            ComposerNote::Problem { problem } => Self::Problem(problem.into()),
        }
    }
}

/// Where the link is, as the connection screen reads it.
pub(super) fn link_of(state: LinkState) -> screens::Link {
    match state {
        LinkState::NotPaired => screens::Link::NotPaired,
        LinkState::Background => screens::Link::Background,
        LinkState::Connecting => screens::Link::Connecting,
        LinkState::Connected => screens::Link::Connected,
        LinkState::Waiting { past_bound, .. } => screens::Link::Waiting { past_bound },
        LinkState::NotAccepted {
            reason: NotAccepted::NotThePairedHost,
        } => screens::Link::NotThePairedHost,
        LinkState::NotAccepted {
            reason: NotAccepted::NoLongerAccepted,
        } => screens::Link::NoLongerAccepted,
    }
}

/// The words that stand by themselves on a screen or a card, with no state to choose among.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum Label {
    ComposerLabel,
    ComposerPlaceholder,
    CancelHint,
    NewSession,
    Working,
    ReadyLede,
    Suggestions,
    SuggestSummarise,
    SuggestFindABug,
    Close,
    AnnounceTrust,
    SessionAnswer,
    NotHereTitle,
    NotHereKind,
    Reject,
    Scroll,
    PrivateValue,
    Ambient,
    Lent,
    WritePath,
    WriteEffect,
    LineEndings,
    SinceCheckout,
    Credentials,
    UntrustedHeading,
    UntrustedDetail,
    ApproveWrite,
    QuarantineHeading,
    QuarantineLabel,
    QuarantineOrigin,
    Withheld,
    PromptAutomatic,
    PromptConsolidation,
    FromOutside,
    RunAsWritten,
    RunPlan,
    RunName,
    RunResolvesTo,
    RunNotResolved,
    RunRuns,
    RunDirectory,
    RunWrites,
    RunInput,
    RunPrivateData,
    RunProtected,
    RunNotConfined,
    RunCoversOnce,
    ApproveOnce,
    FetchConnectsTo,
    FetchAddress,
    FetchRedirected,
    FetchCaption,
    ApproveFetch,
    AskHint,
    AskType,
    AskTypeOwn,
    AskDecline,
    AskSend,
    TrustTitle,
    TrustQuestion,
    TrustDirectory,
    TrustNotKept,
    TrustKeptIn,
    TrustKeptExplained,
    TrustYesExplained,
    TrustNoExplained,
    TrustNo,
    TrustYes,
}

macro_rules! labels {
    ($($variant:ident),* $(,)?) => {
        #[cfg(test)]
        impl Label {
            /// Every label, for the tests of the messages.
            pub(crate) const ALL: &'static [Label] = &[$(Label::$variant),*];
        }

        /// Exhaustive over the presenter's labels, so one it adds that this lacks does not compile.
        impl From<said::Label> for Label {
            fn from(label: said::Label) -> Self {
                match label {
                    $(said::Label::$variant => Label::$variant),*
                }
            }
        }

        impl From<Label> for said::Label {
            fn from(label: Label) -> Self {
                match label {
                    $(Label::$variant => said::Label::$variant),*
                }
            }
        }
    };
}

labels!(
    ComposerLabel,
    ComposerPlaceholder,
    CancelHint,
    NewSession,
    Working,
    ReadyLede,
    Suggestions,
    SuggestSummarise,
    SuggestFindABug,
    Close,
    AnnounceTrust,
    SessionAnswer,
    NotHereTitle,
    NotHereKind,
    Reject,
    Scroll,
    PrivateValue,
    Ambient,
    Lent,
    WritePath,
    WriteEffect,
    LineEndings,
    SinceCheckout,
    Credentials,
    UntrustedHeading,
    UntrustedDetail,
    ApproveWrite,
    QuarantineHeading,
    QuarantineLabel,
    QuarantineOrigin,
    Withheld,
    PromptAutomatic,
    PromptConsolidation,
    FromOutside,
    RunAsWritten,
    RunPlan,
    RunName,
    RunResolvesTo,
    RunNotResolved,
    RunRuns,
    RunDirectory,
    RunWrites,
    RunInput,
    RunPrivateData,
    RunProtected,
    RunNotConfined,
    RunCoversOnce,
    ApproveOnce,
    FetchConnectsTo,
    FetchAddress,
    FetchRedirected,
    FetchCaption,
    ApproveFetch,
    AskHint,
    AskType,
    AskTypeOwn,
    AskDecline,
    AskSend,
    TrustTitle,
    TrustQuestion,
    TrustDirectory,
    TrustNotKept,
    TrustKeptIn,
    TrustKeptExplained,
    TrustYesExplained,
    TrustNoExplained,
    TrustNo,
    TrustYes,
);

/// The message of a state, or the words of a label.
#[uniffi::export]
pub fn end_reason_message(reason: EndReason) -> Message {
    screens::EndReason::from(reason).message().into()
}

/// The line above the composer.
#[uniffi::export]
pub fn composer_note_message(note: ComposerNote) -> Message {
    screens::Note::from(note).message().into()
}

/// The line that says why the person's last action did not do what they asked, as the sessions
/// drawer gives it outside any composer.
#[uniffi::export]
pub fn problem_message(problem: Problem) -> Message {
    local::Problem::from(problem).message().into()
}

/// The round control's name, or nothing where none is offered.
#[uniffi::export]
pub fn composer_control_message(control: ComposerControl) -> Option<Message> {
    screens::Control::from(control).message().map(Message::from)
}

#[uniffi::export]
pub fn asked_kind_message(kind: AskedKind) -> Message {
    screens::AskedKind::from(kind).message().into()
}

/// What a screen reader says when a question of this kind arrives.
#[uniffi::export]
pub fn asked_kind_announcement(kind: AskedKind) -> Message {
    screens::AskedKind::from(kind).announcement().into()
}

#[uniffi::export]
pub fn approval_state_message(state: ApprovalState) -> Message {
    screens::ApprovalState::from(state).message().into()
}

#[uniffi::export]
pub fn call_state_message(state: CallState) -> Message {
    screens::CallState::from(state).message().into()
}

#[uniffi::export]
pub fn reach_message(reach: Reach) -> Message {
    rows::Reach::from(reach).message().into()
}

/// What a row says when its payload did not read.
#[uniffi::export]
pub fn unreadable_message(kind: RowKind) -> Message {
    said::unreadable(kind.into()).into()
}

/// What a row says when a call failed, or was cancelled.
#[uniffi::export]
pub fn failure_message(cancelled: bool) -> Message {
    said::failure(cancelled).into()
}

#[uniffi::export]
pub fn session_state_message(state: SessionState) -> Message {
    screens::SessionState::from(state).message().into()
}

/// What the sessions list says above its rows, or nothing where it says none.
#[uniffi::export]
pub fn list_status_message(status: ListStatus) -> Option<Message> {
    screens::ListStatus::from(status)
        .message()
        .map(Message::from)
}

#[uniffi::export]
pub fn link_message(state: LinkState) -> Message {
    link_of(state).message().into()
}

#[uniffi::export]
pub fn not_here_message(reason: NotHereReason) -> Message {
    screens::NotHere::from(reason).message().into()
}

#[uniffi::export]
pub fn way_out_message(way: WayOut) -> Message {
    screens::WayOut::from(way).message().into()
}

#[uniffi::export]
pub fn intent_message(intent: Intent) -> Message {
    questions::Intent::from(intent).message().into()
}

#[uniffi::export]
pub fn label_message(label: Label) -> Message {
    said::Label::from(label).message().into()
}

/// The prompts an empty session offers, in the order they are shown, where the chat screen says
/// suggestions are offered.
#[uniffi::export]
pub fn suggested_prompt_messages() -> Vec<Message> {
    said::suggested_prompts()
        .into_iter()
        .map(Message::from)
        .collect()
}

/// How many rows the view no longer keeps.
#[uniffi::export]
pub fn omitted_message(count: u64) -> Message {
    said::omitted(count).into()
}

/// The empty session's "Ready in" line, with the workspace it works in.
#[uniffi::export]
pub fn ready_in_message(workspace: Vec<Segment>) -> Message {
    said::ready_in(segments(workspace)).into()
}

#[uniffi::export]
pub fn project_message(workspace: Vec<Segment>) -> Message {
    said::project(segments(workspace)).into()
}

#[uniffi::export]
pub fn preview_message(shown: u64, lines: u64) -> Message {
    said::preview(shown, lines).into()
}

#[uniffi::export]
pub fn watch_message(number: u64, path: Vec<Segment>) -> Message {
    said::watch(number, segments(path)).into()
}

#[uniffi::export]
pub fn attached_message(path: Vec<Segment>) -> Message {
    said::attached(segments(path)).into()
}

#[uniffi::export]
pub fn vetted_message(reference: Vec<Segment>) -> Message {
    said::vetted(segments(reference)).into()
}

#[uniffi::export]
pub fn effect_message(existing: bool) -> Message {
    said::effect(existing).into()
}

#[uniffi::export]
pub fn counts_message(added: u64, removed: u64, exact: bool) -> Message {
    said::counts(added, removed, exact).into()
}

#[uniffi::export]
pub fn remark_message(lines: u64) -> Message {
    said::remark(lines).into()
}

#[uniffi::export]
pub fn hidden_message(count: u64) -> Message {
    said::hidden(count).into()
}

#[uniffi::export]
pub fn added_line_message(text: Vec<Segment>) -> Message {
    said::added_line(segments(text)).into()
}

#[uniffi::export]
pub fn removed_line_message(text: Vec<Segment>) -> Message {
    said::removed_line(segments(text)).into()
}

#[uniffi::export]
pub fn kept_line_message(text: Vec<Segment>) -> Message {
    said::kept_line(segments(text)).into()
}

#[uniffi::export]
pub fn ambient_entry_message(authority: Vec<Segment>, named: Vec<Segment>) -> Message {
    said::ambient_entry(segments(authority), segments(named)).into()
}

#[uniffi::export]
pub fn elided_message(count: u64) -> Message {
    said::elided(count).into()
}

#[uniffi::export]
pub fn programs_message(count: u64) -> Message {
    said::programs(count).into()
}

#[uniffi::export]
pub fn questions_message(count: u64) -> Message {
    said::questions(count).into()
}

#[uniffi::export]
pub fn own_answer_message(header: Vec<Segment>) -> Message {
    said::own_answer(segments(header)).into()
}
