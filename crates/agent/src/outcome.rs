//! Safe failure details and distinct turn endings.

use crate::timing::Timing;
use bravebot_aichat::AccountFailure;
use bravebot_aichat::call::Conceded;
use bravebot_aichat::protocol::{CacheMissCounts, Cached, Costs, Usage};
pub use bravebot_net::TransportCause;

/// Which backend a request was sent to, as a closed set of words.
///
/// Chosen by this program from the variant of [`crate::backend::Backend`] that made the request,
/// so it names no host, address or account and nothing the service wrote
/// ([BACKEND-37](../../../docs/specs/backends.md#BACKEND-37)).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum BackendKind {
    /// The Brave endpoint.
    Aichat,
    /// AWS Bedrock.
    Bedrock,
    /// A gateway the settings configure.
    Gateway,
    /// A ChatGPT account.
    Chatgpt,
    /// An xAI account.
    Xai,
}

impl BackendKind {
    /// Every kind, in the order [`BackendKind::as_str`] lists them.
    pub const ALL: [BackendKind; 5] = [
        BackendKind::Aichat,
        BackendKind::Bedrock,
        BackendKind::Gateway,
        BackendKind::Chatgpt,
        BackendKind::Xai,
    ];

    /// The fixed word a session record keeps for this kind ([SESSION-11](../../../docs/specs/sessions.md#SESSION-11)).
    pub fn as_str(self) -> &'static str {
        match self {
            BackendKind::Aichat => "aichat",
            BackendKind::Bedrock => "bedrock",
            BackendKind::Gateway => "gateway",
            BackendKind::Chatgpt => "chatgpt",
            BackendKind::Xai => "xai",
        }
    }

    /// The kind a record's word names, or `None` for a word that names none, as in a record edited
    /// by hand.
    pub fn named(word: &str) -> Option<BackendKind> {
        BackendKind::ALL
            .into_iter()
            .find(|kind| kind.as_str() == word)
    }
}

/// Fixed failure categories, distinguished by what the user can do about them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    /// The service would not accept the credentials the request was signed with.
    Unauthorized,
    /// The account behind the credential has no credit or has reached a spending limit: a status
    /// 402, or the billing failure a service reports by its code. Chosen from the status the
    /// network layer parsed or from a closed list of codes, so nothing the service wrote is in it.
    Billing,
    /// The service asked for fewer requests.
    RateLimited,
    /// The service was reached and could not answer.
    Unavailable,
    /// The service rejected the request as it stood.
    Refused,
    /// The request did not complete a round trip.
    Transport,
    /// The reply stopped before the service said it was finished.
    Incomplete,
    /// The reply arrived and was not the shape it had to be, or carried nothing usable.
    Undecodable,
    /// The service reported a failure this build has no name for. Chosen only as the fixed
    /// fallback of a closed list of known codes, so nothing the service wrote decides it or is
    /// kept in it.
    Unrecognised,
    /// The model reached its output ceiling before finishing.
    TooLong,
    /// Nothing local could send the request: no credential, no model, no usable address.
    Unconfigured,
    /// A gate in this process refused to let the request leave.
    Blocked,
    /// The workspace could not be used.
    Workspace,
    /// A failure inside this program.
    Internal,
}

impl Category {
    /// A fixed name for driver messages.
    pub fn name(self) -> &'static str {
        match self {
            Self::Unauthorized => "unauthorized",
            Self::Billing => "billing",
            Self::RateLimited => "rate-limited",
            Self::Unavailable => "unavailable",
            Self::Refused => "refused",
            Self::Transport => "transport",
            Self::Incomplete => "incomplete",
            Self::Undecodable => "undecodable",
            Self::Unrecognised => "unrecognised",
            Self::TooLong => "too-long",
            Self::Unconfigured => "unconfigured",
            Self::Blocked => "blocked",
            Self::Workspace => "workspace",
            Self::Internal => "internal",
        }
    }
}

/// Which refusal a service reported in the body of a reply that was answered with a success status,
/// as one of a closed set
/// ([BACKEND-37](../../../docs/specs/backends.md#BACKEND-37)).
///
/// Chosen by the client that read the reply, by comparing the code the service sent with the list it
/// holds, so no text from a reply is in it and it may be said back in this program's own words. A
/// refusal that arrived as a status is told by the status instead.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefusalKind {
    /// The service said the request was not valid.
    InvalidRequest,
    /// The service said the request was larger than it takes.
    RequestTooLarge,
    /// The service said what the request named was not found.
    NotFound,
    /// The service declined to write the reply.
    Declined,
    /// The conversation filled the model's window part way through the reply.
    ContextFull,
}

/// What is known about a failure, and nothing that is merely available.
///
/// Each field beyond the category is optional, and absent means unknown rather than zero. A
/// connection that never reached a server has no status. A counted call can report zero attempts
/// when preparation failed before egress; an uncounted error leaves attempts absent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is a separate fact about the failure, set by the code that saw it and \
              read by the front end that words it"
)]
pub struct Diagnosis {
    pub category: Category,
    /// The status the service answered with, where one arrived.
    pub status: Option<u16>,
    /// Which refusal the service reported in the body of a reply it had already answered with a
    /// success status, where that is how the failure arrived ([`RefusalKind`]).
    ///
    /// Absent for a refusal that came as a status, which [`Diagnosis::status`] tells, and for every
    /// failure that is not a refusal. Never from a reply's text.
    pub in_reply: Option<RefusalKind>,
    /// Requests handed to egress for this call, including retries and capability probes.
    /// Zero means preparation failed first. A policy refusal counts as an attempt.
    pub attempts: Option<u32>,
    /// The output ceiling that stopped the reply, where one did.
    ///
    /// This program's own configured figure rather than anything the service said, which is why
    /// it may be repeated: a person told only that a limit was reached is told nothing they can
    /// act on, and the number is what names the setting to raise. Absent for every other
    /// category, and absent where the ceiling is not known.
    pub ceiling: Option<u64>,
    /// How long the service asked for the next request to wait, where it said.
    ///
    /// A bounded duration the network layer read out of a `Retry-After` header and kept as a
    /// number, so it may be said back as a figure of this program's own wording and never as
    /// anything the service wrote. Absent where no header parsed or the status was not a
    /// rate limit.
    pub retry_after: Option<std::time::Duration>,
    /// Which failure of a ChatGPT account this was, where it was one of them
    /// ([CHATGPT-8](../../../docs/specs/chatgpt-sign-in.md#CHATGPT-8)).
    ///
    /// One of a closed set: a step of the sign-in, or a code the client that sent the request
    /// compared with a closed list. No text from a reply is in it, so a front end may word it as it
    /// words a category, and the category beside it stays the class the failure belongs to. Absent
    /// for every failure that did not come from the account, and never given to the planner.
    pub account: Option<AccountFailure>,
    /// Whether the request was made with the stored premium key, or needed one it could not get.
    ///
    /// Set by the client that made the request, from which host it addressed and whether it
    /// attached the key, and never from anything the service said. A front end uses it to word a
    /// refused credential as the premium key's own sentence
    /// ([BACKEND-37](../../../docs/specs/backends.md#BACKEND-37)). False for every failure of a
    /// request that carried no premium key, and never given to the planner.
    pub premium_key: bool,
    /// Whether this refusal of the request body repeats one an earlier turn of the same
    /// conversation met on another model, so the stored conversation may be what is refused.
    ///
    /// Set by `resume` from the conversation's own record of the earlier refusal (its status and
    /// the model name the person configured) and never from a reply. False for every other failure,
    /// and never given to the planner.
    pub repeats_an_earlier_turn: bool,
    /// Whether signing in to the AWS account again is what mends this failure: AWS would not
    /// resolve the sign-in, or answered a request signed with its credentials with a 401 or 403.
    ///
    /// Set from the error variant and the status the network layer parsed, and never from the
    /// text of the AWS CLI, a reply, a header or an address. False for a refused Bedrock API key,
    /// which has no session to sign in to ([BACKEND-77](../../../docs/specs/backends.md#BACKEND-77)).
    /// A front end uses it to name the AWS sign-in in the failure line
    /// ([BACKEND-37](../../../docs/specs/backends.md#BACKEND-37)). Never given to the planner.
    pub aws_sign_in: bool,
    /// The request fields the call left out of its later requests after the service refused them,
    /// in the order it gave them up
    /// ([BACKEND-37](../../../docs/specs/backends.md#BACKEND-37)).
    ///
    /// Written by the call driver from the status of a refusal and from what the request carried,
    /// one of a closed set of six, and never from a reply. Empty for every failure that tried
    /// nothing without, and never given to the planner.
    pub conceded: Conceded,
    /// Which backend the request went to, where the backend that made it said so.
    ///
    /// Set from the variant that sent the request and never from a reply or an address. Never
    /// given to the planner.
    pub backend: Option<BackendKind>,
    /// Where the backend that sent the request lets a person state `maxRetries`, which is a `provider`
    /// entry or, for an AWS account reached through the tier variables, `BRAVEBOT_BEDROCK_MAX_RETRIES`
    /// ([BACKEND-37](../../../docs/specs/backends.md#BACKEND-37)).
    ///
    /// Set from the variant that sent the request and the configuration it was selected with, and
    /// never from a reply or an address. A front end uses it to name that setting in the next step of
    /// a rate-limited failure. [`RetrySetting::None`] for the Brave endpoint, the Vertex service the
    /// environment names and the two sign-in accounts. Given to the planner only to name the setting
    /// a transport failure is changed by ([TURN-13](../../../docs/specs/turns.md#TURN-13)).
    pub retry_setting: RetrySetting,
    /// Which part of the request a transport failure ended: the connection, the wait for the reply
    /// to begin, or the gap between two pieces of it.
    ///
    /// Chosen by the network layer from the kind of error the transport raised, never from its
    /// text, a reply, a header or an address. Absent for every other category and for a transport
    /// failure that was not one of the three, such as a redirect chain that ran too long, a reply
    /// larger than a reply is read to, or a request whose thread ended without a reply.
    pub cause: Option<TransportCause>,
    /// Whether the client that sent the request does not send it again after this failure, whatever
    /// `maxRetries` and `retryWindowMs` say.
    ///
    /// Set from the kind of error: a transport failure the network layer marked as not worth
    /// another attempt, and a Bedrock reply that went quiet while the service may have been holding
    /// a tool's arguments back. Never from a reply. A front end uses it so that a failure no count
    /// sends again is not told to raise one.
    pub not_sent_again: bool,
    /// The gap between two pieces of a reply that was in force, where the reply went quiet for
    /// longer than it.
    ///
    /// The figure the person stated for the backend (`idleTimeoutMs`,
    /// `BRAVEBOT_BEDROCK_IDLE_TIMEOUT_MS`), or the default the network layer applies where they
    /// stated none. This program's own configuration, never anything the service said. Absent
    /// unless [`Diagnosis::cause`] is [`TransportCause::IdleGap`].
    pub idle_gap: Option<std::time::Duration>,
}

