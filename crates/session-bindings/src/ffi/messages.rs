// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! The words that say each state, as the platform sees them. The presenter names the message of a
//! state and the values for its holes (`messages` of the session presenter), and each function here
//! gives the state to the presenter's own function and says what it returns with the phone's words,
//! in the language of the tag the platform passes. Nothing is chosen here, so an app draws what it
//! is given and holds no words of its own.

use bravebot_i18n::said::{Arg, Phone};
use bravebot_session_presenter::{
    local, messages as said, questions, rows, screens, stopped, text,
};

use super::screens::{
    ApprovalState, AskedKind, CallState, ComposerControl, ComposerNote, Intent, ListStatus,
    NotHereReason, PairingNote, Problem, Reach, Segment, SessionState, WayOut, Went, runs,
};
use super::{EndReason, LinkState, NotAccepted, RowKind};

/// What fills a hole of a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Fill {
    /// A number. A message that counts selects on it.
    Count { value: u64 },
    /// Words from the agent or from outside, as the segments the presenter marked.
    Runs { segments: Vec<Segment> },
}

/// A message of the phone's catalog as the presenter names it: its id and the values for its holes
/// in the order the catalog first reads them. The platform is never given one: it is given the
/// [`Text`] made of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Message {
    pub(crate) id: &'static str,
    pub(crate) phone: Phone,
    pub(crate) fills: Vec<Fill>,
}

