//! What a call to a backend has spent so far, and how it waits between attempts.
//!
//! Every client here counts the requests it sent, keeps the reported usage of the attempts that
//! completed, and waits out a pause in slices that a stop can interrupt. The rules are the same
//! for each, so they are written once.

use crate::protocol::{CacheMissCounts, ChatRequest, Usage};
use crate::request_rate::{RateKey, RequestRate};
use crate::{Completion, Refusals};
use bravebot_core::cancel::Cancel;
use std::num::NonZeroU64;
use std::time::{Duration, Instant};

/// How often a wait looks up to see whether it should stop.
const SLICE: Duration = Duration::from_millis(50);

/// What one call has spent: the requests sent and the usage the service reported for them.
#[derive(Debug, Default, Clone, Copy)]
pub struct Spent {
    /// Requests handed to egress in the last call, including capability probes.
    pub attempts: u32,
    /// The usage the attempt in progress, or the one that just ended, reported.
    pub completed: Option<Usage>,
    /// The usage of the attempts before that one, which a new attempt sets aside so that
    /// `completed` holds only the attempt that just ended.
    pub retried: Option<Usage>,
    /// The cache-miss counts of the attempts set aside in `retried`, one request each. Kept apart
    /// from `retried` because that is a sum, and a sum is not one request (SESSION-41).
    pub retried_misses: CacheMissCounts,
    /// The tokens of the attempt in progress that the service never caches, which only the client
    /// that built the request sets, from the request's own length and the configured model
    /// (SESSION-41). Zero for every other request.
    pub uncacheable: u64,
    /// The fields the call left out of its later requests because the service refused the
    /// request, in the order they were given up
    /// ([BACKEND-37](../../../docs/specs/backends.md#BACKEND-37)).
    pub conceded: Conceded,
}

impl Spent {
    /// Forget everything a previous call spent.
    pub fn begin_call(&mut self) {
        self.attempts = 0;
        self.completed = None;
        self.retried = None;
        self.retried_misses = CacheMissCounts::default();
        self.uncacheable = 0;
        self.conceded = Conceded::default();
    }

    /// State the tokens of the attempt about to be sent that the service never caches.
    pub fn set_uncacheable(&mut self, tokens: u64) {
        self.uncacheable = tokens;
    }

    /// Set aside what the call has been billed so far, so that what the next attempt reports
    /// replaces nothing.
    pub fn begin_attempt(&mut self) {
        if let Some(finished) = self.completed {
            self.retried_misses
                .record_excluding(&finished, self.uncacheable);
        }
        self.retried = self.total();
        self.completed = None;
        self.uncacheable = 0;
    }

    /// Count a request handed to egress.
    pub fn sent(&mut self) {
        self.attempts += 1;
    }

    /// Keep what the service reported for the attempt in progress. `None` leaves the attempt with
    /// no measured usage.
    pub fn record(&mut self, usage: Option<Usage>) {
        self.completed = usage;
    }

    /// Total reported usage of completed attempts in the call, including retries. Incomplete
    /// attempts add nothing. `None` if no usage was reported.
    pub fn total(&self) -> Option<Usage> {
        match (self.retried, self.completed) {
            (Some(mut earlier), Some(current)) => {
                earlier.add_request(current);
                Some(earlier)
            }
            (earlier, current) => earlier.or(current),
        }
    }

    /// The cache-miss counts of the attempts that completed, each classified from its own usage
    /// and never from [`Spent::total`], which sums them. An attempt that reported no usage
    /// completed no request and counts nothing.
    pub fn cache_misses(&self) -> CacheMissCounts {
        let mut counts = self.retried_misses;
        if let Some(finished) = self.completed {
            counts.record_excluding(&finished, self.uncacheable);
        }
        counts
    }

    /// The final attempt's measured prompt size, separate from the cost of earlier attempts.
    pub fn last_prompt_tokens(&self) -> Option<u64> {
        self.completed.map(|usage| usage.prompt_tokens)
    }

    /// Add the usage of earlier attempts to the reply the last one produced. The reply's
    /// uncacheable amount described the last attempt's prompt alone, so a sum of attempts keeps none.
    pub fn bill(&self, completion: &mut Completion) {
        if let Some(usage) = self.retried {
            completion.usage.add_request(usage);
            completion.uncacheable = 0;
        }
    }
}

/// How a client waits between attempts and learns that it should stop.
#[derive(Debug, Clone)]
pub struct Pace {
    /// Checked between attempts, between chunks and during a wait.
    pub cancel: Option<Cancel>,
    /// How long to wait before the first retry. Doubled for each retry after that.
    pub backoff: Duration,
}

impl Pace {
    pub fn new(backoff: Duration) -> Self {
        Self {
            cancel: None,
            backoff,
        }
    }

    /// Whether the caller has said to stop.
    pub fn cancelled(&self) -> bool {
        self.cancel.as_ref().is_some_and(Cancel::is_cancelled)
    }

    /// Wait out a backoff, or give up on it when the caller says to stop.
    ///
    /// Slept in slices, because a stop landing in the middle of a seconds-long pause would otherwise
    /// wait the rest of it out with nothing to stop but a sleep. Returns whether the wait finished,
    /// so a stop is answered rather than swallowed.
    pub fn wait(&self, how_long: Duration) -> bool {
        self.wait_with(how_long, std::thread::sleep)
    }

    fn wait_with(&self, how_long: Duration, mut sleep: impl FnMut(Duration)) -> bool {
        let until = Instant::now() + how_long;
        loop {
            if self.cancelled() {
                return false;
            }
            let left = until.saturating_duration_since(std::time::Instant::now());
            if left.is_zero() {
                return true;
            }
            sleep(left.min(SLICE));
        }
    }
}

/// What a call to a backend keeps while it runs: what it has spent, how it waits and learns that it
/// should stop, and what the model has refused so far.
///
/// Every client holds one, so the counters and the stop handle are written once.
#[derive(Debug, Clone)]
pub struct CallState {
    /// The requests sent and the usage reported for them.
    pub spent: Spent,
    /// The stop to watch for and how long to wait before the first retry.
    pub pace: Pace,
    /// What this model has refused so far in the call in progress, loaded and settled by [`drive`].
    pub refusals: Refusals,
    request_rate: Option<ConfiguredRate>,
}

#[derive(Debug, Clone)]
struct ConfiguredRate {
    provider: String,
    wire_model: String,
    limit: NonZeroU64,
}

impl CallState {
    /// A call that has sent nothing, has no stop to watch for, and waits `backoff` before the
    /// first retry.
    pub fn new(backoff: Duration) -> Self {
        Self {
            spent: Spent::default(),
            pace: Pace::new(backoff),
            refusals: Refusals::default(),
            request_rate: None,
        }
    }

    /// Set or clear the per-minute rate for a provider and wire model resolved from trusted
    /// configuration. Never take the key from a chat request or response.
    pub fn set_request_rate(&mut self, key: RateKey<'_>, limit: Option<NonZeroU64>) {
        self.request_rate = limit.map(|limit| ConfiguredRate {
            provider: key.provider.to_owned(),
            wire_model: key.wire_model.to_owned(),
            limit,
        });
    }

    /// Requests handed to egress in the last call, including capability probes.
    pub fn attempts(&self) -> u32 {
        self.spent.attempts
    }

    /// The request fields the last call left out after the service refused them, in order.
    pub fn conceded(&self) -> Conceded {
        self.spent.conceded
    }

    /// Total reported usage of completed attempts in the last call, including retries.
    /// Incomplete attempts add nothing. `None` if no completed usage was reported.
    pub fn completed_usage(&self) -> Option<Usage> {
        self.spent.total()
    }

    /// The cache-miss counts of the attempts that completed in the last call, one request each.
    pub fn completed_cache_misses(&self) -> CacheMissCounts {
        self.spent.cache_misses()
    }

    /// The final attempt's measured prompt size, separate from the cost of earlier attempts.
    pub fn last_request_tokens(&self) -> Option<u64> {
        self.spent.last_prompt_tokens()
    }

    /// Stop reading a streamed reply as soon as this says to.
    pub fn with_cancel(mut self, cancel: Cancel) -> Self {
        self.pace.cancel = Some(cancel);
        self
    }

    /// Wait this long before the first retry. Later retries still double it.
    pub fn with_backoff(mut self, backoff: Duration) -> Self {
        self.pace.backoff = backoff;
        self
    }
}

/// One optional field of a request that a service may refuse, and that a client can leave out of
/// the request sent next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Concession {
    /// The cache lifetime the settings chose.
    CacheTtl,
    /// The marks on the prefix to cache.
    Breakpoints,
    /// The effort level a turn was given.
    Effort,
    /// The reply ceiling a client assumes where nobody stated one.
    Ceiling,
    /// The ask for a streamed tool's arguments as they are written.
    ArgumentsAsWritten,
    /// The ask to show thinking as it happens.
    ThinkingShown,
    /// The service tier the person's entry asks for.
    ServiceTier,
}

impl Concession {
    /// A fixed name for a front end, one for each variant and never a host, an address or
    /// anything the service wrote ([BACKEND-37](../../../docs/specs/backends.md#BACKEND-37)).
    pub fn name(self) -> &'static str {
        match self {
            Self::CacheTtl => "cache-ttl",
            Self::Breakpoints => "breakpoints",
            Self::Effort => "effort",
            Self::Ceiling => "ceiling",
            Self::ArgumentsAsWritten => "arguments-as-written",
            Self::ThinkingShown => "thinking-shown",
            Self::ServiceTier => "service-tier",
        }
    }
}