/// Where a person states how many times a request is sent again for the backend that failed.
///
/// One of a closed set chosen from the backend variant and its configuration
/// ([BACKEND-55](../../../docs/specs/backends.md#BACKEND-55)).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum RetrySetting {
    /// The backend has no such setting.
    #[default]
    None,
    /// `options.maxRetries` of the `provider` entry that names the backend.
    Entry,
    /// `BRAVEBOT_BEDROCK_MAX_RETRIES`, for an AWS account reached through the tier variables.
    Variable,
}

/// A wait a service asked for, in the minutes a person is told, rounded up so a limit that lifts in
/// seconds is not read as one that has already lifted.
pub fn minutes_to_wait(wait: std::time::Duration) -> u64 {
    wait.as_secs().div_ceil(60).max(1)
}

/// How long a gap is said: in milliseconds below a second, in whole seconds below two minutes, and in
/// whole minutes otherwise.
///
/// Each is rounded down, because the gap is said as one a reply went quiet for longer than, and a
/// figure rounded up would claim a longer silence than the one measured.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Span {
    Milliseconds(u64),
    Seconds(u64),
    Minutes(u64),
}

/// `gap` as it is said. See [`Span`].
pub fn span_of(gap: std::time::Duration) -> Span {
    if gap < std::time::Duration::from_secs(1) {
        Span::Milliseconds(u64::from(gap.subsec_millis()))
    } else if gap < std::time::Duration::from_secs(120) {
        Span::Seconds(gap.as_secs())
    } else {
        Span::Minutes(gap.as_secs() / 60)
    }
}

/// The settings that change a failure that could not connect or went quiet, and where the backend
/// that sent the request states them ([BACKEND-37](../../../docs/specs/backends.md#BACKEND-37)).
///
/// One of a closed set, chosen by [`Diagnosis::transport_remedy`]. Each front end words it in its
/// own way, the failure line from the catalog and the planner's note in fixed words, and both take
/// the choice from here so they name the same settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Remedy {
    /// `retryWindowMs` or `maxRetries` in the options of the provider entry.
    EntryWindowOrRetries,
    /// `idleTimeoutMs` or `maxRetries` in the options of the provider entry.
    EntryGapOrRetries,
    /// `idleTimeoutMs` in the options of the provider entry, for a request no count sends again.
    EntryGap,
    /// `BRAVEBOT_BEDROCK_MAX_RETRIES`.
    VariableRetries,
    /// `BRAVEBOT_BEDROCK_IDLE_TIMEOUT_MS` or `BRAVEBOT_BEDROCK_MAX_RETRIES`.
    VariableGapOrRetries,
    /// `BRAVEBOT_BEDROCK_IDLE_TIMEOUT_MS`, for a request no count sends again.
    VariableGap,
}

impl Diagnosis {
    /// A failure of this kind, with nothing else known about it.
    pub fn of(category: Category) -> Self {
        Self {
            category,
            status: None,
            in_reply: None,
            attempts: None,
            ceiling: None,
            retry_after: None,
            account: None,
            premium_key: false,
            repeats_an_earlier_turn: false,
            aws_sign_in: false,
            conceded: Conceded::default(),
            backend: None,
            retry_setting: RetrySetting::None,
            cause: None,
            not_sent_again: false,
            idle_gap: None,
        }
    }

    /// The same, marked as a failure the client that sent the request does not send again.
    pub fn not_sent_again(mut self) -> Self {
        self.not_sent_again = true;
        self
    }

    /// The settings that change this failure, where it is a transport failure or an incomplete
    /// reply that went quiet past the gap, and the backend has a place for them.
    ///
    /// Chosen from which part of the request ended, where the backend states its figures and
    /// whether the request is sent again, all set by this program from the kind of error and the
    /// configuration. A reply that did not begin has no setting that lengthens the wait, and a
    /// failure no count sends again is told no count: a connection that failed that way is told
    /// nothing, and a reply that went quiet is told the gap alone.
    pub fn transport_remedy(self) -> Option<Remedy> {
        let caused = self.category == Category::Transport
            || (self.category == Category::Incomplete
                && self.cause == Some(TransportCause::IdleGap));
        if !caused {
            return None;
        }
        let sent_again = !self.not_sent_again;
        match (self.cause?, self.retry_setting, sent_again) {
            (TransportCause::Begin, _, _)
            | (_, RetrySetting::None, _)
            | (TransportCause::Connection, _, false) => None,
            (TransportCause::Connection, RetrySetting::Entry, true) => {
                Some(Remedy::EntryWindowOrRetries)
            }
            (TransportCause::Connection, RetrySetting::Variable, true) => {
                Some(Remedy::VariableRetries)
            }
            (TransportCause::IdleGap, RetrySetting::Entry, true) => Some(Remedy::EntryGapOrRetries),
            (TransportCause::IdleGap, RetrySetting::Entry, false) => Some(Remedy::EntryGap),
            (TransportCause::IdleGap, RetrySetting::Variable, true) => {
                Some(Remedy::VariableGapOrRetries)
            }
            (TransportCause::IdleGap, RetrySetting::Variable, false) => Some(Remedy::VariableGap),
        }
    }

    /// The same, with which part of the request a transport failure ended.
    pub fn with_cause(mut self, cause: TransportCause) -> Self {
        self.cause = Some(cause);
        self
    }

    /// The same, with the gap between two pieces of a reply that was in force, kept only where the
    /// failure was that gap running out.
    pub fn with_idle_gap(mut self, gap: std::time::Duration) -> Self {
        if self.cause == Some(TransportCause::IdleGap) {
            self.idle_gap = Some(gap);
        }
        self
    }

    /// The same, with the request fields the call left out after the service refused them.
    pub fn with_conceded(mut self, conceded: Conceded) -> Self {
        self.conceded = conceded;
        self
    }

    /// The same, with the backend that sent the request.
    pub fn on_backend(mut self, backend: BackendKind) -> Self {
        self.backend = Some(backend);
        self
    }

    /// The same, marked with where the backend that sent the request lets a person state
    /// `maxRetries`.
    pub fn with_retry_setting(mut self, setting: RetrySetting) -> Self {
        self.retry_setting = setting;
        self
    }

    /// The same, with the status a service answered with.
    pub fn with_status(mut self, status: u16) -> Self {
        self.status = Some(status);
        self
    }

