// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! Which message of the phone's catalog says each state, and what fills its holes.
//!
//! The presenter gives a screen as values and holds no words. Each state names the message that
//! says it by the id the catalogs hold it under (`phone-` messages in `bravebot-i18n`), with the
//! values for the message's holes. The bindings say the message by that id, in the language of the
//! platform, and fill the holes. A word that comes from the agent or from outside is a hole filled
//! with segments, so a mark is drawn where one is needed and never becomes part of a catalog's
//! text. Nothing here is a word: an id is a name.
//!
//! Every message is written once, in [`specs!`], and every function below chooses among them by an
//! exhaustive `match`, so a state added without a message does not compile. The catalogs are held
//! to [`ALL`] from the other side, by tests in `bravebot-i18n`: each message the presenter names
//! is in the reference with exactly these holes, each catalog the phone ships in says it and reads
//! those holes and no others, and the reference has no `phone-` message the presenter does not name.

use bravebot_view_wire::RowKind;

use crate::local::Problem;
use crate::questions::Intent;
use crate::rows::Reach;
use crate::screens::{
    ApprovalState, AskedKind, CallState, Control, EndReason, Link, ListStatus, NotHere, Note,
    PairingNote, SessionState, WayOut,
};
use crate::stopped::Went;
use crate::text::Segment;

/// What kind of value a hole of a message takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hole {
    /// A number, drawn as digits. A message that counts selects on it, so the language's plural
    /// rules form the words around it; any other number is only digits.
    Count,
    /// Words from the agent or from outside, as segments the app draws with their marks.
    Runs,
}

/// What fills a hole.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fill {
    Count(u64),
    Runs(Vec<Segment>),
}

impl Fill {
    fn hole(&self) -> Hole {
        match self {
            Self::Count(_) => Hole::Count,
            Self::Runs(_) => Hole::Runs,
        }
    }
}

/// A message of the phone's catalog: its id, and the holes it takes by name, in the order the
/// catalog first reads them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Spec {
    pub id: &'static str,
    pub name: Id,
    pub holes: &'static [(&'static str, Hole)],
}

/// A message, with the values for its holes in the order the spec names them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    pub spec: &'static Spec,
    pub fills: Vec<Fill>,
}

impl Spec {
    /// The message with its holes filled. A fill of the wrong kind or number is a defect in this
    /// module, which the tests of every function below would find.
    fn say(&'static self, fills: Vec<Fill>) -> Message {
        debug_assert_eq!(
            fills.iter().map(Fill::hole).collect::<Vec<_>>(),
            self.holes.iter().map(|(_, hole)| *hole).collect::<Vec<_>>(),
            "{} takes other holes",
            self.id
        );
        Message { spec: self, fills }
    }

    fn plain(&'static self) -> Message {
        self.say(Vec::new())
    }
}

/// Every message once, as a constant and in [`ALL`], so a message cannot be named and left out of
/// the list the catalogs are held to.
macro_rules! specs {
    ($($name:ident = $variant:ident $id:literal [$($hole:literal : $kind:ident),*];)*) => {
        /// A message of the catalog by name: its id without `phone-`, in camel case. The bindings
        /// join each to the message of the same name in `bravebot-i18n`.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Id {
            $($variant),*
        }

        $(
            const $name: Spec = Spec {
                id: $id,
                name: Id::$variant,
                holes: &[$(($hole, Hole::$kind)),*],
            };
        )*
        /// Every message the presenter names.
        pub const ALL: &[Spec] = &[$($name),*];
    };
}