/// The fields a call gave up, in the order it gave them up.
///
/// A closed set of at most one of each [`Concession`], written by [`drive`] from the status of a
/// refusal and from what the request carried, and never from a reply. It is what a front end says
/// beside the count of requests, so a person told that a request was refused is told which parts
/// of it were tried without.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Conceded {
    given: [Option<Concession>; 7],
}

impl Conceded {
    /// Note that `concession` was given up. A field already noted is not noted twice.
    pub fn push(&mut self, concession: Concession) {
        if self.has(concession) {
            return;
        }
        if let Some(slot) = self.given.iter_mut().find(|slot| slot.is_none()) {
            *slot = Some(concession);
        }
    }

    /// Take `concession` back out: the request carried it again, so it is not one the call left
    /// out. The fields after it move up, keeping their order.
    pub fn forget(&mut self, concession: Concession) {
        let kept = self
            .given
            .iter()
            .flatten()
            .copied()
            .filter(|&given| given != concession);
        let mut given = [None; 7];
        for (slot, kept) in given.iter_mut().zip(kept) {
            *slot = Some(kept);
        }
        self.given = given;
    }

    /// Whether `concession` was given up.
    pub fn has(&self, concession: Concession) -> bool {
        self.given.contains(&Some(concession))
    }

    /// The fields given up, first to last. The last is the one the service was refusing when the
    /// call ended.
    pub fn in_order(&self) -> impl Iterator<Item = Concession> + '_ {
        self.given.iter().flatten().copied()
    }

    /// Whether nothing was given up.
    pub fn is_empty(&self) -> bool {
        self.given[0].is_none()
    }
}

impl Refusals {
    /// Whether `concession` has been given up.
    pub fn has_given_up(&self, concession: Concession) -> bool {
        match concession {
            Concession::CacheTtl => self.cache_ttl,
            Concession::Breakpoints => self.caching,
            Concession::Effort => self.effort,
            Concession::Ceiling => self.ceiling,
            Concession::ArgumentsAsWritten => self.arguments_as_written,
            Concession::ThinkingShown => self.thinking_shown,
            Concession::ServiceTier => self.service_tier,
        }
    }

    /// Give `concession` up, so that the next request is built without it.
    pub fn give_up(&mut self, concession: Concession) {
        match concession {
            Concession::CacheTtl => self.cache_ttl = true,
            Concession::Breakpoints => self.caching = true,
            Concession::Effort => self.effort = true,
            Concession::Ceiling => self.ceiling = true,
            Concession::ArgumentsAsWritten => self.arguments_as_written = true,
            Concession::ThinkingShown => self.thinking_shown = true,
            Concession::ServiceTier => self.service_tier = true,
        }
    }
}

/// What the attempt driver asks of a client: the state it keeps, how it classifies its own errors,
/// and where it keeps what a model refused.
///
/// A client implements this once, so the loop that sends, concedes, waits and stops is written
/// once and a client differs only in the answers it gives here.
pub trait Driven {
    /// The error the client reports, which is its own type.
    type Error;

    /// The error that says the caller asked to stop.
    fn cancelled() -> Self::Error;

    /// What the call has spent so far, the stop to watch for and the wait between attempts, and
    /// what the call has given up so far, which the client builds each request from.
    fn state(&self) -> &CallState;

    /// The same, to count an attempt or give another field up.
    fn state_mut(&mut self) -> &mut CallState;

    /// What the model under `key` is known to refuse. Read from the memory every client of this
    /// crate shares, unless the client keeps its own.
    fn recall(&self, key: &str) -> Refusals {
        crate::remembered(key)
    }

    /// Keep what the model under `key` was found to refuse. Written to the memory every client of
    /// this crate shares, unless the client keeps its own.
    fn remember(&self, key: &str, found: Refusals) {
        crate::remember(key, found);
    }

    /// Whether this failure is the service refusing `concession` on `request`.
    ///
    /// Decided from the status and from what the request carried, and never from a body. The driver
    /// has already ruled out a concession that was given up.
    fn refused(&self, request: &ChatRequest, concession: Concession, error: &Self::Error) -> bool;

    /// Whether attempt number `attempt` failing with `error` is worth another attempt, by the count
    /// of requests this client allows.
    fn asks_again(&self, attempt: u32, error: &Self::Error) -> bool;

    /// How long after its first such failure a request is still sent again, in place of the count,
    /// where it failed as [`Driven::of_the_connection`] says. `None` where only the count decides.
    fn retry_window(&self) -> Option<Duration>;

    /// Whether `error` is the connection failing, or a status that means not now, in the cases
    /// [`Driven::asks_again`] sends again.
    ///
    /// The failures that are about the connection and not about a reply: no part of a reply was
    /// taken, so sending the request again costs nothing, and the failure is the same however many
    /// times it is repeated until the connection is back. A failure after a reply began is not one.
    fn of_the_connection(error: &Self::Error) -> bool;

    /// How long to wait after `failures` failed attempts, `error` being the last.
    fn pause(&self, failures: u32, error: &Self::Error) -> Duration;

    /// Write the decision to send again to the diagnostic log, under the event the aichat clients
    /// share unless the client names its own.
    fn log_retry(&self, attempt: u32, pause: Duration) {
        crate::log_retry(attempt, pause);
    }

    /// Repair what made `error` happen, where the client can, and say whether it did.
    ///
    /// True sends the request again at once, counting against no limit and announcing nothing, as
    /// a concession does. A client that repairs nothing keeps this default. An error returned here
    /// ends the call.
    fn mend(&mut self, _error: &Self::Error) -> Result<bool, Self::Error> {
        Ok(false)
    }
}

/// A request that is about to wait out a pause before it is sent again, as announced to whoever is
/// showing the reply.
///
/// Numbers the driver worked out from a count and a timer, never anything a service wrote: the
/// longest wait a service can ask for is a figure this program parsed and bounded
/// ([BACKEND-54](../../../docs/specs/backends.md#BACKEND-54)).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Retry {
    /// Which attempt follows the pause, counting from one.
    pub attempt: u32,
    /// How long the pause is, from the moment it is announced.
    pub pause: Duration,
    /// How long, from the same moment, until the request is given up on if every attempt fails.
    /// `None` where a count decides that and not a window, so the time is not known.
    pub gives_up_in: Option<Duration>,
}

/// What differs between one call of the driver and another, other than the client.
#[derive(Debug, Clone, Copy)]
pub struct Plan<'a> {
    /// What the model's refusals are remembered under.
    pub key: &'a str,
    /// The fields to give up, first to last. A refusal gives up the first of these the client says
    /// it could be about and that is still being sent, so a field the service is least likely to
    /// refuse comes last and is blamed last.
    pub order: &'a [Concession],
}

/// Send a request until it is answered, giving up what the service refuses, waiting out a pause,
/// and stopping when asked.
///
/// The caller has begun the call ([`Spent::begin_call`]). `send` makes one attempt and receives
/// `context` and the number of the attempt; `announce` is told which attempt is about to follow a
/// pause and how long the pause is, before the wait, so that a caller showing a reply can say why
/// it went quiet and when it will be sent again.
///
/// A refusal of the request's contents is answered with the next concession in `plan.order` and
/// sent again at once, and counts against no limit. A failure the client mends ([`Driven::mend`])
/// is sent again the same way. Every send still needs capacity if a request rate is configured.
/// Anything else the client says is worth another attempt
/// waits `pause` and counts. What answered after a concession is remembered, and a probe
/// that failed as well remembers nothing and puts back what was known before the request.
///
/// A failure of the connection ([`Driven::of_the_connection`]) is also sent again once the count is
/// spent, for as long as the client's window ([`Driven::retry_window`]) holds the pause that
/// would follow, measured from the first such failure of the call. No attempt starts after the
/// window ends. Every other failure is held to the count.
pub fn drive<C, X, Send, Announce>(
    client: &mut C,
    request: &ChatRequest,
    plan: Plan<'_>,
    context: &mut X,
    send: Send,
    announce: Announce,
) -> Result<Completion, C::Error>
where
    C: Driven,
    Send: FnMut(&mut C, &mut X, u32) -> Result<Completion, C::Error>,
    Announce: FnMut(&mut X, Retry),
{
    drive_with_rate(
        client,
        request,
        plan,
        context,
        send,
        announce,
        |state, cutoff| admit(state, RequestRate::process(), cutoff, Pace::wait),
    )
}

/// Like [`drive`], with local preparation before admission on every attempt. A preparation error
/// ends the call without reserving capacity or changing the last attempt's usage.
pub fn drive_prepared<C, X, P>(
    client: &mut C,
    request: &ChatRequest,
    plan: Plan<'_>,
    context: &mut X,
    prepare: impl FnMut(&C) -> Result<P, C::Error>,
    send: impl FnMut(&mut C, &mut X, u32, P) -> Result<Completion, C::Error>,
    announce: impl FnMut(&mut X, Retry),
) -> Result<Completion, C::Error>
where
    C: Driven,
{
    drive_prepared_with_rate(
        client,
        request,
        plan,
        context,
        (true, prepare, send),
        announce,
        |state, cutoff| admit(state, RequestRate::process(), cutoff, Pace::wait),
    )
}

fn drive_with_rate<C, X, Send, Announce>(
    client: &mut C,
    request: &ChatRequest,
    plan: Plan<'_>,
    context: &mut X,
    mut send: Send,
    announce: Announce,
    admit: impl Fn(&CallState, Option<Instant>) -> Admission,
) -> Result<Completion, C::Error>
where
    C: Driven,
    Send: FnMut(&mut C, &mut X, u32) -> Result<Completion, C::Error>,
    Announce: FnMut(&mut X, Retry),
{
    drive_prepared_with_rate(
        client,
        request,
        plan,
        context,
        (
            false,
            |_: &C| Ok(()),
            |client: &mut C, context: &mut X, attempt, _| send(client, context, attempt),
        ),
        announce,
        admit,
    )
}