    /// The same, with the refusal the service reported in the body of a reply.
    pub fn with_refusal(mut self, refusal: RefusalKind) -> Self {
        self.in_reply = Some(refusal);
        self
    }

    /// The same, with the output ceiling that stopped the reply.
    pub fn at_ceiling(mut self, ceiling: u64) -> Self {
        self.ceiling = Some(ceiling);
        self
    }

    /// The same, with the wait the service asked for.
    pub fn asking_for_a_wait_of(mut self, wait: std::time::Duration) -> Self {
        self.retry_after = Some(wait);
        self
    }

    /// The same, with which failure of a ChatGPT account it was.
    pub fn with_account(mut self, account: AccountFailure) -> Self {
        self.account = Some(account);
        self
    }

    /// The same, marked as a failure of a request that carried the premium key.
    pub fn with_premium_key(mut self) -> Self {
        self.premium_key = true;
        self
    }

    /// The same, marked as a refusal that repeats an earlier turn's on another model.
    pub fn with_repeated_refusal(mut self) -> Self {
        self.repeats_an_earlier_turn = true;
        self
    }

    /// The same, marked as a failure that signing in to the AWS account again mends.
    pub fn with_aws_sign_in(mut self) -> Self {
        self.aws_sign_in = true;
        self
    }

    /// The same, with how many requests were sent.
    pub fn after(mut self, attempts: u32) -> Self {
        self.attempts = Some(attempts);
        self
    }
}

/// A tool's interrupted backend call, carried separately from its planner-facing result.
#[derive(Debug, Clone, Copy)]
pub struct Cancellation {
    pub attempts: Option<u32>,
}

/// Distinguish an answer, a deliberate stop, and a failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ending {
    /// It answered.
    Done,
    /// Somebody stopped it.
    Stopped {
        /// Attempts for the interrupted backend call, not a total over earlier rounds.
        /// None means no count was available; zero means no request was handed to egress.
        attempts: Option<u32>,
    },
    /// It failed, with what is known about why.
    Failed(Diagnosis),
}

impl Ending {
    /// Whether the turn ended without an answer for the caller to judge or use.
    pub fn unanswered(self) -> bool {
        !matches!(self, Self::Done)
    }

    /// What is known about the failure, where it was one.
    pub fn diagnosis(self) -> Option<Diagnosis> {
        match self {
            Self::Failed(diagnosis) => Some(diagnosis),
            Self::Done | Self::Stopped { .. } => None,
        }
    }
}

/// How many calls changed a file and how many ran a program, and whether a program ran after the
/// last change, which is bravebot's own record of its work and never what a model said of it
/// (GROUND-1).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Work {
    /// Calls that changed a file.
    pub writes: usize,
    /// Calls that ran a program. A line is one call however many programs it starts.
    pub commands: usize,
    /// Whether the last call that ran a program came after the last call that changed a file.
    pub ran_after_last_write: bool,
    /// Whether the last call that ran a program ended badly: a stage exited with a status other
    /// than 0, or the line was stopped (OPEN-1).
    pub last_command_failed: bool,
    /// Whether the last call that ran a program left it running in the background, so the call
    /// ended without an exit status for it. The driver may learn one later from `job_output` or
    /// the look between rounds, but this mark does not take it. False where a program ran to its
    /// end.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub last_command_not_ended: bool,
}

impl Work {
    /// Count one call. A call that both ran a program and changed a file is counted as the change
    /// coming last, since nothing ran after what it wrote.
    /// `failed` says the program it ran ended badly.
    pub fn count(&mut self, changed_a_file: bool, ran_a_program: bool, failed: bool) {
        self.then(Work {
            writes: usize::from(changed_a_file),
            commands: usize::from(ran_a_program),
            ran_after_last_write: ran_a_program && !changed_a_file,
            last_command_failed: ran_a_program && failed,
            last_command_not_ended: false,
        });
    }

    /// Add work that came after this, such as a delegate taken back or the next turn: a write in it
    /// is the last write, and a program it ran after its own last write ran after this one's too.
    /// Its last command, where it ran one, is the last command.
    pub fn then(&mut self, later: Work) {
        self.writes += later.writes;
        self.commands += later.commands;
        if later.commands > 0 {
            self.last_command_failed = later.last_command_failed;
            self.last_command_not_ended = later.last_command_not_ended;
        }
        if later.writes > 0 {
            self.ran_after_last_write = later.ran_after_last_write;
        } else if later.commands > 0 {
            self.ran_after_last_write = true;
        }
    }
}

/// One completed planner request, attributed to the service and model it was sent to
/// ([SESSION-42](../../../docs/specs/sessions.md#SESSION-42)).
///
/// Both names come from the configuration the backend was selected with and the model name the
/// caller sent it, never from a reply, so the entry holds no word a service wrote. The figures are
/// the request's own usage as the backend counted it.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Served {
    /// The turn the request belongs to, which the session sets when it takes the entry in and which
    /// is `0` for a request made before any prompt.
    pub turn: usize,
    /// The id of the service that was sent the request: a `provider` block's id, or the closed
    /// word [`BackendKind::as_str`] names for the others.
    pub provider: String,
    /// The model name the request was selected and sent for, as the person configured it.
    pub model: String,
    /// What the request cost in all, as the service counted it.
    pub tokens: u64,
    /// Of those, what the request sent.
    pub input_tokens: u64,
    /// Of those, what the model wrote.
    pub output_tokens: u64,
}

impl Served {
    /// The most entries a session keeps. At about a hundred bytes each, a full list is about a
    /// hundred kilobytes in the record, and a session that makes more requests than this keeps the
    /// latest ones (SESSION-42).
    pub const KEPT: usize = 1000;

    /// Drop the oldest entries beyond [`Served::KEPT`].
    pub fn keep_latest(entries: &mut Vec<Self>) {
        let over = entries.len().saturating_sub(Self::KEPT);
        entries.drain(..over);
    }

    /// Add `served` to `entries` as a request of `turn`, the turn the session sets when it takes
    /// the entry in, and keep the latest [`Served::KEPT`] (SESSION-42). Both clients take an entry
    /// in through this, so the terminal and the window attribute a request the same way.
    pub fn record_under(entries: &mut Vec<Self>, turn: usize, mut served: Self) {
        served.turn = turn;
        entries.push(served);
        Self::keep_latest(entries);
    }

    /// Put `entries` back to the turns up to `turns`, as an undo puts the spend back: an entry of a
    /// later turn belongs to a prompt that is no longer sent (SESSION-42).
    pub fn truncate_to_turn(entries: &mut Vec<Self>, turns: usize) {
        entries.retain(|served| served.turn <= turns);
    }

    /// The entry for a request whose own usage was `usage`, sent to `provider` for `model`.
    pub fn of(provider: &str, model: &str, usage: Usage) -> Self {
        Self {
            turn: 0,
            provider: provider.to_string(),
            model: model.to_string(),
            tokens: usage.total(),
            input_tokens: usage.prompt_tokens,
            output_tokens: usage.completion_tokens,
        }
    }
}

/// Why a request was made: the closed set the driver assigns at each place it charges one
/// ([SESSION-43](../../../docs/specs/sessions.md#SESSION-43)).
///
/// Assigned by the call site and never from a reply, a tool result or any text a model wrote, so a
/// purpose is a fact about the driver's own code path. The word a person reads is a catalog entry
/// per variant.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum Purpose {
    /// A round of the planner.
    Planner,
    /// A summary that shortened the conversation, automatic or asked for with `/compact`.
    Compaction,
    /// A processor reading content nobody vouched for.
    Processor,
    /// A check over content nobody vouched for, before it is released.
    Check,
    /// The check on a server's tool list.
    Server,
    /// A delegate's requests, nested delegates included.
    Delegate,
    /// An advisor's answer.
    Advisor,
    /// An image generated for the planner.
    Image,
    /// A manifest run's own requests.
    Manifest,
    /// The check whether a goal has been met.
    Goal,
    /// A request made beside a turn: `/btw`, a commit message, a handoff, a suggestion.
    Side,
}

impl Purpose {
    /// Every purpose, in the order a report lists them.
    pub const ALL: [Purpose; 11] = [
        Purpose::Planner,
        Purpose::Compaction,
        Purpose::Processor,
        Purpose::Check,
        Purpose::Server,
        Purpose::Delegate,
        Purpose::Advisor,
        Purpose::Image,
        Purpose::Manifest,
        Purpose::Goal,
        Purpose::Side,
    ];

    /// The purpose's place in [`Purpose::ALL`].
    fn index(self) -> usize {
        Self::ALL
            .iter()
            .position(|each| *each == self)
            .unwrap_or_default()
    }
}

