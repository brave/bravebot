//! Lending one confirmer, one reporter, one audit trail and one premium key to several runs at once.
//!
//! A turn and the delegates it spawned run at the same time and each of the four is single: one
//! person answers the questions, one screen shows the lines, one trail records the decisions, one
//! subscription pays for the requests. What they need is not a copy each but a turn each, which is
//! what this is.
//!
//! # Why a lock and not a copy
//!
//! Copying is wrong for all four. Two trails leave a hole in the record exactly over the part of
//! the turn nobody watched. Two reporters interleave half-written lines. Two confirmers put two
//! questions on one screen, and a person cannot answer either without reading both. Two wallets
//! over one batch hand out the same credential twice, which is the one thing a credential may
//! never be.
//!
//! Holding the lock for the whole of one question is deliberate rather than a cost. A person is
//! asked one thing at a time, and a delegate that wants an answer while somebody is reading
//! another delegate's diff waits for them to finish reading it.
//!
//! # What this does not do
//!
//! It carries no content and reads none. Every method here takes what it was handed, takes the
//! lock, and passes it through. Usage is the one thing it combines: a report of the turn's total
//! is the turn's own figure plus what each delegate running under it has reported so far
//! (TURN-5). Labelled content keeps the label it arrived with.

use crate::confirm::{
    Confirmer, Decision, OutputRequest, RunDecision, RunRequest, VetRequest, VouchRequest,
    WriteDecision, WriteRequest,
};
use crate::report::{
    Activity, DelegateId, Delegation, HeardMessage, Landing, Phase, Printed, Reported, Reporter,
    Returned, SentMessage, Shown,
};
use bravebot_aichat::{Subscription, SubscriptionCredential};
use bravebot_core::ask::{Answer, Asking};
use bravebot_core::event::{Event, Sink};
use bravebot_core::todo::Row;
use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard};

/// One thing several runs take turns with.
///
/// Holds the borrow for as long as the turn does, and hands out [`Borrowed`] handles that take
/// the lock for one call each.
pub struct Lent<'a, T: ?Sized> {
    inner: Mutex<&'a mut T>,
    /// What the lent confirmer answers without a person, taken before it was lent so that reading
    /// it never waits for the lock (DELEGATE-16). `None` for anything that is not a confirmer, and
    /// for a confirmer that answers nothing in advance.
    unasked: Option<crate::permission_mode::Unasked>,
    /// Whether the lent confirmer puts the question about a plugin's hook to a person, taken before
    /// it was lent for the reason `unasked` is: reading it never waits on another run's question.
    asks_about_hooks: bool,
    /// Whether the lent confirmer puts the sign-in question to a person, taken before it was lent
    /// for the reason `asks_about_hooks` is (BACKEND-83).
    asks_to_sign_in: bool,
    /// Whether the lent confirmer puts a MCP server's request for input to a person, and where it
    /// does not, why not, taken before it was lent for the reason `asks_about_hooks` is (SERVERS-28).
    puts_server_questions: Result<(), bravebot_core::policy::NobodyToAsk>,
    totals: Mutex<Totals>,
}

/// A fold's usage lock, kept until the publish that follows the fold has returned.
struct Folded<'a>(MutexGuard<'a, Totals>);

impl Folded<'_> {
    fn spent(&self) -> crate::outcome::Spent {
        self.0.reported()
    }
}

/// What the turn and the delegates under it have each reported spending, so that a report of the
/// turn's total can be made whichever of them last spent (TURN-5).
#[derive(Default)]
struct Totals {
    /// The turn's own last report, which already holds every delegate collected before it.
    turn: crate::outcome::Spent,
    /// Each delegate's last report, from its first request until the turn reports again.
    delegates: BTreeMap<DelegateId, Delegated>,
    /// When the latest request reported through any handle of this turn ended, on the driver's
    /// clock. The turn's and its delegates' requests share one prompt cache, so one reading serves
    /// them all ([`crate::report::Request::since_previous_request_ms`]).
    last_request_ended: Option<std::time::Instant>,
}

#[derive(Default)]
struct Delegated {
    spent: crate::outcome::Spent,
    /// Set when the turn has taken this delegate's usage into its own count. The turn's next
    /// report holds it, and until then it is still added here, so the total neither drops nor
    /// counts it twice in between.
    collected: bool,
}

impl Totals {
    /// The turn's figures with what every delegate it has not yet reported has spent added. The
    /// context reading and the clock are the turn's alone: a delegate's context is another
    /// conversation, and its requests overlap the turn's own clock. The counts beside the clock
    /// are made again from the sum, since they were made from the turn's own account.
    fn reported(&self) -> crate::outcome::Spent {
        let mut total = self.turn;
        for delegate in self.delegates.values() {
            total.add_spent(&delegate.spent);
        }
        total.timing.activity =
            crate::timing::Activity::of(&total, total.timing.activity.compactions);
        total
    }
}

impl<'a, T: ?Sized> Lent<'a, T> {
    pub fn new(inner: &'a mut T) -> Self {
        Self {
            inner: Mutex::new(inner),
            unasked: None,
            asks_about_hooks: false,
            asks_to_sign_in: false,
            puts_server_questions: Err(bravebot_core::policy::NobodyToAsk::Headless),
            totals: Mutex::new(Totals::default()),
        }
    }

    /// Lend a confirmer, noting what it answers without a person so that a handle can decide those
    /// questions without taking the lock another run's open question holds (DELEGATE-16).
    pub fn confirming(inner: &'a mut T) -> Self
    where
        T: Confirmer,
    {
        let unasked = inner.answering_unasked();
        let asks_about_hooks = inner.can_ask_about_a_hook();
        let asks_to_sign_in = inner.can_ask_to_sign_in();
        let puts_server_questions = inner.can_put_a_server_question();
        Self {
            unasked,
            asks_about_hooks,
            asks_to_sign_in,
            puts_server_questions,
            ..Self::new(inner)
        }
    }

    /// Take the usage lock. A publish takes the reporter first and holds this lock until the
    /// publish returns, so this lock is never held while the reporter is waited on.
    fn totals(&self) -> MutexGuard<'_, Totals> {
        self.totals.lock().unwrap_or_else(|held| held.into_inner())
    }

    /// A handle for the turn's own work.
    pub fn turn(&self) -> Borrowed<'_, 'a, T> {
        Borrowed {
            lent: self,
            from: None,
            relayed: None,
            stop: None,
            spent: Default::default(),
            inference: Vec::new(),
        }
    }

    /// A handle for one delegate's work, which says whose every report through it is.
    pub fn delegate(&self, id: DelegateId) -> Borrowed<'_, 'a, T> {
        Borrowed {
            lent: self,
            from: Some(id),
            relayed: None,
            stop: None,
            spent: Default::default(),
            inference: Vec::new(),
        }
    }

    /// A handle for one delegate whose prompts a person can decline in advance by stopping it
    /// (DELEGATE-25). A question it has queued for the person is refused instead of asked once the
    /// stop is set, including one that was waiting on another delegate's question.
    pub fn delegate_stoppable(
        &self,
        id: DelegateId,
        stop: bravebot_core::cancel::DelegateStop,
    ) -> Borrowed<'_, 'a, T> {
        Borrowed {
            stop: Some(stop),
            ..self.delegate(id)
        }
    }

    /// Take the lock.
    ///
    /// A delegate that panicked leaves it poisoned, and the turn is still running and still owns
    /// the screen. What is behind the lock is a confirmer, a reporter, a trail or a source, and a
    /// panic leaves none of the four half written: each method here is one call that either
    /// happened or did not, and a spend is recorded before the credential it produced is handed
    /// back. So the turn carries on with what it was lent rather than dying of somebody else's
    /// failure.
    fn hold(&self) -> MutexGuard<'_, &'a mut T> {
        self.inner.lock().unwrap_or_else(|held| held.into_inner())
    }

    /// Take the lock if nothing else holds it.
    ///
    /// For the one question nobody is waiting on the answer to. See [`Borrowed::interjection`].
    fn try_hold(&self) -> Option<MutexGuard<'_, &'a mut T>> {
        match self.inner.try_lock() {
            Ok(held) => Some(held),
            Err(std::sync::TryLockError::Poisoned(held)) => Some(held.into_inner()),
            Err(std::sync::TryLockError::WouldBlock) => None,
        }
    }
}

/// The one source of the premium key a run presents.
///
/// A trait rather than [`Lent`] itself, because `Lent` is invariant in the lifetime of the borrow
/// it holds: a run that has to carry either the source it opened or the one it was handed cannot
/// name both in a single type, and every signature between the turn and its delegates would
/// otherwise state the turn's own borrow.
///
/// Presenting, and nothing else. A run is told what the key is and never where it came from: that
/// belongs to the run that took it from the configuration.
pub trait Spends: Sync {
    /// Take the lock and spend the next credential.
    fn spend_one(&self) -> SubscriptionCredential;
}

impl<T: Subscription + Send + ?Sized> Spends for Lent<'_, T> {
    fn spend_one(&self) -> SubscriptionCredential {
        self.hold().next_credential()
    }
}

/// A source that counts each request it is asked for against a session's spend limit (TURN-8).
///
/// Wrapped round the source a turn takes, which is the one its delegates are lent, so a delegate's
/// requests reach the same count as the turn's own.
pub struct Counted<'a> {
    source: &'a dyn Spends,
    limit: crate::spend_limit::SpendLimit,
}

impl<'a> Counted<'a> {
    pub fn new(source: &'a dyn Spends, limit: crate::spend_limit::SpendLimit) -> Self {
        Self { source, limit }
    }
}

impl Spends for Counted<'_> {
    fn spend_one(&self) -> SubscriptionCredential {
        let credential = self.source.spend_one();
        self.limit.add_credit();
        credential
    }
}

/// One run's handle on the source.
///
/// A handle rather than a copy, so that every handle reaches the one source and a request made
/// through any of them is counted with the rest (TURN-8).
pub struct Spending<'a>(&'a dyn Spends);

impl<'a> Spending<'a> {
    pub fn new(source: &'a dyn Spends) -> Self {
        Self(source)
    }
}

impl Subscription for Spending<'_> {
    fn next_credential(&mut self) -> SubscriptionCredential {
        self.0.spend_one()
    }
}

/// One run's handle on something lent.
///
/// Each handle retains its own progress until the parent collects it.
pub struct Borrowed<'m, 'a, T: ?Sized> {
    lent: &'m Lent<'a, T>,
    /// Whose work goes through this handle, where it is a delegate's.
    from: Option<DelegateId>,
    /// A delegate beneath `from` whose work the next call forwards, as the handle that call came
    /// through said. Only ever one of `from`'s own descendants, and spent by the call it names.
    relayed: Option<DelegateId>,
    /// Set where the person asked this one delegate to stop.
    stop: Option<bravebot_core::cancel::DelegateStop>,
    spent: crate::outcome::Spent,
    inference: Vec<crate::timing::Interval>,
}