impl From<said::Message> for Message {
    fn from(message: said::Message) -> Self {
        Self {
            id: message.spec.id,
            phone: phone_of(message.spec.name),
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

/// Joins each message the presenter names to the message of the same name in the phone's table, by
/// a `match` with no catch-all arm: a message the presenter adds and this lacks does not compile,
/// and nor does a name the table does not have.
macro_rules! phones {
    ($($name:ident),* $(,)?) => {
        fn phone_of(name: said::Id) -> Phone {
            match name {
                $(said::Id::$name => Phone::$name),*
            }
        }
    };
}

phones!(
    ComposerLabel,
    ComposerPlaceholder,
    ComposerProject,
    ControlSend,
    ControlCancel,
    ControlCancelHint,
    ChatCloseRunning,
    ChatCloseKeep,
    ChatSessions,
    ChatCallsMade,
    ChatNoCalls,
    ChatActedLast,
    LinkTryAgain,
    LinkDiscard,
    LinkOpenSettings,
    NoteDetached,
    NoteConnectionLost,
    NoteFellOutOfStep,
    NoteAnswerTrust,
    NoteTrustOnComputer,
    NoteWatchOnly,
    NoteStopped,
    ProblemNotWaiting,
    ProblemTurnRunning,
    ProblemRefused,
    ProblemNotSent,
    ProblemNothingStopped,
    ProblemStopped,
    ProblemKeptOut,
    ProblemPastCeilingAtStart,
    ProblemFailed,
    StoppedTitle,
    StoppedPast,
    StoppedHow,
    SessionStopped,
    WentProjectDirectory,
    WentOpenDirectories,
    WentTrustedPaths,
    WentDistrustedPaths,
    WentUndecidedPaths,
    WentPrograms,
    WentExposedFiles,
    WentMcpServers,
    WentReferences,
    WentSkillDirectories,
    WentCheckouts,
    WentLanguageServers,
    WentStandingAnswers,
    WentAllowRules,
    WentAskRules,
    WentDenyRules,
    WentSandboxMode,
    WentPermissionMode,
    WentReadsOutside,
    WentAutomaticVetting,
    WentConfinedLines,
    WentUnknown,
    ChatNewSession,
    ChatWorking,
    ChatOmitted,
    ChatReadyIn,
    ChatReadyLede,
    ChatSuggestionsHeading,
    ChatSuggestSummarise,
    ChatSuggestFindABug,
    ChatClose,
    AnnounceWrite,
    AnnounceRun,
    AnnounceFetch,
    AnnounceAsk,
    AnnounceTrust,
    KindWrite,
    KindRun,
    KindFetch,
    KindAsk,
    ApprovalWaiting,
    ApprovalApproved,
    ApprovalRejected,
    ApprovalAnswered,
    ApprovalResolved,
    QuarantineHeading,
    QuarantineLabel,
    QuarantineOrigin,
    QuarantinePreview,
    ReachNoModel,
    ReachNotPlanner,
    RowWithheld,
    UnreadablePrompt,
    UnreadableNarration,
    UnreadableQuarantined,
    UnreadableApproval,
    UnreadableReply,
    UnreadableError,
    UnreadableActivity,
    FailureCancelled,
    FailureFailed,
    PromptAttached,
    PromptWatch,
    PromptAutomatic,
    PromptConsolidation,
    PromptVetted,
    CallRunning,
    CallUnfinished,
    CallDone,
    CallFailed,
    CallFromOutside,
    SessionNeedsSetup,
    SessionReady,
    SessionWorking,
    SessionNeedsAnswer,
    SessionDone,
    SessionFailed,
    SessionCancelled,
    SessionClosed,
    SessionAnswer,
    ListAsking,
    ListNotKept,
    ListEmpty,
    ListFailed,
    ListStale,
    LinkNotPaired,
    LinkBackground,
    LinkConnecting,
    LinkConnected,
    LinkWaiting,
    LinkWaitingLong,
    LinkNotThePairedHost,
    LinkNoLongerAccepted,
    PairingInvitationLabel,
    PairingInvitationHint,
    PairingInvitationUnreadable,
    PairingHostAddress,
    PairingHostKey,
    PairingPair,
    PairingCodeInstruction,
    PairingWaiting,
    PairingPaired,
    PairingRefused,
    PairingKeyDiffers,
    PairingNoSecureLock,
    PairingNoRoute,
    PairingNotAccepted,
    PairingClosedBeforeHandshake,
    PairingWorkspaceLabel,
    PairingWorkspaceHint,
    PairingLocalNetworkDenied,
    PairingKeyUnavailable,
    PairingFailed,
    PairingReplaceQuestion,
    PairingReplaceConfirm,
    PairingReplaceCancel,
    NotHereTitle,
    NotHereKind,
    NotHereUnreadable,
    NotHereTrustUnreadable,
    NotHereNotThisDevice,
    NotHereOnTheComputer,
    WayCancel,
    WayNewSession,
    WayAnotherDevice,
    CardReject,
    CardScroll,
    CardPrivateValue,
    CardAmbient,
    CardAmbientEntry,
    CardLent,
    IntentCreate,
    IntentOverwrite,
    IntentEdit,
    IntentRemove,
    WritePath,
    WriteEffect,
    WriteEffectExisting,
    WriteEffectNew,
    WriteCounts,
    WriteCountsApproximate,
    WriteLineEndings,
    WriteSinceCheckout,
    WriteCredentials,
    WriteRemark,
    WriteHidden,
    ChangeAdded,
    ChangeRemoved,
    ChangeKept,
    ChangeElided,
    UntrustedHeading,
    UntrustedDetail,
    ApproveWrite,
    RunAsWritten,
    RunPlan,
    RunPrograms,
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
    AskTitle,
    AskHint,
    AskType,
    AskTypeOwn,
    AskOwnLabel,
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

/// A piece of the words of a message, in the language of the person.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum Piece {
    /// Words of the catalog, with every number written into them.
    Words { text: String },
    /// Words from the agent or from outside, as segments the app draws with their marks, put
    /// where the message holds them.
    Content { segments: Vec<Segment> },
}

/// What a state or a label says: the words of the phone's catalog in the person's language, with
/// the content that came from the agent or from outside kept apart as segments, so the app draws
/// each mark and never has the words and the content in one string.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Text {
    pub pieces: Vec<Piece>,
}

/// The message said in the language of `locale`: the catalog that best answers the tag the
/// platform gives, or the reference where none does.
pub(crate) fn say(locale: &str, message: &Message) -> Text {
    let args: Vec<Arg> = message
        .fills
        .iter()
        .map(|fill| match fill {
            Fill::Count { value } => Arg::Count(*value),
            Fill::Runs { .. } => Arg::Runs,
        })
        .collect();
    let pieces = bravebot_i18n::said::say(bravebot_i18n::resolve(locale), message.phone, &args)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|piece| match piece {
            bravebot_i18n::said::Piece::Text(text) => Some(Piece::Words { text }),
            bravebot_i18n::said::Piece::Hole(position) => match message.fills.get(position) {
                Some(Fill::Runs { segments }) => Some(Piece::Content {
                    segments: segments.clone(),
                }),
                _ => None,
            },
        })
        .collect();
    Text { pieces }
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
    NeedsSetup, Ready, Working, NeedsYourAnswer, Done, Failed, Cancelled, Closed, Stopped
});
reverse!(ListStatus => screens::ListStatus { Asking, NotKept, Empty, Listed, Failed, Stale });
reverse!(Intent => questions::Intent { Create, Overwrite, Edit, Remove });
reverse!(NotHereReason => screens::NotHere { Unreadable, TrustUnreadable, NotThisDevice, OnTheComputer });
reverse!(Went => stopped::Went {
    ProjectDirectory, OpenDirectories, TrustedPaths, DistrustedPaths, UndecidedPaths, Programs,
    ExposedFiles, McpServers, References, SkillDirectories, Checkouts, LanguageServers,
    StandingAnswers, AllowRules, AskRules, DenyRules, SandboxMode, PermissionMode,
    ReadsOutsideTheWorkspace, AutomaticVetting, ConfinedLines, Unknown
});
reverse!(WayOut => screens::WayOut { CancelTheTurn, NewSession, AnotherDevice });
reverse!(PairingNote => screens::PairingNote {
    InvitationLabel, InvitationHint, InvitationUnreadable, HostAddress, HostKey, Pair, CodeInstruction, Waiting, Paired, Refused, KeyDiffers, NoSecureLock, NoRoute, NotAccepted, ClosedBeforeHandshake, WorkspaceLabel, WorkspaceHint, LocalNetworkDenied, KeyUnavailable, Failed, ReplaceQuestion, ReplaceConfirm, ReplaceCancel
});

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
            Problem::Stopped { session } => Self::Stopped {
                session: segments(session),
            },
            Problem::KeptOut => Self::KeptOut,
            Problem::PastCeilingAtStart => Self::PastCeilingAtStart,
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
            ComposerNote::Stopped => Self::Stopped,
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
    CloseRunning,
    CloseKeep,
    Sessions,
    CallsMade,
    NoCalls,
    TryAgain,
    Discard,
    OpenSettings,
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
    StoppedTitle,
    StoppedPast,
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
    CloseRunning,
    CloseKeep,
    Sessions,
    CallsMade,
    NoCalls,
    TryAgain,
    Discard,
    OpenSettings,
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
    StoppedTitle,
    StoppedPast,
);