/// Tokens by [`Purpose`], for one turn or one run. Sums saturate, as every token sum does.
///
/// Written to a session record as the purposes that hold tokens, so a record written before this
/// existed reads as an empty tally ([SESSION-43](../../../docs/specs/sessions.md#SESSION-43)).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Purposes([u64; Purpose::ALL.len()]);

impl Purposes {
    /// The tokens charged for `purpose`.
    pub fn of(&self, purpose: Purpose) -> u64 {
        self.0[purpose.index()]
    }

    /// Charge `tokens` to `purpose`.
    pub fn add(&mut self, purpose: Purpose, tokens: u64) {
        let slot = &mut self.0[purpose.index()];
        *slot = slot.saturating_add(tokens);
    }

    /// Add another tally, purpose by purpose.
    pub fn merge(&mut self, other: &Purposes) {
        for purpose in Purpose::ALL {
            self.add(purpose, other.of(purpose));
        }
    }

    /// Whether no purpose holds any tokens.
    pub fn is_empty(&self) -> bool {
        self.0.iter().all(|tokens| *tokens == 0)
    }

    /// What every purpose holds added together.
    pub fn total(&self) -> u64 {
        self.0
            .iter()
            .fold(0u64, |sum, tokens| sum.saturating_add(*tokens))
    }

    /// This tally with all of it charged to `purpose`.
    pub fn collapsed_to(&self, purpose: Purpose) -> Self {
        let mut collapsed = Self::default();
        collapsed.add(purpose, self.total());
        collapsed
    }

    /// The purposes that hold tokens, in the order of [`Purpose::ALL`].
    pub fn held(&self) -> impl Iterator<Item = (Purpose, u64)> + '_ {
        Purpose::ALL
            .into_iter()
            .map(|purpose| (purpose, self.of(purpose)))
            .filter(|(_, tokens)| *tokens > 0)
    }
}

impl serde::Serialize for Purposes {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_map(self.held())
    }
}

impl<'de> serde::Deserialize<'de> for Purposes {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let held = std::collections::BTreeMap::<Purpose, u64>::deserialize(deserializer)?;
        let mut purposes = Self::default();
        for (purpose, tokens) in held {
            purposes.add(purpose, tokens);
        }
        Ok(purposes)
    }
}

/// Cumulative usage from completed requests, retained even if the turn later fails.
///
/// Reports replace the previous total rather than adding to it. Failed requests contribute only
/// usage measured by completed replies, including replies that could not be used.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Spent {
    /// Every round added together, as the service counted them.
    pub tokens: u64,
    /// Of [`Spent::tokens`], what each purpose charged ([SESSION-43]). Adds up to the total except
    /// for tokens that were charged with no purpose, which none of the charging methods does.
    ///
    /// [SESSION-43]: ../../../docs/specs/sessions.md#SESSION-43
    pub purposes: Purposes,
    /// What the services said the requests cost, where they said. Display only: no limit, budget
    /// or stop reads it ([TURN-8](../../../docs/specs/turns.md#TURN-8), SESSION-43).
    pub cost: Costs,
    /// Of [`Spent::tokens`], what a delegate's token budget counts: everything except the checks
    /// made over content nobody vouched for and the processors' calls (DELEGATE-29).
    ///
    /// Built by adding only what is neither, and never by taking either off the total, so no
    /// check's or processor's reply reaches it. It is the only figure a delegate's budget, the
    /// warning it is sent, the share a child it starts is given and the total a parent counts for a
    /// child are decided from. [`Spent::tokens`] is what the person is told and what their own limits read.
    pub budgeted_tokens: u64,
    /// Of those, the ones the model wrote.
    pub output_tokens: u64,
    /// What the last completed request came to, which is occupancy rather than cost.
    pub context_tokens: u64,
    /// How much of the total the service served out of its prompt cache.
    pub cached: Cached,
    /// Cache-miss categories already counted for the requests in this total.
    ///
    /// Added by classifying one request in [`Spent::add_unbudgeted`], or by adding counts a
    /// delegate already took. A summed usage is not classified again.
    pub cache_misses: CacheMissCounts,
    /// How many model requests completed to make the total: the planner's rounds, a processor's
    /// call, a summary, the check on a released read and a delegate's own requests. Counted by
    /// [`Spent::add_request`], and not by [`Spent::add_usage`], which is also given the empty usage
    /// of a tool that made no request. The check on a server's tool list is not counted.
    pub requests: u64,
    /// Time measured so far. The session uses its own wall clock, starting when Enter is pressed.
    pub timing: Timing,
}

impl Spent {
    /// Add one request's usage to the cost: its total, what the model wrote and what the cache
    /// served. The context reading and the timing are left as they are.
    pub fn add_usage(&mut self, purpose: Purpose, usage: Usage) {
        self.budgeted_tokens = self.budgeted_tokens.saturating_add(usage.total());
        self.add_unbudgeted(purpose, usage);
    }

    /// Add usage to the cost and not to what a delegate's token budget counts (DELEGATE-29): a
    /// check over content nobody vouched for or a processor, whose reply depends on the content it
    /// read, so its size must not decide anything a delegate's planner is told or does; and a
    /// delegate's own cost, whose budgeted part is added to [`Spent::budgeted_tokens`] separately.
    ///
    /// Records no cache-miss count: the usage may be a sum of several requests, or the empty usage
    /// of a call that made none, and neither is one request (SESSION-41). A request that completed
    /// is recorded by [`Spent::add_request`] and [`Spent::add_unbudgeted_call`], and a sum is added
    /// with the counts taken for its requests by [`Spent::add_unbudgeted_counted`].
    pub fn add_unbudgeted(&mut self, purpose: Purpose, usage: Usage) {
        self.tokens = self.tokens.saturating_add(usage.total());
        self.purposes.add(purpose, usage.total());
        self.cost.add(usage.cost);
        self.output_tokens = self.output_tokens.saturating_add(usage.completion_tokens);
        self.cached.add(usage.cached);
    }

    /// Add a sum's tokens and cache, and the counts already taken for the requests it sums.
    ///
    /// Does not call [`CacheMissCounts::record`]: classifying a sum would call a full hit plus a
    /// stated zero a partial miss. Used for a delegate's total and for the checks of the servers'
    /// lists, each of which counted its own requests.
    pub fn add_unbudgeted_counted(
        &mut self,
        purpose: Purpose,
        usage: Usage,
        counts: CacheMissCounts,
    ) {
        self.add_unbudgeted(purpose, usage);
        self.cache_misses.add(counts);
    }

    /// Add a check's or a processor's usage as [`Spent::add_unbudgeted`] does, counting a request
    /// where one completed for it and recording that request's cache figures.
    pub fn add_unbudgeted_call(&mut self, purpose: Purpose, usage: Usage, completed: bool) {
        self.add_unbudgeted(purpose, usage);
        if completed {
            self.requests += 1;
            self.cache_misses.record(&usage);
        }
    }

    /// Add the usage of a model request that completed, and count the request.
    ///
    /// A reply that stated no usage is still a request, which is why the count is made here and
    /// not from whether the usage was empty. It is also what records the request's cache figures,
    /// so a call that made no request records nothing.
    pub fn add_request(&mut self, purpose: Purpose, usage: Usage) {
        self.add_request_excluding(purpose, usage, 0);
    }

    /// [`Spent::add_request`] for a request whose prompt held `uncacheable` tokens the service
    /// never caches, which the client estimated from a length (SESSION-41).
    pub fn add_request_excluding(&mut self, purpose: Purpose, usage: Usage, uncacheable: u64) {
        self.add_usage(purpose, usage);
        self.requests += 1;
        self.cache_misses.record_excluding(&usage, uncacheable);
    }

    /// Add a call's usage, counting a request where one completed for it.
    pub fn add_call(&mut self, purpose: Purpose, usage: Usage, completed: bool) {
        if completed {
            self.add_request(purpose, usage);
        } else {
            self.add_usage(purpose, usage);
        }
    }

    /// Add another run's cost, such as a delegate's, to this one: its total, what the model wrote,
    /// what the cache served and how many requests made it. The context reading is that run's own
    /// conversation and the timing overlaps this one's clock, so both are left as they are.
    ///
    /// The purposes are merged, so a later run of the same session keeps its split. A delegate's
    /// cost is added with [`Spent::under`] so that all of it is charged to the delegate.
    pub fn add_spent(&mut self, other: &Spent) {
        self.tokens = self.tokens.saturating_add(other.tokens);
        self.purposes.merge(&other.purposes);
        self.cost.add(other.cost);
        self.budgeted_tokens = self.budgeted_tokens.saturating_add(other.budgeted_tokens);
        self.output_tokens = self.output_tokens.saturating_add(other.output_tokens);
        self.cached.add(other.cached);
        self.cache_misses.add(other.cache_misses);
        self.requests = self.requests.saturating_add(other.requests);
    }