specs! {
    // The composer.
    COMPOSER_LABEL = ComposerLabel "phone-composer-label" [];
    COMPOSER_PLACEHOLDER = ComposerPlaceholder "phone-composer-placeholder" [];
    COMPOSER_PROJECT = ComposerProject "phone-composer-project" ["name": Runs];
    CONTROL_SEND = ControlSend "phone-control-send" [];
    CONTROL_CANCEL = ControlCancel "phone-control-cancel" [];
    CONTROL_CANCEL_HINT = ControlCancelHint "phone-control-cancel-hint" [];

    // The line above the composer.
    NOTE_DETACHED = NoteDetached "phone-note-detached" [];
    NOTE_CONNECTION_LOST = NoteConnectionLost "phone-note-connection-lost" [];
    NOTE_FELL_OUT_OF_STEP = NoteFellOutOfStep "phone-note-fell-out-of-step" [];
    NOTE_ANSWER_TRUST = NoteAnswerTrust "phone-note-answer-trust" [];
    NOTE_TRUST_ON_COMPUTER = NoteTrustOnComputer "phone-note-trust-on-computer" [];
    NOTE_WATCH_ONLY = NoteWatchOnly "phone-note-watch-only" [];
    NOTE_STOPPED = NoteStopped "phone-note-stopped" [];

    // Why the last action did not do what was asked.
    PROBLEM_NOT_WAITING = ProblemNotWaiting "phone-problem-not-waiting" [];
    PROBLEM_TURN_RUNNING = ProblemTurnRunning "phone-problem-turn-running" [];
    PROBLEM_REFUSED = ProblemRefused "phone-problem-refused" ["code": Runs];
    PROBLEM_NOT_SENT = ProblemNotSent "phone-problem-not-sent" ["detail": Runs];
    PROBLEM_NOTHING_STOPPED = ProblemNothingStopped "phone-problem-nothing-stopped" [];
    PROBLEM_STOPPED = ProblemStopped "phone-problem-stopped" ["session": Runs];
    PROBLEM_KEPT_OUT = ProblemKeptOut "phone-problem-kept-out" [];
    PROBLEM_PAST_CEILING_AT_START = ProblemPastCeilingAtStart "phone-problem-past-ceiling-at-start" [];
    PROBLEM_FAILED = ProblemFailed "phone-problem-failed" [];

    // A session the host stopped this phone for.
    STOPPED_TITLE = StoppedTitle "phone-stopped-title" [];
    STOPPED_PAST = StoppedPast "phone-stopped-past" [];
    STOPPED_HOW = StoppedHow "phone-stopped-how" ["session": Runs];
    SESSION_STOPPED = SessionStopped "phone-session-stopped" [];
    WENT_PROJECT_DIRECTORY = WentProjectDirectory "phone-went-project-directory" [];
    WENT_OPEN_DIRECTORIES = WentOpenDirectories "phone-went-open-directories" [];
    WENT_TRUSTED_PATHS = WentTrustedPaths "phone-went-trusted-paths" [];
    WENT_DISTRUSTED_PATHS = WentDistrustedPaths "phone-went-distrusted-paths" [];
    WENT_UNDECIDED_PATHS = WentUndecidedPaths "phone-went-undecided-paths" [];
    WENT_PROGRAMS = WentPrograms "phone-went-programs" [];
    WENT_EXPOSED_FILES = WentExposedFiles "phone-went-exposed-files" [];
    WENT_MCP_SERVERS = WentMcpServers "phone-went-mcp-servers" [];
    WENT_REFERENCES = WentReferences "phone-went-references" [];
    WENT_SKILL_DIRECTORIES = WentSkillDirectories "phone-went-skill-directories" [];
    WENT_CHECKOUTS = WentCheckouts "phone-went-checkouts" [];
    WENT_LANGUAGE_SERVERS = WentLanguageServers "phone-went-language-servers" [];
    WENT_STANDING_ANSWERS = WentStandingAnswers "phone-went-standing-answers" [];
    WENT_ALLOW_RULES = WentAllowRules "phone-went-allow-rules" [];
    WENT_ASK_RULES = WentAskRules "phone-went-ask-rules" [];
    WENT_DENY_RULES = WentDenyRules "phone-went-deny-rules" [];
    WENT_SANDBOX_MODE = WentSandboxMode "phone-went-sandbox-mode" [];
    WENT_PERMISSION_MODE = WentPermissionMode "phone-went-permission-mode" [];
    WENT_READS_OUTSIDE = WentReadsOutside "phone-went-reads-outside" [];
    WENT_AUTOMATIC_VETTING = WentAutomaticVetting "phone-went-automatic-vetting" [];
    WENT_CONFINED_LINES = WentConfinedLines "phone-went-confined-lines" [];
    WENT_UNKNOWN = WentUnknown "phone-went-unknown" [];

    // The chat screen.
    CHAT_NEW_SESSION = ChatNewSession "phone-chat-new-session" [];
    CHAT_WORKING = ChatWorking "phone-chat-working" [];
    CHAT_OMITTED = ChatOmitted "phone-chat-omitted" ["count": Count];
    CHAT_READY_IN = ChatReadyIn "phone-chat-ready-in" ["name": Runs];
    CHAT_READY_LEDE = ChatReadyLede "phone-chat-ready-lede" [];
    CHAT_SUGGESTIONS = ChatSuggestionsHeading "phone-chat-suggestions-heading" [];
    CHAT_SUGGEST_SUMMARISE = ChatSuggestSummarise "phone-chat-suggest-summarise" [];
    CHAT_SUGGEST_FIND_A_BUG = ChatSuggestFindABug "phone-chat-suggest-find-a-bug" [];
    CHAT_CLOSE = ChatClose "phone-chat-close" [];
    CHAT_CLOSE_RUNNING = ChatCloseRunning "phone-chat-close-running" [];
    CHAT_CLOSE_KEEP = ChatCloseKeep "phone-chat-close-keep" [];
    CHAT_SESSIONS = ChatSessions "phone-chat-sessions" [];
    CHAT_CALLS_MADE = ChatCallsMade "phone-chat-calls-made" [];
    CHAT_NO_CALLS = ChatNoCalls "phone-chat-no-calls" [];
    CHAT_ACTED_LAST = ChatActedLast "phone-chat-acted-last" ["name": Runs];
    LINK_TRY_AGAIN = LinkTryAgain "phone-link-try-again" [];
    LINK_DISCARD = LinkDiscard "phone-link-discard" [];
    LINK_OPEN_SETTINGS = LinkOpenSettings "phone-link-open-settings" [];
    ANNOUNCE_WRITE = AnnounceWrite "phone-announce-write" [];
    ANNOUNCE_RUN = AnnounceRun "phone-announce-run" [];
    ANNOUNCE_FETCH = AnnounceFetch "phone-announce-fetch" [];
    ANNOUNCE_ASK = AnnounceAsk "phone-announce-ask" [];
    ANNOUNCE_TRUST = AnnounceTrust "phone-announce-trust" [];

    // What a question is, and where a row that summarises it stands.
    KIND_WRITE = KindWrite "phone-kind-write" [];
    KIND_RUN = KindRun "phone-kind-run" [];
    KIND_FETCH = KindFetch "phone-kind-fetch" [];
    KIND_ASK = KindAsk "phone-kind-ask" [];
    APPROVAL_WAITING = ApprovalWaiting "phone-approval-waiting" [];
    APPROVAL_APPROVED = ApprovalApproved "phone-approval-approved" [];
    APPROVAL_REJECTED = ApprovalRejected "phone-approval-rejected" [];
    APPROVAL_ANSWERED = ApprovalAnswered "phone-approval-answered" [];
    APPROVAL_RESOLVED = ApprovalResolved "phone-approval-resolved" [];

    // The rows of the transcript.
    QUARANTINE_HEADING = QuarantineHeading "phone-quarantine-heading" [];
    QUARANTINE_LABEL = QuarantineLabel "phone-quarantine-label" [];
    QUARANTINE_ORIGIN = QuarantineOrigin "phone-quarantine-origin" [];
    QUARANTINE_PREVIEW = QuarantinePreview "phone-quarantine-preview" ["shown": Count, "lines": Count];
    REACH_NO_MODEL = ReachNoModel "phone-reach-no-model" [];
    REACH_NOT_PLANNER = ReachNotPlanner "phone-reach-not-planner" [];
    ROW_WITHHELD = RowWithheld "phone-row-withheld" [];
    UNREADABLE_PROMPT = UnreadablePrompt "phone-unreadable-prompt" [];
    UNREADABLE_NARRATION = UnreadableNarration "phone-unreadable-narration" [];
    UNREADABLE_QUARANTINED = UnreadableQuarantined "phone-unreadable-quarantined" [];
    UNREADABLE_APPROVAL = UnreadableApproval "phone-unreadable-approval" [];
    UNREADABLE_REPLY = UnreadableReply "phone-unreadable-reply" [];
    UNREADABLE_ERROR = UnreadableError "phone-unreadable-error" [];
    UNREADABLE_ACTIVITY = UnreadableActivity "phone-unreadable-activity" [];
    FAILURE_CANCELLED = FailureCancelled "phone-failure-cancelled" [];
    FAILURE_FAILED = FailureFailed "phone-failure-failed" [];
    PROMPT_ATTACHED = PromptAttached "phone-prompt-attached" ["path": Runs];
    PROMPT_WATCH = PromptWatch "phone-prompt-watch" ["number": Count, "path": Runs];
    PROMPT_AUTOMATIC = PromptAutomatic "phone-prompt-automatic" [];
    PROMPT_CONSOLIDATION = PromptConsolidation "phone-prompt-consolidation" [];
    PROMPT_VETTED = PromptVetted "phone-prompt-vetted" ["reference": Runs];

    // The calls a turn made.
    CALL_RUNNING = CallRunning "phone-call-running" [];
    CALL_UNFINISHED = CallUnfinished "phone-call-unfinished" [];
    CALL_DONE = CallDone "phone-call-done" [];
    CALL_FAILED = CallFailed "phone-call-failed" [];
    CALL_FROM_OUTSIDE = CallFromOutside "phone-call-from-outside" [];

    // The sessions list.
    SESSION_NEEDS_SETUP = SessionNeedsSetup "phone-session-needs-setup" [];
    SESSION_READY = SessionReady "phone-session-ready" [];
    SESSION_WORKING = SessionWorking "phone-session-working" [];
    SESSION_NEEDS_ANSWER = SessionNeedsAnswer "phone-session-needs-answer" [];
    SESSION_DONE = SessionDone "phone-session-done" [];
    SESSION_FAILED = SessionFailed "phone-session-failed" [];
    SESSION_CANCELLED = SessionCancelled "phone-session-cancelled" [];
    SESSION_CLOSED = SessionClosed "phone-session-closed" [];
    SESSION_ANSWER = SessionAnswer "phone-session-answer" [];
    LIST_ASKING = ListAsking "phone-list-asking" [];
    LIST_NOT_KEPT = ListNotKept "phone-list-not-kept" [];
    LIST_EMPTY = ListEmpty "phone-list-empty" [];
    LIST_FAILED = ListFailed "phone-list-failed" [];
    LIST_STALE = ListStale "phone-list-stale" [];

    // Where the phone's link to its host is.
    LINK_NOT_PAIRED = LinkNotPaired "phone-link-not-paired" [];
    LINK_BACKGROUND = LinkBackground "phone-link-background" [];
    LINK_CONNECTING = LinkConnecting "phone-link-connecting" [];
    LINK_CONNECTED = LinkConnected "phone-link-connected" [];
    LINK_WAITING = LinkWaiting "phone-link-waiting" [];
    LINK_WAITING_LONG = LinkWaitingLong "phone-link-waiting-long" [];
    LINK_NOT_THE_PAIRED_HOST = LinkNotThePairedHost "phone-link-not-the-paired-host" [];
    LINK_NO_LONGER_ACCEPTED = LinkNoLongerAccepted "phone-link-no-longer-accepted" [];

    // The pairing screen.
    PAIRING_INVITATION_LABEL = PairingInvitationLabel "phone-pairing-invitation-label" [];
    PAIRING_INVITATION_HINT = PairingInvitationHint "phone-pairing-invitation-hint" [];
    PAIRING_INVITATION_UNREADABLE = PairingInvitationUnreadable "phone-pairing-invitation-unreadable" [];
    PAIRING_HOST_ADDRESS = PairingHostAddress "phone-pairing-host-address" [];
    PAIRING_HOST_KEY = PairingHostKey "phone-pairing-host-key" [];
    PAIRING_PAIR = PairingPair "phone-pairing-pair" [];
    PAIRING_CODE_INSTRUCTION = PairingCodeInstruction "phone-pairing-code-instruction" [];
    PAIRING_WAITING = PairingWaiting "phone-pairing-waiting" [];
    PAIRING_PAIRED = PairingPaired "phone-pairing-paired" [];
    PAIRING_REFUSED = PairingRefused "phone-pairing-refused" [];
    PAIRING_KEY_DIFFERS = PairingKeyDiffers "phone-pairing-key-differs" [];
    PAIRING_NO_SECURE_LOCK = PairingNoSecureLock "phone-pairing-no-secure-lock" [];
    PAIRING_NO_ROUTE = PairingNoRoute "phone-pairing-no-route" [];
    PAIRING_NOT_ACCEPTED = PairingNotAccepted "phone-pairing-not-accepted" [];
    PAIRING_CLOSED_BEFORE_HANDSHAKE = PairingClosedBeforeHandshake "phone-pairing-closed-before-handshake" [];
    PAIRING_WORKSPACE_LABEL = PairingWorkspaceLabel "phone-pairing-workspace-label" [];
    PAIRING_WORKSPACE_HINT = PairingWorkspaceHint "phone-pairing-workspace-hint" [];
    PAIRING_LOCAL_NETWORK_DENIED = PairingLocalNetworkDenied "phone-pairing-local-network-denied" [];
    PAIRING_KEY_UNAVAILABLE = PairingKeyUnavailable "phone-pairing-key-unavailable" [];
    PAIRING_FAILED = PairingFailed "phone-pairing-failed" [];
    PAIRING_REPLACE_QUESTION = PairingReplaceQuestion "phone-pairing-replace-question" [];
    PAIRING_REPLACE_CONFIRM = PairingReplaceConfirm "phone-pairing-replace-confirm" [];
    PAIRING_REPLACE_CANCEL = PairingReplaceCancel "phone-pairing-replace-cancel" [];

    // A card that offers no answer.
    NOT_HERE_TITLE = NotHereTitle "phone-not-here-title" [];
    NOT_HERE_KIND = NotHereKind "phone-not-here-kind" [];
    NOT_HERE_UNREADABLE = NotHereUnreadable "phone-not-here-unreadable" [];
    NOT_HERE_TRUST_UNREADABLE = NotHereTrustUnreadable "phone-not-here-trust-unreadable" [];
    NOT_HERE_NOT_THIS_DEVICE = NotHereNotThisDevice "phone-not-here-not-this-device" [];
    NOT_HERE_ON_THE_COMPUTER = NotHereOnTheComputer "phone-not-here-on-the-computer" [];
    WAY_CANCEL = WayCancel "phone-way-cancel" [];
    WAY_NEW_SESSION = WayNewSession "phone-way-new-session" [];
    WAY_ANOTHER_DEVICE = WayAnotherDevice "phone-way-another-device" [];

    // What every card says.
    CARD_REJECT = CardReject "phone-card-reject" [];
    CARD_SCROLL = CardScroll "phone-card-scroll" [];
    CARD_PRIVATE_VALUE = CardPrivateValue "phone-card-private-value" [];
    CARD_AMBIENT = CardAmbient "phone-card-ambient" [];
    CARD_AMBIENT_ENTRY = CardAmbientEntry "phone-card-ambient-entry" ["authority": Runs, "named": Runs];
    CARD_LENT = CardLent "phone-card-lent" [];

    // A write.
    INTENT_CREATE = IntentCreate "phone-intent-create" [];
    INTENT_OVERWRITE = IntentOverwrite "phone-intent-overwrite" [];
    INTENT_EDIT = IntentEdit "phone-intent-edit" [];
    INTENT_REMOVE = IntentRemove "phone-intent-remove" [];
    WRITE_PATH = WritePath "phone-write-path" [];
    WRITE_EFFECT = WriteEffect "phone-write-effect" [];
    WRITE_EFFECT_EXISTING = WriteEffectExisting "phone-write-effect-existing" [];
    WRITE_EFFECT_NEW = WriteEffectNew "phone-write-effect-new" [];
    WRITE_COUNTS = WriteCounts "phone-write-counts" ["added": Count, "removed": Count];
    WRITE_COUNTS_APPROXIMATE = WriteCountsApproximate "phone-write-counts-approximate" ["added": Count, "removed": Count];
    WRITE_LINE_ENDINGS = WriteLineEndings "phone-write-line-endings" [];
    WRITE_SINCE_CHECKOUT = WriteSinceCheckout "phone-write-since-checkout" [];
    WRITE_CREDENTIALS = WriteCredentials "phone-write-credentials" [];
    WRITE_REMARK = WriteRemark "phone-write-remark" ["lines": Count];
    WRITE_HIDDEN = WriteHidden "phone-write-hidden" ["count": Count];
    CHANGE_ADDED = ChangeAdded "phone-change-added" ["text": Runs];
    CHANGE_REMOVED = ChangeRemoved "phone-change-removed" ["text": Runs];
    CHANGE_KEPT = ChangeKept "phone-change-kept" ["text": Runs];
    CHANGE_ELIDED = ChangeElided "phone-change-elided" ["count": Count];
    UNTRUSTED_HEADING = UntrustedHeading "phone-untrusted-heading" [];
    UNTRUSTED_DETAIL = UntrustedDetail "phone-untrusted-detail" [];
    APPROVE_WRITE = ApproveWrite "phone-approve-write" [];

    // A command.
    RUN_AS_WRITTEN = RunAsWritten "phone-run-as-written" [];
    RUN_PLAN = RunPlan "phone-run-plan" [];
    RUN_PROGRAMS = RunPrograms "phone-run-programs" ["count": Count];
    RUN_NAME = RunName "phone-run-name" [];
    RUN_RESOLVES_TO = RunResolvesTo "phone-run-resolves-to" [];
    RUN_NOT_RESOLVED = RunNotResolved "phone-run-not-resolved" [];
    RUN_RUNS = RunRuns "phone-run-runs" [];
    RUN_DIRECTORY = RunDirectory "phone-run-directory" [];
    RUN_WRITES = RunWrites "phone-run-writes" [];
    RUN_INPUT = RunInput "phone-run-input" [];
    RUN_PRIVATE_DATA = RunPrivateData "phone-run-private-data" [];
    RUN_PROTECTED = RunProtected "phone-run-protected" [];
    RUN_NOT_CONFINED = RunNotConfined "phone-run-not-confined" [];
    RUN_COVERS_ONCE = RunCoversOnce "phone-run-covers-once" [];
    APPROVE_ONCE = ApproveOnce "phone-approve-once" [];

    // An address.
    FETCH_CONNECTS_TO = FetchConnectsTo "phone-fetch-connects-to" [];
    FETCH_ADDRESS = FetchAddress "phone-fetch-address" [];
    FETCH_REDIRECTED = FetchRedirected "phone-fetch-redirected" [];
    FETCH_CAPTION = FetchCaption "phone-fetch-caption" [];
    APPROVE_FETCH = ApproveFetch "phone-approve-fetch" [];

    // The agent's questions.
    ASK_TITLE = AskTitle "phone-ask-title" ["count": Count];
    ASK_HINT = AskHint "phone-ask-hint" [];
    ASK_TYPE = AskType "phone-ask-type" [];
    ASK_TYPE_OWN = AskTypeOwn "phone-ask-type-own" [];
    ASK_OWN_LABEL = AskOwnLabel "phone-ask-own-label" ["header": Runs];
    ASK_DECLINE = AskDecline "phone-ask-decline" [];
    ASK_SEND = AskSend "phone-ask-send" [];

    // The startup question about trust.
    TRUST_TITLE = TrustTitle "phone-trust-title" [];
    TRUST_QUESTION = TrustQuestion "phone-trust-question" [];
    TRUST_DIRECTORY = TrustDirectory "phone-trust-directory" [];
    TRUST_NOT_KEPT = TrustNotKept "phone-trust-not-kept" [];
    TRUST_KEPT_IN = TrustKeptIn "phone-trust-kept-in" [];
    TRUST_KEPT_EXPLAINED = TrustKeptExplained "phone-trust-kept-explained" [];
    TRUST_YES_EXPLAINED = TrustYesExplained "phone-trust-yes-explained" [];
    TRUST_NO_EXPLAINED = TrustNoExplained "phone-trust-no-explained" [];
    TRUST_NO = TrustNo "phone-trust-no" [];
    TRUST_YES = TrustYes "phone-trust-yes" [];
}