/// Each function below gives the presenter's message for a state, with the values for its holes,
/// before any words are chosen. Tests read the id and the values here; the platform is given only
/// what [`say`] makes of them.
pub(crate) mod given {
    use super::{Label, Message, link_of, segments};
    use crate::ffi::screens::{
        ApprovalState, AskedKind, CallState, ComposerControl, ComposerNote, Intent, ListStatus,
        NotHereReason, PairingNote, Problem, Reach, Segment, SessionState, WayOut, Went,
    };
    use crate::ffi::{EndReason, LinkState, RowKind};
    use bravebot_session_presenter::{local, messages as said, questions, rows, screens, stopped};

    pub(crate) fn end_reason_message(reason: EndReason) -> Message {
        screens::EndReason::from(reason).message().into()
    }

    pub(crate) fn composer_note_message(note: ComposerNote) -> Message {
        screens::Note::from(note).message().into()
    }

    pub(crate) fn problem_message(problem: Problem) -> Message {
        local::Problem::from(problem).message().into()
    }

    pub(crate) fn composer_control_message(control: ComposerControl) -> Option<Message> {
        screens::Control::from(control).message().map(Message::from)
    }

    pub(crate) fn asked_kind_message(kind: AskedKind) -> Message {
        screens::AskedKind::from(kind).message().into()
    }

