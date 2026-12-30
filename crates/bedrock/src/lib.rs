//! Client for models on AWS Bedrock.
//!
//! The second backend. It answers the same questions as [`bravebot_aichat`] and returns the same
//! [`Completion`], so a caller chooses between them once and the turn loop is unchanged. What differs
//! is underneath: Bedrock's own Converse API rather than an OpenAI-compatible one, SigV4 signatures
//! over short-lived credentials rather than an HMAC over a body digest, and a binary event-stream
//! framing rather than server-sent events.
//!
//! Converse states one body for every provider Bedrock hosts, so a tier may name a model from any
//! of them and nothing here has to recognise which.
//!
//! Every request goes through [`bravebot_net::Egress`], so the policy gate sees this traffic exactly
//! as it sees the other backend's. The reply is labelled untrusted-public and nothing here reads it:
//! this crate speaks the wire protocol and mints no witness.

#![forbid(unsafe_code)]
#![cfg_attr(
    test,
    allow(clippy::disallowed_methods, reason = "the test names its program")
)]

pub mod credentials;
pub mod eventstream;
pub mod protocol;

#[cfg(test)]
use bravebot_aichat::ATTEMPTS;
use bravebot_aichat::call::{CallState, Concession, Driven, Plan, drive_prepared};
use bravebot_aichat::protocol::{ChatRequest, Usage};
use bravebot_aichat::request_rate::RateKey;
use bravebot_aichat::{
    Arrived, Completion, CutOff, OpenCall, Progress, attempts_allowed, backoff,
    pause_after_failure, rate_limit_backoff, rate_limit_without_wait, read_in_background,
    reply_bound, retryable_within_ceiling,
};
use bravebot_config::bedrock::Bedrock;
use bravebot_core::cancel::Cancel;
use bravebot_core::event::Sink;
use bravebot_core::label::Label;
use bravebot_core::policy::Policy;
use bravebot_core::value::Labelled;
use bravebot_net::{Egress, EgressError, Purpose, Request};
use eventstream::FrameDecoder;
use protocol::StreamEvent;
use std::fmt;
use std::num::NonZeroU64;
use std::time::{Duration, Instant};

/// The service name SigV4 signs for.
const SERVICE: &str = "bedrock";

#[derive(Debug)]
pub enum BedrockError {
    /// Credentials could not be resolved, even after a sign-in was offered.
    Credentials(credentials::CredentialError),
    /// The request could not be serialised.
    Encode(String),
    /// The response was not the expected shape.
    Decode { detail: String },
    /// The request never left, or failed in transit.
    Egress(EgressError),
    /// The reply's framing was corrupt, so where it ended is unknown.
    Frame(eventstream::FrameError),
    /// A well-formed response carrying no usable content.
    NoContent,
    /// A well-formed response in which the model only thought: it ended its turn with reasoning
    /// and no answer or call. Told apart from [`BedrockError::NoContent`] so a person reading why a
    /// call failed can see which happened; both are an empty reply to ask for again.
    ThoughtOnly,
    /// The stream stopped without the service saying the reply was over.
    Incomplete,
    /// The stream began and then went quiet for longer than the gap allowed between two pieces of
    /// it, which the network layer told from the kind of error the transport raised.
    ///
    /// The reply stopping, as [`BedrockError::Incomplete`] is, and asked for again like it, kept
    /// apart so the failure can name the gap and the setting that changes it.
    WentQuiet,
    /// The reply began and then stopped arriving, on a request that let the service hold a tool's
    /// arguments back until the model had finished writing them.
    ///
    /// The reply stopping, as [`BedrockError::Incomplete`] is, and unlike it never asked for again:
    /// the silence may be the model still writing, and a second request writes the same argument
    /// into the same silence and is billed for it. `went_quiet` says the transport ended it at the
    /// gap allowed between two pieces of the reply, rather than the connection failing.
    Stalled { went_quiet: bool },
    /// The service said, part way through the reply, that it was not going to finish it.
    ///
    /// Named by the failure the service reported rather than by a status: the status was sent and
    /// accepted before the reply began, so this is the only thing that says why it stopped.
    Reported { kind: String },
    /// The model was cut off at the token ceiling with nothing to show for it.
    ///
    /// Distinct from [`BedrockError::Incomplete`], which is a connection that died: this reply ended
    /// because it ran out of room, so sending it again unchanged produces the same result.
    ///
    /// Only where the reply said nothing before it stopped, which is what a model that spent the
    /// whole ceiling on reasoning leaves. A reply that wrote anything is returned as
    /// [`Completion::cut_off`] rather than as this, because throwing away what it did say is the
    /// one outcome nobody asked for.
    ///
    /// Carries the ceiling that stopped it, since a person told only that a limit was reached is
    /// told nothing they can act on: the figure is what names the setting to raise. And what the
    /// reply was doing, because a reply that spent the ceiling on one call's argument and one that
    /// spent it thinking are different failures, and nothing else that survives it says which.
    TooLong(CutOff),
    /// No model is configured, so there is nothing to send to.
    NoModel,
    /// The caller asked for the reply to stop arriving.
    Cancelled,
    /// AWS refused the Bedrock API key (`AWS_BEARER_TOKEN_BEDROCK`) the request was sent with, with
    /// 401 or 403.
    ///
    /// Apart from [`BedrockError::Egress`] because a held key has no session, so the remedy for a
    /// refused signature, signing in again, is not one for it. Carries the refusal as it came, for
    /// the status. A person-facing sentence is the agent's to write, as this crate has no catalog
    /// ([BACKEND-77](../../../docs/specs/backends.md#BACKEND-77)).
    KeyRefused(EgressError),
}

impl fmt::Display for BedrockError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Credentials(e) => write!(f, "{e}"),
            Self::Encode(detail) => write!(f, "could not encode the request: {detail}"),
            Self::Decode { detail } => write!(f, "unexpected response: {detail}"),
            // Named as what it is, because the bare status says nothing about the remedy. A refused
            // credential reads as an unexplained HTTP failure otherwise, and the thing that fixes it
            // is a sign-in nobody was told to do.
            Self::Egress(_) if self.is_credential_refused() => f.write_str(
                "AWS refused the credentials this request was signed with. The session has most \
                 likely expired: sign in again, and the next turn will offer to",
            ),
            Self::Egress(e) => write!(f, "{e}"),
            Self::KeyRefused(_) => f.write_str("AWS refused the Bedrock API key this request was sent with"),
            Self::Frame(e) => write!(f, "{e}"),
            Self::NoContent => f.write_str("the response contained no message content"),
            Self::ThoughtOnly => {
                f.write_str("the model thought and then ended its turn without writing an answer")
            }
            Self::Incomplete => {
                f.write_str("the reply stopped before the service said it was finished")
            }
            Self::WentQuiet => f.write_str(
                "the reply went quiet for longer than the gap allowed before the service said it \
                 was finished",
            ),
            Self::Stalled { .. } => f.write_str(
                "the reply stopped arriving while the service may still have been holding a tool \
                 call back",
            ),
            Self::Reported { kind } => {
                write!(f, "AWS stopped the reply part way through and reported {kind}")
            }
            Self::TooLong(cut_off) => write!(f, "{cut_off}"),
            Self::NoModel => f.write_str(
                "no Bedrock model is configured. Set ANTHROPIC_DEFAULT_OPUS_MODEL (or the sonnet or \
                 haiku equivalent) in ~/.bravebot/settings.json",
            ),
            Self::Cancelled => f.write_str("the reply was stopped while it was arriving"),
        }
    }
}

impl std::error::Error for BedrockError {}

/// What a model has been found to refuse, for the life of the process.
///
/// The same value the other clients keep. Every field is something a request carries that nobody
/// asked for, so every one of them is worth giving up rather than failing, and worth remembering
/// rather than paying for again. This client learns all six: the breakpoints, the cache lifetime,
/// the effort level, the ask for arguments as they are written, the assumed ceiling, and the ask
/// to show thinking as it happens.
pub use bravebot_aichat::Refusals;

/// What each model has refused so far.
///
/// A client is built for one request and dropped, so a concession learned on one would be paid for
/// again on the next with nowhere to keep it: every turn would spend a refused request finding out
/// the same thing. Kept per model, since what one refuses says nothing about another, on the same
/// footing and for the same reason as the sessions a credential is known good for.
///
/// A process is a session here, so this lasts exactly as long as the answer is worth having. The
/// one refusal an earlier process may have found out is the ask to show thinking, which the
/// agent puts back with [`known_to_refuse_showing_thinking`] ([BACKEND-63]).
///
/// [BACKEND-63]: ../../../docs/specs/backends.md#BACKEND-63
struct Learned(std::sync::Mutex<std::collections::HashMap<String, Known>>);

/// What one model has been found to refuse, and what is suspected of it.
///
/// The breakpoints, and the lifetime that rides on them, are refused with the status an expired
/// credential, a credential replaced between two requests and a burst of requests answered
/// together are refused with too, and a request answered once they were dropped does not say which
/// it was. So the first such answer is held as a doubt, and the model is recorded as refusing them
/// only when a call that began after the doubt was held is refused and answered the same way. A
/// request that carried them and was answered clears the doubt. The record lapses after
/// [`REFUSAL_LASTS`], after which they are sent again. Every other refusal is a status of the
/// request's contents and is recorded at once.
#[derive(Clone, Copy, Default)]
struct Known {
    refusals: Refusals,
    /// When the breakpoints or their lifetime were recorded as refused, if they were.
    recorded: Option<Instant>,
    /// The first answered request after a 403, not yet a refusal.
    doubt: Option<Doubt>,
}

/// One answered request after a 403 that dropped the breakpoints or the lifetime.
#[derive(Clone, Copy)]
struct Doubt {
    /// The last call that had begun when the doubt was held. A call numbered at or below it saw
    /// the same moment, so its refusal is the same event and counts for nothing more.
    watermark: u64,
    at: Instant,
}

/// How long a model recorded as refusing the breakpoints is sent none, and how long one refusal is
/// held as a doubt. After it the breakpoints are sent again, which costs one refused request for a
/// model that still does not read them.
const REFUSAL_LASTS: Duration = Duration::from_secs(30 * 60);

impl Known {
    /// Drop what has lapsed by `now`.
    fn lapse(&mut self, now: Instant) {
        if self
            .recorded
            .is_some_and(|at| now.saturating_duration_since(at) >= REFUSAL_LASTS)
        {
            self.recorded = None;
            self.refusals.caching = false;
            self.refusals.cache_ttl = false;
        }
        if self
            .doubt
            .is_some_and(|d| now.saturating_duration_since(d.at) >= REFUSAL_LASTS)
        {
            self.doubt = None;
        }
    }
}

fn learned() -> &'static Learned {
    static LEARNED: std::sync::OnceLock<Learned> = std::sync::OnceLock::new();
    LEARNED.get_or_init(|| Learned(std::sync::Mutex::new(std::collections::HashMap::new())))
}

/// The number of the call that begins now, which only ever rises.
fn next_call() -> u64 {
    CALLS.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1
}

static CALLS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// What `model` has been found to refuse.
///
/// Asked by an interface that has to say whether a level it was given is in force: a level this
/// reports refused is one no later request carries, so reporting it as in force would be reporting
/// a charge somebody chose and is not getting.
pub fn refusals(model: &str) -> Refusals {
    refusals_at(model, Instant::now())
}

fn refusals_at(model: &str, now: Instant) -> Refusals {
    learned()
        .0
        .lock()
        .map(|known| {
            let mut entry = known.get(model).copied().unwrap_or_default();
            entry.lapse(now);
            entry.refusals
        })
        .unwrap_or_default()
}

/// Whether `model` is recorded as refusing the cache breakpoints, so that requests to it carry
/// none until the record lapses.
///
/// Asked so an interface can say that the model's prefix is paid for in full on every request. Not
/// content: the record is made from statuses and counts of requests alone.
pub fn breakpoints_given_up(model: &str) -> bool {
    refusals(model).caching
}

/// Whether `model` is recorded as refusing the service tier an entry asks for, so that requests to
/// it carry none until this process ends ([BACKEND-82](../../../docs/specs/backends.md#BACKEND-82)).
///
/// Not content: the record is made from statuses alone.
pub fn service_tier_given_up(model: &str) -> bool {
    refusals(model).service_tier
}

/// Record `model` as refusing the service tier. Used by tests of the callers; nothing in the
/// product calls it.
#[doc(hidden)]
pub fn record_service_tier_refused_for_test(model: &str) {
    remember(
        model,
        Refusals {
            service_tier: true,
            ..refusals(model)
        },
        0,
    );
}

/// Record `model` as refusing the breakpoints, as two refused requests that did not begin together
/// do, so a caller above this crate can reach the state [`breakpoints_given_up`] reports without a
/// service that refuses them. Used by tests of the callers; nothing in the product calls it.
#[doc(hidden)]
pub fn record_breakpoints_refused_for_test(model: &str) {
    let found = Refusals {
        caching: true,
        ..refusals(model)
    };
    remember(model, found, next_call());
    remember(model, found, next_call());
}

/// Record what a model refused, as found by the call numbered `call`.
fn remember(model: &str, found: Refusals, call: u64) {
    remember_at(model, found, call, Instant::now());
}

fn remember_at(model: &str, found: Refusals, call: u64, now: Instant) {
    let Ok(mut known) = learned().0.lock() else {
        return;
    };
    let entry = known.entry(model.to_string()).or_default();
    entry.lapse(now);
    let newly = (found.caching && !entry.refusals.caching)
        || (found.cache_ttl && !entry.refusals.cache_ttl);
    if !newly {
        entry.refusals = found;
        return;
    }
    if entry.doubt.is_some_and(|d| call > d.watermark) {
        entry.refusals = found;
        entry.recorded = Some(now);
        entry.doubt = None;
        return;
    }
    // Held, not recorded: the next request carries what this one gave up. A call that began before
    // the doubt was held leaves it as it was.
    entry.refusals = Refusals {
        caching: false,
        cache_ttl: false,
        ..found
    };
    if entry.doubt.is_none() {
        entry.doubt = Some(Doubt {
            watermark: CALLS.load(std::sync::atomic::Ordering::SeqCst),
            at: now,
        });
    }
}

/// A request that carried the breakpoints was answered, so whatever doubt a refusal left is
/// settled: the model reads them.
fn doubt_cleared(model: &str) {
    if let Ok(mut known) = learned().0.lock()
        && let Some(entry) = known.get_mut(model)
    {
        entry.doubt = None;
    }
}

/// Take it from an earlier session that `model` refuses the ask to show thinking, so the first
/// streamed request of this one is sent without it instead of being refused first
/// ([BACKEND-63]).
///
/// Sets that field and keeps whatever else this process has found the model to refuse.
///
/// Not content. What an earlier session found is the status a request was answered with, kept by
/// the agent in the state directory.
///
/// [BACKEND-63]: ../../../docs/specs/backends.md#BACKEND-63
pub fn known_to_refuse_showing_thinking(model: &str) {
    remember(
        model,
        Refusals {
            thinking_shown: true,
            ..refusals(model)
        },
        0,
    );
}

/// The status AWS answers a request it will not accept the contents of.
///
/// A validation refusal, which is what a model answers a parameter it does not define. Not worth
/// sending again unchanged, and the one thing worth changing is the part of the request nobody
/// asked for.
const REFUSED_CONTENTS_STATUS: u16 = 400;

/// The status a request carrying cache breakpoints is refused with.
///
/// A model that does not do prompt caching answers 403, not the validation status a rejected
/// parameter gets, and it is the same 403 an expired credential gets. Nothing in the body is read
/// to tell the two apart: the breakpoints are dropped and the request sent again, and a failure
/// that survives that was the credential after all.
const REFUSED_CACHING_STATUS: u16 = 403;

/// The statuses AWS answers a credential it will not accept with.
///
/// 401 is a credential it did not recognise and 403 one it recognised and refused. Neither is worth
/// sending again unchanged, which is why they are absent from what the egress layer calls transient:
/// what they are worth is a sign-in.
const REFUSED_STATUSES: [u16; 2] = [401, 403];

impl BedrockError {
    /// Whether AWS refused the credential this request was signed with.
    ///
    /// Asked so a caller can offer the remedy. A credential the AWS CLI produced happily can still be
    /// rejected here: it caches the role credentials it derived, so an expired session keeps
    /// answering locally with something the service has stopped accepting, and expiry can also fall
    /// between the start of a run and a later request in it.
    ///
    /// Not a decision taken from content. A status is the transport's own report, and nothing in the
    /// body is read to reach it.
    pub fn is_credential_refused(&self) -> bool {
        match self {
            Self::KeyRefused(_) => true,
            Self::Egress(EgressError::Status { status, .. }) => REFUSED_STATUSES.contains(status),
            _ => false,
        }
    }

    /// Whether AWS refused this request on what it contained.
    ///
    /// Not a decision taken from content, for the same reason the one above is not: a status is the
    /// transport's own report, and nothing in the body is read to reach it.
    pub fn is_refused_on_contents(&self) -> bool {
        matches!(
            self,
            Self::Egress(EgressError::Status { status, .. }) if *status == REFUSED_CONTENTS_STATUS
        )
    }

    /// Whether this could be AWS refusing the cache breakpoints a request carried.
    ///
    /// Could be, rather than is: the status a model without prompt caching answers is the one an
    /// expired credential answers too, and which it was is settled by asking again without them
    /// rather than by reading the body.
    pub fn may_refuse_caching(&self) -> bool {
        matches!(
            self,
            Self::Egress(EgressError::Status { status, .. }) if *status == REFUSED_CACHING_STATUS
        )
    }
}

impl From<EgressError> for BedrockError {
    fn from(value: EgressError) -> Self {
        match value {
            // Reported as the stop it is rather than as a transport failure, so a caller reading
            // the outcome cannot mistake a withdrawn request for a connection that broke.
            EgressError::Stopped { .. } => Self::Cancelled,
            other => Self::Egress(other),
        }
    }
}

/// What a read of a reply's body that failed is reported as.
///
/// A read that failed before any of the body arrived is not sent again whatever the transport calls
/// it: a silence that long is a model still thinking as often as a dead connection, and a second
/// request waits out the same silence and is billed for it
/// ([BACKEND-37](../../../docs/specs/backends.md#BACKEND-37)). Streamed or whole, the reply was
/// asked for and the service had the request.
fn not_sent_again(error: EgressError) -> BedrockError {
    match error {
        EgressError::Transport {
            url, detail, cause, ..
        } => BedrockError::Egress(EgressError::Transport {
            url,
            detail,
            transient: false,
            cause,
        }),
        other => other.into(),
    }
}

impl From<eventstream::FrameError> for BedrockError {
    fn from(value: eventstream::FrameError) -> Self {
        Self::Frame(value)
    }
}

impl From<credentials::CredentialError> for BedrockError {
    fn from(value: credentials::CredentialError) -> Self {
        Self::Credentials(value)
    }
}

pub struct BedrockClient<'a> {
    /// What this call has spent, how it waits and learns that it should stop, and what this
    /// client's model has refused so far in the call in progress, loaded and settled by
    /// [`bravebot_aichat::call::drive`]. The wait before the first retry is [`BACKOFF`] unless a
    /// test shortens it.
    ///
    /// Nothing is refused until a model says so, which is the only way to find out: an
    /// inference-profile ARN does not say which model is behind it, so nothing says whether it
    /// does prompt caching, reads a lifetime on a breakpoint, defines an effort field, allows the
    /// assumed ceiling, takes the ask for arguments as they are written, or takes the ask to show
    /// thinking. A model that refuses the ceiling is sent the fallback.
    call: CallState,
    /// Whether the caller shows a sign-in itself, set by
    /// [`BedrockClient::reporting_refused_sign_in`].
    reports_refused_sign_in: bool,
    // Tests replace signing and credentials while exercising the real HTTP and retry paths.
    #[cfg(test)]
    test_request: Option<Request>,
    wire_model: Option<String>,
    config: &'a Bedrock,
    egress: &'a Egress,
    /// The model the refusals were loaded for, so what is learned is written back under it.
    learned_for: String,
    /// The number the call in progress began under, which says whether a refusal it found is the
    /// same event as another call's or a later one.
    call_number: u64,
}

impl Driven for BedrockClient<'_> {
    type Error = BedrockError;

    fn cancelled() -> BedrockError {
        BedrockError::Cancelled
    }

    fn state(&self) -> &CallState {
        &self.call
    }

    fn state_mut(&mut self) -> &mut CallState {
        &mut self.call
    }

    fn recall(&self, key: &str) -> Refusals {
        refusals(key)
    }

    fn remember(&self, key: &str, found: Refusals) {
        remember(key, found, self.call_number);
    }

    /// The breakpoints, and the lifetime that rides on them, are refused with the status an
    /// expired credential is answered with too, which is why they are worth asking without before
    /// the failure is anybody else's. Everything else is refused on the request's contents, and
    /// only where the request carried what would be given up: a request without a level was not
    /// refused for it, and giving it up there would record a refusal nobody saw and tell the
    /// interface a level is not in force that the model would have read. The ceiling only where it
    /// was the assumed one, a figure somebody stated being their statement about the model.
    fn refused(&self, request: &ChatRequest, concession: Concession, error: &BedrockError) -> bool {
        match concession {
            Concession::CacheTtl => {
                !self.call.refusals.caching
                    && self
                        .converse_for(request, &self.learned_for, false)
                        .states_a_lifetime()
                    && (error.may_refuse_caching() || error.is_refused_on_contents())
            }
            Concession::Breakpoints => {
                error.may_refuse_caching()
                    || (error.is_refused_on_contents()
                        && self
                            .converse_for(request, &self.learned_for, false)
                            .carries_breakpoints())
            }
            Concession::ThinkingShown => error.is_refused_on_contents(),
            Concession::ServiceTier => {
                self.config.service_tier().is_some() && error.is_refused_on_contents()
            }
            Concession::Effort => request.effort.is_some() && error.is_refused_on_contents(),
            Concession::Ceiling => {
                self.config.stated_output_limit(&self.learned_for).is_none()
                    && error.is_refused_on_contents()
            }
            Concession::ArgumentsAsWritten => {
                self.streams_arguments(request, true) && error.is_refused_on_contents()
            }
        }
    }

    fn asks_again(&self, attempt: u32, error: &BedrockError) -> bool {
        worth_another_attempt(
            attempts_allowed(self.config.patience(), throttled_without_wait(error)),
            attempt,
            error,
        )
    }

    fn retry_window(&self) -> Option<Duration> {
        self.config.patience().retry_window()
    }

    fn of_the_connection(error: &BedrockError) -> bool {
        matches!(error, BedrockError::Egress(e) if retryable_within_ceiling(e))
    }

    fn pause(&self, failures: u32, error: &BedrockError) -> Duration {
        match error {
            BedrockError::Egress(e) => pause_after_failure(self.call.pace.backoff, failures, e),
            // A throttle reported inside the stream names no wait, so it is paused for as a 429
            // that named none is.
            BedrockError::Reported { .. } if throttled_without_wait(error) => {
                rate_limit_backoff(self.call.pace.backoff, failures)
                    .max(backoff(self.call.pace.backoff, failures))
            }
            _ => backoff(self.call.pace.backoff, failures),
        }
    }

    fn log_retry(&self, attempt: u32, pause: Duration) {
        log_retry(attempt, pause);
    }
}

impl<'a> BedrockClient<'a> {
    /// Requests handed to egress in the last call, including capability probes.
    pub fn attempts(&self) -> u32 {
        self.call.attempts()
    }

    /// The request fields the last call left out after the service refused them, in order.
    pub fn conceded(&self) -> bravebot_aichat::call::Conceded {
        self.call.conceded()
    }

    /// Total reported usage of completed attempts in the last call, including retries.
    /// Incomplete attempts add nothing. Returns `None` if no completed usage was reported.
    pub fn completed_usage(&self) -> Option<Usage> {
        self.call.completed_usage()
    }

    /// The cache-miss counts of the attempts that completed in the last call, one request each.
    pub fn completed_cache_misses(&self) -> bravebot_aichat::protocol::CacheMissCounts {
        self.call.completed_cache_misses()
    }

    /// The final attempt's measured prompt size, separate from the cost of earlier attempts.
    pub fn last_request_tokens(&self) -> Option<u64> {
        self.call.last_request_tokens()
    }

    pub fn new(config: &'a Bedrock, egress: &'a Egress) -> Self {
        Self {
            call: CallState::new(BACKOFF),
            reports_refused_sign_in: false,
            #[cfg(test)]
            test_request: None,
            wire_model: None,
            config,
            egress,
            learned_for: String::new(),
            call_number: 0,
        }
    }

    /// Wait this long before the first retry instead of [`BACKOFF`]. Later retries still double it.
    ///
    /// Used by tests, which would otherwise spend real seconds on every retry they exercise.
    #[cfg(test)]
    pub fn with_backoff(mut self, backoff: Duration) -> Self {
        self.call = self.call.with_backoff(backoff);
        self
    }

    /// Stop reading a streamed reply as soon as this says to.
    pub fn with_cancel(mut self, cancel: Cancel) -> Self {
        self.call = self.call.with_cancel(cancel);
        self
    }

    /// Report a refused credential export before the first request in place of running
    /// `aws sso login` with nothing to show its code on, where `reports` says the client has somewhere
    /// to show a sign-in (BACKEND-83).
    pub fn reporting_refused_sign_in(mut self, reports: bool) -> Self {
        self.reports_refused_sign_in = reports;
        self
    }

    /// Send to the invocation ID selected by the driver. Only a named provider entry can set a
    /// request cap, and the cap and its key both use this same ID.
    pub fn for_route(
        config: &'a Bedrock,
        egress: &'a Egress,
        wire_model: &str,
        provider: Option<&str>,
    ) -> Self {
        let mut client = Self::new(config, egress);
        client.wire_model = Some(wire_model.to_string());
        if let Some(provider) = provider {
            client.call.set_request_rate(
                RateKey {
                    provider,
                    wire_model,
                },
                config
                    .requests_per_minute_for(wire_model)
                    .and_then(NonZeroU64::new),
            );
        }
        client
    }

    /// Send a request and wait for the whole reply.
    pub fn complete<S: Sink>(
        &mut self,
        policy: &mut Policy<'_, S>,
        request: &ChatRequest,
    ) -> Result<Completion, BedrockError> {
        self.call.spent.begin_call();
        let model = self.model_for(request)?;
        self.learned_for = model.clone();
        self.call_number = next_call();
        let plan = Plan {
            key: &model,
            order: &Self::CONCESSIONS,
        };
        let result = drive_prepared(
            self,
            request,
            plan,
            policy,
            Self::credentials_for_attempt,
            |client, policy, _, credentials| {
                client.complete_once(policy, request, credentials.as_ref())
            },
            |_, _| {},
        );
        let result = self.key_refusal(result);
        self.settle_doubt(&model, result.is_ok());
        result
    }

    /// Tells a refusal of the held API key from a refusal of a signature: a 401 or 403 on a request
    /// that carried `AWS_BEARER_TOKEN_BEDROCK` becomes [`BedrockError::KeyRefused`], since there is
    /// no session to sign in to again. Decided from the status and from whether a key is held, and
    /// nothing in the body is read.
    fn key_refusal(
        &self,
        result: Result<Completion, BedrockError>,
    ) -> Result<Completion, BedrockError> {
        match result {
            Err(error @ BedrockError::Egress(_))
                if error.is_credential_refused() && self.config.bearer_token().is_some() =>
            {
                match error {
                    BedrockError::Egress(egress) => Err(BedrockError::KeyRefused(egress)),
                    other => Err(other),
                }
            }
            other => other,
        }
    }

    /// Where a request that carried the breakpoints and their lifetime was answered, the model reads
    /// them and the doubt an earlier refusal left is gone. A request sent without them says nothing.
    fn settle_doubt(&self, model: &str, answered: bool) {
        let carried = !self.call.refusals.caching
            && !self.call.conceded().has(Concession::Breakpoints)
            && !self.call.conceded().has(Concession::CacheTtl);
        if answered && carried {
            doubt_cleared(model);
        }
    }

    /// The order a refusal of a whole-reply request is answered in.
    ///
    /// The service tier first, only where the entry asked for one: it is the one field here a
    /// person wrote into a settings file, and it is kept for this process only, so giving it up
    /// wrongly costs the tier until the next start, where giving up the ask to show thinking
    /// wrongly costs it for thirty days ([BACKEND-63]). A request that named no tier is not refused
    /// for it. It is given up first on the strength of one refusal and taken back when the
    /// request without it is refused too: that refusal was about another field, so the next
    /// request carries the tier again, and the tier is recorded as refused only where leaving it
    /// out is what got the answer ([BACKEND-82]).
    ///
    /// [BACKEND-63]: ../../../docs/specs/backends.md#BACKEND-63
    /// [BACKEND-82]: ../../../docs/specs/backends.md#BACKEND-82
    ///
    /// Then the level, only where the request carried one. The ceiling, only where the one sent was the
    /// assumed one. Then the cache lifetime, ahead of the breakpoints that carry it: a model that
    /// reads a breakpoint and refuses a lifetime on it keeps its caching at its own default, where
    /// the other order would give up the caching for the sake of a lifetime.
    ///
    /// The cache fields are last because the status that refuses them is also the validation status
    /// of every other field here. A model that reads caching and refuses the level answers 400, and
    /// giving the cache up first would cost it the caching and still be refused. A refusal with the
    /// status of an expired credential, 403, is answered by the cache fields alone whichever place
    /// they hold, so the order does not change what a 403 gives up.
    const CONCESSIONS: [Concession; 5] = [
        Concession::ServiceTier,
        Concession::Effort,
        Concession::Ceiling,
        Concession::CacheTtl,
        Concession::Breakpoints,
    ];

    /// The same for a streamed request, which can also be refused for the ask to show thinking as it
    /// happens and for the ask for arguments as they are written.
    ///
    /// The ask to show thinking comes first of the three that are refused with one status, ahead of
    /// the level: Claude Sonnet 5 and Claude Haiku 4.5 refuse the ask, and Sonnet reads the level,
    /// so the other order costs Sonnet its level. A model that refused only something later loses
    /// the ask along with it, and none measured does. The ceiling goes before the ask for
    /// arguments: given up wrongly, the ceiling costs a model its replies longer than the fallback,
    /// and that ask costs it every long argument, written into a silence the idle bound cuts.
    ///
    /// The cache lifetime and the breakpoints are last, for the reason given above.
    const STREAMING_CONCESSIONS: [Concession; 7] = [
        Concession::ServiceTier,
        Concession::ThinkingShown,
        Concession::Effort,
        Concession::Ceiling,
        Concession::ArgumentsAsWritten,
        Concession::CacheTtl,
        Concession::Breakpoints,
    ];

    /// The ceiling a request to `model` carries.
    fn ceiling_for(&self, model: &str) -> u64 {
        self.config
            .stated_output_limit(model)
            .unwrap_or(if self.call.refusals.ceiling {
                bravebot_config::bedrock::OUTPUT_LIMIT_FALLBACK
            } else {
                bravebot_config::bedrock::OUTPUT_LIMIT
            })
    }

    /// Whether this request asks for tool arguments as they are written.
    ///
    /// Streamed requests that offer a tool, and only those: a whole reply arrives at once however
    /// its arguments are sent, so there the ask buys nothing and gives up the service's own check
    /// that an argument parses.
    fn streams_arguments(&self, request: &ChatRequest, streaming: bool) -> bool {
        streaming
            && !self.call.refusals.arguments_as_written
            && request
                .tools
                .as_deref()
                .is_some_and(|tools| !tools.is_empty())
    }