impl EndReason {
    /// What the line above the composer says of a session that ended.
    pub fn message(self) -> Message {
        match self {
            Self::Detached => NOTE_DETACHED.plain(),
            Self::ConnectionLost => NOTE_CONNECTION_LOST.plain(),
            Self::SequenceGap | Self::ProtocolError => NOTE_FELL_OUT_OF_STEP.plain(),
        }
    }
}

impl Note {
    /// What the line above the composer says.
    pub fn message(&self) -> Message {
        match self {
            Self::Ended(reason) => reason.message(),
            Self::AnswerTrust => NOTE_ANSWER_TRUST.plain(),
            Self::TrustOnTheComputer => NOTE_TRUST_ON_COMPUTER.plain(),
            Self::WatchOnly => NOTE_WATCH_ONLY.plain(),
            Self::Stopped => NOTE_STOPPED.plain(),
            Self::Problem(problem) => problem.message(),
        }
    }
}

impl Problem {
    /// Why the last action did not do what was asked.
    pub fn message(&self) -> Message {
        match self {
            Self::NotWaiting => PROBLEM_NOT_WAITING.plain(),
            Self::TurnRunning => PROBLEM_TURN_RUNNING.plain(),
            Self::Refused { code } => PROBLEM_REFUSED.say(vec![Fill::Runs(code.clone())]),
            Self::NotSent { detail } => PROBLEM_NOT_SENT.say(vec![Fill::Runs(detail.clone())]),
            Self::NothingStopped => PROBLEM_NOTHING_STOPPED.plain(),
            Self::Stopped { session } => PROBLEM_STOPPED.say(vec![Fill::Runs(session.clone())]),
            Self::KeptOut => PROBLEM_KEPT_OUT.plain(),
            Self::PastCeilingAtStart => PROBLEM_PAST_CEILING_AT_START.plain(),
            Self::Failed => PROBLEM_FAILED.plain(),
        }
    }
}

impl Control {
    /// The name of the round control at the composer's corner, none where it is not offered.
    pub fn message(self) -> Option<Message> {
        match self {
            Self::Send => Some(CONTROL_SEND.plain()),
            Self::Cancel => Some(CONTROL_CANCEL.plain()),
            Self::NotOffered => None,
        }
    }
}

impl AskedKind {
    /// What the question is, which a card and its row both say.
    pub fn message(self) -> Message {
        match self {
            Self::Write => KIND_WRITE.plain(),
            Self::Run => KIND_RUN.plain(),
            Self::Fetch => KIND_FETCH.plain(),
            Self::Ask | Self::Other => KIND_ASK.plain(),
        }
    }

    /// What a screen reader is told when a question of this kind starts to wait.
    pub fn announcement(self) -> Message {
        match self {
            Self::Write => ANNOUNCE_WRITE.plain(),
            Self::Run => ANNOUNCE_RUN.plain(),
            Self::Fetch => ANNOUNCE_FETCH.plain(),
            Self::Ask | Self::Other => ANNOUNCE_ASK.plain(),
        }
    }
}

impl ApprovalState {
    /// Where the question a row summarises stands.
    pub fn message(self) -> Message {
        match self {
            Self::Waiting => APPROVAL_WAITING.plain(),
            Self::Approved => APPROVAL_APPROVED.plain(),
            Self::Rejected => APPROVAL_REJECTED.plain(),
            Self::Answered => APPROVAL_ANSWERED.plain(),
            Self::Resolved => APPROVAL_RESOLVED.plain(),
        }
    }
}

impl CallState {
    /// Where a call stands.
    pub fn message(self) -> Message {
        match self {
            Self::Running => CALL_RUNNING.plain(),
            Self::Unfinished => CALL_UNFINISHED.plain(),
            Self::Done => CALL_DONE.plain(),
            Self::Failed => CALL_FAILED.plain(),
        }
    }
}