impl<T: Sink + ?Sized> Sink for Borrowed<'_, '_, T> {
    /// Both under one lock, so a record and the run it belongs to cannot be separated by another
    /// run recording in between. The same reason the reports below announce whose they are.
    fn emit(&mut self, event: Event) {
        let whose = self.whose();
        let mut held = self.lent.hold();
        held.recording_for(whose);
        held.emit(event);
    }

    /// Kept for one call only where it names a delegate beneath this handle's own, so a handle
    /// for a delegate cannot be talked into recording as the turn or as a sibling. A delegate's
    /// own turn lends this handle onward and hands its own work a handle for the turn, which says
    /// `None` here and so records as this delegate; a delegate that turn spawned says its own
    /// number, and the trail names it rather than the delegate above it.
    fn recording_for(&mut self, delegate: Option<DelegateId>) {
        self.relay(delegate);
    }
}

/// Forward one report, saying whose it is first.
///
/// Both under one lock, so a line and the run it belongs to cannot be separated by another run
/// reporting in between.
macro_rules! reports {
    ($( fn $name:ident(&mut self $(, $arg:ident: $ty:ty)* $(,)?); )*) => {
        $(
            fn $name(&mut self $(, $arg: $ty)*) {
                let whose = self.whose();
                let mut held = self.lent.hold();
                held.reporting_for(whose);
                held.$name($($arg),*);
            }
        )*
    };
}

impl<T: Reporter + ?Sized> Reporter for Borrowed<'_, '_, T> {
    fn inference_interval(&mut self, interval: crate::timing::Interval) {
        if self.from.is_some() {
            self.inference.push(interval);
        }
        let whose = self.whose();
        let mut held = self.lent.hold();
        held.reporting_for(whose);
        held.inference_interval(interval);
    }

    fn wants_request_view(&self) -> bool {
        self.from.is_none() && self.lent.hold().wants_request_view()
    }

    /// Only the turn's own request: a delegate's is a different conversation with a different
    /// prompt.
    fn request_built(&mut self, view: crate::request_view::RequestView) {
        if self.from.is_none() {
            self.lent.hold().request_built(view);
        }
    }

    fn wants_fork(&self) -> bool {
        self.from.is_none() && self.lent.hold().wants_fork()
    }

    /// Only the turn's own exchange: a delegate's is a different conversation.
    fn exchange_forked(&mut self, fork: crate::aside::Fork) {
        if self.from.is_none() {
            self.lent.hold().exchange_forked(fork);
        }
    }

    fn save_board(&mut self, rows: Vec<crate::conversation::StoredTask>) {
        if self.from.is_none() {
            self.lent.hold().save_board(rows);
        }
    }

    fn prompt_recorded(&mut self, at: usize) {
        // A delegate has its own conversation; its offsets do not describe the parent turn.
        if self.from.is_none() {
            self.lent.hold().prompt_recorded(at);
        }
    }

    /// Only the turn's own requests: a delegate's are a different conversation with a model of its
    /// own (SESSION-42).
    fn request_served(&mut self, served: crate::outcome::Served) {
        if self.from.is_none() {
            self.lent.hold().request_served(served);
        }
    }