/// Send the service tier again where `concession`, a field after it, is now given up: a refusal
/// that outlives the tier shows the tier need not have been what was refused. An answer then proves
/// the tier was accepted, and a refusal gives it up again first. Not where the process already knew
/// the tier was refused (`recalled`).
fn put_the_tier_back<C: Driven>(client: &mut C, recalled: bool, concession: Concession) {
    if concession != Concession::ServiceTier && !recalled && client.state().refusals.service_tier {
        client.state_mut().refusals.service_tier = false;
        client
            .state_mut()
            .spent
            .conceded
            .forget(Concession::ServiceTier);
    }
}

fn drive_prepared_with_rate<C, X, P>(
    client: &mut C,
    request: &ChatRequest,
    plan: Plan<'_>,
    context: &mut X,
    (prepares, mut prepare, mut send): (
        bool,
        impl FnMut(&C) -> Result<P, C::Error>,
        impl FnMut(&mut C, &mut X, u32, P) -> Result<Completion, C::Error>,
    ),
    mut announce: impl FnMut(&mut X, Retry),
    admit: impl Fn(&CallState, Option<Instant>) -> Admission,
) -> Result<Completion, C::Error>
where
    C: Driven,
{
    let recalled = client.recall(plan.key);
    client.state_mut().refusals = recalled;
    let mut probed = false;
    let mut attempt = 1;
    let mut first_failed = None;
    let mut window_retry = None;
    let failure = loop {
        let pending = window_retry.take();
        let cutoff = pending.as_ref().map(|&(cutoff, _)| cutoff);
        let prepared = if prepares {
            let check = || {
                if client.state().pace.cancelled() {
                    Err(Admission::Stopped)
                } else if cutoff.is_some_and(|cutoff| Instant::now() >= cutoff) {
                    Err(Admission::TooLate)
                } else {
                    Ok(())
                }
            };
            // A local operation (such as browser sign-in) can take longer than the retry window.
            let prepared = check().and_then(|()| {
                let prepared = prepare(client);
                check()?;
                Ok(prepared)
            });
            match prepared {
                Ok(Ok(prepared)) => prepared,
                Ok(Err(error)) => break error,
                Err(Admission::Stopped) => break C::cancelled(),
                Err(Admission::TooLate) => break window_retry_error(pending),
                Err(Admission::Ready) => unreachable!("a preparation check cannot admit"),
            }
        } else {
            match prepare(client) {
                Ok(prepared) => prepared,
                Err(error) => break error,
            }
        };
        let result = if cutoff.is_none() && client.state().request_rate.is_none() {
            // Keep the existing accounting and cancellation path without either bound.
            client.state_mut().spent.begin_attempt();
            if client.state().pace.cancelled() {
                Err(C::cancelled())
            } else {
                send(client, context, attempt, prepared)
            }
        } else {
            match admit(client.state(), cutoff) {
                Admission::Stopped => break C::cancelled(),
                Admission::TooLate => break window_retry_error(pending),
                Admission::Ready => {
                    // Keep the last attempt's usage intact until we proceed to send.
                    client.state_mut().spent.begin_attempt();
                    send(client, context, attempt, prepared)
                }
            }
        };
        let error = match result {
            Ok(completion) => return Ok(settled(client, plan.key, probed, completion)),
            Err(error) => error,
        };
        if client.mend(&error)? {
            continue;
        }
        let mut conceded = None;
        for &concession in plan.order {
            if !client.state().refusals.has_given_up(concession)
                && client.refused(request, concession, &error)
            {
                conceded = Some(concession);
                break;
            }
        }
        if let Some(concession) = conceded {
            put_the_tier_back(client, recalled.service_tier, concession);
            client.state_mut().refusals.give_up(concession);
            client.state_mut().spent.conceded.push(concession);
            probed = true;
        } else if let Some((retry, cutoff)) =
            pause_before_next(client, attempt, &error, &mut first_failed)
        {
            client.log_retry(retry.attempt, retry.pause);
            announce(context, retry);
            if !client.state().pace.wait(retry.pause) {
                return Err(C::cancelled());
            }
            attempt += 1;
            window_retry = cutoff.map(|cutoff| (cutoff, error));
        } else {
            break error;
        }
    };
    // A failed probe proves nothing about what it gave up.
    if probed {
        client.state_mut().refusals = recalled;
    }
    Err(failure)
}

fn window_retry_error<E>(pending: Option<(Instant, E)>) -> E {
    let Some((_, error)) = pending else {
        unreachable!("a retry cutoff requires a pending error");
    };
    error
}

#[derive(Debug, PartialEq, Eq)]
enum Admission {
    Ready,
    Stopped,
    TooLate,
}

fn admit(
    state: &CallState,
    table: &RequestRate,
    cutoff: Option<Instant>,
    wait: impl Fn(&Pace, Duration) -> bool,
) -> Admission {
    admit_with_clock(state, table, cutoff, wait, Instant::now)
}

fn admit_with_clock(
    state: &CallState,
    table: &RequestRate,
    cutoff: Option<Instant>,
    wait: impl Fn(&Pace, Duration) -> bool,
    now: impl Fn() -> Instant,
) -> Admission {
    let pace = &state.pace;
    let check = |now| {
        if pace.cancelled() {
            Err(Admission::Stopped)
        } else if cutoff.is_some_and(|cutoff| now >= cutoff) {
            Err(Admission::TooLate)
        } else {
            Ok(())
        }
    };
    let Some(rate) = state.request_rate.as_ref() else {
        return check(now()).err().unwrap_or(Admission::Ready);
    };
    let key = RateKey {
        provider: &rate.provider,
        wire_model: &rate.wire_model,
    };
    loop {
        if let Err(reason) = check(now()) {
            return reason;
        }
        // A denial holds no capacity. A finished wait must contend again. A committed
        // reservation starts the attempt, so do not return a stop or cutoff after it.
        match table.reserve_if(key, rate.limit, &now, check) {
            Ok(None) => return Admission::Ready,
            Err(reason) => return reason,
            Ok(Some(next)) if cutoff.is_some_and(|cutoff| next >= cutoff) => {
                return Admission::TooLate;
            }
            Ok(Some(next)) => {
                if !wait(pace, next.saturating_duration_since(now())) {
                    return Admission::Stopped;
                }
            }
        }
    }
}

/// The retry to announce and wait out after attempt number `attempt` failed with `error`, or `None`
/// where the failure is the caller's.
///
/// The count decides first. Past it, a failure of the connection is sent again while the client's
/// window, measured from `first_failed` (set at the first such failure), still holds the pause
/// that would precede the next attempt. The second result is the cutoff when only the window
/// allows the retry. The pause is asked for only when it is going to be waited on or weighed
/// against the window.
fn pause_before_next<C: Driven>(
    client: &C,
    attempt: u32,
    error: &C::Error,
    first_failed: &mut Option<Instant>,
) -> Option<(Retry, Option<Instant>)> {
    let failed_at =
        C::of_the_connection(error).then(|| *first_failed.get_or_insert_with(Instant::now));
    let window = client.retry_window().zip(failed_at);
    let gives_up_in = window.map(|(window, failed_at)| window.saturating_sub(failed_at.elapsed()));
    let retry = |pause| Retry {
        attempt: attempt + 1,
        pause,
        gives_up_in,
    };
    if client.asks_again(attempt, error) {
        return Some((retry(client.pause(attempt, error)), None));
    }
    let (window, failed_at) = window?;
    let pause = client.pause(attempt, error);
    (failed_at.elapsed() + pause <= window).then(|| (retry(pause), Some(failed_at + window)))
}