impl Reach {
    /// What has read content that stops on a screen.
    pub fn message(self) -> Message {
        match self {
            Self::NoModel => REACH_NO_MODEL.plain(),
            Self::NotThePlanner => REACH_NOT_PLANNER.plain(),
        }
    }
}

/// What a row says where its payload did not read, by the kind of row it is.
pub fn unreadable(kind: RowKind) -> Message {
    match kind {
        RowKind::Prompt => UNREADABLE_PROMPT.plain(),
        RowKind::Narration => UNREADABLE_NARRATION.plain(),
        RowKind::Quarantined => UNREADABLE_QUARANTINED.plain(),
        RowKind::Approval => UNREADABLE_APPROVAL.plain(),
        RowKind::Reply => UNREADABLE_REPLY.plain(),
        RowKind::Error => UNREADABLE_ERROR.plain(),
        RowKind::Activity => UNREADABLE_ACTIVITY.plain(),
    }
}

/// What a row of a turn that failed says, where the turn was cancelled or failed.
pub fn failure(cancelled: bool) -> Message {
    if cancelled {
        FAILURE_CANCELLED.plain()
    } else {
        FAILURE_FAILED.plain()
    }
}

impl SessionState {
    /// Where a session in the list stands.
    pub fn message(self) -> Message {
        match self {
            Self::NeedsSetup => SESSION_NEEDS_SETUP.plain(),
            Self::Ready => SESSION_READY.plain(),
            Self::Working => SESSION_WORKING.plain(),
            Self::NeedsYourAnswer => SESSION_NEEDS_ANSWER.plain(),
            Self::Done => SESSION_DONE.plain(),
            Self::Failed => SESSION_FAILED.plain(),
            Self::Cancelled => SESSION_CANCELLED.plain(),
            Self::Closed => SESSION_CLOSED.plain(),
            Self::Stopped => SESSION_STOPPED.plain(),
        }
    }
}

impl ListStatus {
    /// What the sessions list says above its rows, none where it has nothing to say.
    pub fn message(self) -> Option<Message> {
        match self {
            Self::Asking => Some(LIST_ASKING.plain()),
            Self::NotKept => Some(LIST_NOT_KEPT.plain()),
            Self::Empty => Some(LIST_EMPTY.plain()),
            Self::Listed => None,
            Self::Failed => Some(LIST_FAILED.plain()),
            Self::Stale => Some(LIST_STALE.plain()),
        }
    }
}

impl Link {
    /// Where the phone's link to its host is.
    pub fn message(self) -> Message {
        match self {
            Self::NotPaired => LINK_NOT_PAIRED.plain(),
            Self::Background => LINK_BACKGROUND.plain(),
            Self::Connecting => LINK_CONNECTING.plain(),
            Self::Connected => LINK_CONNECTED.plain(),
            Self::Waiting { past_bound: false } => LINK_WAITING.plain(),
            Self::Waiting { past_bound: true } => LINK_WAITING_LONG.plain(),
            Self::NotThePairedHost => LINK_NOT_THE_PAIRED_HOST.plain(),
            Self::NoLongerAccepted => LINK_NO_LONGER_ACCEPTED.plain(),
        }
    }
}

impl PairingNote {
    /// What the pairing screen says.
    pub fn message(self) -> Message {
        match self {
            Self::InvitationLabel => PAIRING_INVITATION_LABEL.plain(),
            Self::InvitationHint => PAIRING_INVITATION_HINT.plain(),
            Self::InvitationUnreadable => PAIRING_INVITATION_UNREADABLE.plain(),
            Self::HostAddress => PAIRING_HOST_ADDRESS.plain(),
            Self::HostKey => PAIRING_HOST_KEY.plain(),
            Self::Pair => PAIRING_PAIR.plain(),
            Self::CodeInstruction => PAIRING_CODE_INSTRUCTION.plain(),
            Self::Waiting => PAIRING_WAITING.plain(),
            Self::Paired => PAIRING_PAIRED.plain(),
            Self::Refused => PAIRING_REFUSED.plain(),
            Self::KeyDiffers => PAIRING_KEY_DIFFERS.plain(),
            Self::NoSecureLock => PAIRING_NO_SECURE_LOCK.plain(),
            Self::NoRoute => PAIRING_NO_ROUTE.plain(),
            Self::NotAccepted => PAIRING_NOT_ACCEPTED.plain(),
            Self::ClosedBeforeHandshake => PAIRING_CLOSED_BEFORE_HANDSHAKE.plain(),
            Self::WorkspaceLabel => PAIRING_WORKSPACE_LABEL.plain(),
            Self::WorkspaceHint => PAIRING_WORKSPACE_HINT.plain(),
            Self::LocalNetworkDenied => PAIRING_LOCAL_NETWORK_DENIED.plain(),
            Self::KeyUnavailable => PAIRING_KEY_UNAVAILABLE.plain(),
            Self::Failed => PAIRING_FAILED.plain(),
            Self::ReplaceQuestion => PAIRING_REPLACE_QUESTION.plain(),
            Self::ReplaceConfirm => PAIRING_REPLACE_CONFIRM.plain(),
            Self::ReplaceCancel => PAIRING_REPLACE_CANCEL.plain(),
        }
    }
}

impl NotHere {
    /// Why a card offers no answer.
    pub fn message(self) -> Message {
        match self {
            Self::Unreadable => NOT_HERE_UNREADABLE.plain(),
            Self::TrustUnreadable => NOT_HERE_TRUST_UNREADABLE.plain(),
            Self::NotThisDevice => NOT_HERE_NOT_THIS_DEVICE.plain(),
            Self::OnTheComputer => NOT_HERE_ON_THE_COMPUTER.plain(),
        }
    }
}

impl WayOut {
    /// What a person can do about a card that offers no answer.
    pub fn message(self) -> Message {
        match self {
            Self::CancelTheTurn => WAY_CANCEL.plain(),
            Self::NewSession => WAY_NEW_SESSION.plain(),
            Self::AnotherDevice => WAY_ANOTHER_DEVICE.plain(),
        }
    }
}

impl Intent {
    /// What a write does to the file, which names the card.
    pub fn message(self) -> Message {
        match self {
            Self::Create => INTENT_CREATE.plain(),
            Self::Overwrite => INTENT_OVERWRITE.plain(),
            Self::Edit => INTENT_EDIT.plain(),
            Self::Remove => INTENT_REMOVE.plain(),
        }
    }
}

/// The words that stand by themselves on a screen or a card, with no state to choose among.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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

impl Label {
    pub fn message(self) -> Message {
        match self {
            Self::ComposerLabel => COMPOSER_LABEL.plain(),
            Self::ComposerPlaceholder => COMPOSER_PLACEHOLDER.plain(),
            Self::CancelHint => CONTROL_CANCEL_HINT.plain(),
            Self::NewSession => CHAT_NEW_SESSION.plain(),
            Self::Working => CHAT_WORKING.plain(),
            Self::ReadyLede => CHAT_READY_LEDE.plain(),
            Self::Suggestions => CHAT_SUGGESTIONS.plain(),
            Self::SuggestSummarise => CHAT_SUGGEST_SUMMARISE.plain(),
            Self::SuggestFindABug => CHAT_SUGGEST_FIND_A_BUG.plain(),
            Self::Close => CHAT_CLOSE.plain(),
            Self::CloseRunning => CHAT_CLOSE_RUNNING.plain(),
            Self::CloseKeep => CHAT_CLOSE_KEEP.plain(),
            Self::Sessions => CHAT_SESSIONS.plain(),
            Self::CallsMade => CHAT_CALLS_MADE.plain(),
            Self::NoCalls => CHAT_NO_CALLS.plain(),
            Self::TryAgain => LINK_TRY_AGAIN.plain(),
            Self::Discard => LINK_DISCARD.plain(),
            Self::OpenSettings => LINK_OPEN_SETTINGS.plain(),
            Self::AnnounceTrust => ANNOUNCE_TRUST.plain(),
            Self::SessionAnswer => SESSION_ANSWER.plain(),
            Self::NotHereTitle => NOT_HERE_TITLE.plain(),
            Self::NotHereKind => NOT_HERE_KIND.plain(),
            Self::Reject => CARD_REJECT.plain(),
            Self::Scroll => CARD_SCROLL.plain(),
            Self::PrivateValue => CARD_PRIVATE_VALUE.plain(),
            Self::Ambient => CARD_AMBIENT.plain(),
            Self::Lent => CARD_LENT.plain(),
            Self::WritePath => WRITE_PATH.plain(),
            Self::WriteEffect => WRITE_EFFECT.plain(),
            Self::LineEndings => WRITE_LINE_ENDINGS.plain(),
            Self::SinceCheckout => WRITE_SINCE_CHECKOUT.plain(),
            Self::Credentials => WRITE_CREDENTIALS.plain(),
            Self::UntrustedHeading => UNTRUSTED_HEADING.plain(),
            Self::UntrustedDetail => UNTRUSTED_DETAIL.plain(),
            Self::ApproveWrite => APPROVE_WRITE.plain(),
            Self::QuarantineHeading => QUARANTINE_HEADING.plain(),
            Self::QuarantineLabel => QUARANTINE_LABEL.plain(),
            Self::QuarantineOrigin => QUARANTINE_ORIGIN.plain(),
            Self::Withheld => ROW_WITHHELD.plain(),
            Self::PromptAutomatic => PROMPT_AUTOMATIC.plain(),
            Self::PromptConsolidation => PROMPT_CONSOLIDATION.plain(),
            Self::FromOutside => CALL_FROM_OUTSIDE.plain(),
            Self::RunAsWritten => RUN_AS_WRITTEN.plain(),
            Self::RunPlan => RUN_PLAN.plain(),
            Self::RunName => RUN_NAME.plain(),
            Self::RunResolvesTo => RUN_RESOLVES_TO.plain(),
            Self::RunNotResolved => RUN_NOT_RESOLVED.plain(),
            Self::RunRuns => RUN_RUNS.plain(),
            Self::RunDirectory => RUN_DIRECTORY.plain(),
            Self::RunWrites => RUN_WRITES.plain(),
            Self::RunInput => RUN_INPUT.plain(),
            Self::RunPrivateData => RUN_PRIVATE_DATA.plain(),
            Self::RunProtected => RUN_PROTECTED.plain(),
            Self::RunNotConfined => RUN_NOT_CONFINED.plain(),
            Self::RunCoversOnce => RUN_COVERS_ONCE.plain(),
            Self::ApproveOnce => APPROVE_ONCE.plain(),
            Self::FetchConnectsTo => FETCH_CONNECTS_TO.plain(),
            Self::FetchAddress => FETCH_ADDRESS.plain(),
            Self::FetchRedirected => FETCH_REDIRECTED.plain(),
            Self::FetchCaption => FETCH_CAPTION.plain(),
            Self::ApproveFetch => APPROVE_FETCH.plain(),
            Self::AskHint => ASK_HINT.plain(),
            Self::AskType => ASK_TYPE.plain(),
            Self::AskTypeOwn => ASK_TYPE_OWN.plain(),
            Self::AskDecline => ASK_DECLINE.plain(),
            Self::AskSend => ASK_SEND.plain(),
            Self::TrustTitle => TRUST_TITLE.plain(),
            Self::TrustQuestion => TRUST_QUESTION.plain(),
            Self::TrustDirectory => TRUST_DIRECTORY.plain(),
            Self::TrustNotKept => TRUST_NOT_KEPT.plain(),
            Self::TrustKeptIn => TRUST_KEPT_IN.plain(),
            Self::TrustKeptExplained => TRUST_KEPT_EXPLAINED.plain(),
            Self::TrustYesExplained => TRUST_YES_EXPLAINED.plain(),
            Self::TrustNoExplained => TRUST_NO_EXPLAINED.plain(),
            Self::TrustNo => TRUST_NO.plain(),
            Self::TrustYes => TRUST_YES.plain(),
            Self::StoppedTitle => STOPPED_TITLE.plain(),
            Self::StoppedPast => STOPPED_PAST.plain(),
        }
    }
}