    /// This cost with every token it holds charged to `purpose`, as a delegate's total is charged
    /// to the delegate whatever its own requests were for.
    pub fn under(&self, purpose: Purpose) -> Spent {
        Spent {
            purposes: self.purposes.collapsed_to(purpose),
            ..*self
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a_usage(prompt: u64, completion: u64, read: u64, written: u64) -> Usage {
        Usage {
            usage_stated: true,
            cost: Costs::default(),
            prompt_tokens: prompt,
            completion_tokens: completion,
            cached: Cached {
                written_1h_tokens: 0,
                read_tokens: read,
                written_tokens: written,
                stated: true,
            },
        }
    }

    #[test]
    fn adding_usage_or_another_spent_sums_the_cost_and_leaves_context_and_timing() {
        let timing = Timing {
            wall_ms: 900,
            inference_ms: 500,
            ..Timing::default()
        };
        let mut spent = Spent {
            tokens: 1_000,
            purposes: Default::default(),
            cost: Default::default(),
            budgeted_tokens: 900,
            output_tokens: 100,
            context_tokens: 700,
            cached: Cached {
                written_1h_tokens: 0,
                read_tokens: 10,
                written_tokens: 20,
                stated: true,
            },
            cache_misses: Default::default(),
            requests: 4,
            timing,
        };

        spent.add_usage(Purpose::Planner, a_usage(300, 50, 5, 7));
        assert_eq!(
            spent.budgeted_tokens, 1_250,
            "a request counts toward the figure a budget is compared with"
        );
        assert_eq!(
            spent.tokens, 1_350,
            "a request counts its prompt and completion"
        );
        assert_eq!(spent.output_tokens, 150);
        assert_eq!(spent.cached.read_tokens, 15);
        assert_eq!(spent.cached.written_tokens, 27);
        assert_eq!(
            spent.requests, 4,
            "usage added for something that is not one request counts none"
        );

        spent.add_spent(&Spent {
            tokens: 2_000,
            purposes: Default::default(),
            cost: Default::default(),
            budgeted_tokens: 1_500,
            output_tokens: 400,
            context_tokens: 9_999,
            cached: Cached {
                written_1h_tokens: 0,
                read_tokens: 100,
                written_tokens: 200,
                stated: true,
            },
            cache_misses: Default::default(),
            requests: 3,
            timing: Timing {
                wall_ms: 5_000,
                ..Timing::default()
            },
        });
        assert_eq!(spent.tokens, 3_350);
        assert_eq!(
            spent.budgeted_tokens, 2_750,
            "a delegate's budgeted cost is added to the parent's"
        );
        assert_eq!(spent.output_tokens, 550);
        assert_eq!(spent.cached.read_tokens, 115);
        assert_eq!(spent.cached.written_tokens, 227);
        assert_eq!(
            spent.requests, 7,
            "a delegate's requests are part of the cost it was charged"
        );

        assert_eq!(spent.context_tokens, 700, "a context reading is not a cost");
        assert_eq!(spent.timing, timing, "the clock is the turn's own");
    }

    /// DELEGATE-29: what a check wrote depends on the content it read, so it is added to the cost
    /// and never to the figure a delegate's budget is compared with.
    ///
    /// Rejects: a check added with `add_usage`, and one that leaves the cost out.
    #[test]
    fn a_check_is_part_of_the_cost_and_not_of_the_budgeted_figure() {
        let mut spent = Spent::default();
        spent.add_unbudgeted_call(Purpose::Planner, a_usage(0, 9_000, 0, 0), true);
        assert_eq!(spent.tokens, 9_000);
        assert_eq!(spent.output_tokens, 9_000);
        assert_eq!(spent.requests, 1, "a completed check is a request");
        assert_eq!(spent.budgeted_tokens, 0);

        spent.add_unbudgeted_call(Purpose::Planner, a_usage(10, 0, 0, 0), false);
        assert_eq!(
            spent.requests, 1,
            "a check that did not complete is not one"
        );
        assert_eq!((spent.tokens, spent.budgeted_tokens), (9_010, 0));

        spent.add_unbudgeted(Purpose::Planner, a_usage(5, 5, 0, 0));
        assert_eq!((spent.tokens, spent.budgeted_tokens), (9_020, 0));
    }

    /// DELEGATE-29, PROC-16: what a processor wrote depends on the content it read, so its usage
    /// is added to every count of the cost and never to the figure a delegate's budget is
    /// compared with. A delegate's own request added after it still is.
    ///
    /// Rejects: a processor added with `add_call`, which brings its tokens into the budgeted
    /// figure, a processor that leaves out of the cost any of tokens, output tokens or cached
    /// tokens, and a figure that stopped counting what is added to it afterwards.
    #[test]
    fn a_processor_is_part_of_the_cost_and_not_of_the_budgeted_figure() {
        let mut spent = Spent::default();
        spent.add_unbudgeted_call(Purpose::Planner, a_usage(100, 15_000, 20, 30), true);
        assert_eq!(spent.tokens, 15_100);
        assert_eq!(spent.output_tokens, 15_000);
        assert_eq!(spent.cached.read_tokens, 20);
        assert_eq!(spent.cached.written_tokens, 30);
        assert_eq!(spent.requests, 1, "a completed processor is a request");
        assert_eq!(spent.budgeted_tokens, 0);

        spent.add_call(Purpose::Planner, a_usage(10, 5, 0, 0), true);
        assert_eq!((spent.tokens, spent.budgeted_tokens), (15_115, 15));
        assert_eq!(spent.requests, 2);
    }

    /// A figure a gateway states at the largest number a count holds stops there when it is added
    /// to the cost, rather than panicking a debug build or wrapping to a small figure in a release
    /// one. Each adder is reached with a figure at that number on its own, so a fault in one sum
    /// fails the test of that adder and not another.
    ///
    /// Rejects: an unchecked `+=` of the request's total, its completion tokens or a delegate's
    /// figures, in `add_usage`, `add_unbudgeted` or `add_spent`.
    #[test]
    fn add_usage_stated_at_the_largest_number_saturates_both_totals() {
        let mut spent = Spent {
            tokens: 1,
            budgeted_tokens: 1,
            ..Spent::default()
        };
        spent.add_usage(Purpose::Planner, a_usage(u64::MAX, 0, 0, 0));
        assert_eq!(spent.budgeted_tokens, u64::MAX, "the budgeted figure");
        assert_eq!(spent.tokens, u64::MAX, "the total");

        let mut both = Spent::default();
        both.add_usage(Purpose::Planner, a_usage(u64::MAX, u64::MAX, 0, 0));
        assert_eq!(
            (both.tokens, both.budgeted_tokens),
            (u64::MAX, u64::MAX),
            "a total of two largest counts"
        );
    }

    #[test]
    fn add_unbudgeted_stated_at_the_largest_number_saturates_the_total() {
        let mut spent = Spent {
            tokens: 1,
            ..Spent::default()
        };
        spent.add_unbudgeted(Purpose::Planner, a_usage(u64::MAX, 0, 0, 0));
        assert_eq!(spent.tokens, u64::MAX);
        assert_eq!(spent.budgeted_tokens, 0, "it is not a budgeted figure");
    }

    #[test]
    fn add_unbudgeted_stated_at_the_largest_number_saturates_the_output_tokens() {
        let mut spent = Spent {
            output_tokens: 1,
            ..Spent::default()
        };
        spent.add_unbudgeted(Purpose::Planner, a_usage(0, u64::MAX, 0, 0));
        assert_eq!(spent.output_tokens, u64::MAX);
    }

    #[test]
    fn add_spent_stated_at_the_largest_number_saturates_every_figure() {
        let mut spent = Spent {
            tokens: 1,
            budgeted_tokens: 1,
            output_tokens: 1,
            requests: 1,
            ..Spent::default()
        };
        spent.add_spent(&Spent {
            tokens: u64::MAX,
            budgeted_tokens: u64::MAX,
            output_tokens: u64::MAX,
            requests: u64::MAX,
            ..Spent::default()
        });
        assert_eq!(spent.tokens, u64::MAX, "the total");
        assert_eq!(spent.budgeted_tokens, u64::MAX, "the budgeted figure");
        assert_eq!(spent.output_tokens, u64::MAX, "the output tokens");
        assert_eq!(spent.requests, u64::MAX, "the requests");
    }

    /// A tool that made no request is given an empty usage, so counting from the usage being
    /// there, or from it being non-empty, would count a `read_file` as a request or a reply that
    /// stated no usage as none.
    #[test]
    fn a_request_is_counted_when_it_completed_whatever_usage_it_stated() {
        let mut spent = Spent::default();
        spent.add_usage(Purpose::Planner, a_usage(0, 0, 0, 0));
        assert_eq!(spent.requests, 0, "an empty usage is not a request");

        spent.add_request(Purpose::Planner, a_usage(0, 0, 0, 0));
        assert_eq!(spent.requests, 1, "a reply that stated no usage is one");
        assert_eq!(spent.tokens, 0);

        spent.add_request(Purpose::Planner, a_usage(10, 1, 2, 0));
        assert_eq!(spent.requests, 2);
        assert_eq!(
            (spent.tokens, spent.output_tokens, spent.cached.read_tokens),
            (11, 1, 2),
            "a request adds its usage as well"
        );
    }

    /// BACKEND-37: a gap is said in milliseconds below a second, in seconds below two minutes and
    /// in minutes from there, each rounded down, since the line says the reply went quiet for longer
    /// than it.
    ///
    /// The faults this rejects: a gap under a second said as one second, and minutes rounded up
    /// while seconds are rounded down.
    #[test]
    fn a_gap_is_said_in_milliseconds_seconds_or_minutes_each_rounded_down() {
        use std::time::Duration;
        for (gap, said) in [
            (Duration::from_millis(1), Span::Milliseconds(1)),
            (Duration::from_millis(300), Span::Milliseconds(300)),
            (Duration::from_millis(999), Span::Milliseconds(999)),
            (Duration::from_millis(1_000), Span::Seconds(1)),
            (Duration::from_millis(30_400), Span::Seconds(30)),
            (Duration::from_millis(119_999), Span::Seconds(119)),
            (Duration::from_secs(120), Span::Minutes(2)),
            (Duration::from_secs(179), Span::Minutes(2)),
            (Duration::from_secs(180), Span::Minutes(3)),
        ] {
            assert_eq!(span_of(gap), said, "{gap:?}");
        }
    }

    /// BACKEND-37, TURN-13: the settings named for a failure that could not connect or went quiet
    /// are chosen in one place, from the cause, where the backend states its figures and whether
    /// the request is sent again. A request no count sends again is told no count: a reply that went
    /// quiet is told the gap alone and a connection that failed is told nothing.
    ///
    /// The faults this rejects: `maxRetries` named for a Bedrock reply that stalled and is never
    /// sent again, a setting named for a reply that did not begin or for a backend with no place
    /// for one, and a remedy given for a failure that is neither a transport failure nor a reply
    /// that went quiet past the gap.
    #[test]
    fn the_settings_named_follow_the_cause_the_place_and_whether_the_request_is_sent_again() {
        use Category::{Incomplete, Refused, Transport};
        use RetrySetting::{Entry, None as Nowhere, Variable};
        use TransportCause::{Begin, Connection, IdleGap};
        let remedy = |category, cause, setting, sent_again: bool| {
            let diagnosis = Diagnosis::of(category)
                .with_cause(cause)
                .with_retry_setting(setting);
            match sent_again {
                true => diagnosis,
                false => diagnosis.not_sent_again(),
            }
            .transport_remedy()
        };
        for (category, cause, setting, sent_again, named) in [
            (
                Transport,
                Connection,
                Entry,
                true,
                Some(Remedy::EntryWindowOrRetries),
            ),
            (
                Transport,
                Connection,
                Variable,
                true,
                Some(Remedy::VariableRetries),
            ),
            (Transport, Connection, Entry, false, None),
            (Transport, Connection, Variable, false, None),
            (
                Transport,
                IdleGap,
                Entry,
                true,
                Some(Remedy::EntryGapOrRetries),
            ),
            (
                Transport,
                IdleGap,
                Variable,
                true,
                Some(Remedy::VariableGapOrRetries),
            ),
            (Transport, IdleGap, Entry, false, Some(Remedy::EntryGap)),
            (
                Transport,
                IdleGap,
                Variable,
                false,
                Some(Remedy::VariableGap),
            ),
            (
                Incomplete,
                IdleGap,
                Entry,
                true,
                Some(Remedy::EntryGapOrRetries),
            ),
            (Incomplete, IdleGap, Entry, false, Some(Remedy::EntryGap)),
            (
                Incomplete,
                IdleGap,
                Variable,
                false,
                Some(Remedy::VariableGap),
            ),
            (Incomplete, Connection, Entry, true, None),
            (Transport, Begin, Entry, true, None),
            (Transport, Begin, Variable, true, None),
            (Transport, IdleGap, Nowhere, true, None),
            (Transport, Connection, Nowhere, true, None),
            (Refused, Connection, Entry, true, None),
        ] {
            assert_eq!(
                remedy(category, cause, setting, sent_again),
                named,
                "{category:?} {cause:?} {setting:?} sent again: {sent_again}"
            );
        }
        assert_eq!(Diagnosis::of(Transport).transport_remedy(), None);
    }

    #[test]
    fn a_stop_is_neither_of_the_other_two_endings() {
        assert!((Ending::Stopped { attempts: None }).unanswered());
        assert!((Ending::Stopped { attempts: None }).diagnosis().is_none());
        assert!(!Ending::Done.unanswered());
        assert!(
            Ending::Failed(Diagnosis::of(Category::Transport))
                .diagnosis()
                .is_some()
        );
    }

    #[test]
    fn every_category_is_written_down_distinctly() {
        let all = [
            Category::Unauthorized,
            Category::Billing,
            Category::RateLimited,
            Category::Unavailable,
            Category::Refused,
            Category::Transport,
            Category::Incomplete,
            Category::Undecodable,
            Category::Unrecognised,
            Category::TooLong,
            Category::Unconfigured,
            Category::Blocked,
            Category::Workspace,
            Category::Internal,
        ];
        let mut names: Vec<&str> = all.iter().map(|it| it.name()).collect();
        names.sort_unstable();
        let written = names.len();
        names.dedup();
        assert_eq!(names.len(), written, "two categories share a name");
    }

    #[test]
    fn cancellation_conversion_keeps_counts_from_both_clients() {
        for attempts in [0, 1, 2] {
            for cause in [
                crate::backend::BackendError::from(bravebot_aichat::ChatError::Cancelled),
                crate::backend::BackendError::from(bravebot_bedrock::BedrockError::Cancelled),
            ] {
                let error = crate::turn::TurnError::from(cause.counted(attempts, None, None));
                assert_eq!(
                    error.ending(),
                    Ending::Stopped {
                        attempts: Some(attempts)
                    }
                );
            }
        }
    }

    #[test]
    fn a_completed_request_takes_its_instruction_amount_off_its_prompt_and_a_plain_one_takes_none()
    {
        let stated = Usage {
            usage_stated: true,
            cost: Costs::default(),
            prompt_tokens: 1000,
            completion_tokens: 0,
            cached: Cached {
                written_1h_tokens: 0,
                read_tokens: 900,
                written_tokens: 0,
                stated: true,
            },
        };
        let mut spent = Spent::default();
        spent.add_request_excluding(Purpose::Planner, stated, 100);
        assert_eq!(
            spent.cache_misses.misses(),
            0,
            "the amount was not taken off"
        );
        assert_eq!(spent.cache_misses.instruction_requests, 1);
        assert_eq!(spent.requests, 1);

        let mut plain = Spent::default();
        plain.add_request(Purpose::Planner, stated);
        assert_eq!(plain.cache_misses.cause_not_determined, 1);
        assert_eq!(plain.cache_misses.instruction_requests, 0);
    }

    #[test]
    fn one_stated_zero_request_is_counted_once_and_a_full_hit_is_not_a_miss() {
        let stated_zero = Usage {
            usage_stated: true,
            cost: Costs::default(),
            prompt_tokens: 1000,
            completion_tokens: 0,
            cached: Cached {
                written_1h_tokens: 0,
                read_tokens: 0,
                written_tokens: 0,
                stated: true,
            },
        };
        let mut spent = Spent::default();
        spent.add_request(Purpose::Planner, stated_zero);
        assert_eq!(spent.cache_misses.stated_zero, 1);
        assert_eq!(spent.cache_misses.misses(), 1);
        let full_hit = Usage {
            usage_stated: true,
            cost: Costs::default(),
            prompt_tokens: 1000,
            completion_tokens: 0,
            cached: Cached {
                written_1h_tokens: 0,
                read_tokens: 1000,
                written_tokens: 0,
                stated: true,
            },
        };
        spent.add_request(Purpose::Planner, full_hit);
        assert_eq!(spent.cache_misses.misses(), 1, "a full hit is not a miss");
        assert_eq!(spent.requests, 2);
    }

    /// SESSION-41: the empty usage of a local tool call, which made no request, records no category.
    /// `add_call` with `completed` false reaches `add_usage`, and recording there would count an
    /// unstated request for every `read_file`.
    #[test]
    fn a_call_that_made_no_request_records_no_cache_figure() {
        let mut spent = Spent::default();
        spent.add_call(Purpose::Planner, Usage::default(), false);
        assert_eq!(spent.requests, 0);
        assert_eq!(spent.cache_misses, CacheMissCounts::default());

        spent.add_call(Purpose::Planner, Usage::default(), true);
        assert_eq!(spent.requests, 1);
        assert_eq!(
            spent.cache_misses.unstated, 1,
            "a request that stated no figure is unstated"
        );
    }

    /// SESSION-41: a processor's or a check's usage added by `add_unbudgeted_call` records its
    /// request only where one completed, and `add_unbudgeted` records nothing, since it also takes
    /// sums.
    #[test]
    fn a_completed_check_records_its_request_and_a_sum_records_nothing() {
        let stated_zero = Usage {
            usage_stated: true,
            cost: Costs::default(),
            prompt_tokens: 1000,
            completion_tokens: 0,
            cached: Cached {
                written_1h_tokens: 0,
                read_tokens: 0,
                written_tokens: 0,
                stated: true,
            },
        };
        let mut spent = Spent::default();
        spent.add_unbudgeted_call(Purpose::Planner, stated_zero, true);
        assert_eq!(spent.cache_misses.stated_zero, 1);
        spent.add_unbudgeted_call(Purpose::Planner, stated_zero, false);
        assert_eq!(
            spent.cache_misses.stated_zero, 1,
            "a check that did not complete was recorded"
        );
        spent.add_unbudgeted(Purpose::Planner, stated_zero);
        assert_eq!(
            spent.cache_misses.stated_zero, 1,
            "a usage added as a sum was recorded"
        );
    }

    /// A completed request that stated a zero read at zero prompt tokens is still a stated-zero
    /// miss, so a turn that fails after it keeps the miss.
    #[test]
    fn a_stated_zero_request_with_no_tokens_still_records_its_miss() {
        let mut spent = Spent::default();
        spent.add_request(
            Purpose::Planner,
            Usage {
                usage_stated: true,
                cost: Costs::default(),
                prompt_tokens: 0,
                completion_tokens: 0,
                cached: Cached {
                    written_1h_tokens: 0,
                    read_tokens: 0,
                    written_tokens: 0,
                    stated: true,
                },
            },
        );
        assert_eq!(spent.tokens, 0);
        assert_eq!(spent.cache_misses.stated_zero, 1);
    }

    /// SESSION-41: a delegate's usage is a sum over its requests, and its counts were taken per
    /// request. A stated zero and a full hit sum to a read of 1000 of 2000, which classified as one
    /// request is a partial miss with no local cause. Adding the counts the delegate took keeps
    /// the one stated-zero miss it really had, and classifying the sum again would count a
    /// cause-not-determined miss that never happened.
    #[test]
    fn a_delegates_summed_usage_is_added_with_its_own_counts_and_not_classified_again() {
        let mut delegate = Spent::default();
        delegate.add_request(
            Purpose::Planner,
            Usage {
                usage_stated: true,
                cost: Costs::default(),
                prompt_tokens: 1000,
                completion_tokens: 0,
                cached: Cached {
                    written_1h_tokens: 0,
                    read_tokens: 0,
                    written_tokens: 0,
                    stated: true,
                },
            },
        );
        delegate.add_request(
            Purpose::Planner,
            Usage {
                usage_stated: true,
                cost: Costs::default(),
                prompt_tokens: 1000,
                completion_tokens: 0,
                cached: Cached {
                    written_1h_tokens: 0,
                    read_tokens: 1000,
                    written_tokens: 0,
                    stated: true,
                },
            },
        );
        let summed = Usage {
            usage_stated: true,
            cost: Costs::default(),
            prompt_tokens: 2000,
            completion_tokens: 0,
            cached: delegate.cached,
        };
        let mut parent = Spent::default();
        parent.add_unbudgeted_counted(Purpose::Planner, summed, delegate.cache_misses);
        assert_eq!(parent.cache_misses, delegate.cache_misses);
        assert_eq!(parent.cache_misses.stated_zero, 1);
        assert_eq!(
            parent.cache_misses.cause_not_determined, 0,
            "the sum was classified as one request"
        );
        assert_eq!(parent.cached.read_tokens, 1000);
    }

    /// SESSION-42: a request is filed under the turn it was taken in under, whatever turn the
    /// service-side entry carried, and the list keeps the latest [`Served::KEPT`].
    ///
    /// Rejects: an entry that keeps the turn it arrived with, a list that grows past the bound,
    /// and one that drops the newest entries instead of the oldest.
    #[test]
    fn a_request_is_recorded_under_the_turn_it_is_taken_in_under_and_the_list_is_bounded() {
        let entry = |model: &str, turn: usize| Served {
            turn,
            model: model.to_string(),
            ..Served::default()
        };
        let mut entries = Vec::new();
        Served::record_under(&mut entries, 4, entry("first", 99));
        Served::record_under(&mut entries, 5, entry("second", 0));
        let turns: Vec<usize> = entries.iter().map(|each| each.turn).collect();
        assert_eq!(turns, [4, 5]);

        let mut full: Vec<Served> = (0..Served::KEPT)
            .map(|n| entry(&n.to_string(), 1))
            .collect();
        Served::record_under(&mut full, 2, entry("newest", 0));
        assert_eq!(full.len(), Served::KEPT);
        assert_eq!(full.first().map(|each| each.model.as_str()), Some("1"));
        assert_eq!(
            full.last().map(|each| (each.model.as_str(), each.turn)),
            Some(("newest", 2))
        );
    }

    /// SESSION-42: a rewind to a turn keeps the entries of that turn and the turns before it, and
    /// drops those of later turns, including a request made before any prompt (turn 0) being kept.
    ///
    /// Rejects: a cut that is strict (`<`) and drops the turn rewound to, one that keeps later
    /// turns, and one that drops the turn-0 entries.
    #[test]
    fn a_rewind_keeps_the_requests_up_to_its_turn_and_drops_later_ones() {
        let mut entries: Vec<Served> = [0, 1, 1, 2, 3, 3]
            .into_iter()
            .map(|turn| Served {
                turn,
                ..Served::default()
            })
            .collect();
        Served::truncate_to_turn(&mut entries, 2);
        let turns: Vec<usize> = entries.iter().map(|each| each.turn).collect();
        assert_eq!(turns, [0, 1, 1, 2]);
        Served::truncate_to_turn(&mut entries, 0);
        assert_eq!(entries.len(), 1);
        Served::truncate_to_turn(&mut entries, 7);
        assert_eq!(entries.len(), 1, "a later turn removes nothing");
    }

    fn stated(micros: u64) -> Usage {
        Usage {
            cost: Costs::of(micros, bravebot_aichat::protocol::Currency::Credits),
            ..a_usage(10, 5, 0, 0)
        }
    }

    /// SESSION-43: each charging method charges its tokens to the purpose it is given, and the
    /// purposes add up to the total.
    #[test]
    fn every_charge_is_filed_under_the_purpose_it_was_given() {
        let mut spent = Spent::default();
        spent.add_request(Purpose::Planner, a_usage(10, 5, 0, 0));
        spent.add_usage(Purpose::Compaction, a_usage(20, 5, 0, 0));
        spent.add_unbudgeted_call(Purpose::Check, a_usage(30, 5, 0, 0), true);
        spent.add_call(Purpose::Goal, a_usage(40, 5, 0, 0), false);
        spent.add_unbudgeted(Purpose::Side, a_usage(50, 5, 0, 0));
        assert_eq!(spent.purposes.of(Purpose::Planner), 15);
        assert_eq!(spent.purposes.of(Purpose::Compaction), 25);
        assert_eq!(spent.purposes.of(Purpose::Check), 35);
        assert_eq!(spent.purposes.of(Purpose::Goal), 45);
        assert_eq!(spent.purposes.of(Purpose::Side), 55);
        assert_eq!(spent.purposes.of(Purpose::Delegate), 0);
        assert_eq!(spent.purposes.total(), spent.tokens);
    }

    /// SESSION-43: a delegate's total is charged to the delegate whatever its own requests were
    /// for, and a nested delegate's tokens stay in it.
    #[test]
    fn a_delegates_whole_cost_is_filed_under_the_delegate() {
        let mut child = Spent::default();
        child.add_request(Purpose::Planner, a_usage(10, 5, 0, 0));
        child.add_unbudgeted_call(Purpose::Check, a_usage(20, 5, 0, 0), true);
        let mut parent = Spent::default();
        parent.add_request(Purpose::Planner, a_usage(100, 0, 0, 0));
        parent.add_spent(&child.under(Purpose::Delegate));
        assert_eq!(parent.purposes.of(Purpose::Delegate), 40);
        assert_eq!(parent.purposes.of(Purpose::Planner), 100);
        assert_eq!(parent.purposes.of(Purpose::Check), 0);
        assert_eq!(parent.purposes.total(), parent.tokens);
    }

    /// SESSION-43: `add_request` adds a request's cost and tokens to the total and to the purpose
    /// it is given, and each request adds its own.
    ///
    /// The faults it rejects: a cost added under a purpose other than the one given; a request
    /// whose tokens are charged and whose cost is not.
    #[test]
    fn add_request_sums_the_cost_and_the_purpose() {
        let mut spent = Spent::default();
        spent.add_request(Purpose::Planner, stated(40));
        assert_eq!(spent.cost.credits_micros, Some(40));
        assert_eq!(spent.cost.replies, 1);
        assert_eq!(spent.purposes.of(Purpose::Planner), 15);
        assert_eq!(spent.tokens, 15);
        spent.add_request(Purpose::Compaction, stated(2));
        assert_eq!(spent.cost.credits_micros, Some(42));
        assert_eq!(spent.cost.replies, 2);
        assert_eq!(spent.purposes.of(Purpose::Compaction), 15);
        assert_eq!(spent.purposes.of(Purpose::Planner), 15);
    }

    /// SESSION-43: a delegate's own delegate is charged up the chain once. The parent files the
    /// child's whole total, the grandchild's included, under the delegate, and the stated cost
    /// of each request in the chain is added once.
    ///
    /// The faults it rejects: a grandchild's tokens or cost counted twice, once in the child's
    /// total and again when the parent adds the grandchild; a grandchild left under its own
    /// purpose in the parent's split; a grandchild's cost dropped on the way up; the child's
    /// own planner tokens left in the parent's planner row.
    #[test]
    fn a_delegates_own_delegate_is_filed_under_the_delegate_once() {
        let mut grandchild = Spent::default();
        grandchild.add_request(Purpose::Planner, stated(5));
        let mut child = Spent::default();
        child.add_request(Purpose::Planner, stated(30));
        child.add_spent(&grandchild.under(Purpose::Delegate));
        assert_eq!(child.purposes.of(Purpose::Planner), 15);
        assert_eq!(child.purposes.of(Purpose::Delegate), 15);

        let mut parent = Spent::default();
        parent.add_request(Purpose::Planner, stated(100));
        parent.add_spent(&child.under(Purpose::Delegate));
        assert_eq!(parent.purposes.of(Purpose::Planner), 15);
        assert_eq!(
            parent.purposes.of(Purpose::Delegate),
            30,
            "the child's and the grandchild's tokens, once each"
        );
        assert_eq!(parent.tokens, 45);
        assert_eq!(parent.purposes.total(), parent.tokens);
        assert_eq!(parent.cost.credits_micros, Some(135));
        assert_eq!(parent.cost.replies, 3);
    }

    /// SESSION-43: a tally is written as the purposes that hold tokens, and one written before
    /// purposes existed reads as empty.
    #[test]
    fn purposes_are_written_as_the_ones_that_hold_tokens_and_read_back() {
        let mut purposes = Purposes::default();
        purposes.add(Purpose::Side, 7);
        purposes.add(Purpose::Planner, 3);
        let written = serde_json::to_value(purposes).unwrap();
        assert_eq!(written, serde_json::json!({ "planner": 3, "side": 7 }));
        assert_eq!(
            serde_json::from_value::<Purposes>(written).unwrap(),
            purposes
        );
        assert!(
            serde_json::from_value::<Purposes>(serde_json::json!({}))
                .unwrap()
                .is_empty()
        );
        let mut full = Purposes::default();
        full.add(Purpose::Image, u64::MAX);
        full.add(Purpose::Image, 1);
        assert_eq!(full.of(Purpose::Image), u64::MAX, "a sum saturates");
    }

    /// SESSION-43: a stated cost is added with the usage, through a delegate's total too, and a
    /// request that stated none adds none and is told from one that stated zero.
    #[test]
    fn a_stated_cost_is_summed_with_the_usage_and_through_a_delegate() {
        let mut child = Spent::default();
        child.add_request(Purpose::Planner, stated(40));
        child.add_request(Purpose::Planner, a_usage(10, 5, 0, 0));
        assert_eq!(child.cost.credits_micros, Some(40));
        assert_eq!(
            child.cost.replies, 1,
            "a reply that stated none was counted as one that did"
        );
        let mut parent = Spent::default();
        parent.add_request(Purpose::Planner, stated(2));
        parent.add_spent(&child.under(Purpose::Delegate));
        assert_eq!(parent.cost.credits_micros, Some(42));
        assert_eq!(parent.cost.replies, 2);
        let none = Spent::default();
        assert!(none.cost.is_empty());
        assert_eq!(none.cost.credits_micros, None);
    }

    /// TURN-8, SESSION-43: the cost is display only, and no figure a limit or a budget reads moves
    /// with it.
    #[test]
    fn a_stated_cost_moves_no_figure_a_limit_or_budget_reads() {
        let mut with = Spent::default();
        with.add_request(Purpose::Planner, stated(u64::MAX));
        let mut without = Spent::default();
        without.add_request(Purpose::Planner, a_usage(10, 5, 0, 0));
        assert_eq!(with.tokens, without.tokens);
        assert_eq!(with.budgeted_tokens, without.budgeted_tokens);
        assert_eq!(with.output_tokens, without.output_tokens);
    }
}

#[cfg(test)]
mod work_tests {
    use super::Work;

    /// GROUND-1. Each call that changed a file is a write and each that ran a program is a
    /// command, so a refused write, which changed nothing, is not counted.
    #[test]
    fn each_write_that_changed_a_file_is_counted() {
        let mut work = Work::default();
        work.count(true, false, false);
        work.count(true, false, false);
        work.count(false, false, false);
        work.count(false, true, false);
        assert_eq!((work.writes, work.commands), (2, 1));
    }

    /// GROUND-1. A command after the last write is recorded as after it, a write after that
    /// command is not, and a line that ran a program and changed a file left nothing run after
    /// what it wrote.
    #[test]
    fn a_command_after_the_last_write_is_recorded_as_after_it() {
        let mut work = Work::default();
        work.count(true, false, false);
        work.count(false, true, false);
        assert!(work.ran_after_last_write);
        work.count(true, false, false);
        assert!(!work.ran_after_last_write);
        work.count(true, true, false);
        assert!(!work.ran_after_last_write);
    }

    /// GROUND-1, GROUND-4. A later record is after an earlier one: a command in a later turn ran
    /// after a write in an earlier one, a later write is the last write, and a later record with
    /// a write of its own settles the order by its own.
    #[test]
    fn a_command_in_a_later_turn_is_after_a_write_in_an_earlier_one() {
        let wrote = Work {
            writes: 1,
            commands: 0,
            ran_after_last_write: false,
            last_command_failed: false,
            last_command_not_ended: false,
        };
        let ran = Work {
            writes: 0,
            commands: 1,
            ran_after_last_write: true,
            last_command_failed: false,
            last_command_not_ended: false,
        };
        let mut record = wrote;
        record.then(ran);
        assert!(record.ran_after_last_write);
        record.then(wrote);
        assert!(!record.ran_after_last_write);
        record.then(Work::default());
        assert!(!record.ran_after_last_write);
        record.then(Work {
            writes: 2,
            commands: 3,
            ran_after_last_write: true,
            last_command_failed: false,
            last_command_not_ended: false,
        });
        assert_eq!(
            record,
            Work {
                writes: 4,
                commands: 4,
                ran_after_last_write: true,
                last_command_failed: false,
                last_command_not_ended: false,
            }
        );
    }

    /// LOOP-19. A later record that ran a program sets the mark to its own, so a program left
    /// running after one that ended marks the record and a program that ended after one left
    /// running clears it, and a later record that ran none leaves the mark as it was.
    #[test]
    fn the_last_program_left_running_is_the_mark_of_the_record_it_is_added_to() {
        let left_running = Work {
            writes: 0,
            commands: 1,
            ran_after_last_write: true,
            last_command_failed: false,
            last_command_not_ended: true,
        };
        let ended = Work {
            last_command_not_ended: false,
            ..left_running
        };
        let mut record = ended;
        record.then(left_running);
        assert!(record.last_command_not_ended);
        record.then(Work::default());
        assert!(record.last_command_not_ended);
        record.then(Work {
            writes: 1,
            ..Work::default()
        });
        assert!(record.last_command_not_ended);
        record.then(ended);
        assert!(!record.last_command_not_ended);
    }
}