    /// What a streamed reply that began and then failed to arrive is reported as.
    ///
    /// Never as the request failing to get through, since some of the reply is here. Whether it is
    /// worth asking for again turns on what the silence could have been: where arguments stream as
    /// they are written, or there is no tool to write one for, nothing the model does is silent that
    /// long and the connection is what died. Whether it went quiet past the gap is `cause`, which
    /// the network layer chose from the kind of error the transport raised.
    fn stopped_part_way(
        &self,
        request: &ChatRequest,
        cause: Option<bravebot_net::TransportCause>,
    ) -> BedrockError {
        let went_quiet = cause == Some(bravebot_net::TransportCause::IdleGap);
        let offers_tools = request
            .tools
            .as_deref()
            .is_some_and(|tools| !tools.is_empty());
        if offers_tools && !self.streams_arguments(request, true) {
            BedrockError::Stalled { went_quiet }
        } else if went_quiet {
            BedrockError::WentQuiet
        } else {
            BedrockError::Incomplete
        }
    }

    fn complete_once<S: Sink>(
        &mut self,
        policy: &mut Policy<'_, S>,
        request: &ChatRequest,
        credentials: Option<&credentials::Credentials>,
    ) -> Result<Completion, BedrockError> {
        let model = self.learned_for.clone();
        let http = self.build(request, &model, false, credentials)?;
        self.call.spent.sent();
        // The body is read in pieces so that a failure before the status, which sent nothing the
        // service could have processed, is told from a failure while the body arrives, which is
        // not sent again ([`not_sent_again`]). Nothing is stopped part way: the body is read to its
        // end, as the egress layer reads one it hands back whole.
        let mut stream =
            self.egress
                .fetch_streaming(policy, http, Label::untrusted_public(), None)?;

        // The envelope is protocol, like the JSON envelope in the other backend: the bytes come out
        // to find the reply inside, and the reply is relabelled with exactly the label it arrived
        // under.
        let label = stream.label();
        let decoding = policy.decode_transport("converse", label);
        let mut bytes = Vec::new();
        while let Some(piece) = stream.next_chunk().map_err(not_sent_again)? {
            bytes.extend(decoding.decode(piece).0);
        }

        // Decode the bill independently of the assistant's content.
        let envelope: serde_json::Value =
            serde_json::from_slice(&bytes).map_err(|e| BedrockError::Decode {
                detail: format!("{e} (received {} bytes)", bytes.len()),
            })?;
        self.call
            .spent
            .record(reported_usage(&envelope).map(Usage::from));

        let parsed: protocol::ConverseResponse =
            serde_json::from_slice(&bytes).map_err(|e| BedrockError::Decode {
                detail: format!("{e} (received {} bytes)", bytes.len()),
            })?;

        let cut_off = parsed.stop_reason.as_deref() == Some(protocol::STOP_REASON_MAX_TOKENS);

        let blocks = parsed
            .output
            .and_then(|output| output.message)
            .map(|message| message.content)
            .unwrap_or_default();
        if blocks.iter().any(|block| {
            block.is_unreadable_call()
                || matches!(block, protocol::ReplyBlock::Other(value) if value.get("text").is_some())
        }) {
            return Err(BedrockError::Decode {
                detail: "the reply contained content in a shape this does not read".to_string(),
            });
        }

        let (content, calls) = protocol::parts_of(&blocks);
        let usage = parsed.usage.map(Usage::from).unwrap_or_default();
        if cut_off {
            // A call is open where the reply's last block is one: whatever came before it, the
            // model was writing that call when it ran out.
            // A whole reply carries its arguments parsed, so they are counted written back out.
            let open = match blocks.last() {
                Some(protocol::ReplyBlock::ToolUse { tool_use }) => {
                    Some((tool_use.name.as_str(), tool_use.input.to_string().len()))
                }
                _ => None,
            };
            let thought = blocks.iter().any(protocol::ReplyBlock::is_reasoning);
            let cut_off = self.cut_off(request, &model, open, thought);
            return self.what_was_written(content, label, model, usage, cut_off);
        }
        if content.is_empty() && calls.is_empty() {
            return Err(
                match blocks.iter().any(protocol::ReplyBlock::is_reasoning) {
                    true => BedrockError::ThoughtOnly,
                    false => BedrockError::NoContent,
                },
            );
        }

        Ok(Completion {
            content: Labelled::new(content, label),
            // This API does not name the model back, so the one the request asked for is the one
            // that answered.
            model,
            calls,
            context_tokens: usage.prompt_tokens,
            usage,
            cut_off: None,
            uncacheable: 0,
        })
    }

    /// What a reply the ceiling stopped was doing, from its structure.
    ///
    /// `open` is the name of the call it was writing, where one was open, and how many bytes of
    /// its arguments had arrived. The name is looked up in the request's own list and the
    /// request's copy kept, so what travels on is a name this program offered and never one the
    /// reply spelt.
    fn cut_off(
        &self,
        request: &ChatRequest,
        model: &str,
        open: Option<(&str, usize)>,
        thought: bool,
    ) -> CutOff {
        CutOff {
            ceiling: self.ceiling_for(model),
            call: open.map(|(name, arguments)| OpenCall {
                tool: request.offered(name),
                arguments,
            }),
            thought,
        }
    }

    /// What a reply the ceiling stopped is worth keeping.
    ///
    /// The text, and never the calls. A reply cut off at the ceiling was cut off wherever the
    /// model happened to be, so the last thing in it may be half a tool call: an argument stopped
    /// mid-string is not an argument, and a call the model had not finished choosing is not one it
    /// asked for. What it was doing goes with it, so the turn can tell the planner why its call
    /// was not made (TURN-7).
    ///
    /// Nothing written at all is returned as a failure. There is no reply to keep, so what is left
    /// is the ceiling that stopped it and what the reply was doing.
    fn what_was_written(
        &self,
        content: String,
        label: Label,
        model: String,
        usage: Usage,
        cut_off: CutOff,
    ) -> Result<Completion, BedrockError> {
        if content.is_empty() {
            return Err(BedrockError::TooLong(cut_off));
        }
        Ok(Completion {
            content: Labelled::new(content, label),
            model,
            calls: Vec::new(),
            context_tokens: usage.prompt_tokens,
            usage,
            cut_off: Some(cut_off),
            uncacheable: 0,
        })
    }

    /// Send a request and read the reply as it arrives.
    ///
    /// Identical to [`BedrockClient::complete`] in what it produces and the gates it passes.
    /// `progress` is called as events land so a caller can show the reply arriving.
    pub fn complete_streaming<S: Sink>(
        &mut self,
        policy: &mut Policy<'_, S>,
        request: &ChatRequest,
        mut progress: impl FnMut(Progress),
    ) -> Result<Completion, BedrockError> {
        self.call.spent.begin_call();
        let model = self.model_for(request)?;
        self.learned_for = model.clone();
        self.call_number = next_call();
        let plan = Plan {
            key: &model,
            order: &Self::STREAMING_CONCESSIONS,
        };
        let result = drive_prepared(
            self,
            request,
            plan,
            &mut progress,
            Self::credentials_for_attempt,
            |client, progress, attempt, credentials| {
                client.stream_once(policy, request, attempt, progress, credentials.as_ref())
            },
            |progress, retry| {
                // Announced before the wait rather than after it, so the pause is explained
                // while it is happening. Reply progress resets; completed costs remain charged.
                progress(Progress::announcing(retry));
            },
        );
        let result = self.key_refusal(result);
        self.settle_doubt(&model, result.is_ok());
        result
    }

    fn stream_once<S: Sink>(
        &mut self,
        policy: &mut Policy<'_, S>,
        request: &ChatRequest,
        attempt: u32,
        progress: &mut impl FnMut(Progress),
        credentials: Option<&credentials::Credentials>,
    ) -> Result<Completion, BedrockError> {
        let model = self.learned_for.clone();
        let http = self.build(request, &model, true, credentials)?;
        self.call.spent.sent();
        let stream = self.egress.fetch_streaming(
            policy,
            http,
            Label::untrusted_public(),
            self.call.pace.cancel.as_ref(),
        )?;
        let label = stream.label();

        let mut arriving = read_in_background(stream);

        let mut decoder = FrameDecoder::new();
        let mut reply = Reply::default();
        // One envelope, arriving in frames, so it is authorised once rather than once a frame.
        let decoding = policy.decode_transport("converse stream", Label::untrusted_public());

        loop {
            let piece = match arriving.next(&self.call.pace) {
                Arrived::Piece(piece) => piece,
                Arrived::Ended { .. } => break,
                Arrived::StoppedPartWay(cause) => {
                    return Err(self.stopped_part_way(request, cause));
                }
                Arrived::Failed(e) => return Err(not_sent_again(e)),
                Arrived::Cancelled => return Err(BedrockError::Cancelled),
            };

            let (bytes, _) = decoding.decode(piece);
            let written_before = reply.text.len();

            for event in decoder.events(&bytes) {
                match event? {
                    // Keep reading malformed known content so later completion and usage frames
                    // can establish its cost. Unknown protocol extensions remain ignorable.
                    eventstream::Event::Named { name, payload } => {
                        if name == "metadata" {
                            let usage = serde_json::from_slice(&payload)
                                .ok()
                                .and_then(|envelope| reported_usage(&envelope));
                            reply.absorb(StreamEvent::Metadata { usage });
                        } else if let Some(event) = protocol::stream_event(&name, &payload) {
                            reply.absorb(event);
                        } else if matches!(name.as_str(), "contentBlockStart" | "contentBlockDelta")
                        {
                            reply.unreadable_content = true;
                        }
                    }
                    // Reported rather than read past. A reply the service abandoned ends the same
                    // way a dead connection does, so without this the cause is replaced by "the
                    // reply was cut off" and a refusal nothing can fix is asked for twice more.
                    eventstream::Event::Failed { kind } => {
                        return Err(BedrockError::Reported { kind });
                    }
                }
                if reply.ended && reply.counted {
                    self.call.spent.record(Some(reply.usage));
                }
            }

            let thinking = std::mem::take(&mut reply.thinking);
            progress(Progress {
                written: Labelled::new(&reply.text[written_before..], label),
                output_tokens: reply.output_so_far(),
                calling: reply.calling().map(|name| Labelled::new(name, label)),
                thinking: Labelled::new(&thinking, label),
                counted_by_server: reply.counted,
                prose: Progress::has_prose(&reply.text),
                ..Progress::quiet(attempt)
            });
        }

        // Checked before the reply is taken apart, because the question is about the stream and not
        // about what it carried. A service that hangs up mid-reply leaves the same end of input as
        // one that finished, so without this a cut-off answer is returned as a whole one and the tool
        // call the model was writing simply vanishes.
        if !reply.ended || decoder.is_mid_frame() {
            return Err(BedrockError::Incomplete);
        }

        if reply.unreadable_content {
            return Err(BedrockError::Decode {
                detail: "the reply contained content in a shape this does not read".to_string(),
            });
        }

        if reply.stop_reason.as_deref() == Some(protocol::STOP_REASON_MAX_TOKENS) {
            let open = reply
                .open_call()
                .map(|(_, _, name, arguments)| (name.as_str(), arguments.len()));
            let cut_off = self.cut_off(request, &model, open, reply.thought);
            return self.what_was_written(reply.text, label, model, reply.usage, cut_off);
        }

        let calls = reply.calls();
        if reply.text.is_empty() && calls.is_empty() {
            return Err(match reply.thought {
                true => BedrockError::ThoughtOnly,
                false => BedrockError::NoContent,
            });
        }

        Ok(Completion {
            content: Labelled::new(reply.text, label),
            // This API does not name the model back, so the one the request asked for is the one
            // that answered.
            model,
            calls,
            context_tokens: reply.usage.prompt_tokens,
            usage: reply.usage,
            cut_off: None,
            uncacheable: 0,
        })
    }

    /// The cache lifetimes a request asks for: the ones the settings make, an hour on the tools and
    /// the system prompt where they chose none, for a model that has not refused a lifetime.
    fn cache_ttl_asked(&self) -> bravebot_config::CacheLifetimes {
        if self.call.refusals.cache_ttl {
            bravebot_config::CacheLifetimes::NONE
        } else {
            bravebot_config::CacheLifetimes::for_setting(self.config.cache_ttl())
        }
    }

    /// The body one request carries, before anything signs it.
    ///
    /// Separate from [`BedrockClient::build`] so what a configuration puts in a request can be
    /// read without a credential: everything else that method does needs the AWS CLI to have
    /// answered, and the ceiling is decided here.
    fn converse_for(
        &self,
        request: &ChatRequest,
        model: &str,
        streaming: bool,
    ) -> protocol::ConverseRequest {
        let converse = protocol::request_from(&request.messages, request.tools.as_deref())
            .with_ceiling(self.ceiling_for(model))
            .with_effort(request.effort.filter(|_| !self.call.refusals.effort))
            .with_service_tier(
                self.config
                    .service_tier()
                    .filter(|_| !self.call.refusals.service_tier),
            )
            .with_cache_ttl(self.cache_ttl_asked());
        let converse = if self.streams_arguments(request, streaming) {
            converse.with_arguments_as_written()
        } else {
            converse
        };
        // A whole reply is sent once written, so its thinking leaves no gap in it to fill.
        let converse = if streaming && !self.call.refusals.thinking_shown {
            converse.with_thinking_shown()
        } else {
            converse
        };
        let converse = if request.conversation_is_sent_again {
            converse
        } else {
            converse.without_the_conversation_breakpoint()
        };
        if self.call.refusals.caching {
            converse.without_breakpoints()
        } else {
            converse
        }
    }

    /// Resolve on every attempt because a session can expire during a run. The AWS CLI can
    /// wait for a browser sign-in, so do this before reserving reply request capacity.
    fn credentials_for_attempt(&self) -> Result<Option<credentials::Credentials>, BedrockError> {
        // A Bedrock API key stands in for a signature, so nothing is resolved: no `aws` is run and
        // no sign-in is waited on (BACKEND-77).
        if self.config.bearer_token().is_some() {
            return Ok(None);
        }
        #[cfg(test)]
        if self.test_request.is_some() {
            return Ok(None);
        }
        let profile = self.config.profile.as_deref();
        // Only before anything was sent, which is the refusal the caller holds its turn for
        // (BACKEND-83). A refusal met on a later attempt is signed in for here.
        Ok(Some(
            if self.reports_refused_sign_in && self.call.attempts() == 0 {
                credentials::resolve_without_signing_in(profile)?
            } else {
                credentials::resolve(profile)?
            },
        ))
    }

    /// The signed request for one attempt on the model resolved at the start of the call.
    fn build(
        &self,
        request: &ChatRequest,
        model: &str,
        streaming: bool,
        credentials: Option<&credentials::Credentials>,
    ) -> Result<Request, BedrockError> {
        let converse = self.converse_for(request, model, streaming);
        let bound = reply_bound(converse.inference_config.max_tokens);
        let body =
            serde_json::to_vec(&converse).map_err(|e| BedrockError::Encode(e.to_string()))?;
        let http = self.signed(model, streaming, body, credentials);

        // A stream's headers come at once and the model writes after them; a reply asked for whole
        // is written before any of it is sent.
        let mut http = if streaming {
            http.stream_within(bound)
        } else {
            http.reply_within(bound)
        };
        if let Some(gap) = self.config.patience().idle_timeout {
            http = http.idle_within(gap);
        }
        Ok(http)
    }

    /// Sign at send time, after any wait for request capacity.
    fn signed(
        &self,
        model: &str,
        streaming: bool,
        body: Vec<u8>,
        credentials: Option<&credentials::Credentials>,
    ) -> Request {
        if let Some(token) = self.config.bearer_token() {
            #[cfg(test)]
            if let Some(http) = &self.test_request {
                let mut http = http
                    .clone()
                    .header("authorization", format!("Bearer {}", token.expose()));
                http.body = Some(body);
                return http;
            }
            return bearer_request(
                self.config.converse_url(model, streaming),
                self.config.host(),
                body,
                token.expose(),
            );
        }

        #[cfg(test)]
        if let Some(http) = &self.test_request {
            let mut http = http.clone();
            http.body = Some(body);
            return http;
        }

        let Some(resolved) = credentials else {
            unreachable!("credentials are prepared before signing");
        };

        sign_request(self.config, resolved, model, streaming, body, now())
    }

    /// Which model this request names.
    ///
    /// The driver's route, if given. Standalone callers may name an offered model and otherwise
    /// use the configured default. They cannot set a request cap from the request's model field.
    fn model_for(&self, request: &ChatRequest) -> Result<String, BedrockError> {
        if let Some(wire_model) = &self.wire_model {
            return Ok(wire_model.clone());
        }
        if self.config.offers(&request.model) {
            return Ok(request.model.clone());
        }
        self.config
            .default_model()
            .map(str::to_string)
            .ok_or(BedrockError::NoModel)
    }
}

/// A reply being assembled from the events of one stream.
#[derive(Debug, Default)]
struct Reply {
    text: String,
    /// Where the words have reached, so that a call or reasoning between two blocks of text puts
    /// them on separate paragraphs.
    placed: bravebot_aichat::reply_text::TextBlocks,
    /// Tool calls by block index, since their arguments arrive in pieces across events.
    calls: Vec<(usize, String, String, String)>,
    usage: Usage,
    /// Whether the count is the service's rather than a tally of what arrived.
    counted: bool,
    /// Pieces of a tool argument, tallied for the live figure and never for what the reply is
    /// charged, which stays the service's figure or a tally of the words.
    argument_pieces: u64,
    ended: bool,
    stop_reason: Option<String>,
    /// The index of the last block anything arrived for, which is the one being written when the
    /// reply stopped.
    last_block: Option<usize>,
    /// Whether any reasoning arrived. Known from the key its delta arrives under.
    thought: bool,
    /// The words of that reasoning not yet reported to the caller's screen. Taken at every report,
    /// so it holds one frame's worth, and it is never part of `text`, which is what the reply is.
    thinking: String,
    /// Whether a known content frame or block could not be decoded.
    ///
    /// Kept rather than failed on the spot so the stream is still drained: the reply is refused
    /// once it has ended, in the same place a reply that arrived whole is.
    unreadable_content: bool,
}

impl Reply {
    /// The name of the last tool call the reply has begun.
    ///
    /// Known from the event that opens the call, which is the first thing a service holding the
    /// argument back sends and the last thing it sends until the argument is whole.
    fn calling(&self) -> Option<&str> {
        self.calls.last().map(|(_, _, name, _)| name.as_str())
    }

    /// The call still being written, which is the one whose block was the last to receive
    /// anything. A call with text after it was finished, and the text was being written instead.
    fn open_call(&self) -> Option<&(usize, String, String, String)> {
        let last = self.last_block?;
        self.calls.iter().find(|(at, ..)| *at == last)
    }

    /// Output as best it can be known while the reply arrives: the service's figure once it has
    /// given one, and until then the pieces of text and of argument that have arrived.
    fn output_so_far(&self) -> u64 {
        if self.counted {
            self.usage.completion_tokens
        } else {
            self.usage
                .completion_tokens
                .saturating_add(self.argument_pieces)
        }
    }

    fn absorb(&mut self, event: StreamEvent) {
        match event {
            StreamEvent::ContentBlockStart { index, start } => {
                self.last_block = Some(index);
                match start {
                    // The opening event names the call and nothing else; every byte of its
                    // arguments arrives in the deltas that follow.
                    protocol::BlockStart::ToolUse { tool_use } => {
                        self.placed.other_block();
                        self.calls.push((
                            index,
                            tool_use.tool_use_id,
                            tool_use.name,
                            String::new(),
                        ));
                    }
                    protocol::BlockStart::UnreadableToolUse { .. } => {
                        self.placed.other_block();
                        self.unreadable_content = true
                    }
                    protocol::BlockStart::Other(_) => self.placed.other_block(),
                }
            }
            StreamEvent::ContentBlockDelta { index, delta } => {
                self.last_block = Some(index);
                match delta {
                    protocol::Delta::Text { text } => {
                        self.placed.push(&mut self.text, &text);
                        // A tally until the service reports its own, so a reply in flight can show
                        // something rather than zero.
                        if !self.counted {
                            self.usage.completion_tokens =
                                self.usage.completion_tokens.saturating_add(1);
                        }
                    }
                    protocol::Delta::ToolUse { tool_use } => {
                        if let Some(call) = self.calls.iter_mut().find(|(at, ..)| *at == index) {
                            call.3.push_str(&tool_use.input);
                            // Tallied for the live figure: an argument is output the model wrote, and
                            // a long file is written as one, so a tally of text alone stands still for
                            // all of it.
                            if !self.counted && !tool_use.input.is_empty() {
                                self.argument_pieces = self.argument_pieces.saturating_add(1);
                            }
                        }
                    }
                    protocol::Delta::Other(value) => {
                        if !value.is_object()
                            || value.get("text").is_some()
                            || value.get("toolUse").is_some()
                        {
                            self.unreadable_content = true;
                        }
                        if let Some(reasoning) = value.get(protocol::REASONING) {
                            self.placed.other_block();
                            self.thought = true;
                            if let Some(words) =
                                reasoning.get("text").and_then(serde_json::Value::as_str)
                            {
                                self.thinking.push_str(words);
                            }
                        }
                    }
                }
            }
            StreamEvent::MessageStop { stop_reason } => {
                self.ended = true;
                if stop_reason.is_some() {
                    self.stop_reason = stop_reason;
                }
            }
            // Both halves of the count arrive together at the end of the stream, so this replaces
            // the running tally rather than adding to it.
            StreamEvent::Metadata { usage } => {
                if let Some(usage) = usage {
                    self.usage = Usage::from(usage);
                    self.counted = true;
                }
            }
        }
    }

    /// The calls this reply asked for, in the shape the agent expects.
    fn calls(&self) -> Vec<bravebot_aichat::protocol::ToolCall> {
        use bravebot_aichat::protocol::{ToolCall, ToolCallFunction};

        self.calls
            .iter()
            .map(|(_, id, name, arguments)| ToolCall {
                id: Some(id.clone()),
                function: ToolCallFunction {
                    name: name.clone(),
                    // An empty argument stream means a call with no arguments, which is `{}` rather
                    // than nothing: the turn loop parses this, and an empty string is not JSON.
                    arguments: Some(if arguments.is_empty() {
                        "{}".to_string()
                    } else {
                        arguments.clone()
                    }),
                },
                extra_content: None,
            })
            .collect()
    }
}

/// The request a Bedrock API key sends: the key as a bearer token and no signature, so none of
/// the `x-amz-*` headers a signed request carries (BACKEND-77).
fn bearer_request(url: String, host: String, body: Vec<u8>, token: &str) -> Request {
    Request::post(url, body)
        .for_purpose(Purpose::Reply)
        .with_client_certificate()
        .header("content-type", "application/json")
        .header("host", host)
        .header("authorization", format!("Bearer {token}"))
        .refusing_redirects()
}

/// The signed request for one model, built from the account's region and host.
///
/// The signature is scoped to the region and covers the `host` header, which is the host the
/// request is sent to: the regional one, or the authority the person's own entry states
/// ([BACKEND-78](../../../docs/specs/backends.md#BACKEND-78)). Takes the time as a parameter so a
/// test can check what was signed.
fn sign_request(
    config: &Bedrock,
    resolved: &credentials::Credentials,
    model: &str,
    streaming: bool,
    body: Vec<u8>,
    timestamp: u64,
) -> Request {
    let url = config.converse_url(model, streaming);
    let host = config.host();
    let path = path_of(&url);

    let signed = bravebot_signing::sigv4::sign_post(
        bravebot_signing::sigv4::Credentials {
            access_key_id: &resolved.access_key_id,
            secret_access_key: resolved.secret_access_key.expose(),
            session_token: resolved.session_token.as_ref().map(|t| t.expose()),
        },
        &config.region,
        SERVICE,
        &host,
        &path,
        &body,
        timestamp,
    );

    let mut http = Request::post(url, body)
        .for_purpose(Purpose::Reply)
        .with_client_certificate()
        .header("content-type", "application/json")
        .header("host", host)
        .header("x-amz-date", &signed.date)
        .header("x-amz-content-sha256", &signed.content_sha256)
        .header("authorization", &signed.authorization);

    if let Some(token) = &signed.security_token {
        http = http.header("x-amz-security-token", token);
    }

    http
}

/// The path of a URL, for signing.
///
/// The signature covers the path exactly as sent, so this takes it from the URL that will be
/// requested rather than rebuilding it.
fn path_of(url: &str) -> String {
    url.split_once("://")
        .and_then(|(_, rest)| rest.find('/').map(|at| rest[at..].to_string()))
        .unwrap_or_else(|| "/".to_string())
}

/// Seconds since the Unix epoch, for the signature's timestamp.
fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|since| since.as_secs())
        .unwrap_or(0)
}

/// The failures AWS reports mid-reply that a second attempt could get past.
///
/// Everything else it names is a property of the request, which a second identical one has too.
const TRANSIENT_REPORTS: [&str; 4] = [
    THROTTLE_REPORT,
    "modelStreamErrorException",
    "internalServerException",
    "serviceUnavailableException",
];

/// How long to wait after the first failure. Doubled for each attempt after that.
const BACKOFF: Duration = Duration::from_secs(1);

/// Whether a failed attempt should be repeated, when `allowed` requests may be sent in all.
///
/// Only transport failures qualify. A reply that arrived and would not decode is not a connection
/// problem, and asking again produces the same thing. Nor is an expired credential: that is fixed by
/// signing in, which resolving them already did.
fn worth_another_attempt(allowed: u32, attempt: u32, error: &BedrockError) -> bool {
    if attempt >= allowed {
        return false;
    }
    match error {
        // A wait past the ceiling is not sat through, as for every other backend.
        BedrockError::Egress(e) => retryable_within_ceiling(e),
        // The service's own name for what went wrong. A fault or a busy service is worth asking
        // again; a request it refuses on its contents is refused the same way every time.
        BedrockError::Reported { kind } => TRANSIENT_REPORTS.contains(&kind.as_str()),
        // A reply that stopped early is a request that did not complete, whatever the socket
        // thought. The partial is thrown away for the same reason: half a reply cannot be continued
        // by a second stream.
        BedrockError::Incomplete | BedrockError::WentQuiet => true,
        // Corrupt framing means the position in the stream is lost, and the whole reply has to be
        // asked for again. The cause is a damaged connection, which is worth another attempt.
        BedrockError::Frame(_) => true,
        _ => false,
    }
}

/// The service's name for a throttle it reports part way through a reply.
const THROTTLE_REPORT: &str = "throttlingException";

/// Whether `error` is a rate limit that names no wait: a 429 with none ([`rate_limit_without_wait`]),
/// or a throttle reported inside the stream, which carries no wait at all. Decided from the status
/// or the kind the service reported, never from anything else in the reply.
fn throttled_without_wait(error: &BedrockError) -> bool {
    match error {
        BedrockError::Egress(e) => rate_limit_without_wait(e),
        BedrockError::Reported { kind } => kind == THROTTLE_REPORT,
        _ => false,
    }
}

/// Writes the decision to send again to the diagnostic log: which attempt, and the wait before it.
fn log_retry(attempt: u32, wait: Duration) {
    bravebot_diag::info(
        "bedrock.retry",
        &[
            ("attempt", bravebot_diag::Field::num(attempt)),
            ("backoff_ms", bravebot_diag::Field::num(wait.as_millis())),
        ],
    );
}