/// The prompts an empty session offers, in the order they are shown, which the platform fills the
/// composer with when one is chosen. They are offered where [`crate::screens::Chat::suggestions`]
/// says so.
pub fn suggested_prompts() -> Vec<Message> {
    vec![
        Label::SuggestSummarise.message(),
        Label::SuggestFindABug.message(),
    ]
}

/// What the person types on the computer to let the phone go on in `session`.
pub fn stopped_how(session: Vec<Segment>) -> Message {
    STOPPED_HOW.say(vec![Fill::Runs(session)])
}

impl Went {
    /// What went past, in the phone's words.
    pub fn message(self) -> Message {
        match self {
            Self::ProjectDirectory => WENT_PROJECT_DIRECTORY.plain(),
            Self::OpenDirectories => WENT_OPEN_DIRECTORIES.plain(),
            Self::TrustedPaths => WENT_TRUSTED_PATHS.plain(),
            Self::DistrustedPaths => WENT_DISTRUSTED_PATHS.plain(),
            Self::UndecidedPaths => WENT_UNDECIDED_PATHS.plain(),
            Self::Programs => WENT_PROGRAMS.plain(),
            Self::ExposedFiles => WENT_EXPOSED_FILES.plain(),
            Self::McpServers => WENT_MCP_SERVERS.plain(),
            Self::References => WENT_REFERENCES.plain(),
            Self::SkillDirectories => WENT_SKILL_DIRECTORIES.plain(),
            Self::Checkouts => WENT_CHECKOUTS.plain(),
            Self::LanguageServers => WENT_LANGUAGE_SERVERS.plain(),
            Self::StandingAnswers => WENT_STANDING_ANSWERS.plain(),
            Self::AllowRules => WENT_ALLOW_RULES.plain(),
            Self::AskRules => WENT_ASK_RULES.plain(),
            Self::DenyRules => WENT_DENY_RULES.plain(),
            Self::SandboxMode => WENT_SANDBOX_MODE.plain(),
            Self::PermissionMode => WENT_PERMISSION_MODE.plain(),
            Self::ReadsOutsideTheWorkspace => WENT_READS_OUTSIDE.plain(),
            Self::AutomaticVetting => WENT_AUTOMATIC_VETTING.plain(),
            Self::ConfinedLines => WENT_CONFINED_LINES.plain(),
            Self::Unknown => WENT_UNKNOWN.plain(),
        }
    }
}

/// The client that acted last, named by the person who named it.
pub fn acted_last(name: Vec<Segment>) -> Message {
    CHAT_ACTED_LAST.say(vec![Fill::Runs(name)])
}

/// How many earlier rows the view no longer keeps, said above the first row kept.
pub fn omitted(count: u64) -> Message {
    CHAT_OMITTED.say(vec![Fill::Count(count)])
}

/// What an empty session says it is ready in.
pub fn ready_in(workspace: Vec<Segment>) -> Message {
    CHAT_READY_IN.say(vec![Fill::Runs(workspace)])
}

/// The project a session works in, as the composer's strip names it.
pub fn project(workspace: Vec<Segment>) -> Message {
    COMPOSER_PROJECT.say(vec![Fill::Runs(workspace)])
}

/// How much of a quarantined preview is shown, of how many lines there are.
pub fn preview(shown: u64, lines: u64) -> Message {
    QUARANTINE_PREVIEW.say(vec![Fill::Count(shown), Fill::Count(lines)])
}

/// The row of a watch that fired.
pub fn watch(number: u64, path: Vec<Segment>) -> Message {
    PROMPT_WATCH.say(vec![Fill::Count(number), Fill::Runs(path)])
}

/// The row of a file the person attached.
pub fn attached(path: Vec<Segment>) -> Message {
    PROMPT_ATTACHED.say(vec![Fill::Runs(path)])
}

/// The row of a vetted file the person promoted.
pub fn vetted(reference: Vec<Segment>) -> Message {
    PROMPT_VETTED.say(vec![Fill::Runs(reference)])
}

/// What a write does to its file: it changes one that exists, or makes a new one.
pub fn effect(existing: bool) -> Message {
    if existing {
        WRITE_EFFECT_EXISTING.plain()
    } else {
        WRITE_EFFECT_NEW.plain()
    }
}

/// How many lines a write adds and removes, and whether the counts are exact.
pub fn counts(added: u64, removed: u64, exact: bool) -> Message {
    let fills = vec![Fill::Count(added), Fill::Count(removed)];
    if exact {
        WRITE_COUNTS.say(fills)
    } else {
        WRITE_COUNTS_APPROXIMATE.say(fills)
    }
}

/// The note an isolated reader left on a write, by how many lines it has.
pub fn remark(lines: u64) -> Message {
    WRITE_REMARK.say(vec![Fill::Count(lines)])
}

/// How many characters in the changed lines draw as nothing and are written out.
pub fn hidden(count: u64) -> Message {
    WRITE_HIDDEN.say(vec![Fill::Count(count)])
}

/// What names a line a write adds, for a screen reader.
pub fn added_line(text: Vec<Segment>) -> Message {
    CHANGE_ADDED.say(vec![Fill::Runs(text)])
}

/// What names a line a write removes, for a screen reader.
pub fn removed_line(text: Vec<Segment>) -> Message {
    CHANGE_REMOVED.say(vec![Fill::Runs(text)])
}

/// What names a line a write keeps, for a screen reader.
pub fn kept_line(text: Vec<Segment>) -> Message {
    CHANGE_KEPT.say(vec![Fill::Runs(text)])
}

/// What a command reaches that nothing holds: the kind and the word that named it.
pub fn ambient_entry(authority: Vec<Segment>, named: Vec<Segment>) -> Message {
    CARD_AMBIENT_ENTRY.say(vec![Fill::Runs(authority), Fill::Runs(named)])
}

/// How many unchanged lines of a diff are not shown.
pub fn elided(count: u64) -> Message {
    CHANGE_ELIDED.say(vec![Fill::Count(count)])
}

/// The heading of the steps of a command, by how many there are.
pub fn programs(count: u64) -> Message {
    RUN_PROGRAMS.say(vec![Fill::Count(count)])
}

/// The heading of the agent's questions, by how many there are.
pub fn questions(count: u64) -> Message {
    ASK_TITLE.say(vec![Fill::Count(count)])
}