    reports! {
        fn todos(&mut self, rows: Vec<Row>);
        fn references(&mut self, found: &[crate::links::Reference]);
        fn output_tokens(&mut self, written: u64);
        fn phase(&mut self, phase: Phase);
        fn narration(&mut self, text: String);
        fn retrieved(&mut self, retrieved: crate::report::Retrieved);
        fn summary_failed(&mut self, why: crate::report::Why);
        fn fell_back(&mut self, from: &str, to: &str, why: crate::report::Why);
        fn streaming(&mut self, text: String);
        fn thinking(&mut self, text: String);
        fn composing(&mut self, call: Option<&'static str>);
        fn notice(&mut self, text: String);
        fn quarantined(&mut self, shown: Shown);
        fn printed(&mut self, output: Printed);
        fn returned(&mut self, returned: Returned);
        fn landed(&mut self, call: Option<crate::report::CallId>, landing: Landing);
        fn tool_started(&mut self, activity: Activity);
        fn tool_finished(&mut self, activity: Activity);
        fn movable(&mut self, handoff: bravebot_core::cancel::Handoff);
        fn job(&mut self, event: crate::report::JobEvent);
        fn check_started(&mut self, checking: bravebot_core::vetting::Checking);
        fn check_finished(&mut self);
        fn hook_started(&mut self, moment: &'static str, program: String);
        fn hook_finished(&mut self);
        fn interjected(&mut self, said: String);
        fn session_message(&mut self, heard: HeardMessage);
        fn message_sent(&mut self, sent: SentMessage);
        fn board_changed(&mut self, snapshot: bravebot_core::board::Snapshot);
        fn delegate_started(&mut self, delegation: Delegation);
        fn delegate_waiting(&mut self, delegate: DelegateId);
    }

    /// Report the turn's total as the turn's own figure plus what its delegates have spent so far.
    ///
    /// A delegate's report is kept beside the turn's and added to it, because forwarding it as it
    /// stands would replace the turn's cumulative total with one delegate's smaller one. The
    /// reporter is held before the sum is made. The usage lock is held from that sum until the
    /// publish returns, so a delegate cannot publish a later sum in between (TURN-5).
    fn spent(&mut self, spent: crate::outcome::Spent) {
        let mut held = self.lent.hold();
        let folded = self.fold_spent(spent);
        held.reporting_for(None);
        held.spent(folded.spent());
    }

    /// As `spent`, with the request's own usage forwarded beside the combined total and named
    /// for the delegate whose handle it came through.
    fn request_spent(&mut self, request: crate::report::Request, spent: crate::outcome::Spent) {
        let mut held = self.lent.hold();
        let who = request.from.or(self.from);
        let (folded, since_previous_request_ms) = self.fold_request(spent, request.interval);
        let request = crate::report::Request {
            from: who,
            since_previous_request_ms,
            ..request
        };
        held.reporting_for(None);
        held.request_spent(request, folded.spent());
    }

    /// Not through the macro: whose report this is was settled when the handle was made, and a
    /// delegate finishing is the turn's news rather than the delegate's own.
    fn delegate_finished(
        &mut self,
        delegate: DelegateId,
        note: String,
        failed: bool,
        reported: Option<Reported>,
    ) {
        // The turn added this delegate's usage to its own count before saying it finished, and
        // reports that count next. Until it does, the delegate stays in the sum. The reporter is
        // held across the mark so this cannot wait on a publish that already holds the usage lock.
        let mut held = self.lent.hold();
        if let Some(delegated) = self.lent.totals().delegates.get_mut(&delegate) {
            delegated.collected = true;
        }
        held.reporting_for(None);
        held.delegate_finished(delegate, note, failed, reported);
    }

    /// Kept for one call only where it names a delegate beneath this handle's own, so a handle
    /// for a delegate cannot be talked into reporting as the turn or as a sibling. See
    /// [`Borrowed::recording_for`](Sink::recording_for).
    fn reporting_for(&mut self, delegate: Option<DelegateId>) {
        self.relay(delegate);
    }
}

impl<T: Confirmer + ?Sized> Confirmer for Borrowed<'_, '_, T> {
    /// The view taken when the confirmer was lent, so a delegate that lends this handle onward
    /// decides the same questions without the lock.
    fn answering_unasked(&self) -> Option<crate::permission_mode::Unasked> {
        self.lent.unasked.clone()
    }

    fn confirm_write(&mut self, request: &WriteRequest) -> WriteDecision {
        self.asked(
            |unasked| unasked.write(request),
            |held| held.confirm_write(request),
            |refuse| refuse.confirm_write(request),
        )
    }

    fn confirm_write_noting_the_mode(
        &mut self,
        request: &WriteRequest,
    ) -> (WriteDecision, Option<crate::confirm::WhoAnswered>) {
        self.asked(
            |unasked| {
                unasked
                    .write_noting_the_mode(request)
                    .map(|(answer, mode)| (answer, Some(crate::confirm::WhoAnswered::Mode(mode))))
            },
            |held| held.confirm_write_noting_the_mode(request),
            |refuse| refuse.confirm_write_noting_the_mode(request),
        )
    }

    fn confirm_personal_write_noting_the_mode(
        &mut self,
        request: &WriteRequest,
    ) -> (WriteDecision, Option<crate::confirm::WhoAnswered>) {
        self.asked(
            |unasked| {
                unasked
                    .personal_write_noting_the_mode()
                    .map(|(answer, mode)| (answer, Some(crate::confirm::WhoAnswered::Mode(mode))))
            },
            |held| held.confirm_personal_write_noting_the_mode(request),
            |refuse| refuse.confirm_personal_write_noting_the_mode(request),
        )
    }

    fn confirm_run(&mut self, request: &RunRequest) -> RunDecision {
        self.asked(
            |unasked| unasked.run(request),
            |held| held.confirm_run(request),
            |refuse| refuse.confirm_run(request),
        )
    }

    fn confirm_read_output(&mut self, request: &OutputRequest) -> Decision {
        self.asked(
            |unasked| unasked.read_output(request),
            |held| held.confirm_read_output(request),
            |refuse| refuse.confirm_read_output(request),
        )
    }

    fn confirm_vetted_read(&mut self, request: &VetRequest) -> Decision {
        self.asked(
            |unasked| unasked.vetted_read(request),
            |held| held.confirm_vetted_read(request),
            |refuse| refuse.confirm_vetted_read(request),
        )
    }

    fn confirm_fetch(&mut self, request: &crate::confirm::FetchRequest) -> Decision {
        self.asked(
            |unasked| unasked.fetch(request),
            |held| held.confirm_fetch(request),
            |refuse| refuse.confirm_fetch(request),
        )
    }

    fn confirm_fetch_for_the_session(
        &mut self,
        request: &crate::confirm::FetchRequest,
    ) -> crate::confirm::FetchDecision {
        self.asked(
            |unasked| {
                unasked
                    .fetch(request)
                    .map(crate::confirm::FetchDecision::once)
            },
            |held| held.confirm_fetch_for_the_session(request),
            |refuse| refuse.confirm_fetch_for_the_session(request),
        )
    }

    fn confirm_vouch(&mut self, request: &VouchRequest) -> Decision {
        self.asked(
            |unasked| unasked.vouch().map(|(answer, _)| answer),
            |held| held.confirm_vouch(request),
            |refuse| refuse.confirm_vouch(request),
        )
    }

    fn confirm_vouch_noting_the_mode(
        &mut self,
        request: &VouchRequest,
    ) -> (Decision, Option<&'static str>) {
        self.asked(
            |unasked| unasked.vouch().map(|(answer, mode)| (answer, Some(mode))),
            |held| held.confirm_vouch_noting_the_mode(request),
            |refuse| refuse.confirm_vouch_noting_the_mode(request),
        )
    }

    fn confirm_exposing_read(&mut self, request: &crate::confirm::ExposureRequest) -> Decision {
        self.asked(
            |unasked| unasked.exposing_read().map(|(answer, _)| answer),
            |held| held.confirm_exposing_read(request),
            |refuse| refuse.confirm_exposing_read(request),
        )
    }

    fn confirm_exposing_read_noting_the_mode(
        &mut self,
        request: &crate::confirm::ExposureRequest,
    ) -> (Decision, Option<&'static str>) {
        self.asked(
            |unasked| {
                unasked
                    .exposing_read()
                    .map(|(answer, mode)| (answer, Some(mode)))
            },
            |held| held.confirm_exposing_read_noting_the_mode(request),
            |refuse| refuse.confirm_exposing_read_noting_the_mode(request),
        )
    }

    fn confirm_tool_list(
        &mut self,
        request: &crate::confirm::ToolListRequest,
    ) -> crate::confirm::Decision {
        self.asked(
            |unasked| unasked.tool_list(),
            |held| held.confirm_tool_list(request),
            |refuse| refuse.confirm_tool_list(request),
        )
    }

    fn confirm_mcp_call(
        &mut self,
        request: &crate::confirm::McpCallRequest,
    ) -> crate::confirm::CallDecision {
        self.asked(
            |unasked| unasked.mcp_call(request),
            |held| held.confirm_mcp_call(request),
            |refuse| refuse.confirm_mcp_call(request),
        )
    }

    fn confirm_apply(
        &mut self,
        request: &crate::confirm::ApplyRequest,
    ) -> crate::confirm::ApplyDecision {
        // No mode answers an apply step's list: only the person does (MANIFEST-16).
        self.asked(
            |_| None,
            |held| held.confirm_apply(request),
            |refuse| refuse.confirm_apply(request),
        )
    }

    fn can_put_apply_lists(&mut self) -> bool {
        // What the client behind the lock can draw, which no mode answers.
        self.asked(
            |_| None,
            |held| held.can_put_apply_lists(),
            |refuse| refuse.can_put_apply_lists(),
        )
    }

    fn confirm_path(&mut self, request: &crate::confirm::PathRequest) -> Decision {
        self.asked(
            |unasked| unasked.path(),
            |held| held.confirm_path(request),
            |refuse| refuse.confirm_path(request),
        )
    }

    fn confirm_host(&mut self, request: &crate::confirm::HostRequest) -> Decision {
        self.asked(
            |unasked| unasked.host(),
            |held| held.confirm_host(request),
            |refuse| refuse.confirm_host(request),
        )
    }

    fn confirm_message(
        &mut self,
        request: &crate::confirm::MessageRequest,
    ) -> crate::confirm::MessageDecision {
        self.asked(
            |unasked| unasked.message(),
            |held| held.confirm_message(request),
            |refuse| refuse.confirm_message(request),
        )
    }

    fn confirm_move(&mut self, request: &crate::confirm::MoveRequest) -> Decision {
        self.asked(
            |unasked| unasked.moved(),
            |held| held.confirm_move(request),
            |refuse| refuse.confirm_move(request),
        )
    }

    fn can_ask_about_a_hook(&self) -> bool {
        self.lent.asks_about_hooks
    }

    fn can_ask_to_sign_in(&self) -> bool {
        self.lent.asks_to_sign_in
    }

    fn confirm_sign_in(&mut self, request: &crate::confirm::SignInRequest) -> Decision {
        self.asked(
            |_| None,
            |held| held.confirm_sign_in(request),
            |refuse| refuse.confirm_sign_in(request),
        )
    }

    /// What the lent confirmer said when it was lent. Without this a turn's handle would take the
    /// default and every server's request would be answered `cancel` whatever the front end draws.
    fn can_put_a_server_question(&self) -> Result<(), bravebot_core::policy::NobodyToAsk> {
        self.lent.puts_server_questions
    }

    fn confirm_hook(&mut self, request: &crate::confirm::HookRequest) -> Decision {
        // No mode answers it (PLUGIN-7), so nothing is decided in advance.
        self.asked(
            |_| None,
            |held| held.confirm_hook(request),
            |refuse| refuse.confirm_hook(request),
        )
    }

    fn confirm_server(&mut self, request: &crate::confirm::ServerRequest) -> Decision {
        self.asked(
            |unasked| unasked.server().map(|(answer, _)| answer),
            |held| held.confirm_server(request),
            |refuse| refuse.confirm_server(request),
        )
    }

    fn confirm_server_noting_the_mode(
        &mut self,
        request: &crate::confirm::ServerRequest,
    ) -> (Decision, Option<&'static str>) {
        self.asked(
            |unasked| unasked.server().map(|(answer, mode)| (answer, Some(mode))),
            |held| held.confirm_server_noting_the_mode(request),
            |refuse| refuse.confirm_server_noting_the_mode(request),
        )
    }

    fn confirm_manifest(&mut self, request: &crate::confirm::ManifestRequest) -> Decision {
        self.asked(
            |unasked| unasked.manifest().map(|(answer, _)| answer),
            |held| held.confirm_manifest(request),
            |refuse| refuse.confirm_manifest(request),
        )
    }

    fn confirm_manifest_noting_the_mode(
        &mut self,
        request: &crate::confirm::ManifestRequest,
    ) -> (Decision, Option<&'static str>) {
        self.asked(
            |unasked| {
                unasked
                    .manifest()
                    .map(|(answer, mode)| (answer, Some(mode)))
            },
            |held| held.confirm_manifest_noting_the_mode(request),
            |refuse| refuse.confirm_manifest_noting_the_mode(request),
        )
    }

    fn ask_user(&mut self, asking: &Asking) -> Vec<Answer> {
        self.asked(
            |_| None,
            |held| held.ask_user(asking),
            |refuse| refuse.ask_user(asking),
        )
    }

    /// The one method here nobody is waiting on, so it never waits.
    ///
    /// Everything else is a question, and a question is asked because a run has stopped until it
    /// is answered. This is a poll: the turn asks between rounds whether anything was typed. With
    /// somebody part way through answering a delegate's question the lock is held for as long as
    /// they take to read it, and a turn that blocked here would stop for that long over a
    /// question it did not ask. What was typed keeps until the next poll.
    fn interjection(&mut self) -> Option<String> {
        self.lent.try_hold()?.interjection()
    }

    /// The handle of the confirmer behind the lock, which a turn asks for once, when it begins and
    /// nothing else holds the lock. Where the lock is held, a delegate's question being answered,
    /// the handle is one that never reports a line, so no request is cut short for that wait.
    fn arrival(&self) -> crate::interjections::Arrival {
        self.lent
            .try_hold()
            .map_or_else(crate::interjections::Arrival::never, |held| held.arrival())
    }
}

impl<T: Confirmer + ?Sized> Borrowed<'_, '_, T> {
    /// Answer a question, put it to the person, or refuse it where this delegate has been stopped.
    ///
    /// A stopped delegate is refused first, whatever the mode would have answered, so stopping a
    /// delegate ends its questions in every mode (DELEGATE-25).
    ///
    /// Then the mode's answer, if it has one, is taken without the lock (`unasked`): a question
    /// nobody is asked has nobody to wait for, and holding it behind another run's open question
    /// would idle this one for as long as the person takes to answer that (DELEGATE-16). The
    /// answer is read from the mode once, here, and decided on the flags the policy layer derived.
    ///
    /// Only a question that reaches the person takes the lock. It is checked for a stop again once
    /// the lock is held: a delegate waiting its turn behind another's question can be stopped
    /// while it waits, and the person should not be shown the question of a run they just ended.
    /// The confirmer behind the lock reads the mode again, so a mode changed while this waited
    /// decides the question (MODE-8).
    fn asked<R>(
        &mut self,
        unasked: impl FnOnce(&crate::permission_mode::Unasked) -> Option<R>,
        ask: impl FnOnce(&mut T) -> R,
        refuse: impl FnOnce(&mut crate::confirm::Unattended) -> R,
    ) -> R {
        let stopped = |stop: &Option<bravebot_core::cancel::DelegateStop>| {
            stop.as_ref().is_some_and(|stop| stop.is_requested())
        };
        if stopped(&self.stop) {
            return refuse(&mut crate::confirm::Unattended);
        }
        if let Some(answer) = self.lent.unasked.as_ref().and_then(unasked) {
            return answer;
        }
        let mut held = self.lent.hold();
        if stopped(&self.stop) {
            return refuse(&mut crate::confirm::Unattended);
        }
        ask(&mut **held)
    }
}

impl<T: ?Sized> Borrowed<'_, '_, T> {
    /// Remember whose the next call is, where the handle it came through named one of this
    /// handle's descendants, and forget any earlier one either way.
    ///
    /// The numbers are the kernel's, so a descendant's is this handle's own with more after it
    /// and nothing a model wrote reaches the comparison.
    fn relay(&mut self, delegate: Option<DelegateId>) {
        self.relayed = delegate.filter(|id| self.from.is_some_and(|from| id.is_beneath(from)));
    }

    /// Whose the call being forwarded is: the descendant it was relayed for, or this handle's own.
    fn whose(&mut self) -> Option<DelegateId> {
        self.relayed.take().or(self.from)
    }

    /// Record this handle's cumulative figure and return the turn's total with every delegate's
    /// added. The guard stays alive until the caller drops it, which is after the publish: a
    /// delegate cannot fold a later sum in that gap (TURN-5).
    fn fold_spent(&mut self, spent: crate::outcome::Spent) -> Folded<'_> {
        self.spent = spent;
        let mut totals = self.lent.totals();
        match self.from {
            Some(delegate) => totals.delegates.entry(delegate).or_default().spent = spent,
            None => {
                totals.turn = spent;
                totals.delegates.retain(|_, delegate| !delegate.collected);
            }
        }
        Folded(totals)
    }

    /// [`Borrowed::fold_spent`], and under the same lock the time from the end of the latest
    /// earlier request to the start of this one, which is `None` for the first request or where
    /// the request kept no clock.
    ///
    /// Read from `Instant`s the driver took and nothing else. A request that started before the
    /// latest one ended reads as zero, and the latest end only moves forward, so a delegate that
    /// finishes late does not make the next request look idle. A handle that lends this one onward
    /// forwards the request with its interval, and the outermost handle's reading is the one that
    /// reaches the reporter.
    fn fold_request(
        &mut self,
        spent: crate::outcome::Spent,
        interval: Option<crate::timing::Interval>,
    ) -> (Folded<'_>, Option<u64>) {
        self.spent = spent;
        let mut totals = self.lent.totals();
        match self.from {
            Some(delegate) => totals.delegates.entry(delegate).or_default().spent = spent,
            None => {
                totals.turn = spent;
                totals.delegates.retain(|_, delegate| !delegate.collected);
            }
        }
        let since = interval.and_then(|interval| {
            let earlier = totals.last_request_ended;
            totals.last_request_ended =
                Some(earlier.map_or(interval.end, |ended| ended.max(interval.end)));
            earlier.map(|ended| {
                u64::try_from(interval.start.saturating_duration_since(ended).as_millis())
                    .unwrap_or(u64::MAX)
            })
        });
        (Folded(totals), since)
    }

    /// Keep request intervals available on successful, failed and cancelled returns alike.
    pub fn take_inference(&mut self) -> Vec<crate::timing::Interval> {
        std::mem::take(&mut self.inference)
    }

    /// Keep completed usage available when a delegate returns an error without an outcome.
    pub fn last_spent(&self) -> crate::outcome::Spent {
        self.spent
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::outcome::Spent;
    use crate::permission_mode::PermissionMode;
    use crate::report::RecordingReporter;

    fn a_total(tokens: u64) -> Spent {
        Spent {
            tokens,
            ..Default::default()
        }
    }

    /// A request that ran from `start` to `end` milliseconds after `origin`.
    fn a_request_between(
        origin: std::time::Instant,
        start: u64,
        end: u64,
    ) -> crate::report::Request {
        let at = |ms| origin + std::time::Duration::from_millis(ms);
        crate::report::Request {
            usage: Default::default(),
            from: None,
            interval: Some(crate::timing::Interval {
                start: at(start),
                end: at(end),
            }),
            since_previous_request_ms: None,
        }
    }

    /// The time since the previous request is read from the driver's clock between consecutive
    /// requests of the turn, delegates' included, because they share one prompt cache. The first
    /// request has none, a request that overlapped the latest one reads zero, and the latest end only
    /// moves forward.
    ///
    /// Rejects reporting the first request as zero, measuring from the run's start, measuring per
    /// handle so a delegate's first request reads none, taking the previous request's own end
    /// where a longer request finished later, and an unclocked request that clears the latest end.
    #[test]
    fn a_request_records_the_time_since_the_previous_request_of_the_turn_or_any_delegate() {
        let origin = std::time::Instant::now();
        let mut recording = RecordingReporter::default();
        {
            let lent = Lent::new(&mut recording);
            let mut turn = lent.turn();
            let mut delegate = lent.delegate(DelegateId::nth(1));
            // The turn's request ends at 1000 ms.
            turn.request_spent(a_request_between(origin, 500, 1_000), a_total(1));
            // A delegate's, 4000 ms after it, ends at 6000 ms.
            delegate.request_spent(a_request_between(origin, 5_000, 6_000), a_total(2));
            // The turn's next starts at 5500 ms, before the delegate's ended, and ends at 5800.
            turn.request_spent(a_request_between(origin, 5_500, 5_800), a_total(3));
            // The next starts at 6300 ms. The latest end is the delegate's 6000, not 5800.
            turn.request_spent(a_request_between(origin, 6_300, 6_400), a_total(4));
            // A request that kept no clock reads none.
            let mut unclocked = a_request_between(origin, 0, 0);
            unclocked.interval = None;
            turn.request_spent(unclocked, a_total(5));
            // The next clocked request is measured from the 6400 ms end the unclocked one left in
            // place, and starts 500 ms after it.
            turn.request_spent(a_request_between(origin, 6_900, 7_000), a_total(6));
        }
        let since: Vec<Option<u64>> = recording
            .requests_spent
            .iter()
            .map(|request| request.since_previous_request_ms)
            .collect();
        assert_eq!(
            since,
            [None, Some(4_000), Some(0), Some(300), None, Some(500)]
        );
    }

    /// A delegate that lends its own handle onward and runs a turn beneath it reports through two
    /// handles, each with its own latest end. The reading that reaches the reporter is the
    /// outermost handle's, which has seen the requests of the whole turn.
    ///
    /// Rejects keeping the inner handle's reading, which saw only the requests made beneath the
    /// delegate and so reads the first of them as none or measures from an older end.
    #[test]
    fn the_outermost_handles_request_reading_is_the_one_that_reaches_the_reporter() {
        let origin = std::time::Instant::now();
        let mut recording = RecordingReporter::default();
        {
            let lent = Lent::new(&mut recording);
            let mut turn = lent.turn();
            let mut delegate = lent.delegate(DelegateId::nth(1));
            // The turn's request ends at 1000 ms.
            turn.request_spent(a_request_between(origin, 500, 1_000), a_total(1));
            let within = Lent::new(&mut delegate);
            let mut own = within.turn();
            // The delegate's first, which its inner handle has no earlier request for: 200 ms
            // after the turn's.
            own.request_spent(a_request_between(origin, 1_200, 1_500), a_total(2));
            // The turn's next ends at 9000 ms, which the inner handle never saw.
            turn.request_spent(a_request_between(origin, 8_000, 9_000), a_total(3));
            // The delegate's next starts at 9400 ms. Its inner handle's latest end is 1500, so it
            // would read 7900.
            own.request_spent(a_request_between(origin, 9_400, 9_500), a_total(4));
        }
        let since: Vec<Option<u64>> = recording
            .requests_spent
            .iter()
            .map(|request| request.since_previous_request_ms)
            .collect();
        assert_eq!(since, [None, Some(200), Some(6_500), Some(400)]);
    }

    /// One question with one row, which a double that answers questions picks.
    fn a_question() -> Asking {
        Asking {
            prompts: vec![bravebot_core::ask::Prompt {
                rows: vec![bravebot_core::ask::Row {
                    index: 0,
                    label: "yes".to_string(),
                    detail: None,
                }],
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    /// MANIFEST-15. A plan bypassing approved through a lent handle is still noted as the mode's
    /// answer, so it answers no call's question for a person. The regression it rejects is a
    /// handle that drops the mode and lets bypass pass for a person's approval.
    #[test]
    fn a_lent_handle_keeps_the_mode_that_answered_a_plan() {
        let mut person = crate::confirm::ChoosesFirst;
        let mut confining = crate::permission_mode::Confining::new(
            &mut person,
            crate::PermissionMode::Bypass,
            false,
        );
        let lent = Lent::new(&mut confining);
        let mut handle = lent.delegate(DelegateId::nth(1));
        let request = crate::confirm::ManifestRequest {
            task: "organise my bookmarks".to_string(),
            steps: vec!["1. read".to_string()],
        };
        assert_eq!(
            handle.confirm_manifest_noting_the_mode(&request),
            (
                Decision::Approve,
                Some(crate::PermissionMode::Bypass.name())
            )
        );
    }

    /// A delegate the person stopped is not asked about anything further, and one beside it still
    /// is. Reaching the person with a stopped delegate's question would show them the prompt of a
    /// run they had just ended.
    #[test]
    fn a_stopped_delegates_question_is_declined_and_a_siblings_is_asked() {
        let mut person = crate::confirm::ChoosesFirst;
        let lent = Lent::new(&mut person);
        let stop = bravebot_core::cancel::DelegateStop::new();
        let mut stopped = lent.delegate_stoppable(DelegateId::nth(1), stop.clone());
        let mut sibling = lent.delegate_stoppable(
            DelegateId::nth(2),
            bravebot_core::cancel::DelegateStop::new(),
        );

        assert_eq!(
            stopped.ask_user(&a_question()),
            vec![Answer::Chosen(vec![0])]
        );
        stop.request();

        assert!(
            stopped.ask_user(&a_question()).is_empty(),
            "a stopped delegate's question reached the person"
        );
        assert_eq!(
            sibling.ask_user(&a_question()),
            vec![Answer::Chosen(vec![0])],
            "stopping one delegate declined another's question"
        );
    }

    /// A confirmer whose `ask_user` announces the question and then waits to be released, and
    /// which refuses everything else, so an answer to any other question is the mode's.
    struct Slow(
        std::sync::mpsc::Sender<()>,
        std::sync::mpsc::Receiver<()>,
        std::sync::Arc<std::sync::atomic::AtomicUsize>,
    );
    impl Slow {
        /// The double, the receiver that hears a question reach it, the sender that lets the
        /// question go, and a count of the questions other than `ask_user` that reached it.
        fn new() -> (
            Self,
            std::sync::mpsc::Receiver<()>,
            std::sync::mpsc::Sender<()>,
            std::sync::Arc<std::sync::atomic::AtomicUsize>,
        ) {
            let (asked_tx, asked_rx) = std::sync::mpsc::channel();
            let (release_tx, release_rx) = std::sync::mpsc::channel();
            let reached = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
            (
                Self(asked_tx, release_rx, reached.clone()),
                asked_rx,
                release_tx,
                reached,
            )
        }
        fn reached(&self) {
            self.2.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
    }
    impl crate::confirm::Confirmer for Slow {
        fn ask_user(&mut self, asking: &Asking) -> Vec<Answer> {
            self.0.send(()).expect("announce the question");
            self.1
                .recv_timeout(std::time::Duration::from_secs(5))
                .expect("be let go");
            crate::confirm::ChoosesFirst.ask_user(asking)
        }
        fn confirm_write(
            &mut self,
            r: &crate::confirm::WriteRequest,
        ) -> crate::confirm::WriteDecision {
            self.reached();
            crate::confirm::Unattended.confirm_write(r)
        }
        fn confirm_run(&mut self, r: &crate::confirm::RunRequest) -> crate::confirm::RunDecision {
            self.reached();
            crate::confirm::Unattended.confirm_run(r)
        }
        fn confirm_read_output(
            &mut self,
            r: &crate::confirm::OutputRequest,
        ) -> crate::confirm::Decision {
            self.reached();
            crate::confirm::Unattended.confirm_read_output(r)
        }
        fn confirm_vetted_read(
            &mut self,
            r: &crate::confirm::VetRequest,
        ) -> crate::confirm::Decision {
            self.reached();
            crate::confirm::Unattended.confirm_vetted_read(r)
        }
        fn confirm_fetch(&mut self, r: &crate::confirm::FetchRequest) -> crate::confirm::Decision {
            self.reached();
            crate::confirm::Unattended.confirm_fetch(r)
        }
        fn confirm_vouch(&mut self, r: &crate::confirm::VouchRequest) -> crate::confirm::Decision {
            self.reached();
            crate::confirm::Unattended.confirm_vouch(r)
        }
        fn confirm_exposing_read(
            &mut self,
            r: &crate::confirm::ExposureRequest,
        ) -> crate::confirm::Decision {
            self.reached();
            crate::confirm::Unattended.confirm_exposing_read(r)
        }
        fn confirm_tool_list(
            &mut self,
            r: &crate::confirm::ToolListRequest,
        ) -> crate::confirm::Decision {
            self.reached();
            crate::confirm::Unattended.confirm_tool_list(r)
        }
        fn confirm_mcp_call(
            &mut self,
            r: &crate::confirm::McpCallRequest,
        ) -> crate::confirm::CallDecision {
            self.reached();
            crate::confirm::Unattended.confirm_mcp_call(r)
        }
        /// Refuses. This double answers no question about reach.
        fn confirm_path(&mut self, _request: &crate::confirm::PathRequest) -> Decision {
            self.reached();
            Decision::Reject
        }

        fn confirm_host(&mut self, _request: &crate::confirm::HostRequest) -> Decision {
            self.reached();
            Decision::Reject
        }

        fn confirm_message(
            &mut self,
            _request: &crate::confirm::MessageRequest,
        ) -> crate::confirm::MessageDecision {
            self.reached();
            crate::confirm::MessageDecision::Decline
        }

        fn confirm_move(&mut self, r: &crate::confirm::MoveRequest) -> crate::confirm::Decision {
            self.reached();
            crate::confirm::Unattended.confirm_move(r)
        }
        fn confirm_server(
            &mut self,
            r: &crate::confirm::ServerRequest,
        ) -> crate::confirm::Decision {
            self.reached();
            crate::confirm::Unattended.confirm_server(r)
        }
        fn confirm_manifest(
            &mut self,
            r: &crate::confirm::ManifestRequest,
        ) -> crate::confirm::Decision {
            self.reached();
            crate::confirm::Unattended.confirm_manifest(r)
        }
        fn interjection(&mut self) -> Option<String> {
            None
        }
    }

    /// The press can arrive while the delegate is queued behind somebody else's question, which
    /// is the one case a check before taking the lock cannot see.
    #[test]
    fn a_question_waiting_for_the_person_is_declined_when_its_delegate_is_stopped_meanwhile() {
        let (mut person, asked_rx, release_tx, _) = Slow::new();
        let lent = Lent::new(&mut person);
        let stop = bravebot_core::cancel::DelegateStop::new();
        let mut first = lent.delegate(DelegateId::nth(1));
        let mut queued = lent.delegate_stoppable(DelegateId::nth(2), stop.clone());

        std::thread::scope(|scope| {
            let holding = scope.spawn(|| first.ask_user(&a_question()));
            asked_rx
                .recv_timeout(std::time::Duration::from_secs(10))
                .expect("the first question reached the person");
            let waiting = scope.spawn(|| queued.ask_user(&a_question()));
            // Nothing observable says the thread is blocked on the lock. The pause only makes it
            // likely that the stop lands after the check that precedes the lock, which is the
            // case this test is for; a thread that has not got that far is declined all the same.
            std::thread::sleep(std::time::Duration::from_millis(200));
            stop.request();
            release_tx.send(()).expect("let the first question go");
            assert_eq!(
                holding.join().expect("first"),
                vec![Answer::Chosen(vec![0])]
            );
            assert!(
                waiting.join().expect("queued").is_empty(),
                "a question queued behind another was put to the person after its delegate was stopped"
            );
        });
        assert!(
            asked_rx.try_recv().is_err(),
            "the stopped delegate's question reached the person"
        );
    }

    fn an_exposure() -> crate::confirm::ExposureRequest {
        crate::confirm::ExposureRequest {
            path: ".env".to_string(),
            credentials: Vec::new(),
        }
    }

    fn a_file_write() -> WriteRequest {
        WriteRequest {
            written_since_checkout: false,
            path: "src/main.rs".to_string(),
            contents: "fn main() {}\n".to_string(),
            existing: None,
            diff: crate::diff::Diff::compute("", "fn main() {}\n"),
            intent: crate::confirm::Intent::Create,
            untrusted: false,
            remark: None,
            protected: false,
            credentials: Vec::new(),
            may_always: false,
            record: None,
            may_edit: false,
            outgoing: None,
        }
    }

    fn a_file_vouch() -> VouchRequest {
        VouchRequest {
            path: "notes.txt".to_string(),
            rule: "notes.txt".to_string(),
            preview: "a line".to_string(),
            truncated: false,
            hidden: 0,
            verdict: bravebot_core::vetting::Verdict::Safe,
            reason: None,
            label: String::new(),
            reason_label: None,
        }
    }

    fn a_command() -> RunRequest {
        RunRequest::from_pipeline(
            &bravebot_core::Pipeline::new(vec![bravebot_core::Stage::new(
                "git",
                vec!["log".into()],
            )]),
            &["/usr/bin/git".into()],
            "/tmp/project",
        )
    }

    fn a_plan() -> crate::confirm::ManifestRequest {
        crate::confirm::ManifestRequest {
            task: "tidy the notes".to_string(),
            steps: vec!["1. [act] write summary to summary.md".to_string()],
        }
    }

    /// Puts `question` from one delegate while a second delegate's `ask_user` is open on the
    /// person, and says whether `question` returned while that was still open, what it returned,
    /// and how many questions other than `ask_user` reached the person's confirmer. A person
    /// changing the mode is `before`, which runs after the confirmer was lent and before the
    /// delegate puts `question`, or `while_waiting`, which runs after the delegate was started and
    /// before the open question is released.
    fn while_a_question_is_open<R: Send>(
        mode: &crate::permission_mode::LiveMode,
        before: impl FnOnce(),
        while_waiting: impl FnOnce(),
        question: impl FnOnce(&mut Borrowed<'_, '_, crate::permission_mode::Confining<'_, Slow>>) -> R
        + Send,
    ) -> (bool, R, usize) {
        let (mut person, asked_rx, release_tx, reached) = Slow::new();
        let mut confining =
            crate::permission_mode::Confining::new(&mut person, mode.clone(), false);
        let lent = Lent::confirming(&mut confining);
        let mut holder = lent.delegate(DelegateId::nth(1));
        let mut other = lent.delegate(DelegateId::nth(2));
        std::thread::scope(|scope| {
            let holding = scope.spawn(move || holder.ask_user(&a_question()));
            asked_rx
                .recv_timeout(std::time::Duration::from_secs(10))
                .expect("the open question reached the person");
            before();
            let (done_tx, done_rx) = std::sync::mpsc::channel();
            let asking = scope.spawn(move || {
                let answer = question(&mut other);
                let _ = done_tx.send(());
                answer
            });
            while_waiting();
            let early = done_rx
                .recv_timeout(std::time::Duration::from_millis(500))
                .is_ok();
            release_tx.send(()).expect("let the open question go");
            holding.join().expect("the open question");
            let answer = asking.join().expect("the delegate's question");
            (
                early,
                answer,
                reached.load(std::sync::atomic::Ordering::SeqCst),
            )
        })
    }

    /// DELEGATE-16, MODE-4, TRACE-7: a read bypass approves is answered at once, with the mode's
    /// name, while another delegate's `ask_user` is still open. It is the case the issue
    /// reported, where a reader idled for as long as the person took to answer the other. The
    /// regression it rejects is deciding the question only after the single confirmer is free,
    /// which blocks here until the open question is released and so returns late.
    #[test]
    fn a_read_bypassing_approves_is_not_held_behind_another_delegates_open_question() {
        let mode = crate::permission_mode::LiveMode::new(PermissionMode::Bypass);
        let (early, answer, reached) = while_a_question_is_open(
            &mode,
            || {},
            || {},
            |delegate| delegate.confirm_exposing_read_noting_the_mode(&an_exposure()),
        );
        assert!(
            early,
            "a question bypass answers waited for another delegate's open question"
        );
        assert_eq!(
            answer,
            (Decision::Approve, Some("bypass")),
            "the answer was not recorded as the mode's"
        );
        assert_eq!(
            reached, 0,
            "a question the mode answered reached the person"
        );
    }

    /// DELEGATE-16: every kind of question a mode answers without a person is decided at once.
    /// The regression it rejects is moving only the exposing read out of the queue, which leaves a
    /// delegate's write, command, vouch or plan waiting behind a question it has nothing to do
    /// with.
    #[test]
    fn what_a_mode_answers_unasked_is_not_held_behind_an_open_question() {
        let bypass = crate::permission_mode::LiveMode::new(PermissionMode::Bypass);
        let (early, answer, reached) = while_a_question_is_open(
            &bypass,
            || {},
            || {},
            |delegate| {
                (
                    delegate.confirm_write(&a_file_write()),
                    delegate.confirm_run(&a_command()).approved(),
                    delegate.confirm_vouch_noting_the_mode(&a_file_vouch()),
                    delegate.confirm_manifest(&a_plan()),
                )
            },
        );
        assert!(early, "bypass answers waited for the open question");
        assert_eq!(
            answer,
            (
                WriteDecision::approve(),
                true,
                (Decision::Approve, Some("bypass")),
                Decision::Approve
            )
        );
        assert_eq!(reached, 0);

        let accepting = crate::permission_mode::LiveMode::new(PermissionMode::AcceptEdits);
        let (early, answer, reached) = while_a_question_is_open(
            &accepting,
            || {},
            || {},
            |delegate| delegate.confirm_write(&a_file_write()),
        );
        assert!(
            early,
            "accepting edits' answer waited for the open question"
        );
        assert_eq!(answer, WriteDecision::approve());
        assert_eq!(reached, 0);

        let planning = crate::permission_mode::LiveMode::new(PermissionMode::Plan);
        let (early, answer, reached) = while_a_question_is_open(
            &planning,
            || {},
            || {},
            |delegate| delegate.confirm_write(&a_file_write()),
        );
        assert!(early, "plan mode's refusal waited for the open question");
        assert_eq!(answer, WriteDecision::reject());
        assert_eq!(reached, 0);
    }

    /// DELEGATE-16: a question the mode does not answer is put to the person and waits its turn,
    /// so the open question is not disturbed. The regression it rejects is answering for the
    /// person, or putting a second question to them at the same time.
    #[test]
    fn a_question_the_mode_does_not_answer_still_waits_for_the_open_one() {
        let mode = crate::permission_mode::LiveMode::new(PermissionMode::Ask);
        let (early, answer, reached) = while_a_question_is_open(
            &mode,
            || {},
            || {},
            |delegate| {
                (
                    delegate.confirm_exposing_read_noting_the_mode(&an_exposure()),
                    delegate.confirm_run(&a_command()).approved(),
                )
            },
        );
        assert!(
            !early,
            "a question for the person was put while another was open"
        );
        assert_eq!(answer, ((Decision::Reject, None), false));
        assert_eq!(
            reached, 2,
            "the questions did not reach the person in their turn"
        );

        let accepting = crate::permission_mode::LiveMode::new(PermissionMode::AcceptEdits);
        let (early, _, reached) = while_a_question_is_open(
            &accepting,
            || {},
            || {},
            |delegate| delegate.confirm_run(&a_command()).approved(),
        );
        assert!(!early, "accepting edits answered a command");
        assert_eq!(reached, 1);
    }

    /// MODE-8: the mode is read when the question is decided, so a change after the confirmer was
    /// lent decides the questions after it, and a question already waiting is decided under the
    /// mode in force when its turn comes. The regressions it rejects are a mode copied when the
    /// confirmer was lent, which keeps approving after the person leaves bypass, and a waiting
    /// question decided under the mode it queued in.
    #[test]
    fn the_mode_in_force_when_a_question_is_decided_answers_it() {
        let left = crate::permission_mode::LiveMode::new(PermissionMode::Bypass);
        let (early, answer, reached) = while_a_question_is_open(
            &left,
            || left.set(PermissionMode::Ask),
            || {},
            |delegate| delegate.confirm_exposing_read_noting_the_mode(&an_exposure()),
        );
        assert!(!early, "a question answered under the mode left behind");
        assert_eq!(answer, (Decision::Reject, None));
        assert_eq!(reached, 1);

        let entered = crate::permission_mode::LiveMode::new(PermissionMode::Ask);
        let (_, answer, reached) = while_a_question_is_open(
            &entered,
            || {},
            || {
                // Long enough for the delegate to have found the mode asks and queued.
                std::thread::sleep(std::time::Duration::from_millis(200));
                entered.set(PermissionMode::Bypass);
            },
            |delegate| delegate.confirm_exposing_read_noting_the_mode(&an_exposure()),
        );
        assert_eq!(
            answer,
            (Decision::Approve, Some("bypass")),
            "a queued question was decided under the mode it queued in"
        );
        assert_eq!(reached, 0);
    }

    /// DELEGATE-25: a stopped delegate is refused where the mode would have approved, and its
    /// sibling is not. The regression it rejects is answering from the mode before looking at the
    /// stop, which would let a delegate the person ended go on writing in bypass.
    #[test]
    fn a_stopped_delegate_is_refused_what_the_mode_would_have_approved() {
        let (mut person, _asked, _release, reached) = Slow::new();
        let mut confining = crate::permission_mode::Confining::new(
            &mut person,
            crate::permission_mode::LiveMode::new(PermissionMode::Bypass),
            false,
        );
        let lent = Lent::confirming(&mut confining);
        let stop = bravebot_core::cancel::DelegateStop::new();
        let mut stopped = lent.delegate_stoppable(DelegateId::nth(1), stop.clone());
        let mut sibling = lent.delegate_stoppable(
            DelegateId::nth(2),
            bravebot_core::cancel::DelegateStop::new(),
        );
        stop.request();

        assert_eq!(
            stopped.confirm_write(&a_file_write()),
            WriteDecision::reject()
        );
        assert_eq!(
            stopped.confirm_exposing_read_noting_the_mode(&an_exposure()),
            (Decision::Reject, None)
        );
        assert_eq!(
            sibling.confirm_write(&a_file_write()),
            WriteDecision::approve(),
            "stopping one delegate refused another's"
        );
        assert_eq!(reached.load(std::sync::atomic::Ordering::SeqCst), 0);
    }

    /// DELEGATE-16: the view of the mode is taken only from a confirmer that offers one, and a
    /// delegate that lends its handle onward passes it on, so a delegate's own delegates decide
    /// the same way. Anything else is put to the confirmer, which is the safe default.
    #[test]
    fn the_mode_view_reaches_only_a_confirmer_lent_with_one_and_passes_to_nested_handles() {
        let mut confining_over = crate::confirm::Unattended;
        let mut confining = crate::permission_mode::Confining::new(
            &mut confining_over,
            PermissionMode::Bypass,
            false,
        );
        let lent = Lent::confirming(&mut confining);
        assert!(
            lent.delegate(DelegateId::nth(1))
                .answering_unasked()
                .is_some()
        );

        let mut plain = crate::confirm::Unattended;
        let lent = Lent::confirming(&mut plain);
        assert!(
            lent.delegate(DelegateId::nth(1))
                .answering_unasked()
                .is_none()
        );
        let lent = Lent::new(&mut plain);
        assert!(
            lent.delegate(DelegateId::nth(1))
                .answering_unasked()
                .is_none()
        );
    }

    /// IMAGEGEN-6: `Borrowed::confirm_personal_write_noting_the_mode` uses the personal-write
    /// mode shortcut rather than the general write shortcut, so Accept Edits, Auto, and Accept
    /// Runs still ask the inner confirmer through `.turn()` and `.delegate(..)`, while Plan
    /// refuses and Bypass approves unasked.
    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "test checks five permission modes across turn and delegate with a local counting confirmer"
    )]
    fn borrowed_personal_write_asks_inner_confirmer_except_plan_and_bypass() {
        use crate::confirm::{Confirmer, Intent, WhoAnswered, WriteDecision, WriteRequest};
        use crate::diff::Diff;

        struct CountingWrites {
            asked: usize,
        }
        impl Confirmer for CountingWrites {
            fn confirm_write(&mut self, _request: &WriteRequest) -> WriteDecision {
                self.asked += 1;
                WriteDecision::approve()
            }
            fn confirm_run(
                &mut self,
                request: &crate::confirm::RunRequest,
            ) -> crate::confirm::RunDecision {
                crate::confirm::Unattended.confirm_run(request)
            }
            fn confirm_read_output(
                &mut self,
                request: &crate::confirm::OutputRequest,
            ) -> crate::confirm::Decision {
                crate::confirm::Unattended.confirm_read_output(request)
            }
            fn confirm_host(
                &mut self,
                request: &crate::confirm::HostRequest,
            ) -> crate::confirm::Decision {
                crate::confirm::Unattended.confirm_host(request)
            }
            fn confirm_fetch(
                &mut self,
                request: &crate::confirm::FetchRequest,
            ) -> crate::confirm::Decision {
                crate::confirm::Unattended.confirm_fetch(request)
            }
            fn confirm_vetted_read(
                &mut self,
                request: &crate::confirm::VetRequest,
            ) -> crate::confirm::Decision {
                crate::confirm::Unattended.confirm_vetted_read(request)
            }
            fn confirm_exposing_read(
                &mut self,
                request: &crate::confirm::ExposureRequest,
            ) -> crate::confirm::Decision {
                crate::confirm::Unattended.confirm_exposing_read(request)
            }
            fn confirm_manifest(
                &mut self,
                request: &crate::confirm::ManifestRequest,
            ) -> crate::confirm::Decision {
                crate::confirm::Unattended.confirm_manifest(request)
            }
            fn confirm_vouch(
                &mut self,
                request: &crate::confirm::VouchRequest,
            ) -> crate::confirm::Decision {
                crate::confirm::Unattended.confirm_vouch(request)
            }
            fn confirm_path(
                &mut self,
                request: &crate::confirm::PathRequest,
            ) -> crate::confirm::Decision {
                crate::confirm::Unattended.confirm_path(request)
            }
            fn confirm_server(
                &mut self,
                request: &crate::confirm::ServerRequest,
            ) -> crate::confirm::Decision {
                crate::confirm::Unattended.confirm_server(request)
            }
            fn confirm_tool_list(
                &mut self,
                request: &crate::confirm::ToolListRequest,
            ) -> crate::confirm::Decision {
                crate::confirm::Unattended.confirm_tool_list(request)
            }
            fn confirm_mcp_call(
                &mut self,
                request: &crate::confirm::McpCallRequest,
            ) -> crate::confirm::CallDecision {
                crate::confirm::Unattended.confirm_mcp_call(request)
            }
            fn confirm_move(
                &mut self,
                request: &crate::confirm::MoveRequest,
            ) -> crate::confirm::Decision {
                crate::confirm::Unattended.confirm_move(request)
            }
            fn confirm_message(
                &mut self,
                request: &crate::confirm::MessageRequest,
            ) -> crate::confirm::MessageDecision {
                crate::confirm::Unattended.confirm_message(request)
            }
            fn ask_user(
                &mut self,
                asking: &bravebot_core::ask::Asking,
            ) -> Vec<bravebot_core::ask::Answer> {
                crate::confirm::Unattended.ask_user(asking)
            }
            fn interjection(&mut self) -> Option<String> {
                crate::confirm::Unattended.interjection()
            }
        }

        let request = WriteRequest {
            written_since_checkout: false,
            intent: Intent::Create,
            existing: None,
            path: "out.png".to_string(),
            contents: String::new(),
            diff: Diff::compute("", ""),
            untrusted: true,
            remark: None,
            protected: false,
            credentials: Vec::new(),
            may_always: false,
            record: None,
            may_edit: false,
            outgoing: None,
        };

        for mode in [
            PermissionMode::AcceptEdits,
            PermissionMode::Auto,
            PermissionMode::AcceptRuns,
        ] {
            let mut inner = CountingWrites { asked: 0 };
            {
                let mut confining = crate::permission_mode::Confining::new(&mut inner, mode, false);
                let lent = Lent::confirming(&mut confining);

                let (turn_ans, turn_who) =
                    lent.turn().confirm_personal_write_noting_the_mode(&request);
                assert!(turn_ans.approved(), "{mode:?} turn");
                assert_eq!(turn_who, Some(WhoAnswered::Person), "{mode:?} turn");

                let (del_ans, del_who) = lent
                    .delegate(DelegateId::nth(1))
                    .confirm_personal_write_noting_the_mode(&request);
                assert!(del_ans.approved(), "{mode:?} delegate");
                assert_eq!(del_who, Some(WhoAnswered::Person), "{mode:?} delegate");
            }
            assert_eq!(
                inner.asked, 2,
                "{mode:?} must forward both turn and delegate personal writes to inner confirmer"
            );
        }

        for (mode, expected_approved, expected_name) in [
            (PermissionMode::Plan, false, "plan"),
            (PermissionMode::Bypass, true, "bypass"),
        ] {
            let mut inner = CountingWrites { asked: 0 };
            {
                let mut confining = crate::permission_mode::Confining::new(&mut inner, mode, false);
                let lent = Lent::confirming(&mut confining);

                let (turn_ans, turn_who) =
                    lent.turn().confirm_personal_write_noting_the_mode(&request);
                assert_eq!(turn_ans.approved(), expected_approved, "{mode:?} turn");
                assert_eq!(
                    turn_who,
                    Some(WhoAnswered::Mode(expected_name)),
                    "{mode:?} turn"
                );

                let (del_ans, del_who) = lent
                    .delegate(DelegateId::nth(1))
                    .confirm_personal_write_noting_the_mode(&request);
                assert_eq!(del_ans.approved(), expected_approved, "{mode:?} delegate");
                assert_eq!(
                    del_who,
                    Some(WhoAnswered::Mode(expected_name)),
                    "{mode:?} delegate"
                );
            }
            assert_eq!(
                inner.asked, 0,
                "{mode:?} must answer unasked without reaching inner confirmer"
            );
        }
    }

    /// BACKEND-83: the handle a turn is given puts the sign-in question to the confirmer behind it.
    /// A handle that takes the trait's default says nobody can be asked, so a session with a person
    /// at it would run `aws sso login` unasked and discard the URL and code it prints. A delegate's
    /// handle passes the question on too, and the turn loop is what withholds it from a delegate.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_lent_confirmer_passes_the_sign_in_question_on() {
        let mut person = crate::confirm::AnswersHooks::new(crate::confirm::Decision::Reject);
        person.sign_in = Some(crate::confirm::Decision::Approve);
        let request = crate::confirm::SignInRequest {
            account: bravebot_config::bedrock::Bedrock::from_provider(
                "us-east-1".into(),
                None,
                Vec::new(),
            )
            .expect("a region"),
        };
        {
            let lent = Lent::confirming(&mut person);
            for mut handle in [lent.turn(), lent.delegate(DelegateId::nth(1))] {
                assert!(handle.can_ask_to_sign_in());
                assert_eq!(
                    handle.confirm_sign_in(&request),
                    crate::confirm::Decision::Approve
                );
            }
        }
        assert_eq!(person.sign_ins, 2);
    }

    /// SERVERS-28, E13, E31: the handle a turn is given forwards what the lent confirmer says about
    /// putting a server's form, and why not, and a delegate's handle says the same. Rejects: a handle
    /// that takes the trait's default, which answers every server `Headless` whatever the confirmer
    /// behind it says, so bypass would be reported as a run with no terminal.
    #[test]
    fn a_lent_confirmer_says_whether_it_can_put_a_servers_form() {
        use bravebot_core::policy::NobodyToAsk;
        let mut over = crate::confirm::Unattended;
        let mut bypassing =
            crate::permission_mode::Confining::new(&mut over, PermissionMode::Bypass, false);
        let lent = Lent::confirming(&mut bypassing);
        assert_eq!(
            lent.turn().can_put_a_server_question(),
            Err(NobodyToAsk::Bypass)
        );
        assert_eq!(
            lent.delegate(DelegateId::nth(1))
                .can_put_a_server_question(),
            Err(NobodyToAsk::Bypass)
        );
    }

    /// A reporter and a sink that count the calls open at once. A call opens when the handle says
    /// whose it is and closes when the line or the record arrives, and each arrival keeps the run
    /// it was attributed to.
    #[derive(Default)]
    struct Interleaving {
        attributed_to: Option<DelegateId>,
        open: usize,
        most_open: usize,
        arrived: Vec<(Option<DelegateId>, String)>,
    }

    impl Interleaving {
        fn opened_for(&mut self, delegate: Option<DelegateId>) {
            self.attributed_to = delegate;
            self.open += 1;
            self.most_open = self.most_open.max(self.open);
        }

        fn closed_with(&mut self, text: String) {
            self.arrived.push((self.attributed_to, text));
            self.open = self.open.saturating_sub(1);
        }
    }

    impl Reporter for Interleaving {
        fn reporting_for(&mut self, delegate: Option<DelegateId>) {
            self.opened_for(delegate);
        }

        fn narration(&mut self, text: String) {
            self.closed_with(text);
        }

        fn todos(&mut self, _rows: Vec<Row>) {}
    }

    impl Sink for Interleaving {
        fn recording_for(&mut self, delegate: Option<DelegateId>) {
            self.opened_for(delegate);
        }

        fn emit(&mut self, event: Event) {
            if let Event::GatePassed { detail, .. } = event {
                self.closed_with(detail);
            }
        }
    }

    const DELEGATES: u32 = 2;
    const CALLS_EACH: usize = 100_000;

    /// Delegates on one thread each, started together, each making `CALLS_EACH` calls through its
    /// own handle on one lent reporter and sink. A call's text names the delegate making it.
    fn delegates_at_once(
        call: impl Fn(&mut Borrowed<'_, '_, Interleaving>, DelegateId, usize) + Sync,
    ) -> Interleaving {
        let mut shared = Interleaving::default();
        {
            let lent = Lent::new(&mut shared);
            let start = std::sync::Barrier::new(DELEGATES as usize);
            std::thread::scope(|scope| {
                for n in 1..=DELEGATES {
                    let mut handle = lent.delegate(DelegateId::nth(n));
                    let (start, call) = (&start, &call);
                    scope.spawn(move || {
                        start.wait();
                        for at in 0..CALLS_EACH {
                            call(&mut handle, DelegateId::nth(n), at);
                        }
                    });
                }
            });
        }
        shared
    }

    fn assert_taken_one_call_at_a_time(taken: &Interleaving) {
        assert_eq!(
            taken.arrived.len(),
            DELEGATES as usize * CALLS_EACH,
            "a call did not reach the one reporter or sink"
        );
        assert_eq!(
            taken.most_open, 1,
            "a second call began before the first had finished"
        );
        for (whose, text) in &taken.arrived {
            assert_eq!(
                text.split(':').next().map(str::to_string),
                whose.map(|id| id.to_string()),
                "a call was recorded as the other delegate's"
            );
        }
    }

    /// DELEGATE-16: the reporter is single, so a line and the run it belongs to are forwarded
    /// under one hold. The regression it rejects is saying whose a line is and forwarding the line
    /// under two holds, which lets the other delegate say whose its line is in between and
    /// attributes each line to whichever delegate spoke last.
    #[test]
    fn two_delegates_reporting_at_once_are_taken_one_call_at_a_time() {
        let taken = delegates_at_once(|handle, id, at| handle.narration(format!("{id}:{at}")));
        assert_taken_one_call_at_a_time(&taken);
    }

    /// DELEGATE-16: the audit trail is single, so a record and the run it belongs to are written
    /// under one hold. The regression it rejects is naming the run and writing the record under two
    /// holds, which writes a delegate's decision down as the other delegate's.
    #[test]
    fn two_delegates_recording_at_once_are_taken_one_call_at_a_time() {
        let taken = delegates_at_once(|handle, id, at| {
            handle.emit(Event::GatePassed {
                gate: "read",
                detail: format!("{id}:{at}"),
            });
        });
        assert_taken_one_call_at_a_time(&taken);
    }

    /// A turn waiting on a delegate completes no round of its own, so the total a person watches
    /// moves only if the delegate's requests are added to it as they complete (PANEL-9). The
    /// turn's own count is the base and stays the base: reporting a delegate's smaller total in
    /// its place would make the figure fall.
    #[test]
    fn what_a_running_delegate_has_spent_is_added_to_the_turns_total_as_it_goes() {
        let mut recording = RecordingReporter::default();
        {
            let lent = Lent::new(&mut recording);
            let mut turn = lent.turn();
            let mut delegate = lent.delegate(DelegateId::nth(1));
            turn.spent(a_total(1_000));
            delegate.spent(a_total(5));
            delegate.spent(a_total(10));
            turn.spent(a_total(1_200));
        }
        assert_eq!(
            recording.spent,
            vec![
                a_total(1_000),
                a_total(1_005),
                a_total(1_010),
                a_total(1_210)
            ],
            "a delegate's spend was left out of the total, or reported in place of the turn's"
        );
    }

    /// Delegates run side by side, and each one's spend counts while the others work.
    #[test]
    fn every_running_delegates_spend_is_in_the_total() {
        let mut recording = RecordingReporter::default();
        {
            let lent = Lent::new(&mut recording);
            let mut turn = lent.turn();
            let mut first = lent.delegate(DelegateId::nth(1));
            let mut second = lent.delegate(DelegateId::nth(2));
            turn.spent(a_total(1_000));
            first.spent(a_total(500));
            second.spent(a_total(200));
            first.spent(a_total(700));
        }
        assert_eq!(
            recording.spent,
            vec![
                a_total(1_000),
                a_total(1_500),
                a_total(1_700),
                a_total(1_900)
            ],
            "a delegate's spend replaced a sibling's instead of adding to it"
        );
    }

    /// The turn adds a delegate's usage to its own count when it collects it, and the total must
    /// hold that usage once: not dropping it while another delegate reports in the moment between
    /// the collection and the turn's next report, and not adding it a second time after.
    #[test]
    fn a_collected_delegates_spend_is_in_the_total_once() {
        let mut recording = RecordingReporter::default();
        {
            let lent = Lent::new(&mut recording);
            let mut turn = lent.turn();
            let mut first = lent.delegate(DelegateId::nth(1));
            let mut second = lent.delegate(DelegateId::nth(2));
            turn.spent(a_total(1_000));
            first.spent(a_total(500));
            second.spent(a_total(200));
            turn.delegate_finished(DelegateId::nth(1), String::new(), false, None);
            second.spent(a_total(300));
            turn.spent(a_total(1_500));
            second.spent(a_total(400));
        }
        assert_eq!(
            recording.spent,
            vec![
                a_total(1_000),
                a_total(1_500),
                a_total(1_700),
                a_total(1_800),
                a_total(1_800),
                a_total(1_900)
            ],
            "a collected delegate's spend dropped out of the total, or was counted twice"
        );
    }

    /// A reporter that holds a delegate's finish until it is let go, and publishes nothing else.
    struct ParkedFinish {
        entered: std::sync::mpsc::Sender<()>,
        release: std::sync::mpsc::Receiver<()>,
    }
    impl Reporter for ParkedFinish {
        fn todos(&mut self, _rows: Vec<bravebot_core::todo::Row>) {}
        #[expect(clippy::expect_used, reason = "a test fails by panicking")]
        fn delegate_finished(
            &mut self,
            _delegate: DelegateId,
            _note: String,
            _failed: bool,
            _reported: Option<Reported>,
        ) {
            self.entered.send(()).expect("announce the parked finish");
            self.release
                .recv_timeout(std::time::Duration::from_secs(10))
                .expect("be let go");
        }
    }

    /// TURN-5: a report takes the reporter before it adds its spend to the sum, so the sums reach
    /// the interface in the order they were made and the total a person watches does not step
    /// back. A report that summed first and then waited for the reporter could be published after
    /// a later report's larger sum.
    ///
    /// While another call holds the reporter, a delegate's report has not yet been added to the
    /// total. The finish of another delegate is parked in the reporter, which holds the reporter
    /// and not the usage lock, so the test can read the usage the delegate's report would have
    /// left. Nothing signals that a report is waiting for the reporter, so the test looks for its
    /// spend for a short time, and then lets the finish go and shows that the report does add its
    /// spend, so the wait does not pass for a spend that never arrives.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_report_waits_for_the_reporter_before_it_is_added_to_the_total() {
        let (entered_tx, entered_rx) = std::sync::mpsc::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel();
        let mut reporter = ParkedFinish {
            entered: entered_tx,
            release: release_rx,
        };
        let lent = Lent::new(&mut reporter);
        let mut turn = lent.turn();
        let second = DelegateId::nth(2);
        let mut reporting = lent.delegate(second);
        std::thread::scope(|scope| {
            scope.spawn(|| turn.delegate_finished(DelegateId::nth(1), String::new(), false, None));
            entered_rx
                .recv_timeout(std::time::Duration::from_secs(10))
                .expect("the finish reached the reporter");
            let report = scope.spawn(|| reporting.spent(a_total(220)));
            let began = std::time::Instant::now();
            while began.elapsed() < std::time::Duration::from_millis(300) {
                assert!(
                    !lent.totals().delegates.contains_key(&second),
                    "a report was added to the total while the reporter was held by another call"
                );
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            release_tx.send(()).expect("let the finish go");
            report.join().expect("the delegate's report");
        });
        assert_eq!(
            lent.totals().delegates.get(&second).map(|d| d.spent.tokens),
            Some(220),
            "the report never reached the total once the reporter was free"
        );
    }

    /// Only the tokens add up. The context reading describes the turn's own conversation, and a
    /// delegate's is another one.
    #[test]
    fn a_delegates_context_reading_is_not_the_turns() {
        use bravebot_aichat::protocol::Cached;
        let mut recording = RecordingReporter::default();
        {
            let lent = Lent::new(&mut recording);
            let mut turn = lent.turn();
            let mut delegate = lent.delegate(DelegateId::nth(1));
            turn.spent(Spent {
                tokens: 1_000,
                output_tokens: 100,
                context_tokens: 900,
                cached: Cached {
                    written_1h_tokens: 0,
                    read_tokens: 50,
                    written_tokens: 5,
                    stated: true,
                },
                ..Default::default()
            });
            delegate.spent(Spent {
                tokens: 40,
                output_tokens: 7,
                context_tokens: 30_000,
                cached: Cached {
                    written_1h_tokens: 0,
                    read_tokens: 20,
                    written_tokens: 2,
                    stated: true,
                },
                ..Default::default()
            });
        }
        assert_eq!(
            recording.spent.last().copied(),
            Some(Spent {
                tokens: 1_040,
                output_tokens: 107,
                context_tokens: 900,
                cached: Cached {
                    written_1h_tokens: 0,
                    read_tokens: 70,
                    written_tokens: 7,
                    stated: true,
                },
                // The counts beside the clock are made again from the sum, so they hold the
                // delegate's tokens as well as the turn's.
                timing: crate::timing::Timing {
                    activity: crate::timing::Activity {
                        written_tokens: 107,
                        cache_read_tokens: 70,
                        cache_written_tokens: 7,
                        ..Default::default()
                    },
                    ..Default::default()
                },
                ..Default::default()
            }),
            "the delegate's context reading replaced the turn's, or its cache figures were left out"
        );
    }

    /// A delegate's own delegates spend inside its total, which is what reaches the turn.
    #[test]
    fn a_nested_delegates_spend_reaches_the_turns_total() {
        let mut recording = RecordingReporter::default();
        {
            let lent = Lent::new(&mut recording);
            let mut turn = lent.turn();
            turn.spent(a_total(1_000));
            let mut delegate = lent.delegate(d(&[1]));
            let within = Lent::new(&mut delegate);
            let mut own = within.turn();
            let mut nested = within.delegate(d(&[1, 2]));
            own.spent(a_total(100));
            nested.spent(a_total(40));
        }
        assert_eq!(
            recording.spent,
            vec![a_total(1_000), a_total(1_100), a_total(1_140)],
            "what a delegate's own delegate spent never reached the turn's total"
        );
    }

    /// TURN-8: two runs holding handles on one source reach that source, so a premium request made
    /// by either is the one thing counted against a session's limit in credits.
    ///
    /// The turn and its delegates are the two runs. A handle that asked the configuration for the
    /// key instead of the source it was lent would present the same key and count nothing.
    #[test]
    fn two_runs_holding_one_source_both_ask_it() {
        use bravebot_aichat::{Subscription, SubscriptionCredential};

        struct Counting {
            asked: usize,
        }
        impl Subscription for Counting {
            fn next_credential(&mut self) -> SubscriptionCredential {
                self.asked += 1;
                SubscriptionCredential {
                    key: bravebot_config::Secret::new("a-key"),
                }
            }
        }

        let mut source = Counting { asked: 0 };
        {
            let lent = Lent::new(&mut source);
            Spending::new(&lent).next_credential();
            Spending::new(&lent).next_credential();
        }

        assert_eq!(
            source.asked, 2,
            "a request was made that the source the run was lent did not hear of"
        );
    }

    /// Nested delegates cannot replace the parent prompt's position with their own offset.
    #[test]
    fn only_the_parent_reports_its_prompt_position() {
        let mut recording = RecordingReporter::default();
        {
            let lent = Lent::new(&mut recording);
            lent.turn().prompt_recorded(7);
            let mut delegate = lent.delegate(DelegateId::nth(1));
            let nested = Lent::new(&mut delegate);
            nested.turn().prompt_recorded(2);
        }
        assert_eq!(recording.prompts, [7]);
    }

    fn a_gate(gate: &'static str) -> Event {
        Event::GatePassed {
            gate,
            detail: String::new(),
        }
    }

    fn named(sink: &bravebot_core::event::RecordingSink) -> Vec<Option<String>> {
        sink.recorded()
            .map(|(from, _)| from.map(|id| id.to_string()))
            .collect()
    }

    fn d(path: &[u32]) -> DelegateId {
        path[1..].iter().fold(DelegateId::nth(path[0]), |at, &n| {
            at.child(n).expect("within the depth")
        })
    }

    /// A delegate's own turn lends the handle it was given onward, so every record its delegates
    /// make passes through two handles, and the trail has to name the run that took the decision
    /// rather than the delegate above it. Otherwise a grandchild's approvals read as its parent's,
    /// and two grandchildren of one delegate read as one run.
    #[test]
    fn a_nested_delegates_records_name_it_rather_than_the_delegate_above_it() {
        let mut sink = bravebot_core::event::RecordingSink::new();
        {
            let lent = Lent::new(&mut sink);
            lent.turn().emit(a_gate("the turn's"));
            let mut first = lent.delegate(d(&[1]));
            {
                let within = Lent::new(&mut first);
                within.turn().emit(a_gate("the first delegate's"));
                let mut nested = within.delegate(d(&[1, 2]));
                nested.emit(a_gate("its second delegate's"));
                {
                    let deeper = Lent::new(&mut nested);
                    deeper
                        .delegate(d(&[1, 2, 1]))
                        .emit(a_gate("that one's first"));
                    deeper.turn().emit(a_gate("its second delegate's again"));
                }
                within.turn().emit(a_gate("the first delegate's again"));
            }
        }
        let expected = ["", "d1", "d1.2", "d1.2.1", "d1.2", "d1"];
        assert_eq!(
            named(&sink),
            expected
                .iter()
                .map(|name| (!name.is_empty()).then(|| name.to_string()))
                .collect::<Vec<_>>()
        );
    }

    /// The relay takes only a number beneath the handle's own, and only for the next call. A
    /// handle that could be told it was the turn, itself, or a sibling would let one run's records
    /// be written down as another's, which is the whole of what attribution is for.
    #[test]
    fn a_handle_relays_only_its_own_descendants_and_only_once() {
        let mut sink = bravebot_core::event::RecordingSink::new();
        {
            let lent = Lent::new(&mut sink);
            let mut turn = lent.turn();
            turn.recording_for(Some(d(&[1])));
            turn.emit(a_gate("the turn claimed by a delegate"));

            let mut first = lent.delegate(d(&[1]));
            for claimed in [None, Some(d(&[1])), Some(d(&[2])), Some(d(&[2, 1]))] {
                first.recording_for(claimed);
                first.emit(a_gate("a claim that is not a descendant"));
            }
            first.recording_for(Some(d(&[1, 3])));
            first.emit(a_gate("a descendant's"));
            first.emit(a_gate("the delegate's own after it"));
        }
        let expected = [
            None,
            Some("d1"),
            Some("d1"),
            Some("d1"),
            Some("d1"),
            Some("d1.3"),
            Some("d1"),
        ];
        assert_eq!(
            named(&sink),
            expected
                .iter()
                .map(|name| name.map(str::to_string))
                .collect::<Vec<_>>()
        );
    }

    /// Lines, and what each was attributed to when it arrived.
    #[derive(Default)]
    struct Lines {
        attributed_to: Option<DelegateId>,
        lines: Vec<(Option<String>, String)>,
        requests: usize,
    }

    impl Reporter for Lines {
        fn reporting_for(&mut self, delegate: Option<DelegateId>) {
            self.attributed_to = delegate;
        }

        fn narration(&mut self, text: String) {
            self.lines
                .push((self.attributed_to.map(|id| id.to_string()), text));
        }

        fn inference_interval(&mut self, _interval: crate::timing::Interval) {
            self.requests += 1;
        }

        fn job(&mut self, event: crate::report::JobEvent) {
            let crate::report::JobEvent::Started { name, .. } = event else {
                return;
            };
            self.lines
                .push((self.attributed_to.map(|id| id.to_string()), name));
        }

        fn todos(&mut self, _rows: Vec<bravebot_core::todo::Row>) {}
    }

    /// A delegate numbers its jobs from one as the turn does, so the screen tells its `job:1` from
    /// the turn's only by the number it is told the event comes from.
    #[test]
    fn a_delegates_job_is_reported_as_its_own() {
        let started = || crate::report::JobEvent::Started {
            name: "job:1".to_string(),
            line: "sleep 600".to_string(),
            moved_after: None,
            stop: bravebot_core::cancel::JobStop::new(),
        };
        let mut screen = Lines::default();
        {
            let lent = Lent::new(&mut screen);
            lent.turn().job(started());
            lent.delegate(d(&[1])).job(started());
        }
        assert_eq!(
            screen.lines,
            [
                (None, "job:1".to_string()),
                (Some("d1".to_string()), "job:1".to_string()),
            ]
        );
    }

    /// A screen puts a line under the block of the run whose it is, by the number it was told,
    /// so a grandchild's lines have to arrive under the grandchild's number or they land in its
    /// parent's block.
    #[test]
    fn a_nested_delegates_lines_are_reported_as_its_own() {
        let mut screen = Lines::default();
        {
            let lent = Lent::new(&mut screen);
            let mut first = lent.delegate(d(&[1]));
            let within = Lent::new(&mut first);
            within.turn().narration("the first delegate's".to_string());
            within
                .delegate(d(&[1, 1]))
                .narration("its first delegate's".to_string());
            within
                .turn()
                .narration("the first delegate's again".to_string());
        }
        assert_eq!(
            screen.lines,
            [
                (Some("d1".to_string()), "the first delegate's".to_string()),
                (Some("d1.1".to_string()), "its first delegate's".to_string()),
                (
                    Some("d1".to_string()),
                    "the first delegate's again".to_string()
                ),
            ]
        );
    }

    /// The turn above a delegate counts the requests made inside its wait on that delegate, and a
    /// request a grandchild made is one of them: the time went on the person's model whichever run
    /// asked. Kept by every handle on the way up, not only the one it was made through.
    #[test]
    fn a_nested_delegates_requests_reach_every_delegate_above_it() {
        let interval = crate::timing::Interval::since(std::time::Instant::now());
        let mut screen = Lines::default();
        let (kept_by_first, kept_by_nested) = {
            let lent = Lent::new(&mut screen);
            let mut first = lent.delegate(d(&[1]));
            let kept_by_nested = {
                let within = Lent::new(&mut first);
                let mut nested = within.delegate(d(&[1, 1]));
                nested.inference_interval(interval);
                within.turn().inference_interval(interval);
                nested.take_inference().len()
            };
            (first.take_inference().len(), kept_by_nested)
        };
        assert_eq!(
            kept_by_nested, 1,
            "the nested delegate lost its own request"
        );
        assert_eq!(
            kept_by_first, 2,
            "the delegate above lost its own request or its delegate's"
        );
        assert_eq!(
            screen.requests, 2,
            "the screen was not told of both requests"
        );
    }
}