/// The reply of an attempt that answered, with the cost of the earlier ones added, after
/// remembering what the concessions it was sent without proved.
fn settled<C: Driven>(
    client: &mut C,
    key: &str,
    probed: bool,
    mut completion: Completion,
) -> Completion {
    if probed {
        client.remember(key, client.state().refusals);
    }
    client.state_mut().spent.bill(&mut completion);
    completion
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::Effort;
    use crate::{remember, remembered};

    fn usage(prompt: u64, completion: u64) -> Usage {
        Usage {
            prompt_tokens: prompt,
            completion_tokens: completion,
            ..Usage::default()
        }
    }

    fn completion_with(usage: Usage) -> Completion {
        Completion {
            content: bravebot_core::value::Labelled::new(
                String::new(),
                bravebot_core::label::Label::untrusted_public(),
            ),
            model: String::new(),
            calls: Vec::new(),
            context_tokens: 0,
            usage,
            cut_off: None,
            uncacheable: 0,
        }
    }

    #[test]
    fn the_total_is_the_retried_usage_plus_the_completed_usage() {
        let spent = Spent {
            attempts: 2,
            retried: Some(usage(10, 1)),
            completed: Some(usage(20, 2)),
            ..Spent::default()
        };
        assert_eq!(spent.total(), Some(usage(30, 3)));
        // The prompt size is the last attempt's alone.
        assert_eq!(spent.last_prompt_tokens(), Some(20));
    }

    /// SESSION-41: the amount a reply carries describes the last attempt's prompt alone, so a reply
    /// that has earlier attempts billed onto it carries none, and one with no earlier attempt keeps
    /// it. Taking the last attempt's amount off the sum of every attempt would hide uncached tokens
    /// of the earlier ones from the miss counts.
    ///
    /// Rejects: an amount kept on a summed usage, and one cleared where nothing was summed.
    #[test]
    fn billing_earlier_attempts_onto_a_reply_clears_its_uncacheable_amount() {
        let retried = Spent {
            attempts: 2,
            retried: Some(usage(10, 1)),
            completed: Some(usage(20, 2)),
            ..Spent::default()
        };
        let mut summed = completion_with(usage(20, 2));
        summed.uncacheable = 5;
        retried.bill(&mut summed);
        assert_eq!(summed.usage, usage(30, 3));
        assert_eq!(summed.uncacheable, 0);

        let single = Spent {
            attempts: 1,
            completed: Some(usage(20, 2)),
            ..Spent::default()
        };
        let mut alone = completion_with(usage(20, 2));
        alone.uncacheable = 5;
        single.bill(&mut alone);
        assert_eq!(alone.usage, usage(20, 2));
        assert_eq!(alone.uncacheable, 5);
    }

    /// A retried attempt that stated its usage followed by a final reply that stated none is a
    /// sum that is not stated, in the total and in the reply the retry is billed onto. Attempts
    /// that all stated usage give a stated sum.
    ///
    /// Rejects: a sum that is stated where either attempt was.
    #[test]
    fn a_bill_is_stated_only_where_the_retried_and_the_final_attempts_both_were() {
        let stated = |prompt, completion| Usage {
            usage_stated: true,
            ..usage(prompt, completion)
        };
        let spent = |retried, completed| Spent {
            attempts: 2,
            retried: Some(retried),
            completed: Some(completed),
            ..Spent::default()
        };

        let mixed = spent(stated(10, 1), Usage::default());
        let mut completion = completion_with(Usage::default());
        mixed.bill(&mut completion);
        assert_eq!(completion.usage.prompt_tokens, 10);
        assert!(!completion.usage.usage_stated);
        assert!(!mixed.total().unwrap().usage_stated);

        let measured = spent(stated(10, 1), usage(20, 2));
        let mut completion = completion_with(usage(20, 2));
        measured.bill(&mut completion);
        assert_eq!(completion.usage.prompt_tokens, 30);
        assert!(!completion.usage.usage_stated);
        assert!(!measured.total().unwrap().usage_stated);

        let both = spent(stated(10, 1), stated(20, 2));
        let mut completion = completion_with(stated(20, 2));
        both.bill(&mut completion);
        assert!(completion.usage.usage_stated);
        assert!(both.total().unwrap().usage_stated);

        let unstated_retry = spent(usage(10, 1), stated(20, 2));
        let mut completion = completion_with(stated(20, 2));
        unstated_retry.bill(&mut completion);
        assert!(!completion.usage.usage_stated);
    }

    #[test]
    fn a_measured_zero_stays_known_and_nothing_measured_stays_unknown() {
        let zero = Spent {
            completed: Some(Usage::default()),
            ..Spent::default()
        };
        assert_eq!(zero.total(), Some(Usage::default()));
        assert_eq!(zero.last_prompt_tokens(), Some(0));

        let nothing = Spent::default();
        assert_eq!(nothing.total(), None);
        assert_eq!(nothing.last_prompt_tokens(), None);
    }

    #[test]
    fn beginning_an_attempt_keeps_what_the_earlier_ones_were_billed() {
        let mut spent = Spent::default();
        spent.begin_call();
        spent.sent();
        spent.record(Some(usage(10, 1)));
        spent.begin_attempt();
        spent.sent();
        assert_eq!(spent.completed, None);
        assert_eq!(spent.total(), Some(usage(10, 1)));
        spent.record(Some(usage(5, 2)));
        assert_eq!(spent.total(), Some(usage(15, 3)));
        assert_eq!(spent.last_prompt_tokens(), Some(5));
        assert_eq!(spent.attempts, 2);

        // A third attempt that reports nothing still carries both earlier bills.
        spent.begin_attempt();
        spent.sent();
        assert_eq!(spent.completed, None);
        assert_eq!(spent.last_prompt_tokens(), None);
        assert_eq!(spent.total(), Some(usage(15, 3)));
        spent.record(Some(usage(1, 1)));
        assert_eq!(spent.total(), Some(usage(16, 4)));
        assert_eq!(spent.attempts, 3);
    }

    /// SESSION-43: a call that retried and then failed, or retried and then succeeded, holds the
    /// cost each attempt stated once, in the total a caller charges and in the reply a retry is
    /// billed onto. Reading the total again changes nothing.
    ///
    /// The faults it rejects: a retry that drops the earlier attempt's cost; a failed final
    /// attempt whose cost is counted both in `retried` and in `completed`; a bill that adds the
    /// retried cost to a reply that already holds it, so that the cost is counted twice; a total
    /// that moves when it is read twice.
    #[test]
    fn a_retried_and_a_failed_request_each_add_the_stated_cost_once() {
        use crate::protocol::{Costs, Currency};
        let costed = |micros| Usage {
            prompt_tokens: 10,
            cost: Costs::of(micros, Currency::Credits),
            ..Usage::default()
        };
        let mut spent = Spent::default();
        spent.begin_call();
        spent.sent();
        spent.record(Some(costed(7)));
        // The first attempt failed and a second was sent: its cost is set aside, not repeated.
        spent.begin_attempt();
        spent.sent();
        let after_retry = spent.total().unwrap();
        assert_eq!(after_retry.cost.in_currency(Currency::Credits), Some(7));
        assert_eq!(after_retry.cost.replies, 1);

        // The second attempt failed with a cost of its own.
        spent.record(Some(costed(30)));
        for _ in 0..2 {
            let total = spent.total().unwrap();
            assert_eq!(total.cost.in_currency(Currency::Credits), Some(37));
            assert_eq!(total.cost.replies, 2);
        }

        // A reply that carries the last attempt's usage is billed the earlier ones only.
        let mut completion = completion_with(costed(30));
        spent.bill(&mut completion);
        assert_eq!(
            completion.usage.cost.in_currency(Currency::Credits),
            Some(37)
        );
        assert_eq!(completion.usage.cost.replies, 2);
        assert_eq!(Some(completion.usage), spent.total());

        // A third attempt that stated no cost adds none and keeps both earlier figures.
        spent.begin_attempt();
        spent.record(Some(usage(10, 0)));
        let total = spent.total().unwrap();
        assert_eq!(total.cost.in_currency(Currency::Credits), Some(37));
        assert_eq!(total.cost.replies, 2);
    }

    #[test]
    fn an_attempt_that_reports_nothing_replaces_the_one_before_it_with_nothing() {
        let mut spent = Spent::default();
        spent.record(Some(usage(10, 1)));
        spent.record(None);
        assert_eq!(spent.completed, None);
        assert_eq!(spent.total(), None);
    }

    /// SESSION-41: the counts are taken from each attempt's own usage as it is set aside or ends,
    /// so a stated zero followed by a full hit is one stated-zero miss and no cause-not-determined
    /// miss, though their summed usage reads as a partial hit. An attempt that reported nothing
    /// counts nothing, and a new call forgets the counts.
    #[test]
    fn the_counts_are_one_request_each_and_not_taken_from_the_summed_usage() {
        let stated = |read| Usage {
            prompt_tokens: 1000,
            completion_tokens: 0,
            cached: crate::protocol::Cached {
                written_1h_tokens: 0,
                read_tokens: read,
                written_tokens: 0,
                stated: true,
            },
            cost: crate::protocol::Costs::default(),
            usage_stated: true,
        };
        let mut spent = Spent::default();
        spent.begin_call();
        spent.record(Some(stated(0)));
        spent.begin_attempt();
        spent.record(Some(stated(1000)));
        let counts = spent.cache_misses();
        assert_eq!(counts.stated_zero, 1);
        assert_eq!(counts.cause_not_determined, 0, "the sum was classified");
        assert_eq!(
            spent.total().map(|usage| usage.cached.read_tokens),
            Some(1000)
        );

        spent.begin_attempt();
        assert_eq!(
            spent.cache_misses(),
            counts,
            "an attempt with no usage counts nothing"
        );

        spent.begin_call();
        assert_eq!(spent.cache_misses(), CacheMissCounts::default());
    }

    /// SESSION-41: the amount the service never caches belongs to the attempt it was set for. A
    /// full read of the rest is no miss, the next attempt starts with none, and a new call forgets it.
    #[test]
    fn an_attempts_instruction_amount_is_taken_off_its_own_prompt_and_no_other() {
        let stated = |read| Usage {
            prompt_tokens: 1000,
            completion_tokens: 0,
            cached: crate::protocol::Cached {
                written_1h_tokens: 0,
                read_tokens: read,
                written_tokens: 0,
                stated: true,
            },
            cost: crate::protocol::Costs::default(),
            usage_stated: true,
        };
        let mut spent = Spent::default();
        spent.begin_call();
        spent.set_uncacheable(100);
        spent.record(Some(stated(900)));
        let counts = spent.cache_misses();
        assert_eq!(
            counts.cause_not_determined, 0,
            "the amount was not taken off"
        );
        assert_eq!(counts.instruction_requests, 1);
        assert_eq!(counts.instruction_uncached, 100);

        spent.begin_attempt();
        assert_eq!(
            spent.uncacheable, 0,
            "the next attempt inherited the amount"
        );
        spent.record(Some(stated(900)));
        let counts = spent.cache_misses();
        assert_eq!(counts.cause_not_determined, 1);
        assert_eq!(counts.instruction_requests, 1);

        spent.begin_call();
        assert_eq!(spent.uncacheable, 0);
        assert_eq!(spent.cache_misses(), CacheMissCounts::default());
    }

    fn request_with(effort: Option<Effort>) -> ChatRequest {
        ChatRequest::new("model", Vec::new()).with_effort(effort)
    }

    #[test]
    fn beginning_a_call_clears_the_count_and_both_usages() {
        let mut spent = Spent {
            attempts: 3,
            retried: Some(usage(1, 1)),
            completed: Some(usage(2, 2)),
            ..Spent::default()
        };
        spent.begin_call();
        assert_eq!(spent.attempts, 0);
        assert_eq!(spent.total(), None);
        assert_eq!(spent.last_prompt_tokens(), None);
    }

    #[test]
    fn billing_adds_the_earlier_attempts_to_the_reply() {
        let spent = Spent {
            attempts: 2,
            retried: Some(usage(10, 1)),
            completed: Some(usage(20, 2)),
            ..Spent::default()
        };
        let mut completion = completion_with(usage(20, 2));
        spent.bill(&mut completion);
        assert_eq!(completion.usage, usage(30, 3));

        let mut alone = completion_with(usage(20, 2));
        Spent::default().bill(&mut alone);
        assert_eq!(alone.usage, usage(20, 2));
    }

    #[test]
    fn a_wait_ends_early_and_says_so_when_a_stop_lands_in_the_middle_of_it() {
        let cancel = Cancel::new();
        let mut pace = Pace::new(Duration::ZERO);
        pace.cancel = Some(cancel.clone());
        let stopper = std::thread::spawn({
            let cancel = cancel.clone();
            move || {
                std::thread::sleep(Duration::from_millis(120));
                cancel.cancel();
            }
        });
        let started = std::time::Instant::now();
        let finished = pace.wait(Duration::from_secs(20));
        stopper.join().expect("the stopper thread panicked");
        assert!(!finished, "a stopped wait must say it did not finish");
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "the wait slept through the stop"
        );
    }

    #[test]
    fn a_wait_nobody_stops_finishes_and_says_so() {
        let pace = Pace::new(Duration::ZERO);
        assert!(pace.wait(Duration::from_millis(60)));
        assert!(pace.wait(Duration::ZERO));
        let mut idle = Pace::new(Duration::ZERO);
        idle.cancel = Some(Cancel::new());
        assert!(idle.wait(Duration::from_millis(60)));
    }

    #[test]
    fn a_wait_started_after_a_stop_does_not_sleep() {
        let cancel = Cancel::new();
        cancel.cancel();
        let mut pace = Pace::new(Duration::ZERO);
        pace.cancel = Some(cancel);
        let started = std::time::Instant::now();
        assert!(!pace.wait(Duration::from_secs(20)));
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    /// How an attempt of the fake client ended.
    #[derive(Debug, PartialEq, Clone, Copy)]
    enum Ended {
        Answered,
        /// The service refused the contents of the request.
        Refused,
        /// A rate limit, asking for this long a wait.
        Throttled(Duration),
        /// The connection failed before any of a reply came.
        Dropped,
        /// A reply that began and was cut off, which the count sends again and the window does not.
        Cut,
        /// A failure nobody can do anything about.
        Failed,
        /// A failure the client repairs once and sends the request again after.
        Rejected,
        Stopped,
    }

    /// A client that answers from a script, so the driver is exercised without a network.
    struct Fake {
        call: CallState,
        /// What each attempt reports as its usage and how it ends, first to last.
        script: std::collections::VecDeque<(Option<Usage>, Ended)>,
        /// How many requests may be sent in all.
        allowed: u32,
        /// How long after the first failed connection requests are still sent, where stated.
        window: Option<Duration>,
        /// The pause the driver asked this client for, per wait.
        paused: std::cell::RefCell<Vec<Duration>>,
        /// `mend` repairs only the first rejection, so a second repair is told from the first.
        mended: u32,
    }

    impl Fake {
        fn new(script: Vec<(Option<Usage>, Ended)>) -> Self {
            Self {
                call: CallState::new(Duration::ZERO),
                script: script.into(),
                allowed: 3,
                window: None,
                paused: std::cell::RefCell::new(Vec::new()),
                mended: 0,
            }
        }

        fn ending(ends: Vec<Ended>) -> Self {
            Self::new(ends.into_iter().map(|end| (None, end)).collect())
        }
    }

    /// What the driver's closures see: the refusals each request was sent with, and when the
    /// driver announced an attempt.
    struct Seen {
        started: std::time::Instant,
        sent_with: Vec<Refusals>,
        announced: Vec<(u32, Duration)>,
        /// The whole announcement of each retry, in order.
        retries: Vec<Retry>,
    }

    impl Seen {
        fn new() -> Self {
            Self {
                started: std::time::Instant::now(),
                sent_with: Vec::new(),
                announced: Vec::new(),
                retries: Vec::new(),
            }
        }
    }

    impl Driven for Fake {
        type Error = Ended;

        fn cancelled() -> Ended {
            Ended::Stopped
        }

        fn state(&self) -> &CallState {
            &self.call
        }

        fn state_mut(&mut self) -> &mut CallState {
            &mut self.call
        }

        fn refused(&self, _: &ChatRequest, _: Concession, error: &Ended) -> bool {
            *error == Ended::Refused
        }

        fn asks_again(&self, attempt: u32, error: &Ended) -> bool {
            attempt < self.allowed
                && matches!(error, Ended::Throttled(_) | Ended::Dropped | Ended::Cut)
        }

        fn retry_window(&self) -> Option<Duration> {
            self.window
        }

        fn of_the_connection(error: &Ended) -> bool {
            matches!(error, Ended::Throttled(_) | Ended::Dropped)
        }

        fn pause(&self, _: u32, error: &Ended) -> Duration {
            let pause = match error {
                Ended::Throttled(asked) => *asked,
                _ => Duration::ZERO,
            };
            self.paused.borrow_mut().push(pause);
            pause
        }

        fn log_retry(&self, _: u32, _: Duration) {}

        /// Repairs the first rejection only, as a token is replaced once.
        fn mend(&mut self, error: &Ended) -> Result<bool, Ended> {
            if *error == Ended::Rejected && self.mended == 0 {
                self.mended += 1;
                return Ok(true);
            }
            Ok(false)
        }
    }

    /// One attempt of the fake: note what the request carried, count it, and end as scripted.
    fn attempt_of(client: &mut Fake, seen: &mut Seen, _: u32) -> Result<Completion, Ended> {
        seen.sent_with.push(client.call.refusals);
        client.call.spent.sent();
        let Some((reported, end)) = client.script.pop_front() else {
            panic!("the script ran out");
        };
        client.call.spent.record(reported);
        match end {
            Ended::Answered => Ok(completion_with(reported.unwrap_or_default())),
            other => Err(other),
        }
    }

    fn run_fake(
        client: &mut Fake,
        key: &str,
        order: &[Concession],
        seen: &mut Seen,
    ) -> Result<Completion, Ended> {
        client.call.spent.begin_call();
        drive(
            client,
            &request_with(None),
            Plan { key, order },
            seen,
            attempt_of,
            |seen, retry| {
                seen.announced.push((retry.attempt, seen.started.elapsed()));
                seen.retries.push(retry);
            },
        )
    }

    fn no_quota_wait(_: &Pace, _: Duration) -> bool {
        unreachable!("this attempt must not wait for quota")
    }

    const RATE_KEY: RateKey<'static> = RateKey {
        provider: "driver-rate-test",
        wire_model: "configured-wire-model",
    };

    /// Rejects a driver that reserves a slot only for the retries it counts: a concession and a
    /// repair send a request too, so each must spend capacity or the provider's cap is exceeded.
    #[test]
    fn a_retry_a_concession_and_a_repair_each_reserve_capacity() {
        let limit = NonZeroU64::new(4).unwrap();
        let mut client = Fake::ending(vec![
            Ended::Throttled(Duration::ZERO),
            Ended::Refused,
            Ended::Rejected,
            Ended::Answered,
        ]);
        client.call.set_request_rate(RATE_KEY, Some(limit));
        let mut seen = Seen::new();
        run_fake(
            &mut client,
            "driver-test\nreserve-every-send",
            &[Concession::Effort],
            &mut seen,
        )
        .unwrap();
        assert_eq!(client.call.attempts(), 4);
        assert_eq!(
            seen.announced.len(),
            1,
            "only the reactive pause is a retry"
        );
        assert!(
            RequestRate::process().reserve(RATE_KEY, limit).is_err(),
            "four sends must exhaust four slots on the configured key"
        );
    }

    /// Rejects a driver that takes the clock before a slow preparation, so the slot it reserves
    /// starts at the wrong instant and expires early, admitting the next caller inside its minute.
    #[test]
    fn slow_preparation_does_not_age_the_slot_before_a_send() {
        use std::cell::Cell;

        let table = RequestRate::default();
        let limit = NonZeroU64::MIN;
        let minute = Duration::from_secs(60);
        let now = Cell::new(Instant::now());
        let preparations = Cell::new(0);
        let mut client = Fake::ending(vec![Ended::Dropped, Ended::Answered]);
        client.call.set_request_rate(RATE_KEY, Some(limit));
        let mut seen = Seen::new();
        drive_prepared_with_rate(
            &mut client,
            &request_with(None),
            Plan {
                key: "driver-test\nslow-preparation",
                order: &[],
            },
            &mut seen,
            (
                true,
                |_: &Fake| {
                    now.set(now.get() + minute);
                    preparations.set(preparations.get() + 1);
                    Ok(preparations.get())
                },
                |client: &mut Fake, seen: &mut Seen, attempt, prepared| {
                    assert_eq!(prepared, attempt);
                    assert_eq!(
                        table.reserve_if(RATE_KEY, limit, || now.get(), |_| Ok::<_, ()>(())),
                        Ok(Some(now.get() + minute)),
                        "a second caller could send at the same time as this one"
                    );
                    attempt_of(client, seen, attempt)
                },
            ),
            |seen, retry| seen.retries.push(retry),
            |state, cutoff| admit_with_clock(state, &table, cutoff, no_quota_wait, || now.get()),
        )
        .unwrap();
        assert_eq!(preparations.get(), 2);
        assert_eq!(client.call.attempts(), 2);
        assert_eq!(seen.retries.len(), 1);
    }

    /// Rejects a driver that reserves capacity before preparing an attempt: preparation that fails
    /// or is stopped sends nothing, so it must not spend a slot nor drop the last attempt's usage.
    #[test]
    fn an_unsent_retry_preserves_usage_and_reserves_no_slot_when_preparation_ends_it() {
        use std::cell::Cell;

        for stop in [false, true] {
            let table = RequestRate::default();
            let limit = NonZeroU64::MIN;
            let now = Cell::new(Instant::now());
            let cancel = Cancel::new();
            let mut client = Fake::new(vec![(Some(usage(10, 1)), Ended::Dropped)]);
            client.call.set_request_rate(RATE_KEY, Some(limit));
            client.call.pace.cancel = Some(cancel.clone());
            let mut seen = Seen::new();
            let result = drive_prepared_with_rate(
                &mut client,
                &request_with(None),
                Plan {
                    key: "driver-test\npreparation-ends-retry",
                    order: &[],
                },
                &mut seen,
                (
                    true,
                    |client: &Fake| {
                        if client.call.attempts() == 0 {
                            return Ok(());
                        }
                        now.set(now.get() + Duration::from_secs(60));
                        if stop {
                            cancel.cancel();
                            Ok(())
                        } else {
                            Err(Ended::Failed)
                        }
                    },
                    |client: &mut Fake, seen: &mut Seen, attempt, _| {
                        attempt_of(client, seen, attempt)
                    },
                ),
                |seen, retry| seen.retries.push(retry),
                |state, cutoff| {
                    admit_with_clock(state, &table, cutoff, no_quota_wait, || now.get())
                },
            );
            assert_eq!(
                result.unwrap_err(),
                if stop { Ended::Stopped } else { Ended::Failed }
            );
            assert_eq!(client.call.attempts(), 1);
            assert_eq!(client.call.last_request_tokens(), Some(10));
            assert_eq!(client.call.completed_usage(), Some(usage(10, 1)));
            assert_eq!(
                table.reserve_if(RATE_KEY, limit, || now.get(), |_| Ok::<_, ()>(())),
                Ok(None),
                "preparation that did not produce a send must not spend a slot"
            );
        }
    }

    /// Rejects a driver that sends a retry after a stop landed while it waited for quota, and one
    /// that gives up the last attempt's usage while it waits: nothing was sent to bill.
    #[test]
    fn a_stop_during_exhausted_capacity_does_not_start_the_retry() {
        let table = RequestRate::default();
        let limit = NonZeroU64::MIN;
        let mut client = Fake::new(vec![
            (Some(usage(10, 1)), Ended::Dropped),
            (None, Ended::Answered),
        ]);
        client.call.set_request_rate(RATE_KEY, Some(limit));
        let cancel = Cancel::new();
        client.call.pace.cancel = Some(cancel.clone());
        let slept = std::cell::Cell::new(false);
        let mut seen = Seen::new();
        let result = drive_with_rate(
            &mut client,
            &request_with(None),
            Plan {
                key: "driver-test\nstop-in-quota-wait",
                order: &[],
            },
            &mut seen,
            attempt_of,
            |_, _| {},
            |state, cutoff| {
                admit(state, &table, cutoff, |pace, delay| {
                    assert!(delay > SLICE, "the reservation must be exhausted");
                    pace.wait_with(delay, |slice| {
                        assert!(!slept.replace(true), "the wait ignored the stop");
                        cancel.cancel();
                        std::thread::sleep(slice);
                    })
                })
            },
        );
        assert!(slept.get(), "the retry never waited for a reservation");
        assert_eq!(result.unwrap_err(), Ended::Stopped);
        assert_eq!(client.call.attempts(), 1);
        assert_eq!(client.call.last_request_tokens(), Some(10));
        assert_eq!(seen.sent_with.len(), 1);
    }

    /// Rejects a driver that waits out a reservation it can already see falls past the retry
    /// window, and one that ends such a call with anything but the error it was retrying.
    #[test]
    fn a_window_only_retry_that_cannot_get_capacity_in_time_returns_its_error() {
        let table = RequestRate::default();
        let mut client = Fake::ending(vec![Ended::Dropped, Ended::Answered]);
        client.allowed = 1;
        client.window = Some(Duration::from_secs(5));
        client
            .call
            .set_request_rate(RATE_KEY, Some(NonZeroU64::MIN));
        let mut seen = Seen::new();
        let result = drive_with_rate(
            &mut client,
            &request_with(None),
            Plan {
                key: "driver-test\nquota-exceeds-window",
                order: &[],
            },
            &mut seen,
            attempt_of,
            |_, _| {},
            |state, cutoff| admit(state, &table, cutoff, no_quota_wait),
        );
        assert_eq!(result.unwrap_err(), Ended::Dropped);
        assert_eq!(client.call.attempts(), 1);
    }

    /// Rejects a driver that records the reservation before the stop and the cutoff are checked, so
    /// an attempt that is never sent still spends a slot. A stop outranks a cutoff.
    #[test]
    fn a_stop_or_cutoff_during_reservation_leaves_the_slot_free() {
        use std::cell::Cell;

        for (stop, expected) in [(false, Admission::TooLate), (true, Admission::Stopped)] {
            let table = RequestRate::default();
            let limit = NonZeroU64::MIN;
            let mut state = CallState::new(Duration::ZERO);
            state.set_request_rate(RATE_KEY, Some(limit));
            let cancel = Cancel::new();
            state.pace.cancel = Some(cancel.clone());
            let start = Instant::now();
            let cutoff = start + Duration::from_secs(1);
            let reads = Cell::new(0);
            let admission =
                admit_with_clock(&state, &table, Some(cutoff), no_quota_wait, || match reads
                    .replace(reads.get() + 1)
                {
                    0 | 1 => start,
                    _ => {
                        if stop {
                            cancel.cancel();
                        }
                        cutoff
                    }
                });
            assert_eq!(
                admission, expected,
                "a cancelled retry takes precedence over cutoff"
            );
            assert_eq!(
                table.reserve(RATE_KEY, limit),
                Ok(()),
                "an unsent attempt used the slot"
            );
        }
    }

    /// Rejects a driver that treats a denial as final: a slot another caller holds reopens when
    /// that caller's minute ends, and only contending again finds it.
    #[test]
    fn waiting_for_quota_recontends_until_a_slot_is_free() {
        use std::cell::Cell;

        let table = RequestRate::default();
        let mut state = CallState::new(Duration::ZERO);
        let limit = NonZeroU64::MIN;
        state.set_request_rate(RATE_KEY, Some(limit));
        let minute = Duration::from_secs(60);
        let now = Cell::new(Instant::now());
        let reserve = || table.reserve_if(RATE_KEY, limit, || now.get(), |_| Ok::<_, ()>(()));
        assert_eq!(reserve(), Ok(None));
        let waits = Cell::new(0);
        assert_eq!(
            admit_with_clock(
                &state,
                &table,
                None,
                |_, delay| {
                    assert_eq!(delay, minute);
                    now.set(now.get() + delay);
                    let previous = waits.replace(waits.get() + 1);
                    assert!(previous < 2, "capacity reopened without a contender");
                    if previous == 0 {
                        assert_eq!(reserve(), Ok(None), "a contender must get the first slot");
                    }
                    true
                },
                || now.get(),
            ),
            Admission::Ready,
        );
        assert_eq!(waits.get(), 2);
        assert_eq!(reserve(), Ok(Some(now.get() + minute)));
    }

    /// Rejects a driver that sends the retry once the clock has reached the window's cutoff, or
    /// that answers with anything but the error the window was retrying, and one that drops the
    /// last attempt's usage when the window runs out.
    #[test]
    fn an_unlimited_window_only_retry_at_its_cutoff_keeps_the_last_attempt() {
        for (stop, expected) in [(false, Ended::Dropped), (true, Ended::Stopped)] {
            let table = RequestRate::default();
            let cancel = Cancel::new();
            let mut client = Fake::new(vec![
                (Some(usage(10, 1)), Ended::Dropped),
                (None, Ended::Answered),
            ]);
            client.call.pace.cancel = Some(cancel.clone());
            client.allowed = 1;
            client.window = Some(Duration::from_secs(5));
            let mut seen = Seen::new();
            let result = drive_with_rate(
                &mut client,
                &request_with(None),
                Plan {
                    key: "driver-test\nunlimited-cutoff",
                    order: &[],
                },
                &mut seen,
                attempt_of,
                |seen, retry| seen.retries.push(retry),
                |state, cutoff| {
                    let cutoff = cutoff.unwrap();
                    if stop {
                        cancel.cancel();
                    }
                    admit_with_clock(state, &table, Some(cutoff), no_quota_wait, || cutoff)
                },
            );
            assert_eq!(result.unwrap_err(), expected);
            assert_eq!(seen.retries.len(), 1);
            assert_eq!(client.call.attempts(), 1);
            assert_eq!(client.call.last_request_tokens(), Some(10));
            assert_eq!(client.call.completed_usage(), Some(usage(10, 1)));
        }
    }

    fn effort_only() -> Refusals {
        Refusals {
            effort: true,
            ..Refusals::default()
        }
    }

    fn caching_only() -> Refusals {
        Refusals {
            caching: true,
            ..Refusals::default()
        }
    }

    /// Rejects a driver that gives fields up in an order of its own: the same two refusals must
    /// give up a different field first when the caller passes a different order.
    #[test]
    fn the_order_fields_are_given_up_in_is_the_callers() {
        for (order, first, key) in [
            (
                [Concession::Effort, Concession::Breakpoints],
                effort_only(),
                "driver-test\norder-effort-first",
            ),
            (
                [Concession::Breakpoints, Concession::Effort],
                caching_only(),
                "driver-test\norder-breakpoints-first",
            ),
        ] {
            let mut client = Fake::ending(vec![Ended::Refused, Ended::Answered]);
            let mut seen = Seen::new();
            run_fake(&mut client, key, &order, &mut seen).expect("the second request answers");
            assert_eq!(
                seen.sent_with,
                [Refusals::default(), first],
                "the first refusal gave up the wrong field for {order:?}"
            );
            assert_eq!(remembered(key), first, "what answered was not remembered");
        }

        // Two refusals give up both, the second field being the next in the order.
        let key = "driver-test\norder-both";
        let mut client = Fake::ending(vec![Ended::Refused, Ended::Refused, Ended::Answered]);
        let mut seen = Seen::new();
        let order = [Concession::Breakpoints, Concession::Effort];
        run_fake(&mut client, key, &order, &mut seen).expect("the third request answers");
        assert_eq!(
            seen.sent_with.last(),
            Some(&Refusals {
                caching: true,
                effort: true,
                ..Refusals::default()
            })
        );
    }

    /// Rejects a driver that writes down what a failed probe gave up, or leaves it given up: a
    /// refusal that outlived every concession proves nothing about any of them.
    #[test]
    fn a_probe_that_failed_as_well_remembers_nothing_and_restores_what_was_known() {
        let order = [Concession::Effort, Concession::Breakpoints];

        let key = "driver-test\nprobe-fails-unknown";
        let mut client = Fake::ending(vec![Ended::Refused, Ended::Refused, Ended::Refused]);
        let mut seen = Seen::new();
        let result = run_fake(&mut client, key, &order, &mut seen);
        assert_eq!(result.unwrap_err(), Ended::Refused);
        assert_eq!(seen.sent_with.len(), 3, "both fields were not tried");
        assert_eq!(
            remembered(key),
            Refusals::default(),
            "a failed probe was written"
        );
        assert_eq!(
            client.call.refusals,
            Refusals::default(),
            "the fields stayed given up"
        );

        // What was known before the request is what comes back, and stays known.
        let known = "driver-test\nprobe-fails-known";
        remember(known, effort_only());
        let mut client = Fake::ending(vec![Ended::Refused, Ended::Refused]);
        let mut seen = Seen::new();
        let result = run_fake(&mut client, known, &order, &mut seen);
        assert_eq!(result.unwrap_err(), Ended::Refused);
        assert_eq!(
            seen.sent_with,
            [
                effort_only(),
                Refusals {
                    caching: true,
                    effort: true,
                    ..Refusals::default()
                }
            ]
        );
        assert_eq!(client.call.refusals, effort_only());
        assert_eq!(remembered(known), effort_only());
    }

    /// Rejects a driver that ignores a repair, one that waits or announces before sending again
    /// after it, one that counts it against the attempts, and one that repairs without end.
    #[test]
    fn a_mended_failure_is_sent_again_at_once_and_counts_against_nothing() {
        // Three throttled attempts after the repair still fit the three allowed: the repair is not
        // one of them.
        let mut client = Fake::ending(vec![
            Ended::Rejected,
            Ended::Throttled(Duration::ZERO),
            Ended::Throttled(Duration::ZERO),
            Ended::Answered,
        ]);
        let mut seen = Seen::new();
        run_fake(&mut client, "driver-test\nmended", &[], &mut seen)
            .expect("the repair was counted against the attempts");
        assert_eq!(seen.sent_with.len(), 4);
        assert_eq!(client.mended, 1);
        // Only the two rate limits were waited out and announced; the repair was neither.
        assert_eq!(*client.paused.borrow(), [Duration::ZERO; 2]);
        assert_eq!(seen.announced.len(), 2);

        // A failure the client does not repair a second time ends the call.
        let mut client = Fake::ending(vec![Ended::Rejected, Ended::Rejected, Ended::Answered]);
        let mut seen = Seen::new();
        let result = run_fake(&mut client, "driver-test\nmended-once", &[], &mut seen);
        assert_eq!(result.unwrap_err(), Ended::Rejected);
        assert_eq!(seen.sent_with.len(), 2);
    }

    /// Rejects a driver that sends again without looking at the stop. The stop lands while a
    /// refused attempt is ending, so no wait is there to notice it.
    #[test]
    fn a_stop_that_lands_between_attempts_is_answered_before_the_next_is_sent() {
        let cancel = Cancel::new();
        let mut client = Fake::ending(vec![Ended::Refused, Ended::Answered]);
        client.call.pace.cancel = Some(cancel.clone());
        let mut seen = Seen::new();
        client.call.spent.begin_call();
        let result = drive(
            &mut client,
            &request_with(None),
            Plan {
                key: "driver-test\nstop-between",
                order: &[Concession::Effort],
            },
            &mut seen,
            |client: &mut Fake, seen, attempt| {
                let result = attempt_of(client, seen, attempt);
                cancel.cancel();
                result
            },
            |_, _| {},
        );
        assert_eq!(result.unwrap_err(), Ended::Stopped);
        assert_eq!(seen.sent_with.len(), 1, "a request went out after the stop");
        assert_eq!(remembered("driver-test\nstop-between"), Refusals::default());
    }

    /// Rejects a driver that bills only the last attempt, or that bills the first twice.
    #[test]
    fn usage_of_the_earlier_attempts_is_carried_into_the_reply() {
        let mut client = Fake::new(vec![
            (Some(usage(10, 1)), Ended::Throttled(Duration::ZERO)),
            (Some(usage(20, 2)), Ended::Throttled(Duration::ZERO)),
            (Some(usage(5, 3)), Ended::Answered),
        ]);
        let mut seen = Seen::new();
        let reply = run_fake(&mut client, "driver-test\nusage", &[], &mut seen)
            .expect("the third request answers");
        assert_eq!(reply.usage, usage(35, 6));
        assert_eq!(client.call.spent.attempts, 3);
        assert_eq!(client.call.spent.last_prompt_tokens(), Some(5));
    }

    /// Rejects a driver that ignores the pause the client asks for (a 429 naming how long to wait),
    /// and one that announces the attempt after the wait rather than before it.
    #[test]
    fn a_rate_limit_is_waited_out_and_announced_before_the_wait() {
        let asked = Duration::from_millis(300);
        let mut client = Fake::ending(vec![Ended::Throttled(asked), Ended::Answered]);
        let mut seen = Seen::new();
        run_fake(&mut client, "driver-test\nrate-limit", &[], &mut seen)
            .expect("the second request answers");
        assert_eq!(*client.paused.borrow(), [asked]);
        let [(attempt, announced_at)] = seen.announced[..] else {
            panic!("expected one announcement, got {:?}", seen.announced);
        };
        assert_eq!(
            attempt, 2,
            "the announcement names the attempt about to follow"
        );
        assert!(
            announced_at < asked / 2,
            "announced after the wait: {announced_at:?}"
        );
        assert!(
            seen.started.elapsed() >= asked,
            "the wait the service asked for was not taken: {:?}",
            seen.started.elapsed()
        );
    }

    /// Rejects a driver with no cap on attempts, and one that counts a given-up field against it.
    #[test]
    fn attempts_are_capped_and_a_concession_is_not_one() {
        let mut client = Fake::ending(vec![Ended::Throttled(Duration::ZERO); 10]);
        let mut seen = Seen::new();
        let result = run_fake(&mut client, "driver-test\ncap", &[], &mut seen);
        assert_eq!(result.unwrap_err(), Ended::Throttled(Duration::ZERO));
        assert_eq!(seen.sent_with.len(), 3, "more requests than are allowed");

        // Two refusals first: still three attempts at the rate limit before it gives up.
        let mut ends = vec![Ended::Refused, Ended::Refused];
        ends.extend([
            Ended::Throttled(Duration::ZERO),
            Ended::Throttled(Duration::ZERO),
        ]);
        ends.push(Ended::Answered);
        let mut client = Fake::ending(ends);
        let mut seen = Seen::new();
        let order = [Concession::Effort, Concession::Breakpoints];
        run_fake(
            &mut client,
            "driver-test\ncap-concessions",
            &order,
            &mut seen,
        )
        .expect("a concession was counted against the attempts");
        assert_eq!(seen.sent_with.len(), 5);

        // Not worth asking again: no wait and no second request.
        let mut client = Fake::ending(vec![Ended::Failed, Ended::Answered]);
        let mut seen = Seen::new();
        let result = run_fake(&mut client, "driver-test\nfailed", &[], &mut seen);
        assert_eq!(result.unwrap_err(), Ended::Failed);
        assert_eq!(seen.sent_with.len(), 1);
    }

    /// BACKEND-55: a failed connection is sent again past the count for as long as the window
    /// holds the pause that would follow, and no longer.
    ///
    /// The script holds fifty failures, so a driver that ignores the window runs it out (the fake
    /// panics) and one that stops at the count sends three. Every pause taken fits the window,
    /// so a driver that lets one run past it is rejected by the sum.
    ///
    /// The window is ten pauses, so a machine that stalls a test for a few hundred milliseconds
    /// costs some attempts and not the extension past the count. The pauses are slept for real,
    /// since the window is measured on the clock.
    #[test]
    fn a_failed_connection_is_sent_again_past_the_count_while_the_window_holds() {
        let window = Duration::from_secs(1);
        let pause = Duration::from_millis(100);
        let mut client = Fake::ending(vec![Ended::Throttled(pause); 50]);
        client.window = Some(window);
        let mut seen = Seen::new();

        let result = run_fake(&mut client, "driver-test\nwindow", &[], &mut seen);

        assert_eq!(result.unwrap_err(), Ended::Throttled(pause));
        assert!(
            seen.sent_with.len() > 3,
            "the window did not extend the count: {} requests",
            seen.sent_with.len()
        );
        assert!(
            client.script.len() > 30,
            "the window was not honoured, {} of fifty failures were used",
            50 - client.script.len()
        );
        let taken: Duration = client.paused.borrow()[..seen.sent_with.len() - 1]
            .iter()
            .sum();
        assert!(
            taken <= window,
            "pauses of {taken:?} were taken inside a window of {window:?}"
        );
        assert!(
            seen.started.elapsed() < window + Duration::from_millis(500),
            "the call ran on past its window: {:?}",
            seen.started.elapsed()
        );
    }

    /// BACKEND-55: a failure that came after a reply began is held to the count whatever the
    /// window, because each repeat of it is billed. Rejects a driver that widens the window to
    /// every failure the count sends again.
    #[test]
    fn a_window_does_not_extend_the_count_for_a_failure_that_is_not_the_connection() {
        let mut client = Fake::ending(vec![Ended::Cut; 10]);
        client.window = Some(Duration::from_secs(3600));
        let mut seen = Seen::new();

        let result = run_fake(&mut client, "driver-test\ncut", &[], &mut seen);

        assert_eq!(result.unwrap_err(), Ended::Cut);
        assert_eq!(seen.sent_with.len(), 3, "the window sent a cut reply again");
    }

    /// BACKEND-55: where only a count was stated the count alone decides, as it did before there
    /// was a window. Rejects a driver that reads no window as an unlimited one.
    #[test]
    fn with_no_window_the_count_alone_decides() {
        let mut client = Fake::ending(vec![Ended::Dropped; 10]);
        let mut seen = Seen::new();

        let result = run_fake(&mut client, "driver-test\nno-window", &[], &mut seen);

        assert_eq!(result.unwrap_err(), Ended::Dropped);
        assert_eq!(seen.sent_with.len(), 3, "more requests than are allowed");
    }

    /// BACKEND-55: a pause that does not fit the window is not waited on, and the failure is the
    /// caller's at once. Rejects a driver that waits first and finds out afterwards.
    #[test]
    fn a_pause_that_does_not_fit_the_window_is_not_waited_on() {
        let mut client = Fake::ending(vec![Ended::Throttled(Duration::from_secs(30)); 3]);
        client.allowed = 1;
        client.window = Some(Duration::from_millis(50));
        let mut seen = Seen::new();

        let result = run_fake(&mut client, "driver-test\nunfit", &[], &mut seen);

        assert_eq!(
            result.unwrap_err(),
            Ended::Throttled(Duration::from_secs(30))
        );
        assert_eq!(seen.sent_with.len(), 1);
        assert!(
            seen.started.elapsed() < Duration::from_secs(5),
            "the pause was waited on: {:?}",
            seen.started.elapsed()
        );
        assert!(seen.announced.is_empty(), "a retry was announced");
    }

    /// BACKEND-55: a retry is announced with the pause that follows and, where a window decides,
    /// how long is left before the request is given up on, which is less at the second retry than
    /// at the first. Rejects an announcement that carries no time, and one that repeats the
    /// window whole each time.
    #[test]
    fn a_retry_is_announced_with_its_pause_and_the_time_left_in_the_window() {
        let window = Duration::from_secs(10);
        let pause = Duration::from_millis(40);
        let mut client = Fake::ending(vec![
            Ended::Throttled(pause),
            Ended::Throttled(pause),
            Ended::Answered,
        ]);
        client.window = Some(window);
        let mut seen = Seen::new();

        run_fake(&mut client, "driver-test\nannounce-window", &[], &mut seen)
            .expect("the third request answers");

        let [first, second] = seen.retries[..] else {
            panic!("expected two announcements, got {:?}", seen.retries);
        };
        assert_eq!((first.attempt, first.pause), (2, pause));
        assert_eq!((second.attempt, second.pause), (3, pause));
        let (left_first, left_second) = (
            first.gives_up_in.expect("a window decides"),
            second.gives_up_in.expect("a window decides"),
        );
        assert!(
            left_first <= window,
            "more time than the window: {left_first:?}"
        );
        assert!(
            left_first > window - Duration::from_secs(5),
            "the window was spent before the first retry: {left_first:?}"
        );
        assert!(
            left_second < left_first,
            "the time left did not shrink: {left_first:?} then {left_second:?}"
        );
    }

    /// BACKEND-55: where only a count decides, the announcement names the pause and no time to give
    /// up, because there is none to name. Rejects one that invents a deadline.
    #[test]
    fn a_retry_governed_by_a_count_names_no_time_to_give_up() {
        let pause = Duration::from_millis(40);
        let mut client = Fake::ending(vec![Ended::Throttled(pause), Ended::Answered]);
        let mut seen = Seen::new();

        run_fake(&mut client, "driver-test\nannounce-count", &[], &mut seen)
            .expect("the second request answers");

        let [retry] = seen.retries[..] else {
            panic!("expected one announcement, got {:?}", seen.retries);
        };
        assert_eq!((retry.attempt, retry.pause), (2, pause));
        assert_eq!(retry.gives_up_in, None);
    }

    /// BACKEND-37, BACKEND-82: the tier is given up first and put back when the request without it
    /// is refused too, so what is recorded is the field that was the cause. Rejects a driver that
    /// keeps the tier given up after a later field is refused, one that reports the tier among the
    /// fields left out, and one that records it as refused.
    #[test]
    fn a_tier_given_up_is_put_back_when_a_later_field_proves_the_cause() {
        let mut client = Fake::ending(vec![Ended::Refused, Ended::Refused, Ended::Answered]);
        let mut seen = Seen::new();
        let order = [Concession::ServiceTier, Concession::Effort];
        run_fake(&mut client, "driver-test\ntier-put-back", &order, &mut seen).unwrap();
        let tier = |sent: &Refusals| sent.service_tier;
        let effort = |sent: &Refusals| sent.effort;
        assert_eq!(
            seen.sent_with.iter().map(tier).collect::<Vec<_>>(),
            [false, true, false],
            "the tier was not put back once the level was refused"
        );
        assert_eq!(
            seen.sent_with.iter().map(effort).collect::<Vec<_>>(),
            [false, false, true]
        );
        assert_eq!(
            client.call.spent.conceded.in_order().collect::<Vec<_>>(),
            [Concession::Effort],
        );
        let kept = remembered("driver-test\ntier-put-back");
        assert!(kept.effort && !kept.service_tier, "{kept:?}");
    }

    /// The same, where the tier is the cause as well: it is given up again on the next refusal and
    /// recorded.
    #[test]
    fn a_tier_that_is_refused_along_with_a_later_field_is_given_up_again() {
        let mut client = Fake::ending(vec![
            Ended::Refused,
            Ended::Refused,
            Ended::Refused,
            Ended::Answered,
        ]);
        let mut seen = Seen::new();
        let order = [Concession::ServiceTier, Concession::Effort];
        run_fake(
            &mut client,
            "driver-test\ntier-and-level",
            &order,
            &mut seen,
        )
        .unwrap();
        assert_eq!(
            seen.sent_with
                .iter()
                .map(|sent| (sent.service_tier, sent.effort))
                .collect::<Vec<_>>(),
            [(false, false), (true, false), (false, true), (true, true)]
        );
        let kept = remembered("driver-test\ntier-and-level");
        assert!(kept.effort && kept.service_tier, "{kept:?}");
    }

    /// BACKEND-82: a tier the process already knows is refused is not sent again when a later field
    /// is refused, and stays recorded. Rejects a driver that puts back a tier it recalled as
    /// refused.
    #[test]
    fn a_tier_recalled_as_refused_is_not_put_back_when_a_later_field_is_refused() {
        let key = "driver-test\ntier-recalled";
        crate::remember(
            key,
            Refusals {
                service_tier: true,
                ..Refusals::default()
            },
        );
        let mut client = Fake::ending(vec![Ended::Refused, Ended::Answered]);
        let mut seen = Seen::new();
        let order = [Concession::ServiceTier, Concession::Effort];
        run_fake(&mut client, key, &order, &mut seen).unwrap();
        assert_eq!(
            seen.sent_with
                .iter()
                .map(|sent| (sent.service_tier, sent.effort))
                .collect::<Vec<_>>(),
            [(true, false), (true, true)],
            "a tier recalled as refused was sent again"
        );
        let kept = remembered(key);
        assert!(kept.effort && kept.service_tier, "{kept:?}");
    }

    /// BACKEND-37: the fields a call gave up are kept in the order it gave them up, and a later
    /// call starts with none. Rejects a driver that keeps none, one that keeps them in the reverse
    /// order, one that keeps a field a request was never refused for, and one that carries them
    /// into the next call.
    #[test]
    fn the_fields_a_call_gave_up_are_kept_in_order_and_start_afresh() {
        let mut client = Fake::ending(vec![
            Ended::Refused,
            Ended::Refused,
            Ended::Failed,
            Ended::Answered,
        ]);
        let mut seen = Seen::new();
        let order = [
            Concession::Effort,
            Concession::Breakpoints,
            Concession::Ceiling,
        ];
        let result = run_fake(&mut client, "driver-test\nconceded", &order, &mut seen);
        assert_eq!(result.unwrap_err(), Ended::Failed);
        assert_eq!(
            client.call.spent.conceded.in_order().collect::<Vec<_>>(),
            [Concession::Effort, Concession::Breakpoints],
        );

        client.call.spent.begin_call();
        assert!(client.call.spent.conceded.is_empty());
    }
}