/// What names the person's own answer to one of the agent's questions, by its header.
pub fn own_answer(header: Vec<Segment>) -> Message {
    ASK_OWN_LABEL.say(vec![Fill::Runs(header)])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    /// Every message the functions above can give, by the spec it comes from.
    fn given() -> Vec<Message> {
        let runs = || {
            vec![Segment {
                text: "x".into(),
                escaped: false,
            }]
        };
        let mut given = vec![
            Note::AnswerTrust.message(),
            Note::TrustOnTheComputer.message(),
            Note::WatchOnly.message(),
            Problem::NotWaiting.message(),
            Problem::TurnRunning.message(),
            Problem::Refused { code: runs() }.message(),
            Problem::NotSent { detail: runs() }.message(),
            Problem::NothingStopped.message(),
            Problem::Failed.message(),
            omitted(2),
            ready_in(runs()),
            acted_last(runs()),
            project(runs()),
            preview(1, 2),
            watch(1, runs()),
            attached(runs()),
            vetted(runs()),
            effect(true),
            effect(false),
            counts(1, 2, true),
            counts(1, 2, false),
            remark(2),
            hidden(2),
            elided(2),
            programs(2),
            added_line(runs()),
            removed_line(runs()),
            kept_line(runs()),
            ambient_entry(runs(), runs()),
            questions(2),
            own_answer(runs()),
            failure(true),
            failure(false),
            AskedKind::Other.announcement(),
        ];
        for reason in [
            EndReason::Detached,
            EndReason::ConnectionLost,
            EndReason::SequenceGap,
            EndReason::ProtocolError,
        ] {
            given.push(reason.message());
            given.push(Note::Ended(reason).message());
        }
        for control in [Control::Send, Control::Cancel, Control::NotOffered] {
            given.extend(control.message());
        }
        for kind in [
            AskedKind::Write,
            AskedKind::Run,
            AskedKind::Fetch,
            AskedKind::Ask,
            AskedKind::Other,
        ] {
            given.push(kind.message());
            given.push(kind.announcement());
        }
        for state in [
            ApprovalState::Waiting,
            ApprovalState::Approved,
            ApprovalState::Rejected,
            ApprovalState::Answered,
            ApprovalState::Resolved,
        ] {
            given.push(state.message());
        }
        for state in [
            CallState::Running,
            CallState::Unfinished,
            CallState::Done,
            CallState::Failed,
        ] {
            given.push(state.message());
        }
        for reach in [Reach::NoModel, Reach::NotThePlanner] {
            given.push(reach.message());
        }
        for kind in [
            RowKind::Prompt,
            RowKind::Narration,
            RowKind::Quarantined,
            RowKind::Approval,
            RowKind::Reply,
            RowKind::Error,
            RowKind::Activity,
        ] {
            given.push(unreadable(kind));
        }
        given.extend(given_stopped());
        given.extend(given_lists());
        given
    }

    /// The messages of a session the host stopped this phone for.
    fn given_stopped() -> Vec<Message> {
        let session = vec![Segment {
            text: "s1".into(),
            escaped: false,
        }];
        let mut given = vec![
            Note::Stopped.message(),
            Problem::stopped("s1").message(),
            Problem::KeptOut.message(),
            Problem::PastCeilingAtStart.message(),
            stopped_how(session),
        ];
        given.extend(Went::EVERY.map(Went::message));
        given
    }

    /// The messages of the sessions list, the link and a card that offers no answer.
    fn given_lists() -> Vec<Message> {
        let mut given = Vec::new();
        for state in [
            SessionState::NeedsSetup,
            SessionState::Ready,
            SessionState::Working,
            SessionState::NeedsYourAnswer,
            SessionState::Done,
            SessionState::Failed,
            SessionState::Cancelled,
            SessionState::Closed,
            SessionState::Stopped,
        ] {
            given.push(state.message());
        }
        for status in [
            ListStatus::Asking,
            ListStatus::NotKept,
            ListStatus::Empty,
            ListStatus::Listed,
            ListStatus::Failed,
            ListStatus::Stale,
        ] {
            given.extend(status.message());
        }
        for link in [
            Link::NotPaired,
            Link::Background,
            Link::Connecting,
            Link::Connected,
            Link::Waiting { past_bound: false },
            Link::Waiting { past_bound: true },
            Link::NotThePairedHost,
            Link::NoLongerAccepted,
        ] {
            given.push(link.message());
        }
        for why in [
            NotHere::Unreadable,
            NotHere::TrustUnreadable,
            NotHere::NotThisDevice,
            NotHere::OnTheComputer,
        ] {
            given.push(why.message());
        }
        for way in [
            WayOut::CancelTheTurn,
            WayOut::NewSession,
            WayOut::AnotherDevice,
        ] {
            given.push(way.message());
        }
        for note in [
            PairingNote::InvitationLabel,
            PairingNote::InvitationHint,
            PairingNote::InvitationUnreadable,
            PairingNote::HostAddress,
            PairingNote::HostKey,
            PairingNote::Pair,
            PairingNote::CodeInstruction,
            PairingNote::Waiting,
            PairingNote::Paired,
            PairingNote::Refused,
            PairingNote::KeyDiffers,
            PairingNote::NoSecureLock,
            PairingNote::NoRoute,
            PairingNote::NotAccepted,
            PairingNote::ClosedBeforeHandshake,
            PairingNote::WorkspaceLabel,
            PairingNote::WorkspaceHint,
            PairingNote::LocalNetworkDenied,
            PairingNote::KeyUnavailable,
            PairingNote::Failed,
            PairingNote::ReplaceQuestion,
            PairingNote::ReplaceConfirm,
            PairingNote::ReplaceCancel,
        ] {
            given.push(note.message());
        }
        for intent in [
            Intent::Create,
            Intent::Overwrite,
            Intent::Edit,
            Intent::Remove,
        ] {
            given.push(intent.message());
        }
        given
    }

    /// Every message, by its id, is one the list the catalogs are held to names, and each is
    /// given with the holes its spec says.
    #[test]
    fn every_message_a_state_gives_is_one_the_catalogs_are_held_to() {
        let listed: BTreeSet<&str> = ALL.iter().map(|spec| spec.id).collect();
        assert_eq!(listed.len(), ALL.len(), "an id is named twice");
        for message in given() {
            assert!(listed.contains(message.spec.id), "{}", message.spec.id);
            assert_eq!(message.fills.len(), message.spec.holes.len());
        }
    }

    /// Each message's name is its id without `phone-`, in camel case, which is how the bindings join it
    /// to the phone's own list.
    #[test]
    fn each_message_has_the_name_its_id_gives() {
        for spec in ALL {
            let camel: String = spec
                .id
                .trim_start_matches("phone-")
                .split('-')
                .map(|word| {
                    let mut chars = word.chars();
                    chars
                        .next()
                        .map(|first| first.to_ascii_uppercase().to_string() + chars.as_str())
                        .unwrap_or_default()
                })
                .collect();
            assert_eq!(format!("{:?}", spec.name), camel, "{}", spec.id);
        }
    }

    /// Every message the list names is given by some state or label: a message the presenter names
    /// and nothing says is a word nobody reads.
    #[test]
    fn every_message_in_the_list_is_said_by_something() {
        let mut said: BTreeSet<&str> = given().iter().map(|message| message.spec.id).collect();
        for (label, _) in LABEL_IDS {
            said.insert(label.message().spec.id);
        }
        let unsaid: Vec<&str> = ALL
            .iter()
            .map(|spec| spec.id)
            .filter(|id| !said.contains(id))
            .collect();
        assert!(unsaid.is_empty(), "no state or label says {unsaid:?}");
    }

    /// The ids a list of states is said by, in order.
    fn ids(messages: impl IntoIterator<Item = Message>) -> Vec<&'static str> {
        messages
            .into_iter()
            .map(|message| message.spec.id)
            .collect()
    }

    /// The line above the composer: each state is said by the message of its own name, so a card
    /// never reads "Approved" for a question that was rejected. A missed update and an unreadable
    /// one both mean the session fell out of step, so they share a message.
    #[test]
    fn each_line_above_the_composer_is_said_by_its_own_message() {
        let ended = [
            EndReason::Detached,
            EndReason::ConnectionLost,
            EndReason::SequenceGap,
            EndReason::ProtocolError,
        ];
        assert_eq!(
            ids(ended.map(EndReason::message)),
            [
                "phone-note-detached",
                "phone-note-connection-lost",
                "phone-note-fell-out-of-step",
                "phone-note-fell-out-of-step",
            ]
        );
        assert_eq!(
            ids([Control::Send, Control::Cancel, Control::NotOffered]
                .into_iter()
                .filter_map(Control::message)),
            ["phone-control-send", "phone-control-cancel"]
        );
        // The line above the composer is a `Note`, which says an end or a problem as they are.
        assert_eq!(
            ids(ended.map(|reason| Note::Ended(reason).message())),
            [
                "phone-note-detached",
                "phone-note-connection-lost",
                "phone-note-fell-out-of-step",
                "phone-note-fell-out-of-step",
            ]
        );
        assert_eq!(
            ids([
                Note::Problem(Problem::TurnRunning).message(),
                Note::Problem(Problem::Failed).message(),
            ]),
            ["phone-problem-turn-running", "phone-problem-failed"]
        );
        let code = vec![Segment {
            text: "c".into(),
            escaped: false,
        }];
        let noted = Note::Problem(Problem::Refused { code: code.clone() }).message();
        assert_eq!(
            (noted.spec.id, noted.fills),
            ("phone-problem-refused", vec![Fill::Runs(code.clone())])
        );
        let refused = Problem::Refused { code: code.clone() }.message();
        let not_sent = Problem::NotSent {
            detail: code.clone(),
        }
        .message();
        assert_eq!(
            (refused.spec.id, refused.fills),
            ("phone-problem-refused", vec![Fill::Runs(code.clone())])
        );
        assert_eq!(
            (not_sent.spec.id, not_sent.fills),
            ("phone-problem-not-sent", vec![Fill::Runs(code)])
        );
        assert_eq!(
            ids([
                Problem::NotWaiting.message(),
                Problem::TurnRunning.message(),
                Problem::NothingStopped.message(),
                Problem::Failed.message(),
                Note::AnswerTrust.message(),
                Note::TrustOnTheComputer.message(),
                Note::WatchOnly.message(),
            ]),
            [
                "phone-problem-not-waiting",
                "phone-problem-turn-running",
                "phone-problem-nothing-stopped",
                "phone-problem-failed",
                "phone-note-answer-trust",
                "phone-note-trust-on-computer",
                "phone-note-watch-only",
            ]
        );
    }

    /// A card that offers no answer, and the kind of question a card or a row is about. A
    /// question of a kind with no card of its own is called a question, like the agent's.
    #[expect(
        clippy::too_many_lines,
        reason = "one table of each state and the id of its message, which reads as a table"
    )]
    #[test]
    fn each_reason_a_card_offers_no_answer_and_each_kind_is_said_by_its_own_message() {
        let whys = [
            NotHere::Unreadable,
            NotHere::TrustUnreadable,
            NotHere::NotThisDevice,
            NotHere::OnTheComputer,
        ];
        assert_eq!(
            ids(whys.map(NotHere::message)),
            [
                "phone-not-here-unreadable",
                "phone-not-here-trust-unreadable",
                "phone-not-here-not-this-device",
                "phone-not-here-on-the-computer",
            ]
        );
        let ways = [
            WayOut::CancelTheTurn,
            WayOut::NewSession,
            WayOut::AnotherDevice,
        ];
        assert_eq!(
            ids(ways.map(WayOut::message)),
            [
                "phone-way-cancel",
                "phone-way-new-session",
                "phone-way-another-device",
            ]
        );
        let notes = [
            PairingNote::InvitationLabel,
            PairingNote::InvitationHint,
            PairingNote::InvitationUnreadable,
            PairingNote::HostAddress,
            PairingNote::HostKey,
            PairingNote::Pair,
            PairingNote::CodeInstruction,
            PairingNote::Waiting,
            PairingNote::Paired,
            PairingNote::Refused,
            PairingNote::KeyDiffers,
            PairingNote::NoSecureLock,
            PairingNote::NoRoute,
            PairingNote::NotAccepted,
            PairingNote::ClosedBeforeHandshake,
            PairingNote::WorkspaceLabel,
            PairingNote::WorkspaceHint,
            PairingNote::LocalNetworkDenied,
            PairingNote::KeyUnavailable,
            PairingNote::Failed,
            PairingNote::ReplaceQuestion,
            PairingNote::ReplaceConfirm,
            PairingNote::ReplaceCancel,
        ];
        assert_eq!(
            ids(notes.map(PairingNote::message)),
            [
                "phone-pairing-invitation-label",
                "phone-pairing-invitation-hint",
                "phone-pairing-invitation-unreadable",
                "phone-pairing-host-address",
                "phone-pairing-host-key",
                "phone-pairing-pair",
                "phone-pairing-code-instruction",
                "phone-pairing-waiting",
                "phone-pairing-paired",
                "phone-pairing-refused",
                "phone-pairing-key-differs",
                "phone-pairing-no-secure-lock",
                "phone-pairing-no-route",
                "phone-pairing-not-accepted",
                "phone-pairing-closed-before-handshake",
                "phone-pairing-workspace-label",
                "phone-pairing-workspace-hint",
                "phone-pairing-local-network-denied",
                "phone-pairing-key-unavailable",
                "phone-pairing-failed",
                "phone-pairing-replace-question",
                "phone-pairing-replace-confirm",
                "phone-pairing-replace-cancel",
            ]
        );
        let asked = [
            AskedKind::Write,
            AskedKind::Run,
            AskedKind::Fetch,
            AskedKind::Ask,
            AskedKind::Other,
        ];
        assert_eq!(
            ids(asked.map(AskedKind::message)),
            [
                "phone-kind-write",
                "phone-kind-run",
                "phone-kind-fetch",
                "phone-kind-ask",
                "phone-kind-ask",
            ]
        );
        assert_eq!(
            ids(asked.map(AskedKind::announcement)),
            [
                "phone-announce-write",
                "phone-announce-run",
                "phone-announce-fetch",
                "phone-announce-ask",
                "phone-announce-ask",
            ]
        );
    }

    /// Each state of a row is said by the message of its own name, so a rejected question
    /// never reads "Approved" in its row.
    #[test]
    fn each_state_of_a_row_is_said_by_its_own_message() {
        let approvals = [
            ApprovalState::Waiting,
            ApprovalState::Approved,
            ApprovalState::Rejected,
            ApprovalState::Answered,
            ApprovalState::Resolved,
        ];
        assert_eq!(
            ids(approvals.map(ApprovalState::message)),
            [
                "phone-approval-waiting",
                "phone-approval-approved",
                "phone-approval-rejected",
                "phone-approval-answered",
                "phone-approval-resolved",
            ]
        );
        let calls = [
            CallState::Running,
            CallState::Unfinished,
            CallState::Done,
            CallState::Failed,
        ];
        assert_eq!(
            ids(calls.map(CallState::message)),
            [
                "phone-call-running",
                "phone-call-unfinished",
                "phone-call-done",
                "phone-call-failed",
            ]
        );
        let intents = [
            Intent::Create,
            Intent::Overwrite,
            Intent::Edit,
            Intent::Remove,
        ];
        assert_eq!(
            ids(intents.map(Intent::message)),
            [
                "phone-intent-create",
                "phone-intent-overwrite",
                "phone-intent-edit",
                "phone-intent-remove",
            ]
        );
        assert_eq!(
            ids([Reach::NoModel, Reach::NotThePlanner].map(Reach::message)),
            ["phone-reach-no-model", "phone-reach-not-planner"]
        );
    }

    /// The states of the sessions list and of the link to the host, each said by the message of
    /// its own name.
    #[test]
    fn each_state_of_the_sessions_list_and_the_link_is_said_by_its_own_message() {
        let sessions = [
            SessionState::NeedsSetup,
            SessionState::Ready,
            SessionState::Working,
            SessionState::NeedsYourAnswer,
            SessionState::Done,
            SessionState::Failed,
            SessionState::Cancelled,
            SessionState::Closed,
            SessionState::Stopped,
        ];
        assert_eq!(
            ids(sessions.map(SessionState::message)),
            [
                "phone-session-needs-setup",
                "phone-session-ready",
                "phone-session-working",
                "phone-session-needs-answer",
                "phone-session-done",
                "phone-session-failed",
                "phone-session-cancelled",
                "phone-session-closed",
                "phone-session-stopped",
            ]
        );
        let statuses = [
            ListStatus::Asking,
            ListStatus::NotKept,
            ListStatus::Empty,
            ListStatus::Failed,
            ListStatus::Stale,
        ];
        assert_eq!(
            ids(statuses.into_iter().filter_map(ListStatus::message)),
            [
                "phone-list-asking",
                "phone-list-not-kept",
                "phone-list-empty",
                "phone-list-failed",
                "phone-list-stale",
            ]
        );
        assert!(ListStatus::Listed.message().is_none());
        let links = [
            Link::NotPaired,
            Link::Background,
            Link::Connecting,
            Link::Connected,
            Link::Waiting { past_bound: false },
            Link::Waiting { past_bound: true },
            Link::NotThePairedHost,
            Link::NoLongerAccepted,
        ];
        assert_eq!(
            ids(links.map(Link::message)),
            [
                "phone-link-not-paired",
                "phone-link-background",
                "phone-link-connecting",
                "phone-link-connected",
                "phone-link-waiting",
                "phone-link-waiting-long",
                "phone-link-not-the-paired-host",
                "phone-link-no-longer-accepted",
            ]
        );
    }

    /// The empty session offers its prompts in the order they are shown, each by the message of its
    /// own name, so a person is not offered "Find and fix a bug" under the words of the other.
    #[test]
    fn the_prompts_an_empty_session_offers_are_said_in_the_order_they_are_shown() {
        let ids: Vec<&str> = suggested_prompts()
            .iter()
            .map(|message| message.spec.id)
            .collect();
        assert_eq!(
            ids,
            [
                "phone-chat-suggest-summarise",
                "phone-chat-suggest-find-a-bug"
            ]
        );
        assert!(
            suggested_prompts()
                .iter()
                .all(|message| message.fills.is_empty())
        );
    }

    /// Each fixed word is said by the message of its own name, so a swap of two labels, such as
    /// the buttons that approve and reject, would show the wrong word on a decision card.
    #[test]
    fn each_label_is_said_by_its_own_message() {
        for (label, id) in LABEL_IDS {
            assert_eq!(label.message().spec.id, *id, "{label:?}");
        }
    }

    /// What a stopped session says is said by messages of their own, one for each thing that can
    /// have gone past, and the how takes the session the person names on the computer.
    #[test]
    fn each_thing_a_stopped_session_says_has_its_own_message() {
        let ids: Vec<&str> = Went::EVERY
            .iter()
            .map(|went| went.message().spec.id)
            .collect();
        assert_eq!(
            ids,
            [
                "phone-went-project-directory",
                "phone-went-open-directories",
                "phone-went-trusted-paths",
                "phone-went-distrusted-paths",
                "phone-went-undecided-paths",
                "phone-went-programs",
                "phone-went-exposed-files",
                "phone-went-mcp-servers",
                "phone-went-references",
                "phone-went-skill-directories",
                "phone-went-checkouts",
                "phone-went-language-servers",
                "phone-went-standing-answers",
                "phone-went-allow-rules",
                "phone-went-ask-rules",
                "phone-went-deny-rules",
                "phone-went-sandbox-mode",
                "phone-went-permission-mode",
                "phone-went-reads-outside",
                "phone-went-automatic-vetting",
                "phone-went-confined-lines",
                "phone-went-unknown",
            ]
        );
        let session = vec![Segment {
            text: "s1".into(),
            escaped: false,
        }];
        let how = stopped_how(session.clone());
        assert_eq!(
            (how.spec.id, how.fills),
            ("phone-stopped-how", vec![Fill::Runs(session.clone())])
        );
        assert_eq!(Note::Stopped.message().spec.id, "phone-note-stopped");
        assert_eq!(
            Problem::stopped("s1").message().spec.id,
            "phone-problem-stopped"
        );
        assert_eq!(Problem::KeptOut.message().spec.id, "phone-problem-kept-out");
        assert_eq!(
            Problem::PastCeilingAtStart.message().spec.id,
            "phone-problem-past-ceiling-at-start"
        );
    }

    /// A message with holes is filled in the order the message reads them, so "added" and "removed"
    /// are not swapped, and each function gives the message of its own name.
    #[test]
    fn the_functions_fill_the_holes_in_the_order_the_message_reads_them() {
        let runs = |text: &str| {
            vec![Segment {
                text: text.into(),
                escaped: false,
            }]
        };
        let words = |text: &str| Fill::Runs(runs(text));
        let fills = |message: Message| (message.spec.id, message.fills);
        assert_eq!(
            fills(omitted(3)),
            ("phone-chat-omitted", vec![Fill::Count(3)])
        );
        assert_eq!(
            fills(preview(1, 2)),
            (
                "phone-quarantine-preview",
                vec![Fill::Count(1), Fill::Count(2)]
            )
        );
        assert_eq!(
            fills(counts(2, 1, true)),
            ("phone-write-counts", vec![Fill::Count(2), Fill::Count(1)])
        );
        assert_eq!(
            fills(counts(2, 1, false)),
            (
                "phone-write-counts-approximate",
                vec![Fill::Count(2), Fill::Count(1)]
            )
        );
        assert_eq!(
            fills(watch(7, runs("p"))),
            ("phone-prompt-watch", vec![Fill::Count(7), words("p")])
        );
        assert_eq!(
            fills(ambient_entry(runs("a"), runs("n"))),
            ("phone-card-ambient-entry", vec![words("a"), words("n")])
        );
        for (message, id) in [
            (ready_in(runs("w")), "phone-chat-ready-in"),
            (acted_last(runs("w")), "phone-chat-acted-last"),
            (project(runs("w")), "phone-composer-project"),
            (attached(runs("w")), "phone-prompt-attached"),
            (vetted(runs("w")), "phone-prompt-vetted"),
            (own_answer(runs("w")), "phone-ask-own-label"),
            (added_line(runs("w")), "phone-change-added"),
            (removed_line(runs("w")), "phone-change-removed"),
            (kept_line(runs("w")), "phone-change-kept"),
        ] {
            assert_eq!(fills(message), (id, vec![words("w")]));
        }
        for (message, id) in [
            (remark(4), "phone-write-remark"),
            (hidden(4), "phone-write-hidden"),
            (elided(4), "phone-change-elided"),
            (programs(4), "phone-run-programs"),
            (questions(4), "phone-ask-title"),
        ] {
            assert_eq!(fills(message), (id, vec![Fill::Count(4)]));
        }
        assert_eq!(effect(true).spec.id, "phone-write-effect-existing");
        assert_eq!(effect(false).spec.id, "phone-write-effect-new");
        assert_eq!(failure(true).spec.id, "phone-failure-cancelled");
        assert_eq!(failure(false).spec.id, "phone-failure-failed");
        let unread = [
            (RowKind::Prompt, "phone-unreadable-prompt"),
            (RowKind::Narration, "phone-unreadable-narration"),
            (RowKind::Quarantined, "phone-unreadable-quarantined"),
            (RowKind::Approval, "phone-unreadable-approval"),
            (RowKind::Reply, "phone-unreadable-reply"),
            (RowKind::Error, "phone-unreadable-error"),
            (RowKind::Activity, "phone-unreadable-activity"),
        ];
        for (kind, id) in unread {
            assert_eq!(unreadable(kind).spec.id, id);
        }
    }

    /// Each fixed word and the id of the message that says it, written out so a swap of two
    /// labels, such as the buttons that approve and reject, fails a test.
    const LABEL_IDS: &[(Label, &str)] = &[
        (Label::ComposerLabel, "phone-composer-label"),
        (Label::ComposerPlaceholder, "phone-composer-placeholder"),
        (Label::CancelHint, "phone-control-cancel-hint"),
        (Label::NewSession, "phone-chat-new-session"),
        (Label::Working, "phone-chat-working"),
        (Label::ReadyLede, "phone-chat-ready-lede"),
        (Label::Suggestions, "phone-chat-suggestions-heading"),
        (Label::SuggestSummarise, "phone-chat-suggest-summarise"),
        (Label::SuggestFindABug, "phone-chat-suggest-find-a-bug"),
        (Label::Close, "phone-chat-close"),
        (Label::CloseRunning, "phone-chat-close-running"),
        (Label::CloseKeep, "phone-chat-close-keep"),
        (Label::Sessions, "phone-chat-sessions"),
        (Label::CallsMade, "phone-chat-calls-made"),
        (Label::NoCalls, "phone-chat-no-calls"),
        (Label::TryAgain, "phone-link-try-again"),
        (Label::Discard, "phone-link-discard"),
        (Label::OpenSettings, "phone-link-open-settings"),
        (Label::AnnounceTrust, "phone-announce-trust"),
        (Label::SessionAnswer, "phone-session-answer"),
        (Label::NotHereTitle, "phone-not-here-title"),
        (Label::NotHereKind, "phone-not-here-kind"),
        (Label::Reject, "phone-card-reject"),
        (Label::Scroll, "phone-card-scroll"),
        (Label::PrivateValue, "phone-card-private-value"),
        (Label::Ambient, "phone-card-ambient"),
        (Label::Lent, "phone-card-lent"),
        (Label::WritePath, "phone-write-path"),
        (Label::WriteEffect, "phone-write-effect"),
        (Label::LineEndings, "phone-write-line-endings"),
        (Label::SinceCheckout, "phone-write-since-checkout"),
        (Label::Credentials, "phone-write-credentials"),
        (Label::UntrustedHeading, "phone-untrusted-heading"),
        (Label::UntrustedDetail, "phone-untrusted-detail"),
        (Label::ApproveWrite, "phone-approve-write"),
        (Label::QuarantineHeading, "phone-quarantine-heading"),
        (Label::QuarantineLabel, "phone-quarantine-label"),
        (Label::QuarantineOrigin, "phone-quarantine-origin"),
        (Label::Withheld, "phone-row-withheld"),
        (Label::PromptAutomatic, "phone-prompt-automatic"),
        (Label::PromptConsolidation, "phone-prompt-consolidation"),
        (Label::FromOutside, "phone-call-from-outside"),
        (Label::RunAsWritten, "phone-run-as-written"),
        (Label::RunPlan, "phone-run-plan"),
        (Label::RunName, "phone-run-name"),
        (Label::RunResolvesTo, "phone-run-resolves-to"),
        (Label::RunNotResolved, "phone-run-not-resolved"),
        (Label::RunRuns, "phone-run-runs"),
        (Label::RunDirectory, "phone-run-directory"),
        (Label::RunWrites, "phone-run-writes"),
        (Label::RunInput, "phone-run-input"),
        (Label::RunPrivateData, "phone-run-private-data"),
        (Label::RunProtected, "phone-run-protected"),
        (Label::RunNotConfined, "phone-run-not-confined"),
        (Label::RunCoversOnce, "phone-run-covers-once"),
        (Label::ApproveOnce, "phone-approve-once"),
        (Label::FetchConnectsTo, "phone-fetch-connects-to"),
        (Label::FetchAddress, "phone-fetch-address"),
        (Label::FetchRedirected, "phone-fetch-redirected"),
        (Label::FetchCaption, "phone-fetch-caption"),
        (Label::ApproveFetch, "phone-approve-fetch"),
        (Label::AskHint, "phone-ask-hint"),
        (Label::AskType, "phone-ask-type"),
        (Label::AskTypeOwn, "phone-ask-type-own"),
        (Label::AskDecline, "phone-ask-decline"),
        (Label::AskSend, "phone-ask-send"),
        (Label::TrustTitle, "phone-trust-title"),
        (Label::TrustQuestion, "phone-trust-question"),
        (Label::TrustDirectory, "phone-trust-directory"),
        (Label::TrustNotKept, "phone-trust-not-kept"),
        (Label::TrustKeptIn, "phone-trust-kept-in"),
        (Label::TrustKeptExplained, "phone-trust-kept-explained"),
        (Label::TrustYesExplained, "phone-trust-yes-explained"),
        (Label::TrustNoExplained, "phone-trust-no-explained"),
        (Label::TrustNo, "phone-trust-no"),
        (Label::TrustYes, "phone-trust-yes"),
        (Label::StoppedTitle, "phone-stopped-title"),
        (Label::StoppedPast, "phone-stopped-past"),
    ];
}