    pub(crate) fn asked_kind_announcement(kind: AskedKind) -> Message {
        screens::AskedKind::from(kind).announcement().into()
    }

    pub(crate) fn approval_state_message(state: ApprovalState) -> Message {
        screens::ApprovalState::from(state).message().into()
    }

    pub(crate) fn call_state_message(state: CallState) -> Message {
        screens::CallState::from(state).message().into()
    }

    pub(crate) fn reach_message(reach: Reach) -> Message {
        rows::Reach::from(reach).message().into()
    }

    pub(crate) fn unreadable_message(kind: RowKind) -> Message {
        said::unreadable(kind.into()).into()
    }

    pub(crate) fn failure_message(cancelled: bool) -> Message {
        said::failure(cancelled).into()
    }

    pub(crate) fn session_state_message(state: SessionState) -> Message {
        screens::SessionState::from(state).message().into()
    }

    pub(crate) fn list_status_message(status: ListStatus) -> Option<Message> {
        screens::ListStatus::from(status)
            .message()
            .map(Message::from)
    }

    pub(crate) fn link_message(state: LinkState) -> Message {
        link_of(state).message().into()
    }

    pub(crate) fn not_here_message(reason: NotHereReason) -> Message {
        screens::NotHere::from(reason).message().into()
    }

    pub(crate) fn went_message(went: Went) -> Message {
        stopped::Went::from(went).message().into()
    }

    pub(crate) fn stopped_how_message(session: Vec<Segment>) -> Message {
        said::stopped_how(segments(session)).into()
    }

    pub(crate) fn way_out_message(way: WayOut) -> Message {
        screens::WayOut::from(way).message().into()
    }

    pub(crate) fn pairing_message(note: PairingNote) -> Message {
        screens::PairingNote::from(note).message().into()
    }

    pub(crate) fn intent_message(intent: Intent) -> Message {
        questions::Intent::from(intent).message().into()
    }

    pub(crate) fn label_message(label: Label) -> Message {
        said::Label::from(label).message().into()
    }

    pub(crate) fn suggested_prompt_messages() -> Vec<Message> {
        said::suggested_prompts()
            .into_iter()
            .map(Message::from)
            .collect()
    }

    pub(crate) fn omitted_message(count: u64) -> Message {
        said::omitted(count).into()
    }

    pub(crate) fn ready_in_message(workspace: Vec<Segment>) -> Message {
        said::ready_in(segments(workspace)).into()
    }

    pub(crate) fn acted_last_message(name: Vec<Segment>) -> Message {
        said::acted_last(segments(name)).into()
    }

    pub(crate) fn project_message(workspace: Vec<Segment>) -> Message {
        said::project(segments(workspace)).into()
    }

    pub(crate) fn preview_message(shown: u64, lines: u64) -> Message {
        said::preview(shown, lines).into()
    }

    pub(crate) fn watch_message(number: u64, path: Vec<Segment>) -> Message {
        said::watch(number, segments(path)).into()
    }

    pub(crate) fn attached_message(path: Vec<Segment>) -> Message {
        said::attached(segments(path)).into()
    }

    pub(crate) fn vetted_message(reference: Vec<Segment>) -> Message {
        said::vetted(segments(reference)).into()
    }

    pub(crate) fn effect_message(existing: bool) -> Message {
        said::effect(existing).into()
    }

    pub(crate) fn counts_message(added: u64, removed: u64, exact: bool) -> Message {
        said::counts(added, removed, exact).into()
    }

    pub(crate) fn remark_message(lines: u64) -> Message {
        said::remark(lines).into()
    }

    pub(crate) fn hidden_message(count: u64) -> Message {
        said::hidden(count).into()
    }

    pub(crate) fn added_line_message(text: Vec<Segment>) -> Message {
        said::added_line(segments(text)).into()
    }

    pub(crate) fn removed_line_message(text: Vec<Segment>) -> Message {
        said::removed_line(segments(text)).into()
    }

    pub(crate) fn kept_line_message(text: Vec<Segment>) -> Message {
        said::kept_line(segments(text)).into()
    }