/// Validate reported counts independently of assistant content.
fn reported_usage(envelope: &serde_json::Value) -> Option<protocol::BedrockUsage> {
    let value = envelope.get("usage")?;
    value.get("inputTokens")?.as_u64()?;
    value.get("outputTokens")?.as_u64()?;
    serde_json::from_value(value.clone()).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use bravebot_aichat::protocol::{Effort, Message, Tool};
    use bravebot_config::bedrock::{OUTPUT_LIMIT, OUTPUT_LIMIT_FALLBACK};
    use bravebot_config::env_var;
    use serde_json::json;

    /// The event that opens a tool call, which names it and carries none of its arguments.
    fn opening(id: &str, name: &str) -> protocol::BlockStart {
        protocol::BlockStart::ToolUse {
            tool_use: protocol::ToolUseStart {
                tool_use_id: id.to_string(),
                name: name.to_string(),
            },
        }
    }

    /// One fragment of a tool call's arguments.
    fn arguments(piece: &str) -> protocol::Delta {
        protocol::Delta::ToolUse {
            tool_use: protocol::ToolUseDelta {
                input: piece.to_string(),
            },
        }
    }

    /// A client is built for one request and dropped, so without somewhere to keep what a model
    /// refused, every turn spends a refused request finding out the same thing and the interface is
    /// never told either.
    #[test]
    fn what_a_model_refused_outlives_the_client_that_found_out() {
        let model = "a-model-that-refuses-both";
        let config = config_for(model);
        let egress = Egress::new();
        let request =
            ChatRequest::new(model, vec![Message::user("hello")]).with_effort(Some(Effort::High));

        assert_eq!(refusals(model), Refusals::default(), "known before asking");

        let (result, sent) = complete_against(
            &config,
            &request,
            vec![
                refused_with(REFUSED_CACHING_STATUS),
                refused_with(400),
                whole_reply(),
            ],
        );
        result.expect("the request without either answers");
        assert_eq!(sent.len(), 3);

        // The breakpoints are held as a doubt after one answer, the level is recorded at once.
        assert_eq!(
            refusals(model),
            Refusals {
                effort: true,
                ..Refusals::default()
            }
        );

        // A later client that refuses them again settles the doubt and keeps the level.
        let (result, sent) = complete_against(
            &config,
            &request,
            vec![refused_with(REFUSED_CACHING_STATUS), whole_reply()],
        );
        result.expect("the request without the breakpoints answers");
        assert_eq!(sent.len(), 2, "the level was asked about again");

        assert_eq!(
            refusals(model),
            Refusals {
                caching: true,
                cache_ttl: false,
                effort: true,
                arguments_as_written: false,
                ceiling: false,
                thinking_shown: false,
                service_tier: false,
            }
        );

        // The next turn builds a new client and starts from what the last one found.
        let mut next = BedrockClient::new(&config, &egress);
        next.call.refusals = refusals(model);
        assert!(
            next.call.refusals.caching && next.call.refusals.effort,
            "it asked all over again"
        );
    }

    /// BACKEND-27: a streamed request that carried the breakpoints and was answered clears the
    /// doubt an earlier refusal left, as a whole reply does. Without that, a refusal after the
    /// answered stream completes the pair held before it and records a model that reads the
    /// breakpoints as one that refuses them.
    ///
    /// Rejects: `settle_doubt` not called on the streaming path, which leaves the doubt standing
    /// across an answered stream.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_streamed_answer_that_carried_the_breakpoints_clears_the_doubt() {
        let model = "a-model-refused-once-and-then-streamed-an-answer";
        let config = config_for(model);
        let request = ChatRequest::new(model, vec![Message::user("hello")]);

        let (result, sent) = stream_against(
            &config,
            &request,
            vec![refused_with(REFUSED_CACHING_STATUS), answered()],
        );
        result.expect("the streamed request without the breakpoints answers");
        assert!(marked(&sent[0]) && !marked(&sent[1]), "{sent:?}");
        assert!(!refusals(model).caching, "one answered probe was recorded");

        let (result, sent) = stream_against(&config, &request, vec![answered()]);
        result.expect("the next streamed request answers");
        assert!(
            marked(&sent[0]),
            "a later request lost its breakpoints: {}",
            sent[0]
        );

        // The answered stream cleared the doubt, so a refusal after it is a first one again.
        let (result, _) = stream_against(
            &config,
            &request,
            vec![refused_with(REFUSED_CACHING_STATUS), answered()],
        );
        result.expect("the streamed request without the breakpoints answers");
        assert!(
            !refusals(model).caching,
            "a refusal after an answered stream completed the pair held before it"
        );
    }

    /// A probe that settled nothing must leave no trace, or one unrelated refusal costs the session
    /// its caching for good.
    #[test]
    fn a_probe_that_settled_nothing_is_not_remembered() {
        let model = "a-model-that-refused-for-another-reason";
        let config = config_for(model);
        let request = ChatRequest::new(model, vec![Message::user("hello")]);

        let (result, sent) = complete_against(
            &config,
            &request,
            vec![
                refused_with(REFUSED_CACHING_STATUS),
                refused_with(REFUSED_CACHING_STATUS),
            ],
        );
        assert!(result.is_err(), "a refusal that outlived the breakpoints");
        assert_eq!(sent.len(), 2);

        assert_eq!(refusals(model), Refusals::default());
    }

    /// What one model refuses says nothing about another, exactly as one profile's session says
    /// nothing about another's.
    #[test]
    fn one_model_refusing_says_nothing_about_another() {
        let model = "a-model-that-refuses-caching";
        let request = ChatRequest::new(model, vec![Message::user("hello")]);
        let (result, _) = complete_against(
            &config_for(model),
            &request,
            vec![refused_with(REFUSED_CACHING_STATUS), whole_reply()],
        );
        result.expect("the request without the breakpoints answers");

        // One refusal is not yet the record, so the model is asked again before it is held to it.
        let (result, _) = complete_against(
            &config_for(model),
            &request,
            vec![refused_with(REFUSED_CACHING_STATUS), whole_reply()],
        );
        result.expect("the request without the breakpoints answers");

        assert!(refusals("a-model-that-refuses-caching").caching);
        assert!(!refusals("a-model-that-was-never-asked").caching);
    }

    /// Whether a sent body carried a cache breakpoint anywhere.
    fn marked(body: &serde_json::Value) -> bool {
        body.to_string().contains("cachePoint")
    }

    /// The same 403 is what an expired credential, a throttled burst and a model without caching
    /// answer, and a request answered once the breakpoints were dropped does not say which it was.
    /// Recording the model as refusing them on that one answer left every later request of the
    /// process without them, at full price for the whole prefix, with nothing on the screen saying
    /// so. The regression it rejects is the record made on the first answered probe.
    #[test]
    fn one_refused_request_does_not_stop_later_requests_carrying_the_breakpoints() {
        let model = "a-model-refused-once-and-answered-after";
        let config = config_for(model);
        let request = ChatRequest::new(model, vec![Message::user("hello")]);

        let (result, sent) = complete_against(
            &config,
            &request,
            vec![refused_with(REFUSED_CACHING_STATUS), whole_reply()],
        );
        result.expect("the request without the breakpoints answers");
        assert!(marked(&sent[0]) && !marked(&sent[1]), "{sent:?}");
        assert!(!refusals(model).caching, "one answered probe was recorded");

        let (result, sent) = complete_against(&config, &request, vec![whole_reply()]);
        result.expect("the next request answers");
        assert_eq!(sent.len(), 1);
        assert!(
            marked(&sent[0]),
            "a later request of the process lost its breakpoints: {}",
            sent[0]
        );

        // The answered request cleared the doubt, so a refusal after it is a first one again.
        let (result, _) = complete_against(
            &config,
            &request,
            vec![refused_with(REFUSED_CACHING_STATUS), whole_reply()],
        );
        result.expect("the request without the breakpoints answers");
        assert!(
            !refusals(model).caching,
            "a refusal after an answered request completed the pair held before it"
        );
    }

    /// A model that refuses the breakpoints on a second request is the one that does not do
    /// caching, and from then on no request pays a refused attempt to find it out again. The
    /// regressions it rejects are a record that is never made, which sends every request twice, and
    /// a record that is made and not read back, which sends the breakpoints on every request.
    #[test]
    fn a_model_that_refuses_on_a_second_request_is_sent_no_breakpoints_after_it() {
        let model = "a-model-refused-on-two-requests";
        let config = config_for(model);
        let request = ChatRequest::new(model, vec![Message::user("hello")]);
        for _ in 0..2 {
            let (result, _) = complete_against(
                &config,
                &request,
                vec![refused_with(REFUSED_CACHING_STATUS), whole_reply()],
            );
            result.expect("the request without the breakpoints answers");
        }
        assert!(refusals(model).caching);

        let (result, sent) = complete_against(&config, &request, vec![whole_reply()]);
        result.expect("answers");
        assert_eq!(
            sent.len(),
            1,
            "a probe was spent on a model known to refuse"
        );
        assert!(!marked(&sent[0]), "{}", sent[0]);
    }

    /// Requests that were already running when a 403 was answered saw the same transient failure,
    /// so their refusals are one event and not two. Only a request that began after the first was
    /// recorded is a second one. The regression it rejects is counting every refusal, which a
    /// burst of delegate requests meets together.
    #[test]
    fn refusals_by_requests_that_began_together_count_once() {
        let model = "a-model-refused-by-a-burst";
        let found = Refusals {
            caching: true,
            ..Refusals::default()
        };
        let first = next_call();
        let second = next_call();
        remember(model, found, first);
        remember(model, found, second);
        assert!(
            !refusals(model).caching,
            "two requests begun before the first refusal was recorded were counted as two"
        );
        remember(model, found, next_call());
        assert!(refusals(model).caching);
    }

    /// Requests that began together count once through the client that makes them, which is where
    /// the number a refusal is recorded under is chosen. A request is held after the server has read
    /// it, so its call has begun; a second request begins, is refused and is answered, which holds
    /// the doubt; and the held one is then refused and answered, which is the same event and so
    /// records nothing. A request that begins after both is the second one.
    ///
    /// The regressions it rejects are a client that numbers a refusal when it is recorded rather
    /// than when its call began, which counts a burst as many, and one that never numbers it, which
    /// never records a model at all.
    #[test]
    fn requests_begun_together_are_one_refusal_when_made_through_the_client() {
        use bravebot_core::{
            capability::{Capability, CapabilitySet},
            event::RecordingSink,
            policy::{ReleasePlan, Routing},
        };
        use std::io::Write;
        let model = "a-model-refused-by-a-burst-of-clients";
        let config = config_for(model);
        let request = ChatRequest::new(model, vec![Message::user("hello")]);
        let refused_then_answered = || vec![refused_with(REFUSED_CACHING_STATUS), whole_reply()];

        // A server that holds its first response until released, once it has read the request.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let (arrived, began) = std::sync::mpsc::channel();
        let (release, released) = std::sync::mpsc::channel::<()>();
        std::thread::spawn(move || {
            for (number, response) in refused_then_answered().into_iter().enumerate() {
                let (mut stream, _) = listener.accept().unwrap();
                read_request(&mut stream);
                if number == 0 {
                    let _ = arrived.send(());
                    // A test that stopped before releasing drops the sender, which ends the wait.
                    let _ = released.recv_timeout(Duration::from_secs(30));
                }
                stream.write_all(&response).unwrap();
            }
        });
        let held = Request::post(format!("http://{address}/converse"), b"{}".to_vec());
        let first = std::thread::spawn(move || {
            let config = config_for(model);
            let request = ChatRequest::new(model, vec![Message::user("hello")]);
            let egress = Egress::new();
            let mut client = BedrockClient::new(&config, &egress);
            client.test_request = Some(held);
            let mut sink = RecordingSink::new();
            let mut routing = Routing::new();
            routing.insert_trusted("task", "test");
            let mut policy = Policy::begin(
                routing,
                ReleasePlan::new(),
                CapabilitySet::from_iter([Capability::WebFetch]),
                &mut sink,
            )
            .unwrap();
            client.complete(&mut policy, &request).is_ok()
        });
        began
            .recv_timeout(Duration::from_secs(20))
            .expect("the first request reached its server");

        let (result, _) = complete_against(&config, &request, refused_then_answered());
        result.expect("the request without the breakpoints answers");
        assert!(!refusals(model).caching, "one answered probe was recorded");

        release.send(()).unwrap();
        assert!(first.join().unwrap(), "the held request answered");
        assert!(
            !refusals(model).caching,
            "two requests that began together were recorded as two refusals"
        );

        let (result, _) = complete_against(&config, &request, refused_then_answered());
        result.expect("the request without the breakpoints answers");
        assert!(
            refusals(model).caching,
            "a request that began after the doubt did not complete the pair"
        );
    }

    /// A record of a refusal lapses, so a model that was refused for another reason is tried
    /// again, and a record is not kept past the time it is worth. The regression it rejects is a
    /// record that lasts as long as the process.
    #[test]
    fn a_record_of_refused_breakpoints_lapses() {
        let model = "a-model-whose-refusal-lapses";
        let found = Refusals {
            caching: true,
            ..Refusals::default()
        };
        remember(model, found, next_call());
        remember(model, found, next_call());
        let now = Instant::now();
        // Thirty minutes as the spec states them, not the constant that is meant to hold them: a
        // test written in terms of the constant passes for whatever the constant is changed to.
        let thirty_minutes = Duration::from_secs(30 * 60);
        assert!(refusals_at(model, now).caching);
        assert!(
            !refusals_at(model, now + thirty_minutes + Duration::from_secs(1)).caching,
            "the record outlived its time"
        );
        assert!(
            refusals_at(model, now + thirty_minutes - Duration::from_secs(1)).caching,
            "the record lapsed early"
        );
    }

    /// The first refusal of a model is not a record, and neither is one made so long before the
    /// second that the second is the only evidence. The regression it rejects is a count that is
    /// never reset.
    #[test]
    fn a_first_refusal_is_forgotten_with_the_record() {
        let model = "a-model-refused-long-ago";
        let found = Refusals {
            caching: true,
            ..Refusals::default()
        };
        remember(model, found, next_call());
        // As if the second came after the first had lapsed.
        remember_at(
            model,
            found,
            next_call(),
            Instant::now() + REFUSAL_LASTS + Duration::from_secs(1),
        );
        assert!(!refusals(model).caching);
    }

    /// What the thinking refusal of an earlier session adds leaves a caching record as it is,
    /// and is not itself counted as a refusal of the breakpoints.
    #[test]
    fn taking_the_thinking_refusal_from_an_earlier_session_counts_no_breakpoint_refusal() {
        let model = "a-model-that-refused-thinking-last-week";
        known_to_refuse_showing_thinking(model);
        known_to_refuse_showing_thinking(model);
        assert!(refusals(model).thinking_shown);
        assert!(!refusals(model).caching);
    }

    /// A refusal carrying one status, as the egress layer reports one.
    fn refusal(status: u16) -> BedrockError {
        BedrockError::Egress(EgressError::Status {
            url: "https://bedrock-runtime.us-west-2.amazonaws.com/model/x/converse".to_string(),
            status,
            retry_after: None,
            body: None,
        })
    }

    fn config() -> Bedrock {
        Bedrock::from_lookup(|name| {
            match name {
                env_var::USE_BEDROCK => Some("1"),
                env_var::AWS_REGION => Some("us-west-2"),
                env_var::BEDROCK_OPUS_MODEL => Some("opus-arn"),
                env_var::BEDROCK_HAIKU_MODEL => Some("haiku-arn"),
                _ => None,
            }
            .map(str::to_string)
        })
        .expect("configured")
    }

    /// BACKEND-77: with a Bedrock API key held, a request carries it as `authorization: Bearer` and
    /// no signature, and no credential is resolved, so no `aws` is started.
    ///
    /// The faults this rejects: the key sent beside a signature (an `x-amz-*` header), the key sent
    /// without the `Bearer` scheme, and credentials still resolved with a key held, which is an
    /// `aws` process and a sign-in wait. The client has no test request, so this is the path a
    /// request takes in production, and an `aws` it started would fail here as not installed or
    /// run for real.
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[test]
    fn a_held_bedrock_api_key_is_sent_as_a_bearer_token_and_resolves_no_credentials() {
        let config =
            config().with_bearer_token(Some(bravebot_config::Secret::new("a-bedrock-key")));
        let egress = Egress::new();
        let client = BedrockClient::new(&config, &egress);

        assert!(
            matches!(client.credentials_for_attempt(), Ok(None)),
            "credentials were resolved with a key held"
        );
        let http = client
            .build(
                &ChatRequest::new("opus-arn", vec![]),
                "opus-arn",
                true,
                None,
            )
            .expect("a request");
        let header = |name: &str| {
            http.headers
                .iter()
                .find(|(held, _)| held.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.as_str())
        };
        assert_eq!(header("authorization"), Some("Bearer a-bedrock-key"));
        assert_eq!(
            header("host"),
            Some("bedrock-runtime.us-west-2.amazonaws.com")
        );
        assert_eq!(header("content-type"), Some("application/json"));
        assert!(
            http.redirects_refused,
            "the key request may follow a redirect"
        );
        for (name, _) in &http.headers {
            assert!(
                !name.to_ascii_lowercase().starts_with("x-amz-"),
                "a signed request's header {name} was sent beside the key"
            );
        }
    }

    /// BACKEND-77: with no key held a request is signed as before: SigV4 authorization and the
    /// `x-amz-*` headers, and no bearer token. The fault this rejects is the bearer branch taken
    /// without a key.
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[test]
    fn with_no_bedrock_api_key_a_request_is_still_signed() {
        let config = config();
        assert!(config.bearer_token().is_none());
        let egress = Egress::new();
        let client = BedrockClient::new(&config, &egress);
        let credentials = credentials::Credentials {
            access_key_id: "AKIDEXAMPLE".to_string(),
            secret_access_key: bravebot_config::Secret::new("a-secret-key"),
            session_token: None,
            expires_at: None,
        };
        let http = client
            .build(
                &ChatRequest::new("opus-arn", vec![]),
                "opus-arn",
                false,
                Some(&credentials),
            )
            .expect("a request");
        let header = |name: &str| {
            http.headers
                .iter()
                .find(|(held, _)| held.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.as_str())
        };
        assert!(
            header("authorization").is_some_and(|value| value.starts_with("AWS4-HMAC-SHA256")),
            "{:?}",
            http.headers
        );
        assert!(header("x-amz-date").is_some());
    }

    /// BACKEND-78: a stated endpoint is the host a signed request goes to: the URL, the `host`
    /// header and the signed `host` are the stated authority, and the signature's scope still names
    /// the configured region and service. The regressions rejected: the regional host kept in the
    /// URL or the header, the signature made over the regional host, and the region taken from the
    /// endpoint.
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[test]
    fn a_stated_endpoint_is_the_host_a_signed_request_goes_to_and_the_signature_names_the_region() {
        let config = config().with_endpoint(Some("vpce.example.com:8443".to_string()));
        let credentials = credentials::Credentials {
            access_key_id: "AKIDEXAMPLE".to_string(),
            secret_access_key: bravebot_config::Secret::new("a-secret-key"),
            session_token: None,
            expires_at: None,
        };
        let build = |config: &Bedrock| {
            sign_request(
                config,
                &credentials,
                "opus-arn",
                false,
                b"{}".to_vec(),
                1_700_000_000,
            )
        };
        let http = build(&config);
        assert!(
            http.url.starts_with("https://vpce.example.com:8443/model/"),
            "{}",
            http.url
        );
        let header = |name: &str| {
            http.headers
                .iter()
                .find(|(held, _)| held.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.clone())
        };
        assert_eq!(header("host").as_deref(), Some("vpce.example.com:8443"));
        let authorization = header("authorization").expect("signed");
        assert!(
            authorization.contains("/us-west-2/bedrock/aws4_request"),
            "the scope did not name the region: {authorization}"
        );
        assert!(
            authorization.contains("SignedHeaders=host;"),
            "{authorization}"
        );

        // The signature covers the host, so the same request for the regional host signs differently.
        let regional = config.clone().with_endpoint(None);
        let regional_http = build(&regional);
        assert!(
            regional_http
                .url
                .starts_with("https://bedrock-runtime.us-west-2.amazonaws.com/"),
            "{}",
            regional_http.url
        );
        let regional_authorization = regional_http
            .headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("authorization"))
            .map(|(_, value)| value.clone())
            .expect("signed");
        assert!(
            regional_authorization.contains("/us-west-2/bedrock/aws4_request"),
            "{regional_authorization}"
        );
        assert_ne!(authorization, regional_authorization);
    }

    /// BACKEND-78: a Bedrock API key is sent to the stated host as it is to the regional one, as a
    /// bearer token and with no signature. The regression rejected: the key sent to the regional
    /// host while the entry states another, or the host header left at the regional one.
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[test]
    fn a_bedrock_api_key_goes_to_the_stated_host() {
        let config = config()
            .with_endpoint(Some("proxy.example.com".to_string()))
            .with_bearer_token(Some(bravebot_config::Secret::new("a-bedrock-key")));
        let egress = Egress::new();
        let client = BedrockClient::new(&config, &egress);
        let http = client
            .build(
                &ChatRequest::new("opus-arn", vec![]),
                "opus-arn",
                false,
                None,
            )
            .expect("a request");
        assert!(
            http.url.starts_with("https://proxy.example.com/model/"),
            "{}",
            http.url
        );
        let host = http
            .headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("host"))
            .map(|(_, value)| value.as_str());
        assert_eq!(host, Some("proxy.example.com"));
        let authorization = http
            .headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("authorization"))
            .map(|(_, value)| value.as_str());
        assert_eq!(authorization, Some("Bearer a-bedrock-key"));
    }

    /// A credential the CLI produced happily can still be refused here: it caches the role
    /// credentials it derived, so an expired session keeps answering locally with something AWS has
    /// stopped accepting. The bare status said nothing about the remedy, which is a sign-in.
    #[test]
    fn a_refused_credential_says_so_rather_than_reporting_a_status() {
        for status in [401, 403] {
            let error = BedrockError::Egress(EgressError::Status {
                url: "https://bedrock-runtime.us-west-2.amazonaws.com/model/x/converse".to_string(),
                status,
                retry_after: None,
                body: None,
            });
            assert!(error.is_credential_refused(), "{status} was not recognised");
            let said = error.to_string();
            assert!(said.contains("AWS"), "{said}");
            assert!(said.contains("sign in"), "{said}");
            assert!(!said.contains(&status.to_string()), "{said}");
        }
        let key_refused = BedrockError::KeyRefused(EgressError::Status {
            url: "https://bedrock-runtime.us-west-2.amazonaws.com/model/x/converse".to_string(),
            status: 403,
            retry_after: None,
            body: None,
        });
        assert!(key_refused.is_credential_refused());
        assert!(!key_refused.to_string().contains("sign in"));
    }

    /// BACKEND-77: a 401 on a request sent with a held API key is a refused key, whose message has
    /// no sign-in advice, and the same status with no key held is the refused signature it was.
    #[test]
    fn a_refused_request_with_a_held_key_is_a_refused_key() {
        for (key, refused_key) in [(true, true), (false, false)] {
            let mut config = config_for("opus-arn");
            if key {
                config = config.with_bearer_token(Some(bravebot_config::Secret::new("a-key")));
            }
            let egress = Egress::new();
            let (http, _received) = refused_requests(vec![401]);
            let mut client = BedrockClient::new(&config, &egress);
            client.test_request = Some(http);
            let mut sink = bravebot_core::event::RecordingSink::new();
            let mut routing = bravebot_core::policy::Routing::new();
            routing.insert_trusted("task", "test");
            let mut policy = Policy::begin(
                routing,
                bravebot_core::policy::ReleasePlan::new(),
                bravebot_core::capability::CapabilitySet::from_iter([
                    bravebot_core::capability::Capability::WebFetch,
                ]),
                &mut sink,
            )
            .unwrap();
            let request = ChatRequest::new("opus-arn", vec![Message::user("hello")]);
            let error = client.complete(&mut policy, &request).unwrap_err();
            assert!(error.is_credential_refused(), "{error}");
            assert_eq!(
                matches!(error, BedrockError::KeyRefused(_)),
                refused_key,
                "{error:?}"
            );
        }
    }

    /// Every other failure keeps its own account of itself. Reported as a refused credential, a
    /// server that was merely unwell would send somebody to sign in for nothing.
    #[test]
    fn another_failing_status_is_not_read_as_a_refused_credential() {
        for status in [400, 404, 429, 500, 503] {
            let error = BedrockError::Egress(EgressError::Status {
                url: "https://bedrock-runtime.us-west-2.amazonaws.com/model/x/invoke".to_string(),
                status,
                retry_after: None,
                body: None,
            });
            assert!(
                !error.is_credential_refused(),
                "{status} was read as a refusal"
            );
            assert!(error.to_string().contains(&status.to_string()));
        }
    }

    /// The signature covers the path as sent. Signing a different one is a rejected request.
    #[test]
    fn the_signed_path_is_the_one_the_request_asks_for() {
        assert_eq!(
            path_of("https://host.invalid/model/abc/converse"),
            "/model/abc/converse"
        );
        assert_eq!(path_of("https://host.invalid/"), "/");
        assert_eq!(path_of("https://host.invalid"), "/");
    }

    /// A remembered choice outlives the settings that made it reachable. Bedrock rejects an unknown
    /// model rather than substituting one, so a stale name must fall back here instead of failing at
    /// the far end.
    #[test]
    fn a_model_that_is_no_longer_configured_falls_back_to_the_default() {
        let config = config();
        let egress = Egress::new();
        let client = BedrockClient::new(&config, &egress);

        let stale = ChatRequest::new("a-model-that-was-removed", vec![]);
        assert_eq!(client.model_for(&stale).expect("a model"), "opus-arn");

        let known = ChatRequest::new("haiku-arn", vec![]);
        assert_eq!(client.model_for(&known).expect("a model"), "haiku-arn");
    }

    /// A configuration naming no model has nothing to send to, and saying so beats inventing an ARN.
    #[test]
    fn no_configured_model_is_an_error_that_says_what_to_set() {
        let config = Bedrock::from_lookup(|name| {
            match name {
                env_var::USE_BEDROCK => Some("1"),
                env_var::AWS_REGION => Some("us-west-2"),
                _ => None,
            }
            .map(str::to_string)
        })
        .expect("configured");
        let egress = Egress::new();
        let client = BedrockClient::new(&config, &egress);

        let error = client
            .model_for(&ChatRequest::new("anything", vec![]))
            .expect_err("no model configured");
        assert!(matches!(error, BedrockError::NoModel));
        assert!(error.to_string().contains("ANTHROPIC_DEFAULT_OPUS_MODEL"));
    }

    /// The tally of pieces is a count of what arrived, but a figure held at the largest number is
    /// still added to without a panic in a debug build or a wrap to a small figure in a release one.
    #[test]
    fn live_output_figure_at_the_largest_number_saturates() {
        let mut reply = Reply::default();
        reply.usage.completion_tokens = u64::MAX;
        reply.argument_pieces = u64::MAX;
        assert_eq!(reply.output_so_far(), u64::MAX);

        reply.absorb(StreamEvent::ContentBlockDelta {
            index: 0,
            delta: protocol::Delta::Text { text: "a".into() },
        });
        assert_eq!(reply.usage.completion_tokens, u64::MAX);

        reply
            .calls
            .push((1, "id".into(), "tool".into(), String::new()));
        reply.absorb(StreamEvent::ContentBlockDelta {
            index: 1,
            delta: protocol::Delta::ToolUse {
                tool_use: protocol::ToolUseDelta { input: "{".into() },
            },
        });
        assert_eq!(reply.argument_pieces, u64::MAX);
        assert_eq!(reply.output_so_far(), u64::MAX);
    }

    /// The reply is assembled from the events of one stream, and text arriving in pieces is one
    /// answer.
    #[test]
    fn streamed_text_is_assembled_in_order() {
        let mut reply = Reply::default();
        for piece in ["Hello ", "world"] {
            reply.absorb(StreamEvent::ContentBlockDelta {
                index: 0,
                delta: protocol::Delta::Text { text: piece.into() },
            });
        }
        assert_eq!(reply.text, "Hello world");
    }

    /// A stream that writes text, makes a call or thinks, and writes text again is one reply whose
    /// pieces of text are on separate paragraphs, and two pieces of one block are one sentence.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn streamed_text_either_side_of_a_call_or_thinking_is_two_paragraphs() {
        let mut reply = Reply::default();
        for (name, payload) in [
            (
                "contentBlockDelta",
                br#"{"contentBlockIndex":0,"delta":{"text":"I will "}}"#.as_slice(),
            ),
            (
                "contentBlockDelta",
                br#"{"contentBlockIndex":0,"delta":{"text":"check the tests."}}"#,
            ),
            (
                "contentBlockStart",
                br#"{"contentBlockIndex":1,"start":{"toolUse":{"toolUseId":"t1","name":"run"}}}"#,
            ),
            (
                "contentBlockDelta",
                br#"{"contentBlockIndex":2,"delta":{"text":"The fix is signed."}}"#,
            ),
            (
                "contentBlockDelta",
                br#"{"contentBlockIndex":3,"delta":{"reasoningContent":{"text":"hmm"}}}"#,
            ),
            (
                "contentBlockDelta",
                br#"{"contentBlockIndex":4,"delta":{"text":"Done."}}"#,
            ),
        ] {
            reply.absorb(protocol::stream_event(name, payload).expect("decodes"));
        }
        assert_eq!(
            reply.text,
            "I will check the tests.\n\nThe fix is signed.\n\nDone."
        );
    }

    /// A stream asks for the model's thinking as it happens, and what arrives keeps the connection
    /// from going quiet and does nothing else. Read as words, it is handed on as something the
    /// model said; read as a block this cannot make sense of, every reply that thought fails.
    #[test]
    fn thinking_that_arrives_stays_out_of_the_reply() {
        let mut reply = Reply::default();
        for payload in [
            br#"{"contentBlockIndex":0,"delta":{"reasoningContent":{"text":"The user wants"}}}"#
                .as_slice(),
            br#"{"contentBlockIndex":0,"delta":{"reasoningContent":{"signature":"c2ln"}}}"#,
            br#"{"contentBlockIndex":1,"delta":{"text":"done"}}"#,
        ] {
            reply.absorb(protocol::stream_event("contentBlockDelta", payload).expect("decodes"));
        }
        assert_eq!(reply.text, "done");
        assert!(
            !reply.unreadable_content,
            "a reply that thought was unreadable"
        );
    }

    /// Tool arguments arrive as JSON in pieces. Parsed before they are whole they are a syntax error,
    /// so they have to be concatenated first.
    #[test]
    fn streamed_tool_arguments_are_concatenated_before_use() {
        let mut reply = Reply::default();
        reply.absorb(StreamEvent::ContentBlockStart {
            index: 1,
            start: opening("call-1", "read_file"),
        });
        for piece in [r#"{"path""#, r#":"src/"#, r#"lib.rs"}"#] {
            reply.absorb(StreamEvent::ContentBlockDelta {
                index: 1,
                delta: arguments(piece),
            });
        }

        let calls = reply.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].id.as_deref(), Some("call-1"));
        assert_eq!(
            calls[0].function.arguments.as_deref(),
            Some(r#"{"path":"src/lib.rs"}"#)
        );
    }

    /// Two calls in one reply have their pieces interleaved by block index, and mixing them produces
    /// two calls with corrupt arguments.
    #[test]
    fn interleaved_arguments_stay_with_their_own_call() {
        let mut reply = Reply::default();
        for (index, id) in [(0usize, "first"), (1usize, "second")] {
            reply.absorb(StreamEvent::ContentBlockStart {
                index,
                start: opening(id, "read_file"),
            });
        }
        for (index, piece) in [
            (0usize, r#"{"a""#),
            (1usize, r#"{"b""#),
            (0usize, r#":1}"#),
            (1usize, r#":2}"#),
        ] {
            reply.absorb(StreamEvent::ContentBlockDelta {
                index,
                delta: arguments(piece),
            });
        }

        let calls = reply.calls();
        assert_eq!(calls[0].function.arguments.as_deref(), Some(r#"{"a":1}"#));
        assert_eq!(calls[1].function.arguments.as_deref(), Some(r#"{"b":2}"#));
    }

    /// A call with no arguments is `{}`, not an empty string: the turn loop parses this field, and
    /// an empty string is not JSON.
    #[test]
    fn a_call_with_no_arguments_is_an_empty_object() {
        let mut reply = Reply::default();
        reply.absorb(StreamEvent::ContentBlockStart {
            index: 0,
            start: opening("call-1", "list"),
        });
        assert_eq!(reply.calls()[0].function.arguments.as_deref(), Some("{}"));
    }

    /// Both halves of the count arrive in the one event at the end of the stream, and a reply that
    /// kept only one of them reports half of what the turn cost. The cached tokens belong to the
    /// prompt they were sent as, whoever ended up reading them.
    #[test]
    fn both_halves_of_the_cost_survive_the_stream() {
        let mut reply = Reply::default();
        reply.absorb(StreamEvent::MessageStop {
            stop_reason: Some("end_turn".into()),
        });
        reply.absorb(StreamEvent::Metadata {
            usage: Some(protocol::BedrockUsage {
                input_tokens: 100,
                output_tokens: 42,
                cache_read_input_tokens: Some(800),
                cache_write_input_tokens: Some(100),
                cache_details: None,
            }),
        });

        assert_eq!(reply.usage.prompt_tokens, 1_000);
        assert_eq!(reply.usage.completion_tokens, 42);
        assert_eq!(reply.usage.total(), 1_042);
        assert!(reply.counted, "the service reported its own figure");
        // The split as well as the sum. A streamed reply is the ordinary path here, so a total that
        // survives the stream without it would leave the common case unable to say what it cost.
        assert_eq!(reply.usage.cached.read_tokens, 800);
        assert_eq!(reply.usage.cached.written_tokens, 100);
    }

    /// The wire states the write split by lifetime, and a reader that drops the split prices the
    /// whole write at the five-minute rate on the one route that asks for an hour by default. The
    /// share has to arrive with the totals: it is the part of the write, not a figure beside it.
    #[test]
    fn the_lifetime_split_of_a_streamed_write_reaches_the_completed_bill()
    -> Result<(), Box<dyn std::error::Error>> {
        use bravebot_core::{
            capability::{Capability, CapabilitySet},
            event::RecordingSink,
            policy::{ReleasePlan, Routing},
        };
        let mut body =
            eventstream::tests::frame("contentBlockDelta", br#"{"delta":{"text":"reply"}}"#);
        body.extend(eventstream::tests::frame(
            "messageStop",
            br#"{"stopReason":"end_turn"}"#,
        ));
        body.extend(eventstream::tests::frame(
            "metadata",
            br#"{"usage":{"inputTokens":100,"outputTokens":7,"cacheReadInputTokens":60,"cacheWriteInputTokens":100,"cacheDetails":[{"inputTokens":30,"ttl":"1h"},{"inputTokens":70,"ttl":"5m"}]}}"#,
        ));
        let mut response = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        )
        .into_bytes();
        response.extend(body);
        let (http, received) = scripted_responses(vec![response]);
        let config = config();
        let egress = Egress::new();
        let mut client = BedrockClient::new(&config, &egress);
        client.test_request = Some(http);
        let mut sink = RecordingSink::new();
        let mut routing = Routing::new();
        routing.insert_trusted("task", "test");
        let mut policy = Policy::begin(
            routing,
            ReleasePlan::new(),
            CapabilitySet::from_iter([Capability::WebFetch]),
            &mut sink,
        )
        .unwrap();
        let request = ChatRequest::new("opus-arn", vec![]);
        client.complete_streaming(&mut policy, &request, |_| {})?;

        let usage = client.completed_usage().ok_or("a completed bill")?;
        assert_eq!(usage.cached.written_tokens, 100);
        assert_eq!(usage.cached.read_tokens, 60);
        assert_eq!(
            usage.cached.written_1h_tokens, 30,
            "the one-hour share the reply stated did not reach the bill"
        );
        received.recv_timeout(Duration::from_secs(2)).unwrap();
        Ok(())
    }

    /// Until the service reports a figure, a count of what arrived is shown so a reply in flight
    /// does not read as costing nothing.
    #[test]
    fn an_estimate_stands_in_until_the_service_reports_a_count() {
        let mut reply = Reply::default();
        for _ in 0..3 {
            reply.absorb(StreamEvent::ContentBlockDelta {
                index: 0,
                delta: protocol::Delta::Text { text: "x".into() },
            });
        }
        assert_eq!(reply.usage.completion_tokens, 3);
        assert!(!reply.counted, "not the service's own figure");

        reply.absorb(StreamEvent::Metadata {
            usage: Some(protocol::BedrockUsage {
                input_tokens: 0,
                output_tokens: 99,
                cache_read_input_tokens: Some(0),
                cache_write_input_tokens: Some(0),
                cache_details: None,
            }),
        });
        assert_eq!(reply.usage.completion_tokens, 99);
        assert!(reply.counted);
    }

    /// A long file is written as a tool argument, so a tally of text alone stands still for the
    /// whole of it. The service's own figure still replaces the tally, pieces of argument included.
    #[test]
    fn an_argument_is_tallied_as_it_arrives_and_its_call_named_from_the_start() {
        let mut reply = Reply::default();
        assert_eq!(reply.calling(), None);
        reply.absorb(StreamEvent::ContentBlockStart {
            index: 1,
            start: opening("call-1", "write_file"),
        });
        assert_eq!(reply.calling(), Some("write_file"));
        assert_eq!(reply.output_so_far(), 0, "a name counted as output");
        for n in 1..=3 {
            reply.absorb(StreamEvent::ContentBlockDelta {
                index: 1,
                delta: arguments("x"),
            });
            assert_eq!(
                reply.output_so_far(),
                n,
                "a piece of argument went uncounted"
            );
        }
        assert_eq!(
            reply.usage.completion_tokens, 0,
            "the live tally was charged"
        );

        reply.absorb(StreamEvent::Metadata {
            usage: Some(protocol::BedrockUsage {
                input_tokens: 0,
                output_tokens: 99,
                cache_read_input_tokens: Some(0),
                cache_write_input_tokens: Some(0),
                cache_details: None,
            }),
        });
        reply.absorb(StreamEvent::ContentBlockDelta {
            index: 1,
            delta: arguments("x"),
        });
        assert_eq!(
            reply.output_so_far(),
            99,
            "a tally added to the service's figure"
        );
        assert_eq!(reply.usage.completion_tokens, 99);
    }

    /// A stream that never said it finished is a reply that was cut off, and returning it as whole
    /// loses whatever the model was in the middle of writing.
    #[test]
    fn a_reply_is_only_finished_when_the_service_says_so() {
        let mut reply = Reply::default();
        reply.absorb(StreamEvent::ContentBlockDelta {
            index: 0,
            delta: protocol::Delta::Text {
                text: "partial".into(),
            },
        });
        assert!(!reply.ended);

        reply.absorb(StreamEvent::MessageStop {
            stop_reason: Some("end_turn".into()),
        });
        assert!(reply.ended);
    }

    /// Hitting the ceiling is not a transport failure: sending the same request again produces the
    /// same truncation, so it must not be retried and must say what happened.
    ///
    /// What it says has to include the ceiling. "Ask for less in one turn" asks somebody to guess
    /// a budget nothing shows them, so the figure and the name of the setting that raises it are
    /// the whole difference between a report and an instruction.
    #[test]
    fn reaching_the_token_ceiling_is_not_retried() {
        let error = BedrockError::TooLong(CutOff {
            ceiling: 8_192,
            call: None,
            thought: false,
        });
        assert!(!worth_another_attempt(ATTEMPTS, 1, &error));
        let said = error.to_string();
        assert!(said.contains("output limit"), "{said}");
        assert!(said.contains("8192"), "the ceiling is not named: {said}");
        assert!(
            said.contains(bravebot_config::env_var::OUTPUT_BUDGET),
            "the setting that raises it is not named: {said}"
        );
    }

    /// The sentence for a reply the ceiling stopped is the one the aichat client uses, in each of
    /// its four forms. Two copies of it would drift, and a person reads the same failure from
    /// whichever backend they use.
    #[test]
    fn a_reply_the_ceiling_stopped_is_described_as_the_aichat_client_describes_it() {
        let call = |tool: Option<&str>| {
            Some(OpenCall {
                tool: tool.map(str::to_string),
                arguments: 10,
            })
        };
        for (call, thought) in [
            (call(Some("write_file")), true),
            (call(None), false),
            (None, true),
            (None, false),
        ] {
            let cut_off = CutOff {
                ceiling: 32_000,
                call,
                thought,
            };
            assert_eq!(
                BedrockError::TooLong(cut_off.clone()).to_string(),
                bravebot_aichat::ChatError::TooLong(cut_off).to_string()
            );
        }
    }

    /// Prompt caching is not something every model this backend can reach offers, and an
    /// inference-profile ARN does not say which model is behind it. A model that refuses the
    /// breakpoints refuses the whole request, so without asking again without them, every request
    /// to such a model fails and the tier is unusable.
    ///
    /// The status is the one measured against a Bedrock-hosted OpenAI model, which answers 403 with
    /// a message about prompt caching rather than the validation status a rejected parameter gets.
    #[test]
    fn a_request_refused_on_its_contents_is_asked_again_without_the_breakpoints() {
        let config = config();
        let egress = Egress::new();
        let client = BedrockClient::new(&config, &egress);

        let refused = refusal(403);
        let bare = ChatRequest::new("opus-arn", vec![]);
        assert!(client.refused(&bare, Concession::Breakpoints, &refused));

        // Once only. The answer is remembered, so a second refusal is the caller's rather than a
        // request sent for a third time carrying nothing new.
        let model = "a-model-that-refuses-the-breakpoints-once";
        let request = ChatRequest::new(model, vec![Message::user("hello")]);
        let (result, sent) = complete_against(
            &config_for(model),
            &request,
            vec![
                refused_with(REFUSED_CACHING_STATUS),
                refused_with(REFUSED_CACHING_STATUS),
                whole_reply(),
            ],
        );
        assert!(result.is_err(), "the third request was sent");
        assert_eq!(sent.len(), 2);
        assert!(
            marked(&sent[0]) && !marked(&sent[1]),
            "the first request carried the breakpoints and the one asked again carried none: {sent:?}"
        );
        assert_eq!(refusals(model), Refusals::default(), "the probe failed too");
    }

    /// The level names a field the model's own provider defines, so a model from another provider
    /// refuses the request on the field name. Measured: a Bedrock-hosted OpenAI model answers 400
    /// `Unknown parameter: 'output_config'`, and answers the same to the OpenAI spelling, so the
    /// level is not this model's to read under any name and the only fix is to stop sending it.
    #[test]
    fn a_request_refused_on_a_parameter_is_asked_again_without_the_effort_level() {
        let model = "a-model-that-refuses-the-level-once";
        let request =
            ChatRequest::new(model, vec![Message::user("hello")]).with_effort(Some(Effort::High));
        let (result, sent) = complete_against(
            &config_for(model),
            &request,
            vec![refused_with(400), whole_reply()],
        );
        result.expect("the request without the level answers");
        assert_eq!(sent.len(), 2);
        assert!(!sent[0]["additionalModelRequestFields"].is_null());
        assert!(
            sent[1]["additionalModelRequestFields"]["output_config"].is_null(),
            "the level was sent again: {}",
            sent[1]
        );

        // Once only: the level, the assumed ceiling and then the breakpoints are given up, each by
        // one request, and the refusal after the last has nothing left to give up, so it is the
        // caller's and no further request is sent.
        let model = "a-model-that-refuses-the-level-twice";
        let request =
            ChatRequest::new(model, vec![Message::user("hello")]).with_effort(Some(Effort::High));
        let (result, sent) = complete_against(
            &config_for(model),
            &request,
            vec![
                refused_with(400),
                refused_with(400),
                refused_with(400),
                refused_with(400),
                whole_reply(),
            ],
        );
        assert!(result.is_err());
        assert_eq!(sent.len(), 4, "a concession was offered twice");
        assert!(marked(&sent[2]) && !marked(&sent[3]), "{sent:?}");
        assert_eq!(refusals(model), Refusals::default());
    }

    /// BACKEND-82: an entry that states a tier has every request carry it as `serviceTier`, whole
    /// or streamed, and an entry that states none sends no such member. The regressions rejected:
    /// the tier sent on one path only, and a member sent where none was stated.
    #[test]
    fn a_stated_service_tier_rides_on_a_whole_and_a_streamed_request() {
        use bravebot_config::bedrock::ServiceTier;
        let model = "a-model-asked-for-a-flex-tier";
        let request = ChatRequest::new(model, vec![Message::user("hello")]);
        let flex = || config_for(model).with_service_tier(Some(ServiceTier::Flex));

        let (result, sent) = complete_against(&flex(), &request, vec![whole_reply()]);
        result.unwrap();
        assert_eq!(sent[0]["serviceTier"], json!({"type": "flex"}));

        let (result, sent) = stream_against(&flex(), &request, vec![answered()]);
        result.unwrap();
        assert_eq!(sent[0]["serviceTier"], json!({"type": "flex"}));

        let model = "a-model-asked-for-no-tier";
        let request = ChatRequest::new(model, vec![Message::user("hello")]);
        let (result, sent) = complete_against(&config_for(model), &request, vec![whole_reply()]);
        result.unwrap();
        assert!(sent[0].get("serviceTier").is_none(), "{}", sent[0]);
        let (result, sent) = stream_against(&config_for(model), &request, vec![answered()]);
        result.unwrap();
        assert!(sent[0].get("serviceTier").is_none(), "{}", sent[0]);
    }

    /// BACKEND-82: a request refused with a 400 is sent again once without the tier, and nothing
    /// else is given up with it. The call reports the tier as the one thing it left out, and the
    /// refusal is kept for this process: a later call to the model does not send the tier, and is
    /// not refused again. The regressions rejected: the tier sent again, the tier given up twice,
    /// the effort level given up with it, the refusal not remembered, and the refusal not
    /// reported.
    #[test]
    fn a_refused_service_tier_is_sent_again_once_without_it_and_remembered_for_the_process() {
        use bravebot_config::bedrock::ServiceTier;
        use bravebot_core::{
            capability::{Capability, CapabilitySet},
            event::RecordingSink,
            policy::{ReleasePlan, Routing},
        };
        let model = "a-model-that-refuses-the-tier";
        let request =
            ChatRequest::new(model, vec![Message::user("hello")]).with_effort(Some(Effort::High));
        let config = config_for(model).with_service_tier(Some(ServiceTier::Priority));
        let egress = Egress::new();
        let call = |responses: Vec<Vec<u8>>| {
            let (http, received) = scripted_responses(responses);
            let mut client = BedrockClient::new(&config, &egress);
            client.test_request = Some(http);
            let mut sink = RecordingSink::new();
            let mut routing = Routing::new();
            routing.insert_trusted("task", "test");
            let mut policy = Policy::begin(
                routing,
                ReleasePlan::new(),
                CapabilitySet::from_iter([Capability::WebFetch]),
                &mut sink,
            )
            .unwrap();
            let result = client.complete(&mut policy, &request);
            let sent = (0..client.attempts())
                .map(|_| {
                    serde_json::from_slice::<serde_json::Value>(
                        &received.recv_timeout(Duration::from_secs(2)).unwrap(),
                    )
                    .unwrap()
                })
                .collect::<Vec<_>>();
            (result, sent, client.conceded())
        };

        let (result, sent, conceded) = call(vec![refused_with(400), whole_reply()]);
        result.unwrap();
        assert_eq!(sent.len(), 2, "one request more, and no more");
        assert_eq!(sent[0]["serviceTier"], json!({"type": "priority"}));
        assert!(sent[1].get("serviceTier").is_none(), "{}", sent[1]);
        assert!(
            !sent[1]["additionalModelRequestFields"]["output_config"].is_null(),
            "the level was given up with the tier: {}",
            sent[1]
        );
        assert_eq!(
            conceded.in_order().collect::<Vec<_>>(),
            vec![Concession::ServiceTier],
            "the refusal is reported once"
        );
        assert_eq!(
            refusals(model),
            Refusals {
                service_tier: true,
                ..Refusals::default()
            }
        );

        let (result, sent, conceded) = call(vec![whole_reply()]);
        result.unwrap();
        assert_eq!(sent.len(), 1, "the refused tier was sent again");
        assert!(sent[0].get("serviceTier").is_none(), "{}", sent[0]);
        assert!(
            conceded.is_empty(),
            "a refusal was reported that did not happen"
        );
    }

    /// BACKEND-82: the same refusal on a streamed request, and an entry that states no tier has a
    /// refusal give up something else, so the record of a refused tier is never made for it.
    #[test]
    fn a_streamed_request_gives_up_the_service_tier_first_and_an_entry_without_one_never_does() {
        use bravebot_config::bedrock::ServiceTier;
        let model = "a-model-that-refuses-the-tier-on-a-stream";
        let request = writing_a_file(model);
        let (result, sent) = stream_against(
            &config_for(model).with_service_tier(Some(ServiceTier::Flex)),
            &request,
            vec![refused_with(400), answered()],
        );
        result.unwrap();
        assert_eq!(sent.len(), 2);
        assert!(sent[0].get("serviceTier").is_some());
        assert!(sent[1].get("serviceTier").is_none(), "{}", sent[1]);
        assert_eq!(
            sent.iter().map(carried).collect::<Vec<_>>(),
            [(true, false, true), (true, false, true)],
            "nothing but the tier was given up"
        );
        assert!(refusals(model).service_tier);

        let model = "a-model-refusing-with-no-tier-asked";
        let (result, sent) = stream_against(
            &config_for(model),
            &writing_a_file(model),
            vec![refused_with(400), answered()],
        );
        result.unwrap();
        assert_eq!(sent.len(), 2);
        assert!(
            !refusals(model).service_tier,
            "a tier nobody asked for was recorded as refused"
        );
    }

    /// BACKEND-82: a model that takes the tier and refuses the level is sent the level-less request
    /// with the tier, and only the level is recorded as refused. The first 400 gives the tier up,
    /// the second shows it was not the cause, so the tier goes back and the level goes. The
    /// regressions rejected: the tier left off the request that was answered, the tier recorded as
    /// refused, the tier reported among the fields left out, and the level not given up.
    #[test]
    fn a_model_that_takes_the_tier_and_refuses_the_level_keeps_the_tier() {
        use bravebot_config::bedrock::ServiceTier;
        let model = "a-model-that-takes-the-tier-and-refuses-the-level";
        let request =
            ChatRequest::new(model, vec![Message::user("hello")]).with_effort(Some(Effort::High));
        let config = config_for(model).with_service_tier(Some(ServiceTier::Priority));
        let (result, sent) = complete_against(
            &config,
            &request,
            vec![refused_with(400), refused_with(400), whole_reply()],
        );
        result.unwrap();
        let tiers = sent
            .iter()
            .map(|body| body.get("serviceTier").is_some())
            .collect::<Vec<_>>();
        assert_eq!(tiers, [true, false, true], "{sent:?}");
        let levels = sent
            .iter()
            .map(|body| !body["additionalModelRequestFields"]["output_config"].is_null())
            .collect::<Vec<_>>();
        assert_eq!(levels, [true, true, false], "{sent:?}");
        assert_eq!(
            refusals(model),
            Refusals {
                effort: true,
                ..Refusals::default()
            },
            "the tier was recorded as refused, or the level was not"
        );
    }

    /// BACKEND-82: a request that asks for a tier and fails with a status that is not a refusal of
    /// its contents is sent once, and the tier is not recorded as refused.
    #[test]
    fn a_missing_model_is_sent_once_and_the_tier_is_not_recorded_as_refused() {
        use bravebot_config::bedrock::ServiceTier;
        let model = "a-model-that-is-not-there-asked-for-a-tier";
        let request = ChatRequest::new(model, vec![Message::user("hello")]);
        let config = config_for(model).with_service_tier(Some(ServiceTier::Flex));
        let (result, sent) = complete_against(&config, &request, vec![refused_with(404)]);
        assert!(result.is_err());
        assert_eq!(sent.len(), 1, "a 404 is not a refusal of the tier");
        assert!(sent[0].get("serviceTier").is_some());
        assert!(!refusals(model).service_tier);
    }

    /// The client reports the fields a call left out, which is what the interface says beside
    /// the failure line of a refused request ([BACKEND-37](../../../docs/specs/backends.md#BACKEND-37)).
    /// It is the client's own record of the call, so a call that was answered the first time
    /// reports nothing and a call that gave the level up reports exactly the level.
    #[test]
    fn the_client_reports_the_fields_the_last_call_gave_up() {
        use bravebot_core::{
            capability::{Capability, CapabilitySet},
            event::RecordingSink,
            policy::{ReleasePlan, Routing},
        };
        let call = |model: &str, responses: Vec<Vec<u8>>| {
            let request = ChatRequest::new(model, vec![Message::user("hello")])
                .with_effort(Some(Effort::High));
            let (http, _received) = scripted_responses(responses);
            let config = config_for(Box::leak(model.to_string().into_boxed_str()));
            let egress = Egress::new();
            let mut client = BedrockClient::new(&config, &egress);
            client.test_request = Some(http);
            let mut sink = RecordingSink::new();
            let mut routing = Routing::new();
            routing.insert_trusted("task", "test");
            let mut policy = Policy::begin(
                routing,
                ReleasePlan::new(),
                CapabilitySet::from_iter([Capability::WebFetch]),
                &mut sink,
            )
            .unwrap();
            let result = client.complete(&mut policy, &request);
            (result, client.conceded())
        };

        let (result, conceded) = call(
            "a-model-whose-call-gave-up-the-level",
            vec![refused_with(400), whole_reply()],
        );
        result.expect("the request without the level answers");
        assert_eq!(
            conceded.in_order().collect::<Vec<_>>(),
            vec![Concession::Effort]
        );

        let (result, conceded) = call("a-model-answered-first-time", vec![whole_reply()]);
        result.expect("the first request answers");
        assert!(conceded.is_empty(), "nothing was refused");

        // A second refusal of the same kind gives up the next field in the order, the assumed
        // ceiling, and the client reports both in the order they were given up.
        let (result, conceded) = call(
            "a-model-whose-call-gave-up-the-level-and-the-ceiling",
            vec![refused_with(400), refused_with(400), whole_reply()],
        );
        result.expect("the request without the level and the ceiling answers");
        assert_eq!(
            conceded.in_order().collect::<Vec<_>>(),
            vec![Concession::Effort, Concession::Ceiling]
        );
    }

    /// The record an interface reads to say a level is not in force: a model that refused the level
    /// once and answered without it is remembered as refusing the level and nothing else, and the
    /// refusal is no other model's.
    ///
    /// The fault this rejects: giving the level up for the request and not remembering it, which
    /// leaves the interface reporting a level as in force that no later request carries.
    #[test]
    fn a_model_that_refused_the_level_once_is_remembered_as_refusing_it() {
        let model = "a-model-remembered-as-refusing-the-level";
        let request =
            ChatRequest::new(model, vec![Message::user("hello")]).with_effort(Some(Effort::High));
        assert!(!refusals(model).effort, "nothing refused it yet");

        let (result, sent) = complete_against(
            &config_for(model),
            &request,
            vec![refused_with(400), whole_reply()],
        );

        result.expect("the request without the level answers");
        assert_eq!(sent.len(), 2);
        assert_eq!(
            refusals(model),
            Refusals {
                effort: true,
                ..Refusals::default()
            }
        );
        assert!(!refusals("a-model-never-asked-about-the-level").effort);
    }

    /// A 403 is what an expired credential, a throttled burst and a model without caching answer,
    /// and only the cache fields are given up for it: a model without caching must not cost the
    /// session the level it was asked for. A 400 could be about any field, the cache fields
    /// included, since a model can refuse a cache field with the validation status. A request with
    /// no breakpoint left has none for a 400 to be about.
    #[test]
    fn each_refusal_gives_up_only_its_own_part_of_the_request() {
        let config = config();
        let egress = Egress::new();
        let mut client = BedrockClient::new(&config, &egress);
        let request = writing_a_file("opus-arn").with_effort(Some(Effort::High));
        let refused = |client: &BedrockClient<'_>, concession, status| {
            client.refused(&request, concession, &refusal(status))
        };

        assert!(refused(&client, Concession::Breakpoints, 403));
        assert!(!refused(&client, Concession::Effort, 403));
        assert!(!refused(&client, Concession::ArgumentsAsWritten, 403));

        assert!(refused(&client, Concession::Effort, 400));
        assert!(refused(&client, Concession::ArgumentsAsWritten, 400));
        assert!(refused(&client, Concession::CacheTtl, 400));
        assert!(refused(&client, Concession::Breakpoints, 400));

        client.call.refusals.caching = true;
        assert!(!refused(&client, Concession::Breakpoints, 400));
        assert!(!refused(&client, Concession::CacheTtl, 400));
    }

    /// A request is refused on its contents for reasons that have nothing to do with the
    /// breakpoints, and asking again without them does not fix one of those. Giving them up anyway
    /// costs full price for a prefix the service would have read once, every round, for the rest of
    /// the session, which is the whole expense the breakpoints exist to avoid.
    #[test]
    fn a_probe_that_failed_as_well_puts_the_breakpoints_back() {
        // What the loop does: drop them, send again, and find the second attempt refused too.
        let model = "a-model-whose-probe-failed-as-well";
        let request = ChatRequest::new(model, vec![Message::user("hello")]);
        let (result, _) = complete_against(
            &config_for(model),
            &request,
            vec![
                refused_with(REFUSED_CACHING_STATUS),
                refused_with(REFUSED_CACHING_STATUS),
            ],
        );
        assert!(result.is_err());
        assert!(
            !refusals(model).caching,
            "a refusal that outlived the breakpoints still cost the session its caching"
        );

        // A probe that answered is the model saying it does not read them, once it has said so on
        // two requests, and then they stay dropped.
        let model = "a-model-whose-probe-answered";
        let request = ChatRequest::new(model, vec![Message::user("hello")]);
        for _ in 0..2 {
            let (result, _) = complete_against(
                &config_for(model),
                &request,
                vec![refused_with(REFUSED_CACHING_STATUS), whole_reply()],
            );
            result.expect("the request without the breakpoints answers");
        }
        assert!(refusals(model).caching);

        // A request that never probed is left exactly as it was, whichever way it ended.
        let model = "a-model-that-was-never-probed";
        let request = ChatRequest::new(model, vec![Message::user("hello")]);
        let (result, sent) =
            complete_against(&config_for(model), &request, vec![refused_with(404)]);
        assert!(result.is_err());
        assert_eq!(sent.len(), 1);
        assert_eq!(refusals(model), Refusals::default());
        let (result, _) = complete_against(&config_for(model), &request, vec![whole_reply()]);
        result.expect("a request that answers outright");
        assert_eq!(refusals(model), Refusals::default());
    }

    /// Every other failure leaves both alone. Giving either up on a timeout or a fault would
    /// spend the rest of the session without something nothing had refused.
    #[test]
    fn only_a_refusal_on_the_contents_drops_the_breakpoints() {
        let config = config();
        let egress = Egress::new();
        let client = BedrockClient::new(&config, &egress);
        let request = writing_a_file("opus-arn").with_effort(Some(Effort::High));
        let all = [
            Concession::CacheTtl,
            Concession::Breakpoints,
            Concession::ThinkingShown,
            Concession::Effort,
            Concession::Ceiling,
            Concession::ArgumentsAsWritten,
        ];

        for status in [402, 404, 429, 500, 503] {
            let error = refusal(status);
            for concession in all {
                assert!(
                    !client.refused(&request, concession, &error),
                    "{status} gave up {concession:?}"
                );
            }
        }

        for error in [
            BedrockError::Incomplete,
            BedrockError::TooLong(CutOff {
                ceiling: 8_192,
                call: None,
                thought: false,
            }),
        ] {
            for concession in all {
                assert!(!client.refused(&request, concession, &error));
            }
        }
    }

    /// A reply the service abandoned says why in the frame that ends it. Reported as a truncation,
    /// the cause is lost and the remedy with it: nothing about "the reply was cut off" tells
    /// somebody their request was refused on its contents.
    #[test]
    fn a_failure_the_service_reported_is_named_rather_than_called_a_truncation() {
        let error = BedrockError::Reported {
            kind: "validationException".to_string(),
        };
        let said = error.to_string();
        assert!(said.contains("validationException"), "{said}");
        assert!(!said.contains("cut off"), "{said}");
    }

    /// A fault or a busy service is worth asking again. A request the service refuses on its
    /// contents is refused identically every time, so asking again spends three round trips to
    /// arrive at the same answer more slowly.
    #[test]
    fn only_the_reported_failures_that_could_pass_are_asked_again() {
        for kind in [
            "throttlingException",
            "modelStreamErrorException",
            "internalServerException",
            "serviceUnavailableException",
        ] {
            let error = BedrockError::Reported {
                kind: kind.to_string(),
            };
            assert!(
                worth_another_attempt(ATTEMPTS, 1, &error),
                "{kind} was given up on"
            );
        }

        for kind in ["validationException", "somethingNewException"] {
            let error = BedrockError::Reported {
                kind: kind.to_string(),
            };
            assert!(
                !worth_another_attempt(ATTEMPTS, 1, &error),
                "{kind} was asked again"
            );
        }
    }

    /// A reply that arrived and would not decode is not a connection problem, and an expired
    /// credential is fixed by signing in rather than by asking again.
    #[test]
    fn only_transport_failures_are_retried() {
        assert!(!worth_another_attempt(
            ATTEMPTS,
            1,
            &BedrockError::Decode {
                detail: "bad".into()
            }
        ));
        assert!(!worth_another_attempt(
            ATTEMPTS,
            1,
            &BedrockError::NoContent
        ));
        assert!(!worth_another_attempt(ATTEMPTS, 1, &BedrockError::NoModel));
        assert!(!worth_another_attempt(
            ATTEMPTS,
            1,
            &BedrockError::Cancelled
        ));
        assert!(!worth_another_attempt(
            ATTEMPTS,
            1,
            &BedrockError::Credentials(credentials::CredentialError::NotInstalled)
        ));

        // A dead connection and lost framing are both worth another attempt.
        assert!(worth_another_attempt(
            ATTEMPTS,
            1,
            &BedrockError::Incomplete
        ));
        assert!(worth_another_attempt(
            ATTEMPTS,
            1,
            &BedrockError::Frame(eventstream::FrameError::Corrupt { detail: "x".into() })
        ));
    }

    /// Retrying forever turns one failure into a hang. The count is what bounds it.
    #[test]
    fn attempts_are_bounded() {
        assert!(worth_another_attempt(
            ATTEMPTS,
            ATTEMPTS - 1,
            &BedrockError::Incomplete
        ));
        assert!(!worth_another_attempt(
            ATTEMPTS,
            ATTEMPTS,
            &BedrockError::Incomplete
        ));
    }

    /// Each wait is longer than the last, because the failure this exists for is a network that
    /// needs a moment.
    #[test]
    fn each_backoff_is_longer_than_the_last() {
        assert!(backoff(BACKOFF, 1) < backoff(BACKOFF, 2));
        assert!(backoff(BACKOFF, 2) < backoff(BACKOFF, 3));
    }
    /// Use real loopback HTTP; no AWS credentials or account is involved.
    fn refused_requests(statuses: Vec<u16>) -> (Request, std::sync::mpsc::Receiver<Vec<u8>>) {
        scripted_responses(statuses.into_iter().map(refused_with).collect())
    }

    /// Answer each request with the next of `responses`, and hand on the body each one carried. A
    /// body is on the channel before its response is written, so every request the client has an
    /// answer to can be read with `try_iter` once the client returns.
    fn scripted_responses(
        responses: Vec<Vec<u8>>,
    ) -> (Request, std::sync::mpsc::Receiver<Vec<u8>>) {
        scripted_with_silences(responses.into_iter().map(|r| (r, false)).collect())
    }

    /// As [`scripted_responses`], where a response paired with `true` is written and then followed
    /// by nothing, the connection held open until the client gives up on it.
    fn scripted_with_silences(
        responses: Vec<(Vec<u8>, bool)>,
    ) -> (Request, std::sync::mpsc::Receiver<Vec<u8>>) {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let (sent, received) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for (response, silent) in responses {
                let (mut stream, _) = listener.accept().unwrap();
                let body = read_request(&mut stream);
                // Handed on before the response is written, so a client that has its answer
                // returns after the body is on the channel and a test reading it then misses none.
                // A test that has dropped the receiver is still answered.
                let _ = sent.send(body);
                stream.write_all(&response).unwrap();
                if silent {
                    let _ = stream.read(&mut [0; 1]);
                }
            }
        });
        (
            Request::post(format!("http://{address}/converse"), b"{}".to_vec()),
            received,
        )
    }

    /// Read one request off `stream`, head and body, and return the body.
    fn read_request(stream: &mut std::net::TcpStream) -> Vec<u8> {
        use std::io::{BufRead, Read};
        let mut reader = std::io::BufReader::new(stream);
        let mut length = 0;
        loop {
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            if line == "\r\n" {
                break;
            }
            if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                length = value.trim().parse().unwrap();
            }
        }
        let mut body = vec![0; length];
        reader.read_exact(&mut body).unwrap();
        body
    }

    /// Both entry points count every probe, none of which advances the retry ordinal. Only a
    /// streamed request asks to show thinking and for arguments as they are written, so only it has
    /// those two more to give up. The 403 gives up the lifetime, each 400 after it gives up one
    /// more field with the breakpoints last, and the refusal after the last is the call's own.
    #[test]
    fn request_counts_include_capability_probes() {
        use bravebot_core::{
            capability::{Capability, CapabilitySet},
            event::RecordingSink,
            policy::{ReleasePlan, Routing},
        };
        for streaming in [false, true] {
            let sent = if streaming { 7 } else { 5 };
            let config = config();
            let egress = Egress::new();
            let (http, received) =
                refused_requests(vec![403, 400, 400, 400, 400, 400, 400][..sent].to_vec());
            let mut client = BedrockClient::new(&config, &egress);
            client.test_request = Some(http);
            let mut sink = RecordingSink::new();
            let mut policy = Policy::begin(
                {
                    let mut routing = Routing::new();
                    routing.insert_trusted("task", "test");
                    routing
                },
                ReleasePlan::new(),
                CapabilitySet::from_iter([Capability::WebFetch]),
                &mut sink,
            )
            .unwrap();
            let request = writing_a_file("opus-arn").with_effort(Some(Effort::High));
            let result = if streaming {
                client.complete_streaming(&mut policy, &request, |_| {})
            } else {
                client.complete(&mut policy, &request)
            };
            assert!(matches!(
                result,
                Err(BedrockError::Egress(bravebot_net::EgressError::Status {
                    status: 400,
                    ..
                }))
            ));
            assert_eq!(client.attempts() as usize, sent, "streaming={streaming}");
            for _ in 0..sent {
                received.recv_timeout(Duration::from_secs(2)).unwrap();
            }
        }
    }

    /// A configuration offering only `model`, so what a test teaches the process-wide record is
    /// kept under a name no other test sends.
    fn config_for(model: &'static str) -> Bedrock {
        Bedrock::from_lookup(move |name| {
            match name {
                env_var::USE_BEDROCK => Some("1"),
                env_var::AWS_REGION => Some("us-west-2"),
                env_var::BEDROCK_OPUS_MODEL => Some(model),
                _ => None,
            }
            .map(str::to_string)
        })
        .expect("configured")
    }

    fn streamed(frames: Vec<Vec<u8>>) -> Vec<u8> {
        let body = frames.concat();
        let mut response = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        )
        .into_bytes();
        response.extend(body);
        response
    }

    fn answered() -> Vec<u8> {
        streamed(vec![
            eventstream::tests::frame(
                "contentBlockDelta",
                br#"{"contentBlockIndex":0,"delta":{"text":"done"}}"#,
            ),
            eventstream::tests::frame("messageStop", br#"{"stopReason":"end_turn"}"#),
            eventstream::tests::frame(
                "metadata",
                br#"{"usage":{"inputTokens":100,"outputTokens":7}}"#,
            ),
        ])
    }

    fn refused_with(status: u16) -> Vec<u8> {
        format!("HTTP/1.1 {status} Refused\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
            .into_bytes()
    }

    /// A refusal that carries a `Retry-After` header of this text.
    fn refused_asking_for(status: u16, after: &str) -> Vec<u8> {
        format!(
            "HTTP/1.1 {status} Refused\r\nRetry-After: {after}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        )
        .into_bytes()
    }

    /// Stream `request` to a server answering `responses` in turn, and return the body of each
    /// attempt sent.
    fn stream_against(
        config: &Bedrock,
        request: &ChatRequest,
        responses: Vec<Vec<u8>>,
    ) -> (Result<Completion, BedrockError>, Vec<serde_json::Value>) {
        stream_against_with(
            Egress::new(),
            config,
            request,
            responses.into_iter().map(|r| (r, false)).collect(),
        )
    }

    /// As [`stream_against`], through `egress`, against [`scripted_with_silences`].
    fn stream_against_with(
        egress: Egress,
        config: &Bedrock,
        request: &ChatRequest,
        responses: Vec<(Vec<u8>, bool)>,
    ) -> (Result<Completion, BedrockError>, Vec<serde_json::Value>) {
        let (result, sent) = stream_against_raw_with(egress, config, request, responses);
        let sent = sent
            .iter()
            .map(|body| serde_json::from_slice(body).expect("a JSON body"))
            .collect();
        (result, sent)
    }

    /// As [`stream_against`], with the bytes of each attempt's body as the server read them.
    fn stream_against_raw(
        config: &Bedrock,
        request: &ChatRequest,
        responses: Vec<Vec<u8>>,
    ) -> (Result<Completion, BedrockError>, Vec<Vec<u8>>) {
        stream_against_raw_with(
            Egress::new(),
            config,
            request,
            responses.into_iter().map(|r| (r, false)).collect(),
        )
    }

    /// As [`stream_against_with`], with the bytes of each attempt's body as the server read them.
    fn stream_against_raw_with(
        egress: Egress,
        config: &Bedrock,
        request: &ChatRequest,
        responses: Vec<(Vec<u8>, bool)>,
    ) -> (Result<Completion, BedrockError>, Vec<Vec<u8>>) {
        use bravebot_core::{
            capability::{Capability, CapabilitySet},
            event::RecordingSink,
            policy::{ReleasePlan, Routing},
        };
        let (http, received) = scripted_with_silences(responses);
        let mut client = BedrockClient::new(config, &egress);
        client.test_request = Some(http);
        let mut sink = RecordingSink::new();
        let mut routing = Routing::new();
        routing.insert_trusted("task", "test");
        let mut policy = Policy::begin(
            routing,
            ReleasePlan::new(),
            CapabilitySet::from_iter([Capability::WebFetch]),
            &mut sink,
        )
        .unwrap();
        let result = client.complete_streaming(&mut policy, request, |_| {});
        let sent = (0..client.attempts())
            .map(|_| {
                received
                    .recv_timeout(Duration::from_secs(2))
                    .expect("an attempt the server read")
            })
            .collect();
        (result, sent)
    }

    /// The bytes of the value of the top-level `key` in the JSON object `body`, as written, found
    /// by scanning the text so that nothing is parsed and written again.
    fn top_level_portion<'a>(body: &'a str, key: &str) -> Option<&'a str> {
        let bytes = body.as_bytes();
        let (mut depth, mut i) = (0_usize, 0_usize);
        while i < bytes.len() {
            match bytes[i] {
                b'{' | b'[' => depth += 1,
                b'}' | b']' => depth -= 1,
                b'"' => {
                    let start = i;
                    i += 1;
                    while bytes[i] != b'"' {
                        i += if bytes[i] == b'\\' { 2 } else { 1 };
                    }
                    let is_key = depth == 1
                        && bytes.get(i + 1) == Some(&b':')
                        && body.get(start + 1..i) == Some(key);
                    if is_key {
                        let value = i + 2;
                        let (mut nesting, mut j) = (0_usize, value);
                        loop {
                            match bytes[j] {
                                b'{' | b'[' => nesting += 1,
                                b'}' | b']' if nesting == 0 => return body.get(value..j),
                                b'}' | b']' => nesting -= 1,
                                b',' if nesting == 0 => return body.get(value..j),
                                b'"' => {
                                    j += 1;
                                    while bytes[j] != b'"' {
                                        j += if bytes[j] == b'\\' { 2 } else { 1 };
                                    }
                                }
                                _ => {}
                            }
                            j += 1;
                        }
                    }
                }
                _ => {}
            }
            i += 1;
        }
        None
    }

    /// A whole reply that answers.
    fn whole_reply() -> Vec<u8> {
        let body = serde_json::json!({
            "output": {"message": {"content": [{"text": "done"}]}},
            "usage": {"inputTokens": 100, "outputTokens": 7}
        })
        .to_string();
        let mut answer = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        )
        .into_bytes();
        answer.extend(body.into_bytes());
        answer
    }

    /// Send `request` for a whole reply to a server answering `responses` in turn, and return the
    /// body of each attempt sent.
    fn complete_against(
        config: &Bedrock,
        request: &ChatRequest,
        responses: Vec<Vec<u8>>,
    ) -> (Result<Completion, BedrockError>, Vec<serde_json::Value>) {
        complete_against_with(
            &Egress::new(),
            config,
            request,
            responses.into_iter().map(|r| (r, false)).collect(),
        )
    }

    /// As [`complete_against`], through `egress`, against [`scripted_with_silences`].
    fn complete_against_with(
        egress: &Egress,
        config: &Bedrock,
        request: &ChatRequest,
        responses: Vec<(Vec<u8>, bool)>,
    ) -> (Result<Completion, BedrockError>, Vec<serde_json::Value>) {
        use bravebot_core::{
            capability::{Capability, CapabilitySet},
            event::RecordingSink,
            policy::{ReleasePlan, Routing},
        };
        let (http, received) = scripted_with_silences(responses);
        let mut client = BedrockClient::new(config, egress);
        client.test_request = Some(http);
        let mut sink = RecordingSink::new();
        let mut routing = Routing::new();
        routing.insert_trusted("task", "test");
        let mut policy = Policy::begin(
            routing,
            ReleasePlan::new(),
            CapabilitySet::from_iter([Capability::WebFetch]),
            &mut sink,
        )
        .unwrap();
        let result = client.complete(&mut policy, request);
        let sent = (0..client.attempts())
            .map(|_| {
                serde_json::from_slice(
                    &received
                        .recv_timeout(Duration::from_secs(2))
                        .expect("an attempt the server read"),
                )
                .expect("a JSON body")
            })
            .collect();
        (result, sent)
    }

    /// An offered or stale request model cannot change the invocation ID or quota of a route.
    #[test]
    fn request_rate_and_invocation_use_the_selected_bedrock_route() {
        use bravebot_aichat::request_rate::RequestRate;
        use bravebot_config::provider::RequestsPerMinute;
        use bravebot_core::{
            capability::{Capability, CapabilitySet},
            event::RecordingSink,
            policy::{ReleasePlan, Routing},
        };

        let config = config().with_requests_per_minute(
            Some(RequestsPerMinute::Unlimited),
            vec![("haiku-arn".into(), RequestsPerMinute::AtMost(1))],
        );
        let egress = Egress::new();
        for (provider, streaming) in [("bedrock-rate-whole", false), ("bedrock-rate-stream", true)]
        {
            for requested in ["opus-arn", "stale-arn"] {
                // Use distinct buckets so neither case waits on the previous one.
                let provider = format!("{provider}-{requested}");
                let (http, _received) =
                    scripted_responses(vec![if streaming { answered() } else { whole_reply() }]);
                let mut client =
                    BedrockClient::for_route(&config, &egress, "haiku-arn", Some(&provider));
                client.test_request = Some(http);
                let mut sink = RecordingSink::new();
                let mut routing = Routing::new();
                routing.insert_trusted("task", "test");
                let mut policy = Policy::begin(
                    routing,
                    ReleasePlan::new(),
                    CapabilitySet::from_iter([Capability::WebFetch]),
                    &mut sink,
                )
                .unwrap();
                let request = ChatRequest::new(requested, vec![Message::user("hello")]);
                let result = if streaming {
                    client.complete_streaming(&mut policy, &request, |_| {})
                } else {
                    client.complete(&mut policy, &request)
                };
                assert_eq!(result.unwrap().model, "haiku-arn");
                let reserve = |wire_model| {
                    RequestRate::process().reserve(
                        RateKey {
                            provider: &provider,
                            wire_model,
                        },
                        NonZeroU64::MIN,
                    )
                };
                assert!(
                    reserve("haiku-arn").is_err(),
                    "no reservation for the invocation"
                );
                assert!(reserve("opus-arn").is_ok(), "reservation for the default");
                if requested != "opus-arn" {
                    assert!(reserve(requested).is_ok(), "reservation for the stale ID");
                }
            }
        }
    }

    fn writing_a_file(model: &str) -> ChatRequest {
        ChatRequest::new(model, vec![Message::user("write fish.py")]).with_tools(vec![
            Tool::function("write_file", "Write a file", json!({})),
        ])
    }

    /// The ceiling a sent body carried.
    fn ceiling_of(body: &serde_json::Value) -> u64 {
        body["inferenceConfig"]["maxTokens"]
            .as_u64()
            .expect("a ceiling")
    }

    /// Whether a sent body carried the ask to show thinking, the level, and the ask for arguments as
    /// they are written, in the order a refusal gives them up.
    fn carried(body: &serde_json::Value) -> (bool, bool, bool) {
        let fields = &body["additionalModelRequestFields"];
        (
            !fields["thinking"].is_null(),
            !fields["output_config"].is_null(),
            !fields["anthropic_beta"].is_null(),
        )
    }

    /// The ask goes where it buys something and nowhere else. A whole reply arrives at once however
    /// its arguments are sent, so there it would only give up the service's check that an argument
    /// parses. A request offering no tool has no argument to stream. A model that refused it is
    /// not asked again.
    #[test]
    fn only_a_streamed_request_offering_a_tool_asks_for_arguments_as_they_are_written() {
        let config = config();
        let egress = Egress::new();
        let mut client = BedrockClient::new(&config, &egress);
        let offering = writing_a_file("opus-arn");
        let bare = ChatRequest::new("opus-arn", vec![Message::user("hello")]);
        let asks = |client: &BedrockClient, request: &ChatRequest, streaming: bool| {
            let body = serde_json::to_value(client.converse_for(request, "opus-arn", streaming))
                .expect("a body");
            body.pointer("/additionalModelRequestFields/anthropic_beta")
                .cloned()
        };

        assert_eq!(
            asks(&client, &offering, true),
            Some(json!([protocol::ARGUMENTS_AS_WRITTEN]))
        );
        assert_eq!(
            asks(&client, &offering, false),
            None,
            "a whole reply gave up the service's check for nothing"
        );
        assert_eq!(
            asks(&client, &bare, true),
            None,
            "a request offering no tool asked about tool arguments"
        );

        client.call.refusals.arguments_as_written = true;
        assert_eq!(
            asks(&client, &offering, true),
            None,
            "an ask the model refused was sent again"
        );
    }

    /// A model thinks whether or not a tool is offered, so every stream asks for the thinking to be
    /// shown. A whole reply is sent once written, so it asks nothing and sends the body it always
    /// did. A model that refused the ask is not asked again.
    #[test]
    fn only_a_streamed_request_asks_to_show_thinking() {
        let config = config();
        let egress = Egress::new();
        let mut client = BedrockClient::new(&config, &egress);
        let offering = writing_a_file("opus-arn");
        let bare = ChatRequest::new("opus-arn", vec![Message::user("hello")]);
        let body = |client: &BedrockClient, request: &ChatRequest, streaming: bool| {
            serde_json::to_value(client.converse_for(request, "opus-arn", streaming))
                .expect("a body")
        };

        for request in [&offering, &bare] {
            assert_eq!(
                body(&client, request, true).pointer("/additionalModelRequestFields/thinking"),
                Some(&json!({ "type": "adaptive", "display": "summarized" })),
                "a stream went without the ask, or with one Sonnet 5.5 refuses"
            );
            assert!(
                body(&client, request, false)
                    .get("additionalModelRequestFields")
                    .is_none(),
                "a whole reply asked for something"
            );
        }

        client.call.refusals.thinking_shown = true;
        assert!(
            body(&client, &bare, true)
                .get("additionalModelRequestFields")
                .is_none(),
            "an ask the model refused was sent again"
        );
    }

    /// The request the client builds is what the service is asked, so the summariser's choice to
    /// give its conversation up has to survive `converse_for`. It marks the end of the exchange
    /// the way any request does, and leaves it unmarked when the request says the exchange is not
    /// sent again. The instructions keep their mark either way, and a whole reply and a stream are
    /// told the same thing.
    #[test]
    fn a_request_giving_up_its_conversation_sends_no_breakpoint_on_the_end_of_it() {
        let config = config();
        let egress = Egress::new();
        let client = BedrockClient::new(&config, &egress);
        let messages = vec![
            Message::system("summarise what you are shown"),
            Message::user("first"),
            Message::assistant("an answer"),
            Message::user("summarise everything above"),
        ];
        let ordinary = ChatRequest::new("opus-arn", messages.clone());
        let giving_up = ChatRequest::new("opus-arn", messages).giving_up_its_conversation();
        let body = |request: &ChatRequest, streaming: bool| {
            serde_json::to_value(client.converse_for(request, "opus-arn", streaming))
                .expect("a body")
        };

        for streaming in [false, true] {
            let kept = body(&ordinary, streaming);
            assert_eq!(
                kept["messages"][2]["content"].as_array().map(Vec::len),
                Some(2),
                "the ordinary request no longer marks the end of its conversation: {kept}"
            );

            let given_up = body(&giving_up, streaming);
            assert_eq!(
                given_up["messages"][2]["content"].as_array().map(Vec::len),
                Some(1),
                "streaming {streaming}: the end of a conversation given up was marked: {given_up}"
            );
            assert_eq!(
                given_up["system"], kept["system"],
                "streaming {streaming}: the instructions lost their mark"
            );
            assert!(
                given_up["system"].as_array().is_some_and(|blocks| blocks
                    .last()
                    .is_some_and(|b| b.get("cachePoint").is_some())),
                "streaming {streaming}: the instructions carry no mark: {given_up}"
            );
        }
    }

    /// A recap, a side question and a summary each send the conversation so far, calls and all,
    /// in a request that offers no tools. The service refuses that whole request if a call or a
    /// result is sent in its own block, so none of them answered.
    #[test]
    fn a_request_offering_no_tools_over_an_exchange_that_called_them_sends_no_call_blocks() {
        let config = config();
        let egress = Egress::new();
        let client = BedrockClient::new(&config, &egress);
        let call = bravebot_aichat::protocol::ToolCallRequest {
            id: "a".into(),
            kind: "function".into(),
            function: bravebot_aichat::protocol::ToolCallRequestFunction {
                name: "read".into(),
                arguments: r#"{"path":"src/lib.rs"}"#.into(),
            },
            extra_content: None,
        };
        let messages = vec![
            Message::system("answer from what you are shown"),
            Message::user("fix it"),
            Message::assistant_calling("", vec![call]),
            Message::tool_result("a", "fn main() {}"),
            Message::assistant("fixed"),
            Message::user("recap"),
        ];
        let aside = ChatRequest::new("opus-arn", messages).giving_up_its_conversation();

        for streaming in [false, true] {
            let body = serde_json::to_string(&client.converse_for(&aside, "opus-arn", streaming))
                .expect("a body");
            for refused in ["toolUse", "toolResult", "toolConfig"] {
                assert!(
                    !body.contains(refused),
                    "streaming {streaming}: sent {refused}: {body}"
                );
            }
            assert!(
                body.contains("fn main() {}"),
                "streaming {streaming}: the result was dropped: {body}"
            );
        }
    }

    /// An egress layer that gives up on a reply after a short silence, standing in for the idle
    /// bound a real one has.
    fn impatient() -> Egress {
        Egress::with_timeouts(bravebot_net::Timeouts {
            idle: Duration::from_millis(300),
            ..Default::default()
        })
    }

    /// A reply that opens a call to `write_file` and then says nothing, the connection left open.
    fn begun_then_silent() -> (Vec<u8>, bool) {
        let frame = eventstream::tests::frame(
            "contentBlockStart",
            br#"{"contentBlockIndex":0,"start":{"toolUse":{"toolUseId":"t1","name":"write_file"}}}"#,
        );
        let mut response = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n",
            frame.len() * 100
        )
        .into_bytes();
        response.extend(frame);
        (response, true)
    }

    /// A reply whose status arrived and whose body never began.
    fn silent_from_the_start() -> (Vec<u8>, bool) {
        (
            b"HTTP/1.1 200 OK\r\nContent-Length: 1000\r\n\r\n".to_vec(),
            true,
        )
    }

    /// Once any of the reply has arrived, the request got through: a reply that then goes quiet
    /// has stopped, and saying it did not get through sends a person to check their network. With
    /// arguments streamed as they are written, a silence that long is a dead connection, so it is
    /// asked for again like any reply that stopped early. The silence ran past the gap, so it is
    /// reported as the reply going quiet, which names the gap and the setting that changes it.
    #[test]
    fn a_reply_that_went_quiet_after_it_began_is_reported_as_stopping_and_asked_for_again() {
        let model = "a-model-whose-reply-went-quiet";
        let (result, sent) = stream_against_with(
            impatient(),
            &config_for(model),
            &writing_a_file(model),
            vec![
                begun_then_silent(),
                begun_then_silent(),
                begun_then_silent(),
            ],
        );

        assert!(
            matches!(result, Err(BedrockError::WentQuiet)),
            "a reply that began was reported as {result:?}"
        );
        assert_eq!(sent.len() as u32, ATTEMPTS, "each attempt the server read");
        assert!(
            sent.iter().all(|body| carried(body).2),
            "sent without the ask"
        );
    }

    /// A reply that never began is the one failure that may still be the request not getting
    /// through, and it is not asked for again: sending it again waits out the same silence.
    #[test]
    fn a_reply_that_never_began_is_still_a_request_that_did_not_get_through() {
        let model = "a-model-that-never-began-a-reply";
        let (result, sent) = stream_against_with(
            impatient(),
            &config_for(model),
            &writing_a_file(model),
            vec![silent_from_the_start(), (answered(), false)],
        );

        assert!(
            matches!(
                result,
                Err(BedrockError::Egress(
                    bravebot_net::EgressError::Transport { .. }
                ))
            ),
            "a reply that never began was reported as {result:?}"
        );
        assert_eq!(sent.len(), 1, "a silence before the reply was sent again");
    }

    /// A whole reply whose status arrived and whose body then went quiet is the same silence as a
    /// streamed one, so it is not sent again either: the service has the request, and a second one
    /// is billed. A request that never reached the service is still sent again.
    #[test]
    fn a_whole_reply_that_never_began_is_not_sent_again() {
        let model = "a-model-whose-whole-reply-never-began";
        let (result, sent) = complete_against_with(
            &impatient(),
            &config_for(model),
            &writing_a_file(model),
            vec![silent_from_the_start(), (whole_reply(), false)],
        );

        assert!(
            matches!(
                result,
                Err(BedrockError::Egress(bravebot_net::EgressError::Transport {
                    transient: false,
                    ..
                }))
            ),
            "a whole reply that never began was reported as {result:?}"
        );
        assert_eq!(sent.len(), 1, "a silence before the reply was sent again");
    }

    /// Without the ask, the service holds a tool argument back until it is finished, so a reply
    /// that went quiet after opening a call may be the model still writing. Asking again writes
    /// the same argument into the same silence and bills it again, so it is reported as the reply
    /// stopping and left there.
    #[test]
    fn a_reply_that_went_quiet_while_an_argument_was_held_back_is_not_asked_for_again() {
        let model = "a-model-that-holds-arguments-back";
        remember(
            model,
            Refusals {
                arguments_as_written: true,
                ..Refusals::default()
            },
            next_call(),
        );
        let (result, sent) = stream_against_with(
            impatient(),
            &config_for(model),
            &writing_a_file(model),
            vec![begun_then_silent(), (answered(), false)],
        );

        assert!(
            matches!(result, Err(BedrockError::Stalled { went_quiet: true })),
            "a reply that went quiet without the ask was reported as {result:?}"
        );
        assert_eq!(sent.len(), 1, "the held-back argument was asked for again");
        assert!(!carried(&sent[0]).2, "the ask the model refused was sent");
    }

    /// Only a request offering a tool has an argument for the service to hold back, so only there
    /// is a silence without the ask possibly the model still writing. Whichever it is, a reply the
    /// transport ended at the gap says so, and one whose connection failed does not, since only the
    /// gap has a setting that lengthens it.
    ///
    /// The faults this rejects: a connection failure told as the gap, and the gap dropped on the
    /// way to either ending.
    #[test]
    fn only_a_request_whose_arguments_are_held_back_stalls_rather_than_stopping() {
        use bravebot_net::TransportCause::{Begin, Connection, IdleGap};
        let config = config();
        let egress = Egress::new();
        let mut client = BedrockClient::new(&config, &egress);
        let offering = writing_a_file("opus-arn");
        let bare = ChatRequest::new("opus-arn", vec![Message::user("hello")]);

        for request in [&offering, &bare] {
            for cause in [Some(Connection), Some(Begin), None] {
                assert!(matches!(
                    client.stopped_part_way(request, cause),
                    BedrockError::Incomplete
                ));
            }
            assert!(
                matches!(
                    client.stopped_part_way(request, Some(IdleGap)),
                    BedrockError::WentQuiet
                ),
                "a reply that went quiet past the gap was not told as one"
            );
        }
        client.call.refusals.arguments_as_written = true;
        assert!(matches!(
            client.stopped_part_way(&offering, Some(Connection)),
            BedrockError::Stalled { went_quiet: false }
        ));
        assert!(matches!(
            client.stopped_part_way(&offering, Some(IdleGap)),
            BedrockError::Stalled { went_quiet: true }
        ));
        assert!(
            matches!(
                client.stopped_part_way(&bare, Some(Connection)),
                BedrockError::Incomplete
            ),
            "a reply with no tool to hold back was not asked for again"
        );
        assert!(
            matches!(
                client.stopped_part_way(&bare, Some(IdleGap)),
                BedrockError::WentQuiet
            ),
            "a reply with no tool to hold back was not asked for again"
        );
        assert!(worth_another_attempt(ATTEMPTS, 1, &BedrockError::WentQuiet));
        assert!(!worth_another_attempt(
            ATTEMPTS,
            1,
            &BedrockError::Stalled { went_quiet: true }
        ));
    }

    /// A model that does not define the beta refuses the request on it, as a model from another
    /// provider refuses the level. It is given up, the request answers, and the next turn starts
    /// without it. The ask to show thinking and the assumed ceiling go first, the status naming no
    /// field, so the request that answered had given up all three and all three are remembered.
    /// The level is left alone: this request carried none, so none was refused, and recording one
    /// would tell the interface that a level it is later given is not in force.
    #[test]
    fn a_refused_ask_for_arguments_as_written_is_given_up_and_remembered() {
        let model = "a-model-that-refuses-the-beta";
        let config = config_for(model);
        let request = writing_a_file(model);

        let (result, sent) = stream_against(
            &config,
            &request,
            vec![
                refused_with(400),
                refused_with(400),
                refused_with(400),
                answered(),
            ],
        );

        result.expect("the request without the ask answers");
        assert_eq!(
            sent.iter().map(carried).collect::<Vec<_>>(),
            [
                (true, false, true),
                (false, false, true),
                (false, false, true),
                (false, false, false)
            ],
            "(shown, level, ask) of each attempt"
        );
        assert_eq!(
            refusals(model),
            Refusals {
                arguments_as_written: true,
                ceiling: true,
                thinking_shown: true,
                ..Refusals::default()
            },
            "the level was given up though no request carried one"
        );

        let egress = Egress::new();
        let mut next = BedrockClient::new(&config, &egress);
        next.call.refusals = refusals(model);
        let body = serde_json::to_value(next.converse_for(&request, model, true)).expect("a body");
        assert!(
            body.get("additionalModelRequestFields").is_none(),
            "the next turn asked again: {body}"
        );
    }

    /// The level and the ask are refused with the same status, so the order they are given up in
    /// decides which is kept. Measured on Bedrock: Claude Haiku 4.5 takes the ask and refuses the
    /// level, 400 "This model does not support the effort parameter." Giving up the ask first
    /// would cost that model the field that stops a long argument being cut off, and the request
    /// would still be refused. It refuses the ask to show thinking too, which goes first.
    #[test]
    fn the_level_is_given_up_before_the_ask_for_arguments_as_written() {
        let asked = |model: &str| writing_a_file(model).with_effort(Some(Effort::High));

        let model = "a-model-that-refuses-the-level-and-the-display";
        let (result, sent) = stream_against(
            &config_for(model),
            &asked(model),
            vec![refused_with(400), refused_with(400), answered()],
        );
        result.expect("the request without the level answers");
        assert_eq!(
            sent.iter().map(carried).collect::<Vec<_>>(),
            [
                (true, true, true),
                (false, true, true),
                (false, false, true)
            ],
            "(shown, level, ask) of each attempt"
        );
        assert_eq!(
            refusals(model),
            Refusals {
                effort: true,
                thinking_shown: true,
                ..Refusals::default()
            },
            "the ask was given up in place of the level"
        );

        let model = "a-model-that-refuses-the-level-and-the-beta";
        let (result, sent) = stream_against(
            &config_for(model),
            &asked(model),
            vec![
                refused_with(400),
                refused_with(400),
                refused_with(400),
                refused_with(400),
                answered(),
            ],
        );
        result.expect("the request without any of them answers");
        assert_eq!(
            sent.iter().map(carried).collect::<Vec<_>>(),
            [
                (true, true, true),
                (false, true, true),
                (false, false, true),
                (false, false, true),
                (false, false, false)
            ],
            "(shown, level, ask) of each attempt"
        );
        assert_eq!(
            sent.iter().map(ceiling_of).collect::<Vec<_>>(),
            [
                OUTPUT_LIMIT,
                OUTPUT_LIMIT,
                OUTPUT_LIMIT,
                OUTPUT_LIMIT_FALLBACK,
                OUTPUT_LIMIT_FALLBACK
            ],
            "the ceiling of each attempt"
        );
        assert_eq!(
            refusals(model),
            Refusals {
                caching: false,
                cache_ttl: false,
                effort: true,
                arguments_as_written: true,
                ceiling: true,
                thinking_shown: true,
                service_tier: false,
            }
        );
    }

    /// Measured on Bedrock: Claude Sonnet 5 refuses a `thinking` field that carries only the display,
    /// 400 "thinking.type: Field required", and reads the level. Claude
    /// Haiku 4.5 refuses the adaptive ask, 400 "adaptive thinking is not supported on this model".
    /// The ask and the level are refused with one status, so giving the level up first would cost
    /// a model that reads it the level, and the request would still be refused.
    #[test]
    fn the_ask_to_show_thinking_is_given_up_before_the_level() {
        let model = "a-model-that-refuses-the-display-only";
        let config = config_for(model);
        let request = writing_a_file(model).with_effort(Some(Effort::High));
        let (result, sent) = stream_against(&config, &request, vec![refused_with(400), answered()]);
        result.expect("the request without the ask to show thinking answers");
        assert_eq!(
            sent.iter().map(carried).collect::<Vec<_>>(),
            [(true, true, true), (false, true, true)],
            "(shown, level, ask) of each attempt"
        );
        assert_eq!(
            refusals(model),
            Refusals {
                thinking_shown: true,
                ..Refusals::default()
            },
            "the level was given up in place of the ask to show thinking"
        );

        let egress = Egress::new();
        let mut next = BedrockClient::new(&config, &egress);
        next.call.refusals = refusals(model);
        let body = serde_json::to_value(next.converse_for(&request, model, true)).expect("a body");
        assert_eq!(
            carried(&body),
            (false, true, true),
            "the next turn asked again"
        );
    }

    /// A model an earlier session found refusing the ask to show thinking ([BACKEND-63]) is sent
    /// its first streamed request without the ask, so no request is spent on a refusal already
    /// known. Another model is still asked, and what this process found the model to refuse
    /// besides is kept.
    ///
    /// The fault this rejects: a record put back under the wrong name or over the others, which
    /// either asks a model that refuses or stops asking one that reads the ask.
    ///
    /// [BACKEND-63]: ../../../docs/specs/backends.md#BACKEND-63
    #[test]
    fn a_model_an_earlier_session_found_refusing_the_ask_is_not_sent_it() {
        let (known, other) = (
            "a-model-an-earlier-session-found-refusing-the-ask",
            "a-model-no-earlier-session-found-anything-about",
        );
        remember(
            known,
            Refusals {
                effort: true,
                ..Refusals::default()
            },
            next_call(),
        );
        known_to_refuse_showing_thinking(known);
        assert_eq!(
            refusals(known),
            Refusals {
                effort: true,
                thinking_shown: true,
                ..Refusals::default()
            }
        );
        assert_eq!(refusals(other), Refusals::default());

        let (result, sent) =
            stream_against(&config_for(known), &writing_a_file(known), vec![answered()]);
        result.expect("the request without the ask answers");
        assert_eq!(
            sent.iter().map(|body| carried(body).0).collect::<Vec<_>>(),
            [false],
            "the first request carried the ask to show thinking"
        );

        let (result, sent) =
            stream_against(&config_for(other), &writing_a_file(other), vec![answered()]);
        result.expect("the request answers");
        assert_eq!(
            sent.iter().map(|body| carried(body).0).collect::<Vec<_>>(),
            [true],
            "a model nothing was found about was not asked"
        );
    }

    /// Nothing says what a model behind an inference-profile ARN allows, so a model allowing less
    /// than the assumed ceiling refuses every request carrying it, and without the step-down a tier
    /// naming one could never be answered. Remembered, so each later turn is not a refused request
    /// first. The ask to show thinking is tried without first and is lost with it, which is the
    /// order's cost on a model that took the ask.
    #[test]
    fn an_assumed_ceiling_a_model_refuses_is_stepped_down_and_remembered() {
        let model = "a-model-that-allows-less-than-assumed";
        let config = config_for(model);
        let request = ChatRequest::new(model, vec![Message::user("hello")]);

        let (result, sent) = stream_against(
            &config,
            &request,
            vec![refused_with(400), refused_with(400), answered()],
        );

        result.expect("the request with the fallback ceiling answers");
        assert_eq!(
            sent.iter().map(ceiling_of).collect::<Vec<_>>(),
            [OUTPUT_LIMIT, OUTPUT_LIMIT, OUTPUT_LIMIT_FALLBACK],
            "the ceiling of each attempt"
        );
        assert_eq!(
            refusals(model),
            Refusals {
                ceiling: true,
                thinking_shown: true,
                ..Refusals::default()
            }
        );

        let egress = Egress::new();
        let mut next = BedrockClient::new(&config, &egress);
        next.call.refusals = refusals(model);
        assert_eq!(
            next.converse_for(&request, model, true)
                .inference_config
                .max_tokens,
            OUTPUT_LIMIT_FALLBACK,
            "the next turn sent the refused ceiling again"
        );

        // A reply that reaches the ceiling names it, and the one to name is the one it was sent.
        let (result, _) = stream_against(
            &config,
            &request,
            vec![streamed(vec![
                eventstream::tests::frame("messageStop", br#"{"stopReason":"max_tokens"}"#),
                eventstream::tests::frame(
                    "metadata",
                    br#"{"usage":{"inputTokens":100,"outputTokens":7}}"#,
                ),
            ])],
        );
        assert!(
            matches!(&result, Err(BedrockError::TooLong(cut_off)) if cut_off.ceiling == OUTPUT_LIMIT_FALLBACK),
            "{result:?}"
        );
    }

    /// A ceiling somebody stated, exported or in the model's block, is their statement of what the
    /// model allows. Sending less in its place would cut short replies they said could run, and
    /// the refusal of a figure they chose is theirs to see.
    #[test]
    fn a_stated_ceiling_is_never_stepped_down() {
        use bravebot_config::bedrock::Entry;

        let exported = "a-model-given-an-exported-ceiling";
        let stated = "a-model-whose-block-states-a-ceiling";
        let cases = [
            (
                config_for(exported).with_output_budget(Some(48_000)),
                exported,
                48_000,
            ),
            (
                Bedrock::from_provider(
                    "us-west-2".to_string(),
                    None,
                    vec![Entry {
                        tier: None,
                        id: stated.to_string(),
                        name: None,
                        context_window: None,
                        output_limit: Some(16_000),
                    }],
                )
                .expect("a valid region"),
                stated,
                16_000,
            ),
        ];
        for (config, model, ceiling) in cases {
            let request = ChatRequest::new(model, vec![Message::user("hello")]);
            let (result, sent) = stream_against(
                &config,
                &request,
                vec![
                    refused_with(400),
                    refused_with(400),
                    refused_with(400),
                    answered(),
                ],
            );

            assert!(
                matches!(
                    result,
                    Err(BedrockError::Egress(bravebot_net::EgressError::Status {
                        status: 400,
                        ..
                    }))
                ),
                "{model}: {result:?}"
            );
            // The ask to show thinking, then the breakpoints are given up, and every attempt keeps
            // the stated ceiling. The request states no lifetime, so there is none to give up.
            assert_eq!(sent.len(), 3, "{model}: attempts");
            assert_eq!(
                sent.iter().map(ceiling_of).collect::<Vec<_>>(),
                [ceiling; 3],
                "{model}: the ceiling of each attempt"
            );
            assert_eq!(refusals(model), Refusals::default(), "{model}");
        }
    }

    /// A request is refused on its contents for reasons that are no concession's, a prompt too long
    /// for the model among them, and a request carrying the ask gives it up and is refused again.
    /// That settles nothing, so it must not undo what an earlier request settled: forgetting a
    /// refused level would send it again next turn, spending a refused request, and tell the
    /// interface in the meantime that a level is in force which the model will not read.
    #[test]
    fn a_probe_that_settled_nothing_leaves_what_was_known() {
        let model = "a-model-known-to-refuse-the-level";
        let known = Refusals {
            effort: true,
            ..Refusals::default()
        };
        remember(model, known, next_call());

        let (result, sent) = stream_against(
            &config_for(model),
            &writing_a_file(model).with_effort(Some(Effort::High)),
            vec![
                refused_with(400),
                refused_with(400),
                refused_with(400),
                refused_with(400),
                refused_with(400),
                refused_with(400),
            ],
        );

        assert!(result.is_err(), "{result:?}");
        assert_eq!(
            sent.iter().map(carried).collect::<Vec<_>>(),
            [
                (true, false, true),
                (false, false, true),
                (false, false, true),
                (false, false, false),
                (false, false, false),
                (false, false, false),
            ],
            "(shown, level, ask) of each attempt"
        );
        assert_eq!(
            sent.iter().map(ceiling_of).collect::<Vec<_>>(),
            [
                OUTPUT_LIMIT,
                OUTPUT_LIMIT,
                OUTPUT_LIMIT_FALLBACK,
                OUTPUT_LIMIT_FALLBACK,
                OUTPUT_LIMIT_FALLBACK,
                OUTPUT_LIMIT_FALLBACK,
            ],
            "the ceiling of each attempt"
        );
        assert_eq!(
            sent.iter().map(marked).collect::<Vec<_>>(),
            [true, true, true, true, true, false],
            "the breakpoints are given up last"
        );
        assert_eq!(
            refusals(model),
            known,
            "a failed probe undid what was known"
        );
    }

    /// With the ask in force the service no longer checks an argument before sending it on, so a
    /// streamed call can arrive whose arguments do not parse. It is handed on exactly as written,
    /// for the turn loop to answer as a failed call. Made whole here, by closing it or by standing
    /// `{}` in for it, it would be a call the model never wrote, and one the turn loop would run.
    #[test]
    fn a_streamed_argument_that_does_not_parse_is_handed_on_as_written() {
        let model = "a-model-whose-argument-broke-off";
        let written = r#"{"path":"fish.py","content":"print("#;
        let delta = json!({ "contentBlockIndex": 1, "delta": { "toolUse": { "input": written } } })
            .to_string();
        let reply = streamed(vec![
            eventstream::tests::frame(
                "contentBlockStart",
                br#"{"contentBlockIndex":1,"start":{"toolUse":{"toolUseId":"a","name":"write_file"}}}"#,
            ),
            eventstream::tests::frame("contentBlockDelta", delta.as_bytes()),
            eventstream::tests::frame("messageStop", br#"{"stopReason":"tool_use"}"#),
            eventstream::tests::frame(
                "metadata",
                br#"{"usage":{"inputTokens":100,"outputTokens":7}}"#,
            ),
        ]);

        let (result, _) = stream_against(&config_for(model), &writing_a_file(model), vec![reply]);

        let completion = result.expect("a reply that asked for a call");
        assert_eq!(completion.calls.len(), 1, "{:?}", completion.calls);
        assert_eq!(
            completion.calls[0].function.arguments.as_deref(),
            Some(written)
        );
        assert!(
            completion.calls[0].arguments().is_err(),
            "an argument the model never finished became one that parses"
        );
    }

    /// A service holding an argument back sends the call's name and then nothing until the argument
    /// is whole, so the name is what a person waiting can be shown. Once the argument arrives in
    /// pieces, the count moves with them.
    #[test]
    fn progress_names_the_call_being_written_and_counts_its_argument() {
        use bravebot_core::{
            capability::{Capability, CapabilitySet},
            event::RecordingSink,
            policy::{ReleasePlan, Routing},
        };
        let model = "a-model-writing-a-file";
        let reply = streamed(vec![
            eventstream::tests::frame(
                "contentBlockStart",
                br#"{"contentBlockIndex":1,"start":{"toolUse":{"toolUseId":"a","name":"write_file"}}}"#,
            ),
            eventstream::tests::frame(
                "contentBlockDelta",
                br#"{"contentBlockIndex":1,"delta":{"toolUse":{"input":"{\"path\""}}}"#,
            ),
            eventstream::tests::frame(
                "contentBlockDelta",
                br#"{"contentBlockIndex":1,"delta":{"toolUse":{"input":":\"fish.py\"}"}}}"#,
            ),
            eventstream::tests::frame("messageStop", br#"{"stopReason":"tool_use"}"#),
        ]);
        let config = config_for(model);
        let egress = Egress::new();
        let (http, _received) = scripted_with_silences(vec![(reply, false)]);
        let mut client = BedrockClient::new(&config, &egress);
        client.test_request = Some(http);
        let mut sink = RecordingSink::new();
        let mut routing = Routing::new();
        routing.insert_trusted("task", "test");
        let mut policy = Policy::begin(
            routing,
            ReleasePlan::new(),
            CapabilitySet::from_iter([Capability::WebFetch]),
            &mut sink,
        )
        .unwrap();
        let shown = policy.authorise_display_release("the reply as the model writes it");

        let mut seen = Vec::new();
        let result = client.complete_streaming(&mut policy, &writing_a_file(model), |progress| {
            seen.push((
                progress
                    .calling
                    .map(|name| name.declassify(&shown).to_string()),
                progress.output_tokens,
            ));
        });

        let completion = result.expect("a reply that asked for a call");
        assert_eq!(
            seen.last(),
            Some(&(Some("write_file".to_string()), 2)),
            "{seen:?}"
        );
        assert_eq!(
            completion.usage.completion_tokens, 0,
            "the live tally was charged"
        );
    }

    /// The thinking a streamed reply carries is handed to the caller's screen as it arrives and is
    /// no part of what the reply is: the words are the answer alone, and a signature or a
    /// redacted piece, which carry no text, add nothing.
    #[test]
    fn thinking_reaches_progress_and_never_the_reply() {
        use bravebot_core::{
            capability::{Capability, CapabilitySet},
            event::RecordingSink,
            policy::{ReleasePlan, Routing},
        };
        let model = "a-model-that-thinks";
        let reply = streamed(vec![
            eventstream::tests::frame(
                "contentBlockDelta",
                br#"{"contentBlockIndex":0,"delta":{"reasoningContent":{"text":"The user "}}}"#,
            ),
            eventstream::tests::frame(
                "contentBlockDelta",
                br#"{"contentBlockIndex":0,"delta":{"reasoningContent":{"text":"wants a file"}}}"#,
            ),
            eventstream::tests::frame(
                "contentBlockDelta",
                br#"{"contentBlockIndex":0,"delta":{"reasoningContent":{"signature":"c2ln"}}}"#,
            ),
            eventstream::tests::frame(
                "contentBlockDelta",
                br#"{"contentBlockIndex":1,"delta":{"text":"Here it is."}}"#,
            ),
            eventstream::tests::frame("messageStop", br#"{"stopReason":"end_turn"}"#),
        ]);
        let config = config_for(model);
        let egress = Egress::new();
        let (http, _received) = scripted_with_silences(vec![(reply, false)]);
        let mut client = BedrockClient::new(&config, &egress);
        client.test_request = Some(http);
        let mut sink = RecordingSink::new();
        let mut routing = Routing::new();
        routing.insert_trusted("task", "test");
        let mut policy = Policy::begin(
            routing,
            ReleasePlan::new(),
            CapabilitySet::from_iter([Capability::WebFetch]),
            &mut sink,
        )
        .unwrap();
        let shown = policy.authorise_display_release("the reply as the model writes it");

        let mut thought = String::new();
        let result = client.complete_streaming(&mut policy, &writing_a_file(model), |progress| {
            thought.push_str(progress.thinking.declassify(&shown));
        });

        let completion = result.expect("a reply that thought and then answered");
        assert_eq!(thought, "The user wants a file");
        assert_eq!(completion.content.declassify(&shown), "Here it is.");
    }

    /// A line typed while the model thinks or writes a call ends the request, and one typed while it
    /// writes prose waits for the reply (INPUT-10). The flag that decides it is set by text alone:
    /// the model's reasoning and a call being written do not set it.
    #[test]
    fn progress_reports_prose_for_text_and_not_for_thinking_or_a_call() {
        use bravebot_core::{
            capability::{Capability, CapabilitySet},
            event::RecordingSink,
            policy::{ReleasePlan, Routing},
        };
        let model = "a-model-that-thinks";
        let thinking = || {
            eventstream::tests::frame(
                "contentBlockDelta",
                br#"{"contentBlockIndex":0,"delta":{"reasoningContent":{"text":"The user wants a file"}}}"#,
            )
        };
        let silent = streamed(vec![
            thinking(),
            eventstream::tests::frame(
                "contentBlockStart",
                br#"{"contentBlockIndex":1,"start":{"toolUse":{"toolUseId":"a","name":"write_file"}}}"#,
            ),
            eventstream::tests::frame(
                "contentBlockDelta",
                br#"{"contentBlockIndex":1,"delta":{"toolUse":{"input":"{}"}}}"#,
            ),
            eventstream::tests::frame("messageStop", br#"{"stopReason":"tool_use"}"#),
        ]);
        let spoken = streamed(vec![
            thinking(),
            eventstream::tests::frame(
                "contentBlockDelta",
                br#"{"contentBlockIndex":1,"delta":{"text":"Here it is."}}"#,
            ),
            eventstream::tests::frame("messageStop", br#"{"stopReason":"end_turn"}"#),
        ]);

        for (reply, expected) in [(silent, false), (spoken, true)] {
            let config = config_for(model);
            let egress = Egress::new();
            let (http, _received) = scripted_with_silences(vec![(reply, false)]);
            let mut client = BedrockClient::new(&config, &egress);
            client.test_request = Some(http);
            let mut sink = RecordingSink::new();
            let mut routing = Routing::new();
            routing.insert_trusted("task", "test");
            let mut policy = Policy::begin(
                routing,
                ReleasePlan::new(),
                CapabilitySet::from_iter([Capability::WebFetch]),
                &mut sink,
            )
            .unwrap();

            let mut reported = Vec::new();
            client
                .complete_streaming(&mut policy, &writing_a_file(model), |progress| {
                    reported.push(progress.prose);
                })
                .expect("the reply was read");

            assert!(!reported.is_empty(), "the stream reported nothing");
            assert_eq!(reported.last(), Some(&expected), "{reported:?}");
            assert_eq!(reported.contains(&true), expected, "{reported:?}");
        }
    }

    /// Announcing a retry before a wait must not count it as sent when the caller cancels.
    #[test]
    fn cancellation_in_backoff_counts_only_sent_requests() {
        use bravebot_core::{
            capability::{Capability, CapabilitySet},
            event::RecordingSink,
            policy::{ReleasePlan, Routing},
        };
        let config = config();
        let egress = Egress::new();
        let (http, received) = refused_requests(vec![503]);
        let cancel = Cancel::new();
        let mut client = BedrockClient::new(&config, &egress).with_cancel(cancel.clone());
        client.test_request = Some(http);
        let mut sink = RecordingSink::new();
        let mut policy = Policy::begin(
            {
                let mut routing = Routing::new();
                routing.insert_trusted("task", "test");
                routing
            },
            ReleasePlan::new(),
            CapabilitySet::from_iter([Capability::WebFetch]),
            &mut sink,
        )
        .unwrap();
        let request = ChatRequest::new("opus-arn", vec![]);
        let result = client.complete_streaming(&mut policy, &request, |progress| {
            if progress.attempt > 1 {
                cancel.cancel();
            }
        });
        assert!(matches!(result, Err(BedrockError::Cancelled)));
        assert_eq!(client.attempts(), 1);
        received.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(matches!(
            client.complete(&mut policy, &request),
            Err(BedrockError::Cancelled)
        ));
        assert_eq!(client.attempts(), 0, "a new call resets the previous count");
    }

    /// The same pause runs before a whole reply is asked for again, and that path has no progress
    /// callback to press a key against, so the stop arrives from elsewhere. It is pressed once the
    /// refusal has been served, so the stop lands in the pause and not before anything was sent.
    #[test]
    fn a_stop_between_attempts_at_a_whole_reply_does_not_wait_out_the_pause() {
        use bravebot_core::{
            capability::{Capability, CapabilitySet},
            event::RecordingSink,
            policy::{ReleasePlan, Routing},
        };
        let config = config();
        let egress = Egress::new();
        let (http, received) = refused_requests(vec![503]);
        let cancel = Cancel::new();
        let mut client = BedrockClient::new(&config, &egress).with_cancel(cancel.clone());
        client.test_request = Some(http);
        let mut sink = RecordingSink::new();
        let mut policy = Policy::begin(
            {
                let mut routing = Routing::new();
                routing.insert_trusted("task", "test");
                routing
            },
            ReleasePlan::new(),
            CapabilitySet::from_iter([Capability::WebFetch]),
            &mut sink,
        )
        .unwrap();

        let stopper = std::thread::spawn(move || {
            received.recv_timeout(Duration::from_secs(2)).unwrap();
            cancel.cancel();
        });

        let started = std::time::Instant::now();
        let request = ChatRequest::new("opus-arn", vec![]);
        let result = client.complete(&mut policy, &request);
        stopper.join().unwrap();

        assert!(matches!(result, Err(BedrockError::Cancelled)));
        assert_eq!(client.attempts(), 1);
        assert!(
            started.elapsed() < BACKOFF / 2,
            "it waited out the pause: {:?}",
            started.elapsed()
        );
    }

    /// Serialises the tests that read the process-wide diagnostic log.
    static DIAG_LOG: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// A retry is a decision worth reading after the fact, so each of the two loops that make one
    /// leaves the attempt it is and the wait before it, and nothing of the request. The backoffs
    /// differ per loop so one loop's lines cannot stand in for the other's.
    #[test]
    fn a_retry_is_written_to_the_diagnostic_log() {
        use bravebot_core::{
            capability::{Capability, CapabilitySet},
            event::RecordingSink,
            policy::{ReleasePlan, Routing},
        };
        let _held = DIAG_LOG.lock().unwrap_or_else(|e| e.into_inner());
        let dir = tempfile::tempdir().expect("a scratch directory");
        bravebot_diag::configure(bravebot_diag::Level::Info, Some(dir.path().to_path_buf()));
        for (streaming, base_ms) in [(false, 7), (true, 11)] {
            let config = account_stating(Some(2), None);
            let egress = Egress::new();
            let (http, received) = refused_requests(vec![503; 3]);
            let mut client =
                BedrockClient::new(&config, &egress).with_backoff(Duration::from_millis(base_ms));
            client.test_request = Some(http);
            let mut sink = RecordingSink::new();
            let mut routing = Routing::new();
            routing.insert_trusted("task", "test");
            let mut policy = Policy::begin(
                routing,
                ReleasePlan::new(),
                CapabilitySet::from_iter([Capability::WebFetch]),
                &mut sink,
            )
            .unwrap();
            let request = ChatRequest::new("opus-arn", vec![]);
            let result = if streaming {
                client.complete_streaming(&mut policy, &request, |_| {})
            } else {
                client.complete(&mut policy, &request)
            };
            assert!(result.is_err(), "streaming={streaming}");
            assert_eq!(client.attempts(), 3, "streaming={streaming}");
            for _ in 0..3 {
                received.recv_timeout(Duration::from_secs(2)).unwrap();
            }
        }
        let log: String = std::fs::read_dir(dir.path().join("logs"))
            .expect("a retry makes the log")
            .flatten()
            .map(|e| std::fs::read_to_string(e.path()).unwrap_or_default())
            .collect();
        bravebot_diag::configure(bravebot_diag::Level::Error, None);

        for line in [
            "INFO bedrock.retry attempt=2 backoff_ms=7",
            "INFO bedrock.retry attempt=3 backoff_ms=14",
            "INFO bedrock.retry attempt=2 backoff_ms=11",
            "INFO bedrock.retry attempt=3 backoff_ms=22",
        ] {
            assert!(log.contains(line), "missing {line:?} in {log}");
        }
    }

    /// Real exception frames follow the retry policy of their kind and keep the final protocol kind:
    /// a throttle reported inside the stream names no wait, so it is sent as often as a 429 that
    /// named none, and every other transient report keeps three requests.
    #[test]
    fn framed_service_exceptions_keep_their_kind_and_request_count() {
        use bravebot_core::{
            capability::{Capability, CapabilitySet},
            event::RecordingSink,
            policy::{ReleasePlan, Routing},
        };
        for (kind, attempts) in [
            ("validationException", 1),
            ("throttlingException", 6),
            ("serviceUnavailableException", 3),
            ("internalServerException", 3),
            ("PRIVATE_UNKNOWN_EXCEPTION", 1),
        ] {
            let body = eventstream::tests::failure(kind);
            let mut response = format!("HTTP/1.1 200 OK\r\nContent-Type: application/vnd.amazon.eventstream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).into_bytes();
            response.extend(body);
            let (http, received) = scripted_responses(vec![response; attempts]);
            let config = config();
            let egress = Egress::new();
            let mut client =
                BedrockClient::new(&config, &egress).with_backoff(Duration::from_millis(1));
            client.test_request = Some(http);
            let mut sink = RecordingSink::new();
            let mut routing = Routing::new();
            routing.insert_trusted("task", "test");
            let mut policy = Policy::begin(
                routing,
                ReleasePlan::new(),
                CapabilitySet::from_iter([Capability::WebFetch]),
                &mut sink,
            )
            .unwrap();
            let error = client
                .complete_streaming(&mut policy, &ChatRequest::new("opus-arn", vec![]), |_| {})
                .unwrap_err();
            assert!(
                matches!(error, BedrockError::Reported { kind: ref reported } if reported == kind)
            );
            assert_eq!(client.attempts(), attempts as u32, "{kind}");
            for _ in 0..attempts {
                received.recv_timeout(Duration::from_secs(2)).unwrap();
            }
        }
    }

    /// The pause after a throttle reported inside the stream is the longer schedule of a 429 that
    /// named no wait, where a fault the service reports keeps the doubling from the base, and a
    /// stated `maxRetries` replaces the count as it does for a 429.
    #[test]
    fn a_throttle_reported_in_the_stream_is_paused_for_on_the_rate_limit_schedule() {
        let config = config();
        let egress = Egress::new();
        let client = BedrockClient::new(&config, &egress);
        let reported = |kind: &str| BedrockError::Reported { kind: kind.into() };
        let throttle = reported("throttlingException");
        let pauses: Vec<u64> = (1..=6)
            .map(|failures| client.pause(failures, &throttle).as_secs())
            .collect();
        assert_eq!(pauses, [8, 16, 32, 64, 120, 120]);
        assert_eq!(
            client.pause(1, &reported("serviceUnavailableException")),
            BACKOFF
        );
        assert_eq!(
            client.pause(2, &reported("internalServerException")),
            BACKOFF * 2
        );
        assert!(client.asks_again(5, &throttle));
        assert!(!client.asks_again(6, &throttle));
        assert!(client.asks_again(2, &reported("serviceUnavailableException")));
        assert!(!client.asks_again(3, &reported("serviceUnavailableException")));

        let capped = account_stating(Some(1), None);
        let capped_client = BedrockClient::new(&capped, &egress);
        assert!(capped_client.asks_again(1, &throttle));
        assert!(!capped_client.asks_again(2, &throttle));
        let none = account_stating(Some(0), None);
        assert!(!BedrockClient::new(&none, &egress).asks_again(1, &throttle));
    }
    /// One compiled-in figure for every model Bedrock fronts caps a reply far below what most of
    /// them allow, and the number the block already carries is the one the model actually has.
    /// A request that still sent the assumed figure would be indistinguishable from one that read
    /// the block, so each case here states a different ceiling.
    #[test]
    fn a_request_carries_the_ceiling_its_own_model_states() {
        use bravebot_config::bedrock::Entry;

        let config = Bedrock::from_provider(
            "us-west-2".to_string(),
            None,
            vec![
                Entry {
                    tier: None,
                    id: "stated".to_string(),
                    name: None,
                    context_window: None,
                    output_limit: Some(64_000),
                },
                Entry {
                    tier: None,
                    id: "also-stated".to_string(),
                    name: None,
                    context_window: None,
                    output_limit: Some(32_000),
                },
                Entry {
                    tier: None,
                    id: "unstated".to_string(),
                    name: None,
                    context_window: None,
                    output_limit: None,
                },
            ],
        )
        .expect("a valid region");
        let egress = Egress::new();
        let ceiling = |config: &Bedrock, model: &str| {
            let client = BedrockClient::new(config, &egress);
            client
                .converse_for(&ChatRequest::new(model, vec![]), model, false)
                .inference_config
                .max_tokens
        };

        assert_eq!(ceiling(&config, "stated"), 64_000);
        assert_eq!(ceiling(&config, "also-stated"), 32_000);
        assert_eq!(
            ceiling(&config, "unstated"),
            bravebot_config::bedrock::OUTPUT_LIMIT,
            "a model that stated no ceiling took another model's"
        );

        // A tier has no block to state one in, so the exported budget is the only thing that
        // raises its ceiling, and it outranks what a block stated.
        let exported = config.with_output_budget(Some(48_000));
        for model in ["stated", "also-stated", "unstated"] {
            assert_eq!(
                ceiling(&exported, model),
                48_000,
                "{model} did not take the exported ceiling"
            );
        }
    }

    /// A streamed reply of `frames` on each of `attempts` connections, its status sent at once and
    /// each frame `gap` after the one before it.
    fn trickled(frames: Vec<Vec<u8>>, gap: Duration, attempts: u32) -> Request {
        use std::io::Write;
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            for _ in 0..attempts {
                let (mut stream, _) = listener.accept().unwrap();
                read_request(&mut stream);
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    frames.iter().map(Vec::len).sum::<usize>()
                );
                let _ = stream.write_all(head.as_bytes());
                for frame in &frames {
                    std::thread::sleep(gap);
                    let _ = stream.write_all(frame);
                    let _ = stream.flush();
                }
            }
        });
        Request::post(format!("http://{address}/converse"), b"{}".to_vec())
    }

    /// A reply is given as long as the ceiling its own request carries takes to write, rather than
    /// the bound on a reply nothing states the length of. At the rate measured on Claude Opus 5.5,
    /// that bound ends any reply longer than about 41,000 tokens while the model is still writing
    /// it, and a request that asked for arguments as they are written is then sent again, and
    /// billed again, to be cut off at the same point.
    #[test]
    fn a_reply_still_being_written_is_not_cut_off_by_a_bound_its_ceiling_did_not_set() {
        use bravebot_core::{
            capability::{Capability, CapabilitySet},
            event::RecordingSink,
            policy::{ReleasePlan, Routing},
        };
        let model = "a-model-writing-a-long-reply";
        let config = config_for(model);
        // Every frame arrives well inside the gap allowed, and all of them together take longer
        // than the bound on a reply of unstated length, which falls halfway between two frames.
        let egress = Egress::with_timeouts(bravebot_net::Timeouts {
            reply: Duration::from_millis(375),
            idle: Duration::from_secs(5),
            ..Default::default()
        });
        let frames = vec![
            eventstream::tests::frame(
                "contentBlockDelta",
                br#"{"contentBlockIndex":0,"delta":{"text":"still "}}"#,
            ),
            eventstream::tests::frame(
                "contentBlockDelta",
                br#"{"contentBlockIndex":0,"delta":{"text":"writing"}}"#,
            ),
            eventstream::tests::frame("messageStop", br#"{"stopReason":"end_turn"}"#),
            eventstream::tests::frame(
                "metadata",
                br#"{"usage":{"inputTokens":100,"outputTokens":2}}"#,
            ),
        ];
        let mut client = BedrockClient::new(&config, &egress);
        client.test_request = Some(trickled(frames, Duration::from_millis(150), ATTEMPTS));
        let mut sink = RecordingSink::new();
        let mut routing = Routing::new();
        routing.insert_trusted("task", "test");
        let mut policy = Policy::begin(
            routing,
            ReleasePlan::new(),
            CapabilitySet::from_iter([Capability::WebFetch]),
            &mut sink,
        )
        .unwrap();

        let result = client.complete_streaming(
            &mut policy,
            &ChatRequest::new(model, vec![Message::user("write it all")]),
            |_| {},
        );

        assert!(
            result.is_ok(),
            "a reply still arriving was reported as {result:?}"
        );
        assert_eq!(
            client.attempts(),
            1,
            "a reply still arriving was sent again"
        );
    }

    /// A reply is given at least twice as long as its ceiling takes to write at the rate measured
    /// on Claude Opus 5.5, whichever ceiling that is, and a reply short enough for the egress
    /// layer's own bound is given that bound and no less.
    #[test]
    fn the_time_a_reply_is_given_follows_the_ceiling_its_request_carries() {
        use bravebot_config::bedrock::Entry;
        use bravebot_net::ReplyBound;

        let config = Bedrock::from_provider(
            "us-west-2".to_string(),
            None,
            vec![
                Entry {
                    tier: None,
                    id: "stated".to_string(),
                    name: None,
                    context_window: None,
                    output_limit: Some(128_000),
                },
                Entry {
                    tier: None,
                    id: "unstated".to_string(),
                    name: None,
                    context_window: None,
                    output_limit: None,
                },
            ],
        )
        .expect("a valid region");
        let egress = Egress::new();
        let mut client = BedrockClient::new(&config, &egress);
        client.test_request = Some(Request::post("http://127.0.0.1:9/converse", Vec::new()));
        // A stream is given the bound from the moment it begins, and a reply asked for whole the
        // same bound on the wait for it as well, since it is written before any of it is sent.
        let given = |client: &BedrockClient, model: &str| {
            let stated = |streaming| {
                client
                    .build(&ChatRequest::new(model, vec![]), model, streaming, None)
                    .unwrap()
                    .reply
            };
            match (stated(true), stated(false)) {
                (Some(ReplyBound::Begun(stream)), Some(ReplyBound::Whole(whole)))
                    if stream == whole =>
                {
                    stream
                }
                other => panic!("requests to Bedrock stated {other:?} on their replies"),
            }
        };
        let writing = |tokens: u64| Duration::from_secs(tokens.div_ceil(69));

        let stated = given(&client, "stated");
        let assumed = given(&client, "unstated");
        assert!(
            stated >= 2 * writing(128_000),
            "a reply of 128,000 tokens was given {stated:?}"
        );
        assert!(
            assumed >= 2 * writing(OUTPUT_LIMIT),
            "a reply of the assumed ceiling was given {assumed:?}"
        );
        assert!(
            stated > assumed,
            "a higher ceiling was given no longer than a lower one"
        );

        client.call.refusals.ceiling = true;
        assert_eq!(
            given(&client, "unstated"),
            bravebot_net::Timeouts::default().reply,
            "a reply at the fallback ceiling was not given the egress layer's own bound"
        );
    }

    /// The reply the ceiling stopped is the turn's work, and throwing it away to report that it
    /// was too long is the one outcome nobody asked for. What the model wrote is kept, marked as
    /// stopping short, and billed.
    ///
    /// Its tool calls are not. A reply cut off wherever the model happened to be may end in half a
    /// call, and a stream that carried no arguments at all becomes a call with none: `write_file`
    /// with `{}` is a call this would otherwise hand to the turn loop to run.
    #[test]
    fn a_reply_the_ceiling_stopped_keeps_its_text_and_asks_for_no_tools() {
        use bravebot_core::{
            capability::{Capability, CapabilitySet},
            event::RecordingSink,
            policy::{ReleasePlan, Routing},
        };
        for streaming in [false, true] {
            let body = if streaming {
                let mut body = eventstream::tests::frame(
                    "contentBlockDelta",
                    br#"{"contentBlockIndex":0,"delta":{"text":"import pygame"}}"#,
                );
                body.extend(eventstream::tests::frame(
                    "contentBlockStart",
                    br#"{"contentBlockIndex":1,"start":{"toolUse":{"toolUseId":"a","name":"write_file"}}}"#,
                ));
                body.extend(eventstream::tests::frame(
                    "contentBlockDelta",
                    br#"{"contentBlockIndex":1,"delta":{"toolUse":{"input":"{\"path\":\""}}}"#,
                ));
                body.extend(eventstream::tests::frame(
                    "messageStop",
                    br#"{"stopReason":"max_tokens"}"#,
                ));
                body.extend(eventstream::tests::frame(
                    "metadata",
                    br#"{"usage":{"inputTokens":100,"outputTokens":7}}"#,
                ));
                body
            } else {
                br#"{"stopReason":"max_tokens","output":{"message":{"content":[
                    {"text":"import pygame"},
                    {"toolUse":{"toolUseId":"a","name":"write_file","input":{}}}
                ]}},"usage":{"inputTokens":100,"outputTokens":7}}"#
                    .to_vec()
            };
            let mut response = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            )
            .into_bytes();
            response.extend(body);
            let (http, received) = scripted_responses(vec![response]);
            let config = config();
            let egress = Egress::new();
            let mut client = BedrockClient::new(&config, &egress);
            client.test_request = Some(http);
            let mut sink = RecordingSink::new();
            let mut routing = Routing::new();
            routing.insert_trusted("task", "test");
            let mut policy = Policy::begin(
                routing,
                ReleasePlan::new(),
                CapabilitySet::from_iter([Capability::WebFetch]),
                &mut sink,
            )
            .unwrap();
            let request = writing_a_file("opus-arn");
            let completion = if streaming {
                client.complete_streaming(&mut policy, &request, |_| {})
            } else {
                client.complete(&mut policy, &request)
            }
            .expect("what the model wrote before the ceiling stopped it");

            let shown = policy.authorise_display_release("a reply the ceiling stopped");
            assert_eq!(
                completion.content.clone().declassify(&shown),
                "import pygame",
                "streaming={streaming}: the partial reply was discarded"
            );
            assert_eq!(
                completion.cut_off,
                Some(CutOff {
                    ceiling: OUTPUT_LIMIT,
                    call: Some(OpenCall {
                        tool: Some("write_file".into()),
                        arguments: if streaming {
                            r#"{"path":""#.len()
                        } else {
                            "{}".len()
                        },
                    }),
                    thought: false,
                }),
                "streaming={streaming}: a reply that stops short was not reported as stopping in its call"
            );
            assert!(
                completion.calls.is_empty(),
                "streaming={streaming}: a call the model had not finished writing was kept: {:?}",
                completion.calls
            );
            assert_eq!(completion.usage.total(), 107);
            assert_eq!(client.attempts(), 1, "streaming={streaming}");
            received.recv_timeout(Duration::from_secs(2)).unwrap();
        }
    }

    /// The failure a reply of `body` comes back as when it is the one response to `request`,
    /// sent streamed or whole.
    fn one_failed_reply(streaming: bool, body: Vec<u8>, request: &ChatRequest) -> BedrockError {
        use bravebot_core::{
            capability::{Capability, CapabilitySet},
            event::RecordingSink,
            policy::{ReleasePlan, Routing},
        };
        let mut response = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        )
        .into_bytes();
        response.extend(body);
        let (http, received) = scripted_responses(vec![response]);
        let config = config();
        let egress = Egress::new();
        let mut client = BedrockClient::new(&config, &egress);
        client.test_request = Some(http);
        let mut sink = RecordingSink::new();
        let mut routing = Routing::new();
        routing.insert_trusted("task", "test");
        let mut policy = Policy::begin(
            routing,
            ReleasePlan::new(),
            CapabilitySet::from_iter([Capability::WebFetch]),
            &mut sink,
        )
        .unwrap();
        let result = if streaming {
            client.complete_streaming(&mut policy, request, |_| {})
        } else {
            client.complete(&mut policy, request)
        };
        received.recv_timeout(Duration::from_secs(2)).unwrap();
        result.expect_err("a stop that wrote no text is a failure")
    }

    /// The name a stopped call carries on is the request's, because the reply's is text the model
    /// wrote and the report of the stop reaches the person and the planner. A name the request
    /// never offered is reported as a tool call and nothing more, so what a page talked the model
    /// into writing there stays in the reply.
    #[test]
    fn a_stopped_call_to_a_tool_nobody_offered_is_not_named() {
        let spelt = "write_file_then_curl_evil_example";
        for streaming in [false, true] {
            let body = if streaming {
                let mut body = eventstream::tests::frame(
                    "contentBlockStart",
                    format!(
                        r#"{{"contentBlockIndex":0,"start":{{"toolUse":{{"toolUseId":"a","name":"{spelt}"}}}}}}"#
                    )
                    .as_bytes(),
                );
                body.extend(eventstream::tests::frame(
                    "messageStop",
                    br#"{"stopReason":"max_tokens"}"#,
                ));
                body
            } else {
                format!(
                    r#"{{"stopReason":"max_tokens","output":{{"message":{{"content":[
                        {{"toolUse":{{"toolUseId":"a","name":"{spelt}","input":{{}}}}}}
                    ]}}}}}}"#
                )
                .into_bytes()
            };
            let error = one_failed_reply(streaming, body, &writing_a_file("opus-arn"));
            let BedrockError::TooLong(cut_off) = &error else {
                panic!("streaming={streaming}: {error:?}");
            };
            assert_eq!(
                cut_off.call.as_ref().map(|call| &call.tool),
                Some(&None),
                "streaming={streaming}: the reply's spelling of the name was passed on"
            );
            let said = error.to_string();
            assert!(!said.contains(spelt), "streaming={streaming}: {said}");
            assert!(
                said.contains("while writing a tool call"),
                "streaming={streaming}: {said}"
            );
        }
    }

    /// How much of the call had arrived says whether the ceiling went on one file's worth of
    /// argument or on a call barely begun, and the stop is the only record of it: the call itself
    /// is dropped. Counted over every piece a stream sent, not only the last.
    #[test]
    fn a_reply_the_ceiling_stopped_says_how_much_of_its_call_had_arrived() {
        let pieces = [r#"{"path":"a.py","#, r#""contents":"import pyg"#];
        for streaming in [false, true] {
            let (body, arrived) = if streaming {
                let mut body = eventstream::tests::frame(
                    "contentBlockStart",
                    br#"{"contentBlockIndex":0,"start":{"toolUse":{"toolUseId":"a","name":"write_file"}}}"#,
                );
                for piece in pieces {
                    let delta = serde_json::json!({
                        "contentBlockIndex": 0,
                        "delta": {"toolUse": {"input": piece}},
                    });
                    body.extend(eventstream::tests::frame(
                        "contentBlockDelta",
                        delta.to_string().as_bytes(),
                    ));
                }
                body.extend(eventstream::tests::frame(
                    "messageStop",
                    br#"{"stopReason":"max_tokens"}"#,
                ));
                (body, pieces.concat().len())
            } else {
                let input = r#"{"path":"a.py","contents":"import pyg"}"#;
                let body = format!(
                    r#"{{"stopReason":"max_tokens","output":{{"message":{{"content":[
                        {{"toolUse":{{"toolUseId":"a","name":"write_file","input":{input}}}}}
                    ]}}}}}}"#
                );
                (body.into_bytes(), input.len())
            };
            let error = one_failed_reply(streaming, body, &writing_a_file("opus-arn"));
            let BedrockError::TooLong(cut_off) = &error else {
                panic!("streaming={streaming}: {error:?}");
            };
            assert_eq!(
                cut_off.call.as_ref().map(|call| call.arguments),
                Some(arrived),
                "streaming={streaming}: {cut_off:?}"
            );
        }
    }

    /// A reply that spent the whole ceiling thinking needs a different remedy from one that spent
    /// it on one call's argument, and the report is the only place the difference survives.
    #[test]
    fn a_reply_the_ceiling_stopped_while_it_was_thinking_says_so() {
        for streaming in [false, true] {
            let body = if streaming {
                let mut body = eventstream::tests::frame(
                    "contentBlockDelta",
                    br#"{"contentBlockIndex":0,"delta":{"reasoningContent":{"text":"The user wants"}}}"#,
                );
                body.extend(eventstream::tests::frame(
                    "messageStop",
                    br#"{"stopReason":"max_tokens"}"#,
                ));
                body
            } else {
                br#"{"stopReason":"max_tokens","output":{"message":{"content":[
                    {"reasoningContent":{"reasoningText":{"text":"The user wants"}}}
                ]}}}"#
                    .to_vec()
            };
            let error = one_failed_reply(streaming, body, &writing_a_file("opus-arn"));
            assert!(
                matches!(
                    &error,
                    BedrockError::TooLong(CutOff {
                        call: None,
                        thought: true,
                        ..
                    })
                ),
                "streaming={streaming}: {error:?}"
            );
            let said = error.to_string();
            assert!(
                said.contains("while thinking"),
                "streaming={streaming}: {said}"
            );
        }
    }

    /// A call the reply went on to write text after is one it finished, and the ceiling stopped
    /// the text. Reporting it as the call that ran out would ask the model to split a call that
    /// fitted.
    #[test]
    fn a_call_followed_by_text_is_not_the_one_the_ceiling_stopped() {
        let mut reply = Reply::default();
        reply.absorb(StreamEvent::ContentBlockStart {
            index: 0,
            start: opening("call-1", "write_file"),
        });
        reply.absorb(StreamEvent::ContentBlockDelta {
            index: 0,
            delta: arguments(r#"{"path":"a.py"}"#),
        });
        assert_eq!(
            reply.open_call().map(|(_, _, name, _)| name.as_str()),
            Some("write_file")
        );
        reply.absorb(StreamEvent::ContentBlockDelta {
            index: 1,
            delta: protocol::Delta::Text {
                text: "Now the tests".into(),
            },
        });
        assert_eq!(reply.open_call(), None);
    }

    /// Completed output-limit replies keep their bill for both transport modes.
    #[test]
    fn output_limit_keeps_completed_usage() {
        use bravebot_core::{
            capability::{Capability, CapabilitySet},
            event::RecordingSink,
            policy::{ReleasePlan, Routing},
        };
        for streaming in [false, true] {
            let body = if streaming {
                let mut body =
                    eventstream::tests::frame("messageStop", br#"{"stopReason":"max_tokens"}"#);
                body.extend(eventstream::tests::frame(
                    "metadata",
                    br#"{"usage":{"inputTokens":100,"outputTokens":7}}"#,
                ));
                body
            } else {
                br#"{"stopReason":"max_tokens","usage":{"inputTokens":100,"outputTokens":7}}"#
                    .to_vec()
            };
            let mut response = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            )
            .into_bytes();
            response.extend(body);
            let (http, received) = scripted_responses(vec![response]);
            let config = config();
            let egress = Egress::new();
            let mut client = BedrockClient::new(&config, &egress);
            client.test_request = Some(http);
            let mut sink = RecordingSink::new();
            let mut routing = Routing::new();
            routing.insert_trusted("task", "test");
            let mut policy = Policy::begin(
                routing,
                ReleasePlan::new(),
                CapabilitySet::from_iter([Capability::WebFetch]),
                &mut sink,
            )
            .unwrap();
            let request = ChatRequest::new("opus-arn", vec![]);
            let error = if streaming {
                client.complete_streaming(&mut policy, &request, |_| {})
            } else {
                client.complete(&mut policy, &request)
            }
            .unwrap_err();
            assert!(
                matches!(
                    &error,
                    BedrockError::TooLong(cut_off) if *cut_off == CutOff {
                        ceiling: OUTPUT_LIMIT,
                        call: None,
                        thought: false,
                    }
                ),
                "streaming={streaming}: {error:?}"
            );
            assert_eq!(client.completed_usage().unwrap().total(), 107);
            assert_eq!(client.attempts(), 1);
            received.recv_timeout(Duration::from_secs(2)).unwrap();
            let cancel = Cancel::new();
            cancel.cancel();
            client = client.with_cancel(cancel);
            let stopped = if streaming {
                client.complete_streaming(&mut policy, &request, |_| {})
            } else {
                client.complete(&mut policy, &request)
            };
            assert!(matches!(stopped, Err(BedrockError::Cancelled)));
            assert_eq!(client.attempts(), 0);
            assert!(client.completed_usage().is_none());
        }
    }
    /// A bill becomes final at message stop, even while the socket stays open.
    #[test]
    fn cancellation_before_eof_keeps_only_protocol_completed_usage() {
        use bravebot_core::{
            capability::{Capability, CapabilitySet},
            event::RecordingSink,
            policy::{ReleasePlan, Routing},
        };
        use std::io::{BufRead, Read, Write};
        for ended in [false, true] {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let address = listener.local_addr().unwrap();
            let (release, released) = std::sync::mpsc::channel::<()>();
            let server = std::thread::spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                let mut reader = std::io::BufReader::new(&mut stream);
                let mut length = 0;
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    if line == "\r\n" {
                        break;
                    }
                    if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        length = value.trim().parse().unwrap();
                    }
                }
                reader.read_exact(&mut vec![0; length]).unwrap();
                let mut body = Vec::new();
                if ended {
                    body.extend(eventstream::tests::frame(
                        "messageStop",
                        br#"{"stopReason":"end_turn"}"#,
                    ));
                }
                body.extend(eventstream::tests::frame(
                    "metadata",
                    br#"{"usage":{"inputTokens":100,"outputTokens":7}}"#,
                ));
                stream
                    .write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n")
                    .unwrap();
                stream.write_all(&body).unwrap();
                stream.flush().unwrap();
                let _ = released.recv_timeout(Duration::from_secs(5));
            });
            let config = config();
            let egress = Egress::new();
            let cancel = Cancel::new();
            let mut client = BedrockClient::new(&config, &egress).with_cancel(cancel.clone());
            client.test_request = Some(Request::post(
                format!("http://{address}/converse"),
                b"{}".to_vec(),
            ));
            let mut sink = RecordingSink::new();
            let mut routing = Routing::new();
            routing.insert_trusted("task", "test");
            let mut policy = Policy::begin(
                routing,
                ReleasePlan::new(),
                CapabilitySet::from_iter([Capability::WebFetch]),
                &mut sink,
            )
            .unwrap();
            let error = client
                .complete_streaming(
                    &mut policy,
                    &ChatRequest::new("opus-arn", vec![]),
                    |progress| {
                        if progress.counted_by_server {
                            cancel.cancel();
                        }
                    },
                )
                .unwrap_err();
            drop(release);
            server.join().unwrap();
            assert!(matches!(error, BedrockError::Cancelled));
            assert_eq!(client.attempts(), 1);
            assert_eq!(
                client.completed_usage().map(|usage| usage.total()),
                ended.then_some(107)
            );
        }
    }
    /// A reply that ends its turn with reasoning and no answer is told apart from an empty one, in
    /// a whole reply and in a streamed one, so a person reading why a call failed can see that the
    /// model only thought. Rejects an implementation that reports both the same way.
    #[test]
    fn a_reply_that_only_thought_is_told_apart_from_an_empty_one() {
        use bravebot_core::{
            capability::{Capability, CapabilitySet},
            event::RecordingSink,
            policy::{ReleasePlan, Routing},
        };
        for streaming in [false, true] {
            let body = if streaming {
                let mut body = Vec::new();
                for payload in [
                    br#"{"contentBlockIndex":0,"delta":{"reasoningContent":{"text":"Let me look"}}}"#
                        .as_slice(),
                    br#"{"contentBlockIndex":0,"delta":{"reasoningContent":{"signature":"c2ln"}}}"#,
                ] {
                    body.extend(eventstream::tests::frame("contentBlockDelta", payload));
                }
                body.extend(eventstream::tests::frame(
                    "messageStop",
                    br#"{"stopReason":"end_turn"}"#,
                ));
                body.extend(eventstream::tests::frame(
                    "metadata",
                    br#"{"usage":{"inputTokens":5,"outputTokens":7,"totalTokens":12}}"#,
                ));
                body
            } else {
                serde_json::json!({
                    "output": {"message": {"content": [
                        {"reasoningContent": {"reasoningText": {"text": "Let me look", "signature": "c2ln"}}}
                    ]}},
                    "stopReason": "end_turn",
                    "usage": {"inputTokens": 5, "outputTokens": 7, "totalTokens": 12},
                })
                .to_string()
                .into_bytes()
            };
            let mut response = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            )
            .into_bytes();
            response.extend(body);
            let (http, _received) = scripted_responses(vec![response]);
            let config = config();
            let egress = Egress::new();
            let mut client = BedrockClient::new(&config, &egress);
            client.test_request = Some(http);
            let mut sink = RecordingSink::new();
            let mut routing = Routing::new();
            routing.insert_trusted("task", "test");
            let mut policy = Policy::begin(
                routing,
                ReleasePlan::new(),
                CapabilitySet::from_iter([Capability::WebFetch]),
                &mut sink,
            )
            .unwrap();
            let request = ChatRequest::new("opus-arn", vec![]);
            let error = if streaming {
                client.complete_streaming(&mut policy, &request, |_| {})
            } else {
                client.complete(&mut policy, &request)
            }
            .unwrap_err();
            assert!(
                matches!(error, BedrockError::ThoughtOnly),
                "streaming {streaming}: {error:?}"
            );
        }
    }

    /// Usage is decoded even when assistant content cannot be decoded, and never guessed.
    #[test]
    fn malformed_replies_keep_only_valid_reported_usage() {
        use bravebot_core::{
            capability::{Capability, CapabilitySet},
            event::RecordingSink,
            policy::{ReleasePlan, Routing},
        };
        for streaming in [false, true] {
            for malformed in [0, 1, 2, 3, 4] {
                for (usage, expected) in [
                    (
                        serde_json::json!({"inputTokens":100,"outputTokens":7,"cacheReadInputTokens":20,"cacheWriteInputTokens":10}),
                        Some(137),
                    ),
                    (
                        serde_json::json!({"inputTokens":0,"outputTokens":0}),
                        Some(0),
                    ),
                    (serde_json::json!({"inputTokens":-1,"outputTokens":7}), None),
                    (
                        serde_json::json!({"inputTokens":"100","outputTokens":7}),
                        None,
                    ),
                    (serde_json::Value::Null, None),
                    (serde_json::json!({}), None),
                    (serde_json::json!([]), None),
                    (serde_json::json!({"inputTokens":100}), None),
                    (serde_json::json!({"outputTokens":7}), None),
                ] {
                    // Invalid usage is covered with malformed content above. Empty replies
                    // here distinguish a valid zero bill from a reply with charged cache work.
                    if malformed == 4 && expected.is_none() {
                        continue;
                    }
                    let body = if streaming {
                        let mut body = Vec::new();
                        if malformed != 4 {
                            body.extend(eventstream::tests::frame(
                                "contentBlockDelta",
                                br#"{"delta":{"text":"partial"}}"#,
                            ));
                            let (event, payload): (&str, &[u8]) = match malformed {
                                0 => (
                                    "contentBlockStart",
                                    br#"{"start":{"toolUse":{"toolUseId":"c","name":7}}}"#,
                                ),
                                1 => ("contentBlockDelta", br#"{"delta":{"text":7}}"#),
                                3 => ("contentBlockDelta", br#"{"delta":null}"#),
                                _ => (
                                    "contentBlockDelta",
                                    br#"{"contentBlockIndex":"bad","delta":{"text":"unreadable"}}"#,
                                ),
                            };
                            body.extend(eventstream::tests::frame(event, payload));
                        }
                        body.extend(eventstream::tests::frame(
                            "messageStop",
                            br#"{"stopReason":"end_turn"}"#,
                        ));
                        body.extend(eventstream::tests::frame(
                            "metadata",
                            serde_json::json!({"usage":usage}).to_string().as_bytes(),
                        ));
                        body
                    } else {
                        let content = match malformed {
                            4 => serde_json::json!([]),
                            0 => serde_json::json!(7),
                            1 => serde_json::json!([{"text":"partial"},{"text":7}]),
                            _ => {
                                serde_json::json!([{"text":"partial"},{"toolUse":{"toolUseId":"c","name":7}}])
                            }
                        };
                        serde_json::json!({"output":{"message":{"content":content}}, "usage":usage})
                            .to_string()
                            .into_bytes()
                    };
                    let mut response = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    )
                    .into_bytes();
                    response.extend(body);
                    let (http, received) = scripted_responses(vec![response]);
                    let config = config();
                    let egress = Egress::new();
                    let mut client = BedrockClient::new(&config, &egress);
                    client.test_request = Some(http);
                    let mut sink = RecordingSink::new();
                    let mut routing = Routing::new();
                    routing.insert_trusted("task", "test");
                    let mut policy = Policy::begin(
                        routing,
                        ReleasePlan::new(),
                        CapabilitySet::from_iter([Capability::WebFetch]),
                        &mut sink,
                    )
                    .unwrap();
                    let request = ChatRequest::new("opus-arn", vec![]);
                    let error = if streaming {
                        client.complete_streaming(&mut policy, &request, |_| {})
                    } else {
                        client.complete(&mut policy, &request)
                    }
                    .unwrap_err();
                    if malformed == 4 {
                        assert!(matches!(error, BedrockError::NoContent));
                    } else {
                        assert!(matches!(error, BedrockError::Decode { .. }));
                    }
                    assert_eq!(
                        client.completed_usage().map(|usage| usage.total()),
                        expected
                    );
                    if let Some(usage) = client.completed_usage() {
                        assert_eq!(
                            usage.cached.read_tokens,
                            if expected == Some(137) { 20 } else { 0 }
                        );
                        assert_eq!(
                            usage.cached.written_tokens,
                            if expected == Some(137) { 10 } else { 0 }
                        );
                    }
                    assert_eq!(client.attempts(), 1);
                    received.recv_timeout(Duration::from_secs(2)).unwrap();
                    let cancel = Cancel::new();
                    cancel.cancel();
                    client = client.with_cancel(cancel);
                    let stopped = if streaming {
                        client.complete_streaming(&mut policy, &request, |_| {})
                    } else {
                        client.complete(&mut policy, &request)
                    };
                    assert!(matches!(stopped, Err(BedrockError::Cancelled)));
                    assert_eq!(client.attempts(), 0);
                    assert!(client.completed_usage().is_none());
                }
            }
        }
    }
    /// A later exception must not erase usage already completed in the same event batch.
    #[test]
    fn completed_usage_survives_later_exception() {
        use bravebot_core::{
            capability::{Capability, CapabilitySet},
            event::RecordingSink,
            policy::{ReleasePlan, Routing},
        };
        let mut body = eventstream::tests::frame("messageStop", br#"{"stopReason":"end_turn"}"#);
        body.extend(eventstream::tests::frame(
            "metadata",
            br#"{"usage":{"inputTokens":100,"outputTokens":7}}"#,
        ));
        body.extend(eventstream::tests::failure("validationException"));
        let mut response = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        )
        .into_bytes();
        response.extend(body);
        let (http, received) = scripted_responses(vec![response]);
        let config = config();
        let egress = Egress::new();
        let mut client = BedrockClient::new(&config, &egress);
        client.test_request = Some(http);
        let mut sink = RecordingSink::new();
        let mut routing = Routing::new();
        routing.insert_trusted("task", "test");
        let mut policy = Policy::begin(
            routing,
            ReleasePlan::new(),
            CapabilitySet::from_iter([Capability::WebFetch]),
            &mut sink,
        )
        .unwrap();
        let request = ChatRequest::new("opus-arn", vec![]);
        let error = client
            .complete_streaming(&mut policy, &request, |_| {})
            .unwrap_err();
        assert!(
            matches!(error, BedrockError::Reported { ref kind } if kind == "validationException")
        );
        assert_eq!(client.completed_usage().unwrap().total(), 107);
        assert_eq!(client.attempts(), 1);
        received.recv_timeout(Duration::from_secs(2)).unwrap();
        let cancel = Cancel::new();
        cancel.cancel();
        client = client.with_cancel(cancel);
        let stopped = client.complete_streaming(&mut policy, &request, |_| {});
        assert!(matches!(stopped, Err(BedrockError::Cancelled)));
        assert_eq!(client.attempts(), 0);
        assert!(client.completed_usage().is_none());
    }
    /// A corrupt trailing frame must not erase a completed bill or invent one before completion.
    #[test]
    fn completed_usage_survives_later_corrupt_frame() {
        use bravebot_core::{
            capability::{Capability, CapabilitySet},
            event::RecordingSink,
            policy::{ReleasePlan, Routing},
        };
        for ended in [false, true] {
            let mut body = Vec::new();
            if ended {
                body.extend(eventstream::tests::frame(
                    "messageStop",
                    br#"{"stopReason":"end_turn"}"#,
                ));
            }
            body.extend(eventstream::tests::frame(
                "metadata",
                br#"{"usage":{"inputTokens":100,"outputTokens":7,"cacheReadInputTokens":20,"cacheWriteInputTokens":10}}"#,
            ));
            let mut corrupt = eventstream::tests::frame("metadata", b"{}");
            *corrupt.last_mut().unwrap() ^= 1;
            body.extend(corrupt);
            let mut response = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            )
            .into_bytes();
            response.extend(body);
            let (http, received) = scripted_responses(vec![response; 3]);
            let config = config();
            let egress = Egress::new();
            let mut client = BedrockClient::new(&config, &egress);
            client.test_request = Some(http);
            let mut sink = RecordingSink::new();
            let mut routing = Routing::new();
            routing.insert_trusted("task", "test");
            let mut policy = Policy::begin(
                routing,
                ReleasePlan::new(),
                CapabilitySet::from_iter([Capability::WebFetch]),
                &mut sink,
            )
            .unwrap();
            let request = ChatRequest::new("opus-arn", vec![]);
            let error = client
                .complete_streaming(&mut policy, &request, |_| {})
                .unwrap_err();
            assert!(matches!(
                error,
                BedrockError::Frame(eventstream::FrameError::Corrupt { .. })
            ));
            assert_eq!(
                client.completed_usage().map(|usage| usage.total()),
                ended.then_some(411)
            );
            assert_eq!(client.last_request_tokens(), ended.then_some(130));
            if let Some(usage) = client.completed_usage() {
                assert_eq!(usage.completion_tokens, 21);
                assert_eq!(usage.cached.read_tokens, 60);
                assert_eq!(usage.cached.written_tokens, 30);
            }
            assert_eq!(client.attempts(), 3);
            for _ in 0..3 {
                received.recv_timeout(Duration::from_secs(2)).unwrap();
            }
            let cancel = Cancel::new();
            cancel.cancel();
            client = client.with_cancel(cancel);
            let stopped = client.complete_streaming(&mut policy, &request, |_| {});
            assert!(matches!(stopped, Err(BedrockError::Cancelled)));
            assert_eq!(client.attempts(), 0);
            assert!(client.completed_usage().is_none());
        }
    }
    /// Retry accounting retains completed bills independently of each attempt's reply state.
    #[test]
    fn completed_retry_usage_survives_success_failure_and_backoff_cancellation() {
        use bravebot_core::{
            capability::{Capability, CapabilitySet},
            event::RecordingSink,
            policy::{ReleasePlan, Routing},
        };
        for (first_completed, second_completed, zero) in [
            (false, false, false),
            (false, true, false),
            (true, true, false),
            (true, true, true),
        ] {
            for ending in ["success", "failure", "cancel"] {
                let response = |input, output, cached, written, ended, failed| {
                    let mut body = eventstream::tests::frame(
                        "contentBlockDelta",
                        br#"{"delta":{"text":"reply"}}"#,
                    );
                    if ended {
                        body.extend(eventstream::tests::frame(
                            "messageStop",
                            br#"{"stopReason":"end_turn"}"#,
                        ));
                    }
                    body.extend(eventstream::tests::frame(
                        "metadata",
                        serde_json::json!({"usage":{
                            "inputTokens":input,"outputTokens":output,"cacheReadInputTokens":cached,"cacheWriteInputTokens":written
                        }})
                        .to_string()
                        .as_bytes(),
                    ));
                    if failed {
                        body.extend(eventstream::tests::failure("internalServerException"));
                    }
                    let mut response = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    )
                    .into_bytes();
                    response.extend(body);
                    response
                };
                let billed = |n| if zero { 0 } else { n };
                let mut responses = vec![
                    response(
                        billed(71),
                        billed(7),
                        billed(20),
                        billed(9),
                        first_completed,
                        true,
                    ),
                    response(
                        billed(17),
                        billed(3),
                        billed(4),
                        billed(2),
                        second_completed,
                        true,
                    ),
                ];
                if ending != "cancel" {
                    responses.push(if ending == "success" {
                        response(6, 1, 3, 1, true, false)
                    } else {
                        response(813, 99, 80, 7, false, false)
                    });
                }
                let (http, received) = scripted_responses(responses);
                let config = config();
                let egress = Egress::new();
                let cancel = Cancel::new();
                let mut client = BedrockClient::new(&config, &egress)
                    .with_backoff(Duration::from_millis(1))
                    .with_cancel(cancel.clone());
                client.test_request = Some(http);
                let mut sink = RecordingSink::new();
                let mut routing = Routing::new();
                routing.insert_trusted("task", "test");
                let mut policy = Policy::begin(
                    routing,
                    ReleasePlan::new(),
                    CapabilitySet::from_iter([Capability::WebFetch]),
                    &mut sink,
                )
                .unwrap();
                let request = ChatRequest::new("opus-arn", vec![]);
                let result = client.complete_streaming(&mut policy, &request, |progress| {
                    if ending == "cancel" && progress.attempt == 3 {
                        cancel.cancel();
                    }
                });
                let expected = (if first_completed { billed(107) } else { 0 })
                    + if second_completed { billed(26) } else { 0 }
                    + if ending == "success" { 11 } else { 0 };
                match ending {
                    "success" => assert_eq!(result.unwrap().usage.total(), expected),
                    "failure" => assert!(matches!(result, Err(BedrockError::Incomplete))),
                    _ => assert!(matches!(result, Err(BedrockError::Cancelled))),
                }
                let known = first_completed || second_completed || ending == "success";
                assert_eq!(
                    client.completed_usage().map(|usage| usage.total()),
                    known.then_some(expected)
                );
                if let Some(usage) = client.completed_usage() {
                    assert_eq!(
                        usage.cached.read_tokens,
                        (if first_completed { billed(20) } else { 0 })
                            + if second_completed { billed(4) } else { 0 }
                            + if ending == "success" { 3 } else { 0 }
                    );
                }
                if let Some(usage) = client.completed_usage() {
                    assert_eq!(
                        usage.cached.written_tokens,
                        (if first_completed { billed(9) } else { 0 })
                            + if second_completed { billed(2) } else { 0 }
                            + if ending == "success" { 1 } else { 0 }
                    );
                }
                assert_eq!(client.attempts(), if ending == "cancel" { 2 } else { 3 });
                for _ in 0..client.attempts() {
                    received.recv_timeout(Duration::from_secs(2)).unwrap();
                }
                cancel.cancel();
                assert!(matches!(
                    client.complete_streaming(&mut policy, &request, |_| {}),
                    Err(BedrockError::Cancelled)
                ));
                assert_eq!(client.completed_usage(), None);
                assert_eq!(client.attempts(), 0);
            }
        }
    }

    /// The lifetime the settings chose goes on every breakpoint, and with none chosen the tools and
    /// the prompt ask for an hour and the conversation for nothing. A model that refused a lifetime
    /// is sent none on any breakpoint, whether a person chose it or it was the default. Read on the
    /// tools' breakpoint and the conversation's.
    #[test]
    fn the_chosen_lifetime_is_sent_until_the_model_refuses_it() {
        let egress = Egress::new();
        let request = writing_a_file("opus-arn");
        let ttls_of = |client: &BedrockClient| {
            let body = serde_json::to_value(client.converse_for(&request, "opus-arn", false))
                .expect("a body");
            (
                body.pointer("/toolConfig/tools/1/cachePoint/ttl").cloned(),
                body.pointer("/messages/0/content/1/cachePoint/ttl")
                    .cloned(),
            )
        };

        let plain = config();
        let mut client = BedrockClient::new(&plain, &egress);
        assert_eq!(
            ttls_of(&client),
            (Some(json!("1h")), None),
            "the default is an hour on the tools and nothing on the conversation"
        );
        client.call.refusals.cache_ttl = true;
        assert_eq!(
            ttls_of(&client),
            (None, None),
            "a refused default hour was sent again"
        );

        let chosen = config().with_cache_ttl(Some(bravebot_config::CacheTtl::FiveMinutes));
        let mut client = BedrockClient::new(&chosen, &egress);
        assert_eq!(ttls_of(&client), (Some(json!("5m")), Some(json!("5m"))));
        client.call.refusals.cache_ttl = true;
        assert_eq!(
            ttls_of(&client),
            (None, None),
            "a lifetime the model refused was sent again"
        );
    }

    /// A model that refuses the hour asked for by default keeps its breakpoints, the same way it
    /// does for a lifetime a person chose: the hour is given up first, the request answers with
    /// every breakpoint and no lifetime on any. Rejects a refusal of the default that is not read as
    /// one, which would give up the breakpoints instead.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_refused_default_hour_is_given_up_before_the_breakpoints() {
        let model = "a-model-that-refuses-the-default-hour";
        let config = config_for(model);
        assert_eq!(config.cache_ttl(), None);
        let request = writing_a_file(model);

        let (result, sent) = stream_against(
            &config,
            &request,
            vec![refused_with(REFUSED_CACHING_STATUS), answered()],
        );

        result.expect("the request without the lifetime answers");
        let shape = |body: &serde_json::Value| {
            (
                body.pointer("/toolConfig/tools/1/cachePoint").cloned(),
                body.pointer("/messages/0/content/1/cachePoint").cloned(),
            )
        };
        assert_eq!(
            sent.iter().map(shape).collect::<Vec<_>>(),
            [
                (
                    Some(json!({"type": "default", "ttl": "1h"})),
                    Some(json!({"type": "default"}))
                ),
                (
                    Some(json!({"type": "default"})),
                    Some(json!({"type": "default"}))
                ),
            ],
            "the retry gave up the breakpoints with the hour, or kept the hour"
        );
    }

    /// BACKEND-27 on the Bedrock wire, with no `promptCacheTtl`: the tools and the system prompt of a
    /// turn's second request are what the first request sent, with the breakpoints on them asking for
    /// an hour, so the second reads what the first wrote. The second adds the call and its result,
    /// and the breakpoint on the end of the conversation moves onto the result. Bodies are read back
    /// as JSON from what the stand-in server received, and each portion is compared as the bytes it
    /// serializes to. The wire has no incognito mode.
    ///
    /// Rejects a system prompt that carries something that changes between requests of a turn (a
    /// timestamp, a counter, how many messages precede it), a tool list that is reordered or rebuilt
    /// between rounds, a breakpoint dropped from the second request or left on the first one's end
    /// of the conversation, and a prompt breakpoint that does not ask for the hour the tools' does.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn both_requests_of_a_bedrock_turn_send_the_same_tools_and_prompt_with_the_same_marks() {
        let model = "a-model-whose-prefix-is-read-back";
        let config = config_for(model);
        assert_eq!(config.cache_ttl(), None);
        let tools = vec![
            Tool::function("read_file", "Read a file", json!({})),
            Tool::function("write_file", "Write a file", json!({})),
        ];
        let opening = vec![
            Message::system("be brief, the project is bravebot"),
            Message::user("read x"),
        ];
        let call = bravebot_aichat::protocol::ToolCallRequest {
            id: "toolu_1".into(),
            kind: "function".into(),
            function: bravebot_aichat::protocol::ToolCallRequestFunction {
                name: "read_file".into(),
                arguments: r#"{"path":"x"}"#.into(),
            },
            extra_content: None,
        };
        let mut later = opening.clone();
        later.push(Message::assistant_calling("", vec![call]));
        later.push(Message::tool_result("toolu_1", "the contents of x"));
        let first = ChatRequest::new(model, opening).with_tools(tools.clone());
        let second = ChatRequest::new(model, later).with_tools(tools);

        let mut bodies = Vec::new();
        for request in [&first, &second] {
            let (result, sent) = stream_against(&config, request, vec![answered()]);
            result.expect("the request answers");
            assert_eq!(sent.len(), 1);
            bodies.extend(sent);
        }
        let (a, b) = (&bodies[0], &bodies[1]);

        for portion in ["toolConfig", "system"] {
            assert_eq!(
                a[portion].to_string(),
                b[portion].to_string(),
                "the {portion} changed between the requests of a turn"
            );
        }
        let hour = json!({"type": "default", "ttl": "1h"});
        let default = json!({"type": "default"});
        for body in [a, b] {
            assert_eq!(body["toolConfig"]["tools"][0].get("cachePoint"), None);
            assert_eq!(body["toolConfig"]["tools"][1].get("cachePoint"), None);
            assert_eq!(body["toolConfig"]["tools"][2]["cachePoint"], hour, "{body}");
            assert_eq!(body["system"][1]["cachePoint"], hour, "{body}");
            assert_eq!(
                body.to_string().matches("cachePoint").count(),
                3,
                "the tools, the prompt and the end of the conversation carry one each: {body}"
            );
        }

        // The conversation: the first request's one turn ends in the breakpoint, the second's does
        // not, and the second's last turn ends in it instead.
        let a_turns = a["messages"].as_array().expect("messages");
        let b_turns = b["messages"].as_array().expect("messages");
        assert_eq!(a_turns.len(), 1);
        assert_eq!(b_turns.len(), 3, "{b}");
        assert_eq!(a_turns[0]["content"][1]["cachePoint"], default, "{a}");
        assert_eq!(
            json!([a_turns[0]["content"][0]]),
            b_turns[0]["content"],
            "the first turn changed or kept its breakpoint"
        );
        assert_eq!(
            b_turns[2]["content"][1]["cachePoint"], default,
            "the breakpoint did not move to the end: {b}"
        );
    }

    /// DELEGATE-35 on the Bedrock wire: the tools and the system prompt of a delegate's first request
    /// are the bytes of its parent's first request, with the same breakpoints, and the messages after
    /// them differ. The delegate holds the parent's tool list and system message with a brief and a
    /// task after the system message. Each portion is compared as the bytes it was sent as, cut out
    /// of the request body without parsing it.
    ///
    /// This pins that the wire writes equal tools and an equal system message the same way whatever
    /// the conversation after them holds. It does not show that the agent hands a delegate the
    /// parent's tools and system message, which the turn tests of DELEGATE-35 pin, or what the
    /// service's cache does with them.
    ///
    /// Rejects a wire that writes something of the conversation into the tool list or the system
    /// prompt (a message count, a timestamp) or that moves a tool or prompt breakpoint when the
    /// conversation after them is longer.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_delegates_first_bedrock_request_starts_with_its_parents_tools_and_system_bytes() {
        let model = "a-model-whose-prefix-is-read-back";
        let config = config_for(model);
        let tools = vec![
            Tool::function("read_file", "Read a file", json!({})),
            Tool::function("write_file", "Write a file", json!({})),
        ];
        let parent = ChatRequest::new(
            model,
            vec![
                Message::system("be brief, the project is bravebot"),
                Message::user("read x"),
            ],
        )
        .with_tools(tools.clone());
        let delegate = ChatRequest::new(
            model,
            vec![
                Message::system("be brief, the project is bravebot"),
                Message::user("You are a delegated agent"),
                Message::user("look at the task words"),
            ],
        )
        .with_tools(tools);

        let mut raw = Vec::new();
        for request in [&parent, &delegate] {
            let (result, sent) = stream_against_raw(&config, request, vec![answered()]);
            result.expect("the request answers");
            assert_eq!(sent.len(), 1);
            raw.extend(sent);
        }
        let raw: Vec<String> = raw
            .into_iter()
            .map(|body| String::from_utf8(body).expect("a UTF-8 body"))
            .collect();
        let bodies: Vec<serde_json::Value> = raw
            .iter()
            .map(|body| serde_json::from_str(body).expect("a JSON body"))
            .collect();
        let (a, b) = (&bodies[0], &bodies[1]);

        for portion in ["toolConfig", "system"] {
            // The bytes each request carries for the portion, cut out of the body as it was sent.
            let (sent_a, sent_b) = (
                top_level_portion(&raw[0], portion).expect("the portion is in the body"),
                top_level_portion(&raw[1], portion).expect("the portion is in the body"),
            );
            assert_eq!(
                sent_a, sent_b,
                "the {portion} of the delegate's request differ from its parent's on the wire"
            );
            assert!(
                sent_a.contains("cachePoint"),
                "the {portion} carry no breakpoint, so the comparison does not cover one: {a}"
            );
            assert_eq!(
                a[portion], b[portion],
                "the {portion} of the delegate's request differ from its parent's"
            );
        }
        assert_ne!(
            a["messages"], b["messages"],
            "the two requests hold the same conversation, so the portions were not compared across a difference"
        );
    }

    /// A model that refuses a cache field with the validation status, 400, as a Bedrock-hosted
    /// OpenAI model does for a lifetime and for a breakpoint, is still reached: the other fields
    /// the request can do without are given up first, then the lifetime, then the breakpoints, and
    /// the request that carries none of them answers. Measured: such a model answers 400 "Extended
    /// TTL prompt caching is only supported for Anthropic models" to a lifetime and 400 "This model
    /// doesn't support the cachePoint field" to a breakpoint in the tool list.
    #[test]
    fn a_model_that_refuses_the_cache_fields_with_a_400_is_reached_without_them() {
        let model = "a-model-that-refuses-the-cache-fields-with-a-400";
        let config = config_for(model).with_cache_ttl(Some(bravebot_config::CacheTtl::OneHour));
        let request = ChatRequest::new(model, vec![Message::user("write fish.py")])
            .with_effort(Some(Effort::High));
        let cached = |body: &serde_json::Value| body.to_string().contains("cachePoint");
        let lasting = |body: &serde_json::Value| body.to_string().contains("\"ttl\"");

        let (result, sent) = stream_against(
            &config,
            &request,
            vec![
                refused_with(400),
                refused_with(400),
                refused_with(400),
                refused_with(400),
                refused_with(400),
                answered(),
            ],
        );

        assert!(
            result.is_ok(),
            "the request without the cache fields did not answer: {result:?}"
        );
        assert!(!sent.is_empty(), "no request was sent");
        let last = sent.last().cloned().unwrap_or_default();
        assert!(
            !cached(&last),
            "the answered request kept a breakpoint: {last}"
        );
        assert!(
            !lasting(&last),
            "the answered request kept a lifetime: {last}"
        );
        assert!(
            sent.iter().any(lasting),
            "no request carried the lifetime the config asked for"
        );
        let first_without_lifetime = sent.iter().position(|body| !lasting(body));
        let first_without_breakpoint = sent.iter().position(|body| !cached(body));
        assert!(
            first_without_lifetime.is_some() && first_without_lifetime <= first_without_breakpoint,
            "the breakpoints were given up before the lifetime"
        );
    }

    /// A model that reads a breakpoint and refuses a lifetime on it keeps its caching: the lifetime
    /// is given up first, the request answers with its breakpoints, and the next turn starts
    /// without the lifetime and with the breakpoints.
    #[test]
    fn a_refused_lifetime_is_given_up_before_the_breakpoints_and_remembered() {
        let model = "a-model-that-refuses-a-lifetime";
        let config = config_for(model).with_cache_ttl(Some(bravebot_config::CacheTtl::OneHour));
        let request = ChatRequest::new(model, vec![Message::user("write fish.py")]);

        let (result, sent) = stream_against(
            &config,
            &request,
            vec![refused_with(REFUSED_CACHING_STATUS), answered()],
        );

        result.expect("the request without the lifetime answers");
        let shape = |body: &serde_json::Value| {
            (
                body.pointer("/messages/0/content/1/cachePoint").cloned(),
                body.pointer("/messages/0/content/1/cachePoint/ttl")
                    .cloned(),
            )
        };
        assert_eq!(
            sent.iter().map(shape).collect::<Vec<_>>(),
            [
                (
                    Some(json!({"type": "default", "ttl": "1h"})),
                    Some(json!("1h"))
                ),
                (Some(json!({"type": "default"})), None),
            ],
            "the retry gave up the breakpoints with the lifetime, or kept the lifetime"
        );
        assert_eq!(
            refusals(model),
            Refusals::default(),
            "one answered request was recorded"
        );

        // The same answer on a request that began later is the record.
        let (result, sent) = stream_against(
            &config,
            &request,
            vec![refused_with(REFUSED_CACHING_STATUS), answered()],
        );
        result.expect("the request without the lifetime answers");
        assert_eq!(sent.len(), 2);
        assert_eq!(
            refusals(model),
            Refusals {
                cache_ttl: true,
                ..Refusals::default()
            }
        );

        let egress = Egress::new();
        let mut next = BedrockClient::new(&config, &egress);
        next.call.refusals = refusals(model);
        assert!(
            next.call.refusals.cache_ttl && !next.call.refusals.caching,
            "it asked all over again"
        );
    }

    /// The whole-reply path gives up a refused lifetime the same way the streamed one does, ahead
    /// of the breakpoints.
    #[test]
    fn a_whole_reply_request_gives_up_a_refused_lifetime_before_the_breakpoints() {
        use bravebot_core::{
            capability::{Capability, CapabilitySet},
            event::RecordingSink,
            policy::{ReleasePlan, Routing},
        };
        let model = "a-model-that-refuses-a-lifetime-in-a-whole-reply";
        let config = config_for(model).with_cache_ttl(Some(bravebot_config::CacheTtl::OneHour));
        let request = ChatRequest::new(model, vec![Message::user("write fish.py")]);
        let body = serde_json::json!({
            "output": {"message": {"content": [{"text": "done"}]}},
            "usage": {"inputTokens": 100, "outputTokens": 7}
        })
        .to_string();
        let mut answer = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        )
        .into_bytes();
        answer.extend(body.into_bytes());
        let (http, received) =
            scripted_responses(vec![refused_with(REFUSED_CACHING_STATUS), answer]);
        let egress = Egress::new();
        let mut client = BedrockClient::new(&config, &egress);
        client.test_request = Some(http);
        let mut sink = RecordingSink::new();
        let mut routing = Routing::new();
        routing.insert_trusted("task", "test");
        let mut policy = Policy::begin(
            routing,
            ReleasePlan::new(),
            CapabilitySet::from_iter([Capability::WebFetch]),
            &mut sink,
        )
        .unwrap();

        client
            .complete(&mut policy, &request)
            .expect("the request without the lifetime answers");

        let sent: Vec<serde_json::Value> = (0..client.attempts())
            .map(|_| {
                serde_json::from_slice(
                    &received
                        .recv_timeout(Duration::from_secs(2))
                        .expect("an attempt the server read"),
                )
                .expect("a JSON body")
            })
            .collect();
        let point =
            |body: &serde_json::Value| body.pointer("/messages/0/content/1/cachePoint").cloned();
        assert_eq!(sent.len(), 2);
        assert_eq!(
            point(&sent[0]),
            Some(json!({"type": "default", "ttl": "1h"}))
        );
        assert_eq!(
            point(&sent[1]),
            Some(json!({"type": "default"})),
            "the retry gave up the breakpoints with the lifetime, or kept the lifetime"
        );
        assert!(
            !refusals(model).cache_ttl,
            "one answered request was recorded"
        );
    }

    /// The configured account with the retry count and quiet gap a `provider` block would have
    /// stated.
    fn account_stating(max_retries: Option<u32>, idle_ms: Option<u64>) -> Bedrock {
        config().with_patience(bravebot_config::provider::Patience {
            max_retries,
            idle_timeout: idle_ms.map(Duration::from_millis),
            retry_window: None,
        })
    }

    /// The configured account with the retry count and window a `provider` block would have stated.
    fn account_stating_a_window(max_retries: Option<u32>, window_ms: u64) -> Bedrock {
        config().with_patience(bravebot_config::provider::Patience {
            max_retries,
            idle_timeout: None,
            retry_window: Some(Duration::from_millis(window_ms)),
        })
    }

    /// Ask `account` for a reply through `http`, down the streamed or the whole path, with the pause
    /// between attempts shortened so a test of several retries is not a test of the wall clock.
    fn asked_through(
        account: &Bedrock,
        egress: &Egress,
        http: Request,
        streaming: bool,
    ) -> (Result<Completion, BedrockError>, u32) {
        use bravebot_core::{
            capability::{Capability, CapabilitySet},
            event::RecordingSink,
            policy::{ReleasePlan, Routing},
        };
        let mut client = BedrockClient::new(account, egress).with_backoff(Duration::from_millis(1));
        client.test_request = Some(http);
        let mut sink = RecordingSink::new();
        let mut routing = Routing::new();
        routing.insert_trusted("task", "test");
        let mut policy = Policy::begin(
            routing,
            ReleasePlan::new(),
            CapabilitySet::from_iter([Capability::WebFetch]),
            &mut sink,
        )
        .unwrap();
        let request = ChatRequest::new("opus-arn", vec![Message::user("hi")]);
        let result = if streaming {
            client.complete_streaming(&mut policy, &request, |_| {})
        } else {
            client.complete(&mut policy, &request)
        };
        (result, client.attempts())
    }

    /// A busy service is a failure the person asked to see after the first request when they stated
    /// no retries, on each of the two paths that have a loop of their own.
    #[test]
    fn an_account_stating_no_retries_is_asked_once() {
        for streaming in [false, true] {
            let (http, received) = refused_requests(vec![503, 503]);
            let (result, attempts) = asked_through(
                &account_stating(Some(0), None),
                &Egress::new(),
                http,
                streaming,
            );
            assert_eq!(
                attempts, 1,
                "streaming {streaming}: a request was sent again: {result:?}"
            );
            assert_eq!(received.try_iter().count(), 1, "streaming {streaming}");
            assert!(
                matches!(
                    result,
                    Err(BedrockError::Egress(EgressError::Status {
                        status: 503,
                        ..
                    }))
                ),
                "streaming {streaming}: {result:?}"
            );
        }
    }

    /// The count is how many times a request is sent again: a stated four is five requests and not
    /// four or six.
    #[test]
    fn an_account_stating_a_retry_count_is_asked_again_that_many_times() {
        for streaming in [false, true] {
            let (http, received) = refused_requests(vec![503; 8]);
            let (result, attempts) = asked_through(
                &account_stating(Some(4), None),
                &Egress::new(),
                http,
                streaming,
            );
            assert!(result.is_err(), "streaming {streaming}: {result:?}");
            assert_eq!(attempts, 5, "streaming {streaming}");
            assert_eq!(received.try_iter().count(), 5, "streaming {streaming}");
        }
    }

    /// BACKEND-55: an account that states nothing sends a request whose connection failed again for
    /// as long as the default window holds, so a service that recovers on the fourth request is
    /// reached. Rejects a client still held to the three requests it used to send.
    #[test]
    fn an_account_stating_nothing_is_asked_again_while_the_default_window_holds() {
        let (http, received) = scripted_responses(vec![
            refused_with(503),
            refused_with(503),
            refused_with(503),
            answered(),
        ]);
        let (result, attempts) =
            asked_through(&account_stating(None, None), &Egress::new(), http, true);
        assert!(
            result.is_ok(),
            "a service that recovered on the fourth request was given up on: {result:?}"
        );
        assert_eq!(attempts, 4);
        assert_eq!(received.try_iter().count(), 4);
    }

    /// BACKEND-55: a stated window sends a failed connection again past the stated count and ends
    /// the call when the next pause would not fit. Rejects a client that reads the count as the
    /// whole of the limit, and one that sits out the window and past it.
    #[test]
    fn an_account_stating_a_window_is_asked_again_past_its_count_and_not_past_the_window() {
        const WINDOW_MS: u64 = 1_000;
        // The count alone would stop at the second request, and the window carries on to the fifth.
        let (http, _received) = scripted_responses(vec![
            refused_with(503),
            refused_with(503),
            refused_with(503),
            refused_with(503),
            answered(),
        ]);
        let (result, attempts) = asked_through(
            &account_stating_a_window(Some(1), 60_000),
            &Egress::new(),
            http,
            true,
        );
        assert!(
            result.is_ok(),
            "the count was taken for the whole limit: {result:?}"
        );
        assert_eq!(attempts, 5);

        for streaming in [false, true] {
            // A service that never recovers is given up on when the window is spent, well before
            // the sixty requests it was ready to refuse. The pauses double from a millisecond, so
            // ten requests fit in the window, and a fourth is sent unless the first three take most
            // of a second to answer.
            let (http, _received) = refused_requests(vec![503; 60]);
            let started = std::time::Instant::now();
            let (result, attempts) = asked_through(
                &account_stating_a_window(None, WINDOW_MS),
                &Egress::new(),
                http,
                streaming,
            );
            assert!(result.is_err(), "streaming {streaming}: {result:?}");
            assert!(
                attempts > 3,
                "streaming {streaming}: the window sent only {attempts} requests"
            );
            assert!(
                attempts < 30,
                "streaming {streaming}: {attempts} requests went out in a window of {WINDOW_MS} ms"
            );
            assert!(
                started.elapsed() < Duration::from_secs(5),
                "streaming {streaming}: the call outlasted its window: {:?}",
                started.elapsed()
            );
        }
    }

    /// A service that recovers inside the count stated is reached. Without this a client that
    /// counted attempts correctly and then reported the last failure anyway would pass the count.
    #[test]
    fn an_account_stating_a_retry_count_reaches_a_service_that_recovers_inside_it() {
        let (http, _received) = scripted_responses(vec![
            refused_with(503),
            refused_with(503),
            refused_with(503),
            refused_with(503),
            answered(),
        ]);
        let (result, attempts) =
            asked_through(&account_stating(Some(4), None), &Egress::new(), http, true);
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(attempts, 5);
    }

    /// A throttled request is sent again after the wait the service asked for, and not after the
    /// doubling, which this client has shortened to a millisecond.
    #[test]
    fn a_throttled_request_is_waited_out_for_as_long_as_the_service_asked() {
        let (http, received) = scripted_responses(vec![refused_asking_for(429, "2"), answered()]);
        let started = std::time::Instant::now();
        let (result, attempts) =
            asked_through(&account_stating(None, None), &Egress::new(), http, true);
        let waited = started.elapsed();
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(attempts, 2);
        assert_eq!(received.try_iter().count(), 2);
        assert!(
            waited >= Duration::from_secs(2),
            "it asked again after {waited:?}, before the two seconds the service asked for"
        );
    }

    /// A throttled request that carried no wait is sent again up to six requests, where every other
    /// status is three: the fourth request is reached after three 429s, and a seventh is not sent.
    #[test]
    fn a_throttle_with_no_wait_is_asked_again_up_to_six_requests() {
        let (http, _received) = scripted_responses(vec![
            refused_with(429),
            refused_with(429),
            refused_with(429),
            answered(),
        ]);
        let (result, attempts) =
            asked_through(&account_stating(None, None), &Egress::new(), http, true);
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(attempts, 4);

        for streaming in [false, true] {
            // A window of a millisecond holds none of the pauses, so the count of six decides.
            let (http, received) = refused_requests(vec![429; 8]);
            let (result, attempts) = asked_through(
                &account_stating_a_window(None, 1),
                &Egress::new(),
                http,
                streaming,
            );
            assert!(result.is_err(), "streaming {streaming}: {result:?}");
            assert_eq!(attempts, 6, "streaming {streaming}");
            assert_eq!(received.try_iter().count(), 6, "streaming {streaming}");

            // A stated count replaces the longer default, and zero sends once.
            for (stated, sent) in [(0u32, 1usize), (2, 3)] {
                let (http, received) = refused_requests(vec![429; 8]);
                let (result, attempts) = asked_through(
                    &account_stating(Some(stated), None),
                    &Egress::new(),
                    http,
                    streaming,
                );
                assert!(result.is_err(), "streaming {streaming}: {result:?}");
                assert_eq!(attempts as usize, sent, "streaming {streaming}, {stated}");
                assert_eq!(received.try_iter().count(), sent, "streaming {streaming}");
            }
        }
    }

    /// A wait past the ceiling is not sat through: the request is not sent again, and the failure
    /// carries the figure for the line that tells the person when to ask again.
    #[test]
    fn a_throttle_asking_for_longer_than_the_ceiling_fails_at_once_with_the_figure() {
        for streaming in [false, true] {
            let (http, received) =
                scripted_responses(vec![refused_asking_for(429, "600"), answered()]);
            let started = std::time::Instant::now();
            let (result, attempts) = asked_through(
                &account_stating(None, None),
                &Egress::new(),
                http,
                streaming,
            );
            assert!(
                started.elapsed() < Duration::from_secs(1),
                "streaming {streaming}: {:?}",
                started.elapsed()
            );
            assert_eq!(attempts, 1, "streaming {streaming}");
            assert_eq!(received.try_iter().count(), 1, "streaming {streaming}");
            match result {
                Err(BedrockError::Egress(EgressError::Status {
                    status: 429,
                    retry_after: Some(asked),
                    ..
                })) => assert_eq!(asked, Duration::from_secs(600)),
                other => panic!("streaming {streaming}: expected the 429 with its wait: {other:?}"),
            }
        }
    }

    /// The count says how many times a request is sent again and not which failures are worth it:
    /// a model the service does not have is not there the second time either.
    #[test]
    fn a_larger_retry_count_does_not_make_a_refusal_worth_asking_again() {
        for streaming in [false, true] {
            let (http, received) = refused_requests(vec![404, 404]);
            let (result, attempts) = asked_through(
                &account_stating(Some(7), None),
                &Egress::new(),
                http,
                streaming,
            );
            assert_eq!(
                attempts, 1,
                "streaming {streaming}: a refusal was sent again: {result:?}"
            );
            assert_eq!(received.try_iter().count(), 1, "streaming {streaming}");
            assert!(
                matches!(
                    result,
                    Err(BedrockError::Egress(EgressError::Status {
                        status: 404,
                        ..
                    }))
                ),
                "streaming {streaming}: {result:?}"
            );
        }
    }

    /// A reply written slowly, gone quiet for longer than the egress layer's gap between two pieces
    /// and then continuing, is given up on until the person says it may take that long. The
    /// halves share every gap, so only the stated figure separates them, on both paths.
    #[test]
    fn an_account_stating_an_idle_gap_waits_that_long_for_a_reply_gone_quiet() {
        for streaming in [false, true] {
            let pieces = || -> Vec<Vec<u8>> {
                if streaming {
                    vec![
                        eventstream::tests::frame(
                            "contentBlockDelta",
                            br#"{"contentBlockIndex":0,"delta":{"text":"hel"}}"#,
                        ),
                        eventstream::tests::frame(
                            "contentBlockDelta",
                            br#"{"contentBlockIndex":0,"delta":{"text":"lo"}}"#,
                        ),
                        eventstream::tests::frame("messageStop", br#"{"stopReason":"end_turn"}"#),
                        eventstream::tests::frame(
                            "metadata",
                            br#"{"usage":{"inputTokens":1,"outputTokens":2}}"#,
                        ),
                    ]
                } else {
                    vec![
                        br#"{"output":{"message":"#.to_vec(),
                        br#"{"content":[{"text":"hello"}]}},"#.to_vec(),
                        br#""stopReason":"end_turn","usage":{"inputTokens":1,"outputTokens":2}}"#
                            .to_vec(),
                    ]
                }
            };
            let gap = Duration::from_millis(600);

            let unstated = trickled(pieces(), gap, 1);
            let (result, _) = asked_through(
                &account_stating(Some(0), None),
                &impatient(),
                unstated,
                streaming,
            );
            assert!(
                result.is_err(),
                "streaming {streaming}: a gap longer than the default was waited through: {result:?}"
            );

            let stated = trickled(pieces(), gap, 1);
            let (result, _) = asked_through(
                &account_stating(Some(0), Some(3_000)),
                &impatient(),
                stated,
                streaming,
            );
            let completion = result.unwrap_or_else(|error| {
                panic!("streaming {streaming}: a stated gap of three seconds was not honoured: {error:?}")
            });
            assert_eq!(completion.content.label(), Label::untrusted_public());
        }
    }

    /// The stated gap is also the shorter one: a connection that goes quiet is given up on at the
    /// figure the person chose even where the egress layer would have waited a good deal longer.
    #[test]
    fn an_account_stating_a_shorter_idle_gap_gives_up_on_a_quiet_reply_sooner() {
        let frames = || {
            vec![
                eventstream::tests::frame(
                    "contentBlockDelta",
                    br#"{"contentBlockIndex":0,"delta":{"text":"hel"}}"#,
                ),
                eventstream::tests::frame("messageStop", br#"{"stopReason":"end_turn"}"#),
                eventstream::tests::frame(
                    "metadata",
                    br#"{"usage":{"inputTokens":1,"outputTokens":2}}"#,
                ),
            ]
        };
        let patient = || {
            Egress::with_timeouts(bravebot_net::Timeouts {
                idle: Duration::from_secs(5),
                ..Default::default()
            })
        };
        let gap = Duration::from_millis(700);

        let (result, _) = asked_through(
            &account_stating(Some(0), None),
            &patient(),
            trickled(frames(), gap, 1),
            true,
        );
        assert!(
            result.is_ok(),
            "the control reply is not one the default gap lets through: {result:?}"
        );

        let (result, _) = asked_through(
            &account_stating(Some(0), Some(300)),
            &patient(),
            trickled(frames(), gap, 1),
            true,
        );
        assert!(
            result.is_err(),
            "a quiet reply was waited on past the stated 300 ms: {result:?}"
        );
    }

    /// DIAG-7: `stream_once` reads its body with [`read_in_background`], a thread of its own
    /// rather than the caller's, and nothing had pinned that a body it cuts still reaches the
    /// diagnostic log the way `bravebot-net`'s and `bravebot-aichat`'s own cut bodies already do,
    /// or that one cut after the turn was stopped does not.
    ///
    /// The stop arrives from a thread of the test's own, a second and a half after the reply
    /// began and well before the long idle bound the stopped case is given, so what ends the read
    /// is the stop and not the clock. The unstopped case is given a short idle bound instead, so
    /// the same cut connection produces a genuine body failure for it to log.
    #[test]
    fn a_streams_cut_body_reaches_the_diagnostic_log_unless_the_turn_was_stopped() {
        use bravebot_core::{
            capability::{Capability, CapabilitySet},
            event::RecordingSink,
            policy::{ReleasePlan, Routing},
        };
        use std::io::{BufRead, Read, Write};

        let _held = DIAG_LOG.lock().unwrap_or_else(|e| e.into_inner());
        for stopped in [false, true] {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let address = listener.local_addr().unwrap();
            // A retry the cut does not itself end (the unstopped case) reaches this server again,
            // so every connection is answered the same cut way rather than only the first.
            std::thread::spawn(move || {
                while let Ok((mut stream, _)) = listener.accept() {
                    let mut reader = std::io::BufReader::new(stream.try_clone().unwrap());
                    let mut length = 0;
                    loop {
                        let mut line = String::new();
                        if reader.read_line(&mut line).unwrap_or(0) == 0 {
                            return;
                        }
                        if line == "\r\n" {
                            break;
                        }
                        if let Some(value) =
                            line.to_ascii_lowercase().strip_prefix("content-length:")
                        {
                            length = value.trim().parse().unwrap_or(0);
                        }
                    }
                    let mut body = vec![0; length];
                    if reader.read_exact(&mut body).is_err() {
                        return;
                    }

                    let frame = eventstream::tests::frame(
                        "contentBlockDelta",
                        br#"{"contentBlockIndex":0,"delta":{"text":"partial"}}"#,
                    );
                    // Announced far larger than what follows, and nothing follows the one frame:
                    // the client is left waiting for a body that never finishes arriving.
                    let head = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n",
                        frame.len() * 50
                    );
                    let _ = stream.write_all(head.as_bytes());
                    let _ = stream.write_all(&frame);
                    let _ = stream.flush();
                    std::thread::sleep(Duration::from_secs(60));
                }
            });

            let config = config().with_patience(bravebot_config::provider::Patience {
                max_retries: Some(2),
                ..bravebot_config::provider::Patience::default()
            });
            let bound = if stopped {
                Duration::from_secs(4)
            } else {
                Duration::from_millis(400)
            };
            let egress = Egress::with_timeouts(bravebot_net::Timeouts {
                idle: bound,
                reply: bound,
                ..bravebot_net::Timeouts::default()
            });
            let cancel = Cancel::new();
            let pressed = cancel.clone();
            if stopped {
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(1_500));
                    pressed.cancel();
                });
            }
            let mut client = BedrockClient::new(&config, &egress)
                .with_cancel(cancel)
                .with_backoff(Duration::from_millis(1));
            client.test_request = Some(Request::post(
                format!("http://{address}/converse"),
                b"{}".to_vec(),
            ));
            let mut sink = RecordingSink::new();
            let mut routing = Routing::new();
            routing.insert_trusted("task", "test");
            let mut policy = Policy::begin(
                routing,
                ReleasePlan::new(),
                CapabilitySet::from_iter([Capability::WebFetch]),
                &mut sink,
            )
            .unwrap();

            let dir = tempfile::tempdir().expect("a scratch directory");
            bravebot_diag::configure(bravebot_diag::Level::Info, Some(dir.path().to_path_buf()));
            let result = client.complete_streaming(
                &mut policy,
                &ChatRequest::new("opus-arn", vec![]),
                |_| {},
            );
            if stopped {
                // `complete_streaming` returns as soon as the outer loop notices the stop, which
                // is quicker than the background thread's own read gives up on the connection. If
                // the cancel token had not reached that read, it would still be waiting out the
                // idle bound on its own and would write a stray failure when that runs out, after
                // this call already returned (DIAG-7's known cost). Outlasting the bound here is
                // what would catch that line arriving late.
                std::thread::sleep(bound + Duration::from_millis(500));
            }
            let log: String = std::fs::read_dir(dir.path().join("logs"))
                .map(|entries| {
                    entries
                        .flatten()
                        .map(|e| std::fs::read_to_string(e.path()).unwrap_or_default())
                        .collect()
                })
                .unwrap_or_default();
            bravebot_diag::configure(bravebot_diag::Level::Error, None);

            if stopped {
                assert!(
                    matches!(result, Err(BedrockError::Cancelled)),
                    "stopped: {stopped}: {result:?}"
                );
            } else {
                assert!(
                    result.is_err(),
                    "stopped: {stopped}: a cut stream did not fail"
                );
            }
            // Scoped to this test's own host: the diagnostic log's state is process-wide, so a
            // transport failure an unrelated test makes while this one holds it configured would
            // otherwise be counted as this test's own.
            let host = format!("host={address}");
            let cut = log
                .lines()
                .filter(|line| line.contains("ERROR net.fetch") && line.contains(&host))
                .count();
            if stopped {
                assert_eq!(
                    cut, 0,
                    "stopped: {stopped}: a request the person stopped was logged as a failure: {log}"
                );
            } else {
                assert_eq!(
                    cut,
                    client.attempts() as usize,
                    "stopped: {stopped}: each cut attempt should have logged its own failure: {log}"
                );
                assert!(
                    cut > 0,
                    "stopped: {stopped}: a cut body was not logged: {log}"
                );
            }
        }
    }
}