    pub(crate) fn ambient_entry_message(authority: Vec<Segment>, named: Vec<Segment>) -> Message {
        said::ambient_entry(segments(authority), segments(named)).into()
    }

    pub(crate) fn elided_message(count: u64) -> Message {
        said::elided(count).into()
    }

    pub(crate) fn programs_message(count: u64) -> Message {
        said::programs(count).into()
    }

    pub(crate) fn questions_message(count: u64) -> Message {
        said::questions(count).into()
    }

    pub(crate) fn own_answer_message(header: Vec<Segment>) -> Message {
        said::own_answer(segments(header)).into()
    }
}

// The words of a state or a label, said in the language of the person.

/// The message of a state, or the words of a label.
#[uniffi::export]
pub fn end_reason_message(locale: &str, reason: EndReason) -> Text {
    say(locale, &given::end_reason_message(reason))
}

/// The line above the composer.
#[uniffi::export]
pub fn composer_note_message(locale: &str, note: ComposerNote) -> Text {
    say(locale, &given::composer_note_message(note))
}

/// The line that says why the person's last action did not do what they asked, as the sessions
/// drawer gives it outside any composer.
#[uniffi::export]
pub fn problem_message(locale: &str, problem: Problem) -> Text {
    say(locale, &given::problem_message(problem))
}

/// The round control's name, or nothing where none is offered.
#[uniffi::export]
pub fn composer_control_message(locale: &str, control: ComposerControl) -> Option<Text> {
    given::composer_control_message(control).map(|message| say(locale, &message))
}

#[uniffi::export]
pub fn asked_kind_message(locale: &str, kind: AskedKind) -> Text {
    say(locale, &given::asked_kind_message(kind))
}

/// What a screen reader says when a question of this kind arrives.
#[uniffi::export]
pub fn asked_kind_announcement(locale: &str, kind: AskedKind) -> Text {
    say(locale, &given::asked_kind_announcement(kind))
}

#[uniffi::export]
pub fn approval_state_message(locale: &str, state: ApprovalState) -> Text {
    say(locale, &given::approval_state_message(state))
}

#[uniffi::export]
pub fn call_state_message(locale: &str, state: CallState) -> Text {
    say(locale, &given::call_state_message(state))
}

#[uniffi::export]
pub fn reach_message(locale: &str, reach: Reach) -> Text {
    say(locale, &given::reach_message(reach))
}

/// What a row says when its payload did not read.
#[uniffi::export]
pub fn unreadable_message(locale: &str, kind: RowKind) -> Text {
    say(locale, &given::unreadable_message(kind))
}

/// What a row says when a call failed, or was cancelled.
#[uniffi::export]
pub fn failure_message(locale: &str, cancelled: bool) -> Text {
    say(locale, &given::failure_message(cancelled))
}

#[uniffi::export]
pub fn session_state_message(locale: &str, state: SessionState) -> Text {
    say(locale, &given::session_state_message(state))
}

/// What the sessions list says above its rows, or nothing where it says none.
#[uniffi::export]
pub fn list_status_message(locale: &str, status: ListStatus) -> Option<Text> {
    given::list_status_message(status).map(|message| say(locale, &message))
}

#[uniffi::export]
pub fn link_message(locale: &str, state: LinkState) -> Text {
    say(locale, &given::link_message(state))
}

#[uniffi::export]
pub fn not_here_message(locale: &str, reason: NotHereReason) -> Text {
    say(locale, &given::not_here_message(reason))
}

/// What went past what the person approved for this phone, in plain words.
#[uniffi::export]
pub fn went_message(locale: &str, went: Went) -> Text {
    say(locale, &given::went_message(went))
}

/// What the person types on the computer to let the phone go on in `session`.
#[uniffi::export]
pub fn stopped_how_message(locale: &str, session: Vec<Segment>) -> Text {
    say(locale, &given::stopped_how_message(session))
}

#[uniffi::export]
pub fn way_out_message(locale: &str, way: WayOut) -> Text {
    say(locale, &given::way_out_message(way))
}

/// What the pairing screen says, other than the values it draws.
#[uniffi::export]
pub fn pairing_message(locale: &str, note: PairingNote) -> Text {
    say(locale, &given::pairing_message(note))
}

#[uniffi::export]
pub fn intent_message(locale: &str, intent: Intent) -> Text {
    say(locale, &given::intent_message(intent))
}

#[uniffi::export]
pub fn label_message(locale: &str, label: Label) -> Text {
    say(locale, &given::label_message(label))
}

/// The prompts an empty session offers, in the order they are shown, where the chat screen says
/// suggestions are offered.
#[uniffi::export]
pub fn suggested_prompt_messages(locale: &str) -> Vec<Text> {
    given::suggested_prompt_messages()
        .into_iter()
        .map(|message| say(locale, &message))
        .collect()
}

/// How many rows the view no longer keeps.
#[uniffi::export]
pub fn omitted_message(locale: &str, count: u64) -> Text {
    say(locale, &given::omitted_message(count))
}

/// The line that names the client that acted last, by the name the person gave it.
#[uniffi::export]
pub fn acted_last_message(locale: &str, name: Vec<Segment>) -> Text {
    say(locale, &given::acted_last_message(name))
}

/// The empty session's "Ready in" line, with the workspace it works in.
#[uniffi::export]
pub fn ready_in_message(locale: &str, workspace: Vec<Segment>) -> Text {
    say(locale, &given::ready_in_message(workspace))
}

#[uniffi::export]
pub fn project_message(locale: &str, workspace: Vec<Segment>) -> Text {
    say(locale, &given::project_message(workspace))
}

#[uniffi::export]
pub fn preview_message(locale: &str, shown: u64, lines: u64) -> Text {
    say(locale, &given::preview_message(shown, lines))
}

#[uniffi::export]
pub fn watch_message(locale: &str, number: u64, path: Vec<Segment>) -> Text {
    say(locale, &given::watch_message(number, path))
}

#[uniffi::export]
pub fn attached_message(locale: &str, path: Vec<Segment>) -> Text {
    say(locale, &given::attached_message(path))
}

#[uniffi::export]
pub fn vetted_message(locale: &str, reference: Vec<Segment>) -> Text {
    say(locale, &given::vetted_message(reference))
}

#[uniffi::export]
pub fn effect_message(locale: &str, existing: bool) -> Text {
    say(locale, &given::effect_message(existing))
}

#[uniffi::export]
pub fn counts_message(locale: &str, added: u64, removed: u64, exact: bool) -> Text {
    say(locale, &given::counts_message(added, removed, exact))
}

#[uniffi::export]
pub fn remark_message(locale: &str, lines: u64) -> Text {
    say(locale, &given::remark_message(lines))
}

#[uniffi::export]
pub fn hidden_message(locale: &str, count: u64) -> Text {
    say(locale, &given::hidden_message(count))
}

#[uniffi::export]
pub fn added_line_message(locale: &str, text: Vec<Segment>) -> Text {
    say(locale, &given::added_line_message(text))
}

#[uniffi::export]
pub fn removed_line_message(locale: &str, text: Vec<Segment>) -> Text {
    say(locale, &given::removed_line_message(text))
}

#[uniffi::export]
pub fn kept_line_message(locale: &str, text: Vec<Segment>) -> Text {
    say(locale, &given::kept_line_message(text))
}

#[uniffi::export]
pub fn ambient_entry_message(locale: &str, authority: Vec<Segment>, named: Vec<Segment>) -> Text {
    say(locale, &given::ambient_entry_message(authority, named))
}

#[uniffi::export]
pub fn elided_message(locale: &str, count: u64) -> Text {
    say(locale, &given::elided_message(count))
}

#[uniffi::export]
pub fn programs_message(locale: &str, count: u64) -> Text {
    say(locale, &given::programs_message(count))
}

#[uniffi::export]
pub fn questions_message(locale: &str, count: u64) -> Text {
    say(locale, &given::questions_message(count))
}

#[uniffi::export]
pub fn own_answer_message(locale: &str, header: Vec<Segment>) -> Text {
    say(locale, &given::own_answer_message(header))
}
