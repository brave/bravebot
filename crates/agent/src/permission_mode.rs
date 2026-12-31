//! How much a session asks before it acts.
//!
//! A different axis from [`crate::Mode`], which decides *when* control flow is settled. This decides
//! what happens when a gate has already established that an effect needs a person's consent: whether
//! the question is put to them, answered yes on their behalf, or answered no without asking.
//!
//! Held by the session rather than by a task, because it is a standing answer the person changes
//! while they work: they watch a turn edit files it should not be editing and want the next one to
//! stop and ask, or they have read enough diffs for one afternoon and want the next ten to go
//! through. One key cycles it, and the mode in force is written under the box for as long as it is.
//!
//! # Why plan mode refuses rather than asks
//!
//! [`PermissionMode::Plan`] is not a stricter [`PermissionMode::Ask`]. Its point is that the session
//! is for deciding what to do, so a write is refused outright and the planner is told why: a mode
//! whose only difference was that the person keeps saying no is one where a planner keeps proposing
//! writes and a person keeps declining them, which is the interaction it exists to avoid.
//!
//! Commands are still asked about, and deliberately. Research is most of what planning is, `git log`
//! and a test run are how it is done, and a mode that could not read the tree would write plans from
//! less than the person could see themselves.

use crate::confirm::{
    Classified, Confirmer, Decision, OutputRequest, PromptAlert, RunDecision, RunRequest,
    VetRequest, VouchRequest, WriteDecision, WriteRequest,
};
use bravebot_core::event::Sink;
use bravebot_core::policy::Policy;
use bravebot_core::vetting::{Endorsed, Verdict};

/// How much this session asks before it acts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PermissionMode {
    /// Every effect is put to the person. What a session has always done, and the default.
    #[default]
    Ask,
    /// Writes go through unasked. Commands are still asked about, and so is a write that would
    /// create a credential.
    ///
    /// The two are not the same risk: a write lands in a tree the person can read afterwards, and
    /// `git diff` will show them all of it. A command runs with everything their own shell has and
    /// leaves no diff, so it keeps its prompt. A credential is the exception on the write side:
    /// the diff shows it to the person, and it shows it too late, since the value is in the tree
    /// by then. See [`Confining::confirm_write`].
    AcceptEdits,
    /// Nothing is written. The session is for deciding what to do, not doing it.
    Plan,
    /// Nothing is asked at all, including vouching for files nobody vouched for.
    ///
    /// What `--dangerously-skip-permissions` selects, and what the mode key reaches unless a settings
    /// layer wrote `permissions.bypassUnreachable`. See
    /// [`Confining::confirm_vouch`] for what the last of those costs, and
    /// [`Confining::confirm_vetted_read`] for the one answer this mode does not give itself.
    Bypass,
    /// Writes go through unasked as [`PermissionMode::AcceptEdits`] answers them, a run the sandbox
    /// confines and the first question about a URL are put to a classifier that reads only the
    /// person's words and the action, and every other question is put to the person.
    ///
    /// The classifier removes a question and never refuses one: anything but its allow word leaves
    /// the question with the person (AUTO-2, AUTO-6). The key reaches it, and a one-shot run or a
    /// session in the terminal opens in it with `--auto`. A session in the terminal or a window opens
    /// in it where the person's own settings say `permissions.startInAuto`. No checkout's file,
    /// managed file, recorded session or background session does (AUTO-1).
    Auto,
    /// Writes go through unasked as [`PermissionMode::AcceptEdits`] answers them, and so does every
    /// run the sandbox does not confine, but two: a line that hands the person's own data to a
    /// program, and a line that redirects into a protected path (MODE-15). The key reaches it only
    /// where the sandbox mode is `off`, and a line the sandbox confines is put to the person. An
    /// `ask` rule makes a line a question and the mode answers it, as bypassing does.
    ///
    /// It answers the question a run asks and nothing a run leads to. It vouches for no program, so
    /// what a line prints stays quarantined and reading it is asked as in every other mode, unless
    /// auto-vetting answers it (RUN-22). A fetch, a vouch, a server and the questions a session
    /// opens with are put to the person. This is the difference from bypassing: a file nobody
    /// vouched for is still kept from the planner behind a reference.
    AcceptRuns,
}

impl PermissionMode {
    /// The modes one key cycles through, in order, ending back at the first.
    ///
    /// `Bypass` and `AcceptRuns` are not among them: each is on the ladder only where something
    /// says so, so the ladder depends on that and is built by [`PermissionMode::cycle`] rather than
    /// listed here. `Auto` is the last rung listed, so a press that is one too many from planning
    /// lands in the mode that asks a model (AUTO-1). `AcceptRuns` follows it because it starts
    /// programs with nobody asked, and `Bypass` is always the last press (MODE-15).
    const LADDER: [Self; 4] = [Self::Ask, Self::AcceptEdits, Self::Plan, Self::Auto];

    /// The next mode round the ladder.
    ///
    /// `bypass_reachable` is false where a settings layer wrote `permissions.bypassUnreachable`
    /// (PERM-17). Then the last rung does not exist, and the key cannot reach bypassing however
    /// many times it is pressed. `sandbox_off` is whether the sandbox mode is `off`, and accepting
    /// runs is the rung after auto only then (MODE-15): it answers the lines the sandbox does not
    /// confine, and under any other sandbox mode that is none of them.
    pub fn cycle(self, bypass_reachable: bool, sandbox_off: bool) -> Self {
        let after_auto = |mode: Self| match mode {
            Self::Auto if sandbox_off => Self::AcceptRuns,
            _ if bypass_reachable => Self::Bypass,
            _ => Self::Ask,
        };
        match self {
            // From bypass the ladder is rejoined at the start, so the key remains a cycle rather
            // than a one-way door out of the mode.
            Self::Bypass => Self::Ask,
            Self::AcceptRuns => after_auto(self),
            _ => {
                let Some(rung) = Self::LADDER.iter().position(|mode| *mode == self) else {
                    return Self::Ask;
                };
                match Self::LADDER.get(rung + 1) {
                    Some(next) => *next,
                    None => after_auto(self),
                }
            }
        }
    }

    /// What a person is told on a move from `was` to this mode, where auto-vetting is `vetting`:
    /// the line that says a read a check does not pass is refused with nobody asked, on the move that
    /// enters bypass and on no other (MODE-5). Every client decides it here, and only says it its
    /// own way.
    pub fn vetting_notice_from(self, was: Self, vetting: bool) -> Option<String> {
        (self == Self::Bypass && was != Self::Bypass && vetting)
            .then(crate::report::vetting_in_bypass)
    }

    /// The name the audit trail gives this mode.
    ///
    /// Static text and never a word of anything a turn read, so the trail can hold it (TRACE-2).
    pub fn name(self) -> &'static str {
        match self {
            Self::Ask => "ask",
            Self::AcceptEdits => "accept-edits",
            Self::Plan => "plan",
            Self::Bypass => "bypass",
            Self::Auto => "auto",
            Self::AcceptRuns => "accept-runs",
        }
    }

    /// Whether a command the policy would ask about is answered yes without drawing a prompt, and
    /// a `request_path` with it.
    ///
    /// Bypassing only. Accepting runs answers a run too, but by [`Self::answers_this_run_unasked`],
    /// which reads the line: it does not answer a request for a path, and a quarantined result in
    /// it is still told how to stop the asking, since the person is still asked about output.
    pub fn answers_a_run_unasked(self) -> bool {
        self == Self::Bypass
    }

    /// Whether an offer to vouch for a file is answered yes without drawing a prompt (MODE-4).
    /// [`Unasked::vouch`] answers from this, and [`LiveMode::answers_a_vouch`] says from it
    /// whether a run nobody watches can have the offer answered.
    pub fn answers_a_vouch_unasked(self) -> bool {
        self == Self::Bypass
    }

    /// Whether this request's prompt is answered yes without being drawn.
    ///
    /// A line that asked to start with no sandbox is the exception: the permission mode never
    /// widens the sandbox mode (SANDBOX-22), and an approved request is the mode `off` for that
    /// line, so it goes to the person in this mode as in every other. [`Confining::confirm_run`]
    /// and the trail's record of who answered both ask this, so the record cannot credit the mode
    /// with a prompt it passed on (TRACE-7).
    ///
    /// `sandbox` is the sandbox mode in force, which accepting runs reads (MODE-15).
    pub fn answers_this_run_unasked(
        self,
        request: &RunRequest,
        sandbox: bravebot_sandbox::SandboxMode,
    ) -> bool {
        // A value the person registered as private is asked about in every mode but bypassing,
        // which asks about nothing and says so (CRED-27).
        if request.private_value && self != Self::Bypass {
            return false;
        }
        match self {
            // Auto answers a run only on the classifier's word, and only a line the sandbox
            // confines, that did not ask to start without a profile and that has no git stage
            // (AUTO-3). The classifier judges the words of the line and cannot see what its
            // program name resolves to, so the profile is what holds the line to them.
            //
            // Not a line that redirects into a protected path either: the file runs code later
            // with the person's rights, so no word of a classifier stands in for the person
            // (MODE-2, PERM-9).
            Self::Auto => {
                request.classified == Classified::Allowed
                    && request.confined.is_some()
                    && !request.unconfined
                    && !request.protected
            }
            // A line the sandbox does not confine, under the sandbox mode `off`, where neither the
            // trusted directory nor the classifier answers one (MODE-15). Both are read: a turn
            // that confines no run under another sandbox mode, as a delegate may, starts lines with
            // no profile that the person chose to have confined, and a line a profile holds is the
            // person's, so a sandbox mode moved away from `off` while a turn runs leaves the rest
            // of it asking. Not a line that kept a request to start with no profile, which under
            // `off` is refused before it gets here and elsewhere is `off` for that line, which the
            // mode never widens to (SANDBOX-22, SANDBOX-29); not one that hands the person's own
            // data to a program, which every mode but bypass asks about (RUN-6); and not a
            // redirection into a protected path, which runs code later with the person's rights
            // (MODE-2, PERM-9).
            Self::AcceptRuns => {
                sandbox == bravebot_sandbox::SandboxMode::Off
                    && request.confined.is_none()
                    && !request.unconfined
                    && !request.protected
                    && !request.releases_private()
            }
            _ => self.answers_a_run_unasked() && !request.unconfined,
        }
    }

    /// Whether this fetch question is answered yes without being drawn.
    ///
    /// Only in auto, only on the classifier's word, and never for the host a redirect led to: that
    /// host is a server's choice and no classifier is shown it (AUTO-3, FETCH-4). Bypassing
    /// answers a fetch too, but [`Confining::confirm_fetch`] does that on its own and the trail has
    /// never credited it, so this is the question auto asks.
    pub fn answers_this_fetch_unasked(self, request: &crate::confirm::FetchRequest) -> bool {
        self == Self::Auto
            && !request.private_value
            && request.classified == Classified::Allowed
            && request.redirected_from.is_none()
    }

    /// Whether the start of a language server is answered yes without drawing a prompt.
    ///
    /// Only where the sandbox mode is `off`. A server runs with no profile (LSP-5), so approving
    /// one under a mode that confines every other program would give it access no stage of the
    /// session has, and the permission mode never widens the sandbox mode (SANDBOX-22). Under `off`
    /// there is no profile for it to be outside of. [`Confining::confirm_server`] asks this, and
    /// the trail's record of who answered is the name it hands back with the answer, so the record
    /// cannot credit the mode with a prompt it passed on (TRACE-7).
    pub fn answers_a_server_start_unasked(self, sandbox: bravebot_sandbox::SandboxMode) -> bool {
        self == Self::Bypass && sandbox == bravebot_sandbox::SandboxMode::Off
    }

    /// Whether a write the policy would ask about is answered without drawing a prompt.
    ///
    /// A write that would create a credential is the exception in accept-edits: the diff shows the
    /// person the value only after it is in the tree. So is a write to a protected path, which
    /// runs code the next time something reads it (MODE-2).
    pub fn answers_a_write_unasked(self, creates_a_credential: bool, protected: bool) -> bool {
        match self {
            Self::Plan | Self::Bypass => true,
            Self::AcceptEdits | Self::Auto | Self::AcceptRuns => {
                !creates_a_credential && !protected
            }
            Self::Ask => false,
        }
    }

    /// Whether writing is refused however the person would have answered.
    pub fn refuses_writes(self) -> bool {
        self == Self::Plan
    }

    /// Whether a prompt that would promote quarantined content is worth a check first.
    ///
    /// False in one case. Bypassing draws no such prompt, so a check there is a model call over a
    /// whole slot to produce a word nobody reads, and the run pays for it. Asking for auto-vetting
    /// takes that back: the word is then what answers in the absent person's place, so it is read
    /// after all, and a word that objects is the only thing left that can keep the bytes back.
    pub fn checks_before_promoting(self, auto_vetting: bool) -> bool {
        self != Self::Bypass || auto_vetting
    }

    /// Who the trail is told released one slot's bytes, which is not always who the prompt would
    /// have asked.
    ///
    /// Three answers because a promotion happens three ways, and a record naming the wrong one is
    /// the one entry a reader cannot check. Bypassing with no screening asked for is the mode's
    /// own release: [`Confining::screened`] answers the prompt yes without drawing it, so nobody
    /// read the bytes, and [`PermissionMode::checks_before_promoting`] made no check, so nothing
    /// read them either. Where screening was asked for, a safe verdict is what answered and every
    /// other word refuses before a promotion is reached. Everywhere else the prompt is drawn, so
    /// the answer is a person's.
    ///
    /// The verdict decides nothing here without auto-vetting: off, which is the default, the word
    /// travels to the prompt and a person answers, so it is the person who is credited whatever
    /// the check said.
    pub fn released_by(self, auto_vetting: bool, verdict: Verdict) -> Endorsed {
        match (self, auto_vetting) {
            (Self::Bypass, false) => Endorsed::ByBypassing,
            (_, true) if verdict.is_safe() => Endorsed::ByASafeVerdict,
            _ => Endorsed::ByAPerson,
        }
    }

    /// What the planner is told about the mode, or `None` where there is nothing to say.
    ///
    /// Only plan mode says anything. The others change who answers a question, which is not a fact
    /// about the work and not one the planner is better for knowing: told that its writes are going
    /// through unasked, a model has been handed a reason to be bolder than the person expected.
    ///
    /// Plan mode is different because the refusal is unconditional. Without this the planner spends
    /// the session proposing writes and reading back a refusal it cannot account for, and a planner
    /// that cannot tell a policy from a mistake retries.
    pub fn instruction(self) -> Option<&'static str> {
        match self {
            Self::Plan => Some(
                "\n\nPlan mode. The user is deciding what to do, so writing is refused while it \
                 lasts however they would have answered: do not call write or edit, and do not \
                 offer to. Read the code, run what you need to understand it, and answer with what \
                 you would do and why. When the plan is settled, call propose_plan with it if that \
                 tool is offered to you, so they can approve it and choose how the work \
                 continues; otherwise they will leave this mode and ask you to carry it out.",
            ),
            Self::Ask | Self::AcceptEdits | Self::Bypass | Self::Auto | Self::AcceptRuns => None,
        }
    }
}

impl PermissionMode {
    /// What the planner is told when the mode it was last told differs from the one in force
    /// (MODE-8).
    ///
    /// `self` is the mode the planner was last told. A turn's prompt states the mode the turn starts
    /// in, and a notice stays in the conversation after its turn ends, so the first request of a later
    /// turn can also need one: a turn that starts outside plan mode after a plan-mode notice says the
    /// refusal is over. A change into plan mode repeats the instruction. Between the other modes
    /// nothing is said, for the reason [`PermissionMode::instruction`] says nothing about them. Both
    /// notices say what is true from then on and name no turn, because they are read in later turns.
    pub fn change_notice(self, to: PermissionMode) -> Option<String> {
        match (self, to) {
            (from, to) if from == to => None,
            (_, Self::Plan) => to.instruction().map(|instruction| {
                format!("The user changed the mode while this turn was running.{instruction}")
            }),
            (Self::Plan, _) => Some(
                "Plan mode has ended. The user changed the mode, so writing is no longer refused \
                 by it."
                    .to_string(),
            ),
            _ => None,
        }
    }
}

/// What set a permission mode, for the trail (TRACE-12).
///
/// A choice the caller makes from what it already knows, never from anything a turn read, so
/// [`ModeCause::phrase`] is static text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModeCause {
    /// The session asks until something else says otherwise.
    Default,
    /// A command-line flag.
    Flag,
    /// The person's `permissions.startInAuto` setting.
    Setting,
    /// The mode key.
    Key,
    /// A click on the mode under the box.
    Click,
    /// A slash command, which is `/plan`.
    Command,
    /// The person approving a plan.
    PlanApproval,
    /// A settings layer taking bypass off the ladder.
    BypassUnreachable,
    /// The sandbox mode moving away from `off`, which takes accepting runs off the ladder
    /// (MODE-15).
    SandboxConfines,
    /// A request from a client that is not the terminal.
    Request,
    /// A caller that did not say.
    Unnamed,
}

impl ModeCause {
    /// The words the trail uses for this cause.
    pub fn phrase(self) -> &'static str {
        match self {
            Self::Default => "by default",
            Self::Flag => "by a command-line flag",
            Self::Setting => "by the startInAuto setting",
            Self::Key => "by the mode key",
            Self::Click => "by a click on the mode",
            Self::Command => "by the /plan command",
            Self::PlanApproval => "by approving a plan",
            Self::BypassUnreachable => "because settings made bypass unreachable",
            Self::SandboxConfines => "because the sandbox mode left off",
            Self::Request => "by a request from the client",
            Self::Unnamed => "without a cause being given",
        }
    }
}

/// One change of mode, kept until a turn writes it to the trail (TRACE-12).
#[derive(Debug, Clone, Copy)]
struct ModeChange {
    from: PermissionMode,
    to: PermissionMode,
    cause: ModeCause,
}

/// What a handle has not yet put in the trail: the mode the sitting opened in, which only the first
/// turn writes, and every change since the last write, in the order they happened.
#[derive(Debug)]
struct ModeLog {
    opening: Option<(PermissionMode, ModeCause)>,
    changes: Vec<ModeChange>,
}

/// The mode a session is in, readable from a turn that is running while the person changes it.
///
/// Cloning gives another handle on the same mode, so the key that sets it, the confirmer that
/// answers under it, the tools that refuse under it and a delegate's turn all read what the person
/// chose last (MODE-8). A value made from a [`PermissionMode`] is a handle nobody else holds.
///
/// It also says whether anybody is there to ask, and whether the client can take the session into
/// auto. Those are facts about the run and not choices the person makes while it goes, so each is
/// fixed when the handle is made and no key reaches it.
#[derive(Debug, Clone)]
pub struct LiveMode {
    mode: std::sync::Arc<std::sync::atomic::AtomicU8>,
    /// Whether the mode was bypass at any moment since this handle was made, which a later
    /// change of mode does not take back (MODE-4).
    bypassed: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// Shared by every handle, so the turn that writes the trail sees a change made through any
    /// of them (TRACE-12).
    log: std::sync::Arc<std::sync::Mutex<ModeLog>>,
    nobody_to_ask: bool,
    auto_reachable: bool,
}

impl LiveMode {
    /// A handle on `mode`. It is not one a client that can reach auto has said so for
    /// ([`LiveMode::reaching_auto`]), so a handle nobody vouched for never offers auto (MODE-14).
    pub fn new(mode: PermissionMode) -> Self {
        Self {
            mode: std::sync::Arc::new(std::sync::atomic::AtomicU8::new(mode as u8)),
            bypassed: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(
                mode == PermissionMode::Bypass,
            )),
            log: std::sync::Arc::new(std::sync::Mutex::new(ModeLog {
                opening: Some((mode, ModeCause::Default)),
                changes: Vec::new(),
            })),
            nobody_to_ask: false,
            auto_reachable: false,
        }
    }

    /// Say whether the client holding this handle can take the session into auto and out of it again:
    /// the terminal client and the desktop window, and not a background session, an editor's ACP
    /// server, the local host or a one-shot run (AUTO-1, BG-7). The prompt of `propose_plan` offers
    /// auto only where this is true (MODE-14).
    pub fn reaching_auto(mut self, reachable: bool) -> Self {
        self.auto_reachable = reachable;
        self
    }

    /// Whether the client holding this handle can take the session into auto.
    pub fn auto_reachable(&self) -> bool {
        self.auto_reachable
    }

    fn locked(&self) -> std::sync::MutexGuard<'_, ModeLog> {
        self.log
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Say the mode this handle was made with was chosen by `cause`, which is what the trail
    /// gives for the mode a session opened in (TRACE-12).
    pub fn opened_by(self, cause: ModeCause) -> Self {
        if let Some((_, was)) = self.locked().opening.as_mut() {
            *was = cause;
        }
        self
    }

    /// Open in `mode` because of `cause`. Before the trail has been written and before any change,
    /// this is the mode the session opened in; after either it is a change like any other.
    pub fn starting_in(&self, mode: PermissionMode, cause: ModeCause) {
        let mut log = self.locked();
        if log.opening.is_some() && log.changes.is_empty() {
            log.opening = Some((mode, cause));
            self.store(mode);
        } else {
            drop(log);
            self.set_by(mode, cause);
        }
    }

    /// Write what has not been written yet to the trail: the opening mode, once, then each change
    /// in the order it was made (TRACE-12).
    ///
    /// A session that has quarantine off (`quarantine_off`, which the caller took from the
    /// session's own record) writes one more entry beside the opening one, in a fixed phrase
    /// (QUARANTINE-6). It rides on the opening, which is taken once, so a later turn does not
    /// repeat it. Not written in an incognito session, which keeps no trail (INCOG-4). The callers
    /// that write for a delegate do not call this at all.
    pub(crate) fn record_into<S: Sink>(&self, policy: &mut Policy<'_, S>, quarantine_off: bool) {
        let (opening, changes) = {
            let mut log = self.locked();
            (log.opening.take(), std::mem::take(&mut log.changes))
        };
        if let Some((mode, cause)) = opening {
            if quarantine_off && !bravebot_core::incognito::engaged() {
                policy.record_quarantine_off();
            }
            policy.record_permission_mode_opened(mode.name(), cause.phrase());
        }
        for change in changes {
            policy.record_permission_mode_changed(
                change.from.name(),
                change.to.name(),
                change.cause.phrase(),
            );
        }
    }

    /// A mode for a run nobody is watching, a one-shot command or a pipeline (CLI-1).
    pub fn unattended(mode: PermissionMode) -> Self {
        Self {
            nobody_to_ask: true,
            ..Self::new(mode)
        }
    }

    /// Whether nobody is there to ask in this run, a one-shot command or a pipeline (CLI-1).
    pub fn nobody_to_ask(&self) -> bool {
        self.nobody_to_ask
    }

    /// The mode in force now. Read once per decision: two reads in one decision can disagree.
    pub fn get(&self) -> PermissionMode {
        match self.mode.load(std::sync::atomic::Ordering::Acquire) {
            x if x == PermissionMode::AcceptEdits as u8 => PermissionMode::AcceptEdits,
            x if x == PermissionMode::Plan as u8 => PermissionMode::Plan,
            x if x == PermissionMode::Bypass as u8 => PermissionMode::Bypass,
            x if x == PermissionMode::Auto as u8 => PermissionMode::Auto,
            x if x == PermissionMode::AcceptRuns as u8 => PermissionMode::AcceptRuns,
            _ => PermissionMode::Ask,
        }
    }

    /// Whether bypass was the mode at any moment of this session's sitting, so that a rule the
    /// map holds may be one the mode answered and not a person (MODE-4, TRUST-6).
    pub fn has_bypassed(&self) -> bool {
        self.bypassed.load(std::sync::atomic::Ordering::Acquire)
    }

    pub fn set(&self, mode: PermissionMode) {
        self.set_by(mode, ModeCause::Unnamed);
    }

    /// Move to `mode`, and keep the move for the trail where it is a change (TRACE-12). The lock is
    /// held across the read and the store, so two setters leave their changes in the order they
    /// took effect.
    pub fn set_by(&self, mode: PermissionMode, cause: ModeCause) {
        let mut log = self.locked();
        let from = self.get();
        self.store(mode);
        if from != mode {
            log.changes.push(ModeChange {
                from,
                to: mode,
                cause,
            });
        }
    }

    /// Put a session in bypass back to asking, because something has put bypass out of its reach
    /// (PERM-17, MODE-11). Returns whether it moved, which is when the person is told. The lock is
    /// held across the read and the store, so a key pressed between them is not lost.
    pub fn leave_unreachable_bypass(&self) -> bool {
        let mut log = self.locked();
        let from = self.get();
        if from != PermissionMode::Bypass {
            return false;
        }
        self.store(PermissionMode::Ask);
        log.changes.push(ModeChange {
            from,
            to: PermissionMode::Ask,
            cause: ModeCause::BypassUnreachable,
        });
        true
    }

    fn store(&self, mode: PermissionMode) {
        if mode == PermissionMode::Bypass {
            self.bypassed
                .store(true, std::sync::atomic::Ordering::Release);
        }
        self.mode
            .store(mode as u8, std::sync::atomic::Ordering::Release);
    }

    /// Whether a write is put to the confirmer whatever the trust map says about its path, unless a
    /// rule the person wrote allows it (`tools::put_where_nobody_can_be_asked`).
    ///
    /// A run with nobody to ask holds a trust map its own command line wrote, and what that vouches
    /// for is what the tree's files say, never a write the planner composed: trusting a directory
    /// opens reads. What may let a write through there is a rule the person wrote in advance, or
    /// the flag that selects the bypass mode, where the confirmer answers for the person who typed
    /// it (CLI-1).
    pub fn writes_are_always_asked(&self) -> bool {
        self.nobody_to_ask && self.get() != PermissionMode::Bypass
    }

    /// Whether a `scopes` argument or a `request_path` call can be answered yes in this run: there
    /// is somebody to ask, or the mode is the one that answers a run and a path request unasked.
    /// Where nobody can be asked otherwise, the confirmer refuses every request (CLI-1, SANDBOX-26),
    /// so a sentence that names one points the planner at a refusal.
    pub fn answers_requests(&self) -> bool {
        !self.nobody_to_ask || self.get().answers_a_run_unasked()
    }

    /// Whether an offer to vouch for a file that `read_file` makes can be answered in this run:
    /// there is somebody to ask, or the mode is the one that answers the offer unasked
    /// ([`Unasked::vouch`]). Where nobody can be asked otherwise, the confirmer refuses the offer
    /// (CLI-1), so a sentence that sends the planner to it points at a refusal.
    pub fn answers_a_vouch(&self) -> bool {
        !self.nobody_to_ask || self.get().answers_a_vouch_unasked()
    }
}

impl Default for LiveMode {
    fn default() -> Self {
        Self::new(PermissionMode::default())
    }
}

impl From<PermissionMode> for LiveMode {
    fn from(mode: PermissionMode) -> Self {
        Self::new(mode)
    }
}

/// Another confirmer, with the questions this mode does not put to a person already answered.
///
/// A wrapper over whatever the caller already had rather than an implementation of its own, because
/// two of the confirmer's questions are not permission questions and must still reach the person: a question
/// the planner posed asks for information rather than consent, and an interjection is the person
/// speaking unprompted. Answering either here would put words in the mouth of somebody sitting in
/// front of the session.
///
/// Wired unconditionally, with the mode deciding what it does, so there is no second branch of an
/// otherwise identical turn for a permission bug to live in.
pub struct Confining<'a, C: Confirmer> {
    inner: &'a mut C,
    /// What the mode answers without a person: the mode, the sandbox mode and the screening flag.
    /// The same view is handed to [`Confirmer::answering_unasked`], so a run that shares one
    /// confirmer decides these questions without waiting for it.
    unasked: Unasked,
    /// Called before each question that is not answered by the mode, which is the questions that
    /// reach a person (HOOK-2).
    alert: Option<PromptAlert>,
}

impl<'a, C: Confirmer> Confining<'a, C> {
    /// The confirmer behind the mode, for what it kept of the questions it was asked.
    pub fn inner(&self) -> &C {
        self.inner
    }

    /// The inner confirmer, for a question the mode did not answer: a person is about to be asked,
    /// so whoever asked to be told is, first.
    fn asking(&mut self) -> &mut C {
        if self.inner.asks_a_person()
            && let Some(alert) = &self.alert
        {
            alert();
        }
        self.inner
    }

    /// `auto_vetting` is whatever [`bravebot_core::vetting::auto`] resolved for this run, and the
    /// same value the task carries. A parameter rather than a default, because the two prompts that
    /// promote quarantined content answer yes without it: a builder call left off at one of the
    /// callers below would be a run that stopped screening and said nothing about it.
    ///
    /// `mode` is a [`LiveMode`] where the person can change it while the work runs, and each
    /// question is answered under the mode in force when it is asked. A bare [`PermissionMode`]
    /// is a mode that never changes.
    pub fn new(inner: &'a mut C, mode: impl Into<LiveMode>, auto_vetting: bool) -> Self {
        Self {
            inner,
            unasked: Unasked {
                mode: mode.into(),
                auto_vetting,
                sandbox: crate::LiveSandbox::default(),
            },
            alert: None,
        }
    }

    /// The sandbox mode the session's programs run under, the same value the task carries.
    ///
    /// Left off, a confirmer holds the default mode, which confines, so a caller that forgets it
    /// puts a question that could have been answered and never answers one that should be put.
    ///
    /// A [`crate::LiveSandbox`] is read when each question is asked, so a mode the person chooses
    /// while the work runs decides the questions after it (SANDBOX-22).
    #[must_use]
    pub fn with_sandbox_mode(mut self, sandbox: impl Into<crate::LiveSandbox>) -> Self {
        self.unasked.sandbox = sandbox.into();
        self
    }
}

/// What the permission mode answers without putting a question to a person.
///
/// A view onto the mode, the sandbox mode and the screening flag, and nothing else: cloning it
/// gives another handle on the same live modes, so a mode the person chooses while a turn runs is
/// the one the next question is decided under (MODE-8). Each method reads the mode once and
/// returns `None` where the question is not the mode's to answer, which is every question that
/// reaches a person. It reads only the mode and the flags the policy layer derived from the
/// routing path (`protected`, the credential findings, `unconfined`, `classified`,
/// `redirected_from`, `asked_every_call`) and the verdict word a check produced, never the bytes
/// of a file, a reference or a page.
///
/// It is here and not behind the confirmer's lock so that the answer to a question nobody is asked
/// does not wait for a question somebody is being asked (DELEGATE-16): a delegate whose read the
/// mode approves would otherwise queue behind another run's open question for as long as the
/// person takes to answer it.
#[derive(Debug, Clone)]
pub struct Unasked {
    mode: LiveMode,
    auto_vetting: bool,
    /// The sandbox mode the session's programs run under, which decides with the permission mode
    /// whether a language server's start is asked about ([`PermissionMode::answers_a_server_start_unasked`]).
    sandbox: crate::LiveSandbox,
}

impl Unasked {
    /// What bypassing answers where a prompt would have promoted one slot's bytes.
    ///
    /// Yes, unless somebody asked for screening. Then the check's own word is what answers in the
    /// place of the person who is not there, and a word that objects is a refusal rather than a
    /// warning drawn beside bytes on a screen nobody is reading: the alternative is promoting
    /// content a check objected to, which is what the screening was asked for to stop.
    ///
    /// Unsafe and a check that did not complete are answered alike, and that is the whole of what
    /// fail closed means here. A check can be made to fail by content that has some influence over
    /// the call, so an answer that promoted on a failure would be an answer an attacker can reach.
    fn screened(&self, verdict: Verdict) -> Decision {
        match self.auto_vetting && !verdict.is_safe() {
            true => Decision::Reject,
            false => Decision::Approve,
        }
    }

    /// The answer to a write, or `None` where a person is to be asked. See [`Confining::confirm_write`].
    pub fn write(&self, request: &WriteRequest) -> Option<WriteDecision> {
        self.write_noting_the_mode(request)
            .map(|(answer, _)| answer)
    }

    /// The answer to a write and the name of the mode that gave it, read from one look at the mode.
    /// `None` where a person is to be asked.
    pub fn write_noting_the_mode(
        &self,
        request: &WriteRequest,
    ) -> Option<(WriteDecision, &'static str)> {
        // A removal is answered only by planning and bypassing, which answer it as a write.
        if request.intent == crate::confirm::Intent::Remove
            && !matches!(
                self.mode.get(),
                PermissionMode::Plan | PermissionMode::Bypass
            )
        {
            return None;
        }
        let creates_a_credential = !request.credentials.is_empty();
        match self.mode.get() {
            mode @ PermissionMode::Plan => Some((WriteDecision::reject(), mode.name())),
            mode if mode.answers_a_write_unasked(creates_a_credential, request.protected) => {
                Some((WriteDecision::approve(), mode.name()))
            }
            _ => None,
        }
    }

    /// Construct a view for a single mode snapshot, so a confirmer that does not report
    /// [`crate::confirm::WhoAnswered`] is answered by the same personal-write policy as `Confining`.
    pub(crate) fn for_mode(mode: PermissionMode) -> Self {
        Self {
            mode: LiveMode::new(mode),
            auto_vetting: false,
            sandbox: crate::LiveSandbox::new(bravebot_sandbox::SandboxMode::default()),
        }
    }

    /// The answer to a write that requires personal per-call approval (`IMAGEGEN-6`), or `None`
    /// where a person is to be asked. Only `Plan` (refuses) and `Bypass` (approves, `MODE-4`)
    /// answer unasked; `Ask`, `AcceptEdits`, `Auto`, and `AcceptRuns` all ask the person.
    pub fn personal_write_noting_the_mode(&self) -> Option<(WriteDecision, &'static str)> {
        match self.mode.get() {
            mode @ PermissionMode::Plan => Some((WriteDecision::reject(), mode.name())),
            mode @ PermissionMode::Bypass => Some((WriteDecision::approve(), mode.name())),
            PermissionMode::Ask
            | PermissionMode::AcceptEdits
            | PermissionMode::Auto
            | PermissionMode::AcceptRuns => None,
        }
    }

    /// See [`Confining::confirm_run`].
    pub fn run(&self, request: &RunRequest) -> Option<RunDecision> {
        self.mode
            .get()
            .answers_this_run_unasked(request, self.sandbox.get())
            .then(RunDecision::approve)
    }

    /// See [`Confining::confirm_read_output`].
    pub fn read_output(&self, request: &OutputRequest) -> Option<Decision> {
        match self.mode.get() {
            PermissionMode::Bypass => Some(self.screened(request.verdict)),
            PermissionMode::Ask
            | PermissionMode::AcceptEdits
            | PermissionMode::Plan
            | PermissionMode::Auto
            | PermissionMode::AcceptRuns => None,
        }
    }

    /// See [`Confining::confirm_vetted_read`].
    pub fn vetted_read(&self, request: &VetRequest) -> Option<Decision> {
        match self.mode.get() {
            PermissionMode::Bypass => Some(self.screened(request.verdict)),
            PermissionMode::Ask
            | PermissionMode::AcceptEdits
            | PermissionMode::Plan
            | PermissionMode::Auto
            | PermissionMode::AcceptRuns => None,
        }
    }

    /// See [`Confining::confirm_fetch`].
    pub fn fetch(&self, request: &crate::confirm::FetchRequest) -> Option<Decision> {
        let mode = self.mode.get();
        match mode {
            PermissionMode::Bypass if request.redirected_from.is_none() => Some(Decision::Approve),
            PermissionMode::Auto if mode.answers_this_fetch_unasked(request) => {
                Some(Decision::Approve)
            }
            PermissionMode::Bypass
            | PermissionMode::Ask
            | PermissionMode::AcceptEdits
            | PermissionMode::Plan
            | PermissionMode::Auto
            | PermissionMode::AcceptRuns => None,
        }
    }

    /// The answer and the name of the mode that gave it, read from one look at the mode (MODE-8,
    /// TRACE-7). See [`Confining::confirm_server`].
    pub fn server(&self) -> Option<(Decision, &'static str)> {
        let mode = self.mode.get();
        mode.answers_a_server_start_unasked(self.sandbox.get())
            .then(|| (Decision::Approve, mode.name()))
    }

    /// See [`Confining::confirm_manifest`].
    /// The answer and the name of the mode that gave it.
    pub fn manifest(&self) -> Option<(Decision, &'static str)> {
        let mode = self.mode.get();
        match mode {
            PermissionMode::Bypass => Some((Decision::Approve, mode.name())),
            PermissionMode::Ask
            | PermissionMode::AcceptEdits
            | PermissionMode::Plan
            | PermissionMode::Auto
            | PermissionMode::AcceptRuns => None,
        }
    }

    /// The answer and the name of the mode that gave it. See [`Confining::confirm_vouch`].
    pub fn vouch(&self) -> Option<(Decision, &'static str)> {
        let mode = self.mode.get();
        mode.answers_a_vouch_unasked()
            .then(|| (Decision::Approve, mode.name()))
    }

    /// The answer and the name of the mode that gave it. See [`Confining::confirm_exposing_read`].
    pub fn exposing_read(&self) -> Option<(Decision, &'static str)> {
        let mode = self.mode.get();
        match mode {
            PermissionMode::Bypass => Some((Decision::Approve, mode.name())),
            PermissionMode::Ask
            | PermissionMode::AcceptEdits
            | PermissionMode::Plan
            | PermissionMode::Auto
            | PermissionMode::AcceptRuns => None,
        }
    }

    /// See [`Confining::confirm_tool_list`].
    pub fn tool_list(&self) -> Option<Decision> {
        match self.mode.get() {
            PermissionMode::Bypass => Some(Decision::Approve),
            PermissionMode::Ask
            | PermissionMode::AcceptEdits
            | PermissionMode::Plan
            | PermissionMode::Auto
            | PermissionMode::AcceptRuns => None,
        }
    }

    /// See [`Confining::confirm_mcp_call`].
    pub fn mcp_call(
        &self,
        request: &crate::confirm::McpCallRequest,
    ) -> Option<crate::confirm::CallDecision> {
        match self.mode.get() {
            PermissionMode::Bypass if !request.asked_every_call => {
                Some(crate::confirm::CallDecision::approve())
            }
            PermissionMode::Bypass
            | PermissionMode::Ask
            | PermissionMode::AcceptEdits
            | PermissionMode::Plan
            | PermissionMode::Auto
            | PermissionMode::AcceptRuns => None,
        }
    }

    /// See [`Confining::confirm_path`].
    pub fn path(&self) -> Option<Decision> {
        self.mode
            .get()
            .answers_a_run_unasked()
            .then_some(Decision::Approve)
    }

    /// See [`Confining::confirm_host`].
    pub fn host(&self) -> Option<Decision> {
        match self.mode.get() {
            PermissionMode::Bypass => Some(Decision::Reject),
            PermissionMode::Ask
            | PermissionMode::AcceptEdits
            | PermissionMode::Plan
            | PermissionMode::Auto
            | PermissionMode::AcceptRuns => None,
        }
    }

    /// See [`Confining::confirm_message`].
    pub fn message(&self) -> Option<crate::confirm::MessageDecision> {
        match self.mode.get() {
            PermissionMode::Bypass => Some(crate::confirm::MessageDecision::Decline),
            PermissionMode::Ask
            | PermissionMode::AcceptEdits
            | PermissionMode::Plan
            | PermissionMode::Auto
            | PermissionMode::AcceptRuns => None,
        }
    }

    /// See [`Confining::confirm_move`].
    pub fn moved(&self) -> Option<Decision> {
        match self.mode.get() {
            PermissionMode::Bypass => Some(Decision::Reject),
            PermissionMode::Ask
            | PermissionMode::AcceptEdits
            | PermissionMode::Plan
            | PermissionMode::Auto
            | PermissionMode::AcceptRuns => None,
        }
    }
}

impl<C: Confirmer> Confirmer for Confining<'_, C> {
    /// What this wrapper answers unasked, for a run that lends the confirmer to several (DELEGATE-16).
    fn answering_unasked(&self) -> Option<Unasked> {
        Some(self.unasked.clone())
    }

    /// Kept here for the questions this asks of a person, and handed to the inner confirmer for the
    /// ones it asks itself while refusing the rest, as a one-shot run does for a plan.
    fn alert_when_asking(&mut self, alert: Option<PromptAlert>) {
        self.inner.alert_when_asking(alert.clone());
        self.alert = alert;
    }

    fn asks_a_person(&self) -> bool {
        self.inner.asks_a_person()
    }

    /// The one question the mode may answer either way.
    ///
    /// A refusal is not the same as a person having said no, but the tool reports it the same way,
    /// and that is the right thing to tell the planner: what it needs to know is that the write did
    /// not happen and retrying will not help. Plan mode also says so in the system prompt, which is
    /// where the reason belongs.
    ///
    /// Refusing here is not what enforces plan mode, and cannot be: this is reached only where
    /// something wanted to prompt, and a write into a path the trust map covers or a rule allows
    /// wants no prompt. The write tools refuse on the mode itself, before any of that. What this
    /// arm holds is the mode's answer wherever a write prompt does get raised.
    ///
    /// Accepting edits does not answer a write to a protected path either: the destination is where
    /// a write runs code later, so the question goes to the inner confirmer and an unattended one
    /// refuses. The branch reads the `protected` flag the policy layer derived from the routing
    /// path, never the body.
    ///
    /// Accepting edits does not answer a write that would create a credential. CRED-13 puts an
    /// inferred one to a person, and a mode that said yes here would be that person: the approval
    /// is for the exact bytes that were shown, and nobody was shown them. So where the policy layer
    /// listed a finding, the question goes to the inner confirmer, and an unattended one refuses.
    /// The branch reads the findings the policy layer produced and never the body, which is
    /// untrusted.
    ///
    /// Bypassing does answer it, as it answers every other question here: the flag is the record
    /// that somebody accepted not being asked. A declared credential is refused before this is
    /// reached, in this mode as in every other. Neither yes remembers anything, since no prompt was
    /// drawn for a key to reach.
    fn confirm_write(&mut self, request: &WriteRequest) -> WriteDecision {
        self.confirm_write_noting_the_mode(request).0
    }

    /// The answer and who gave it, from one look at the mode: the mode where it answers, and a
    /// person where the question went to the confirmer behind it (TRUST-4, MODE-8).
    fn confirm_write_noting_the_mode(
        &mut self,
        request: &WriteRequest,
    ) -> (WriteDecision, Option<crate::confirm::WhoAnswered>) {
        match self.unasked.write_noting_the_mode(request) {
            Some((answer, mode)) => (answer, Some(crate::confirm::WhoAnswered::Mode(mode))),
            None => (
                self.asking().confirm_write(request),
                Some(crate::confirm::WhoAnswered::Person),
            ),
        }
    }

    fn confirm_personal_write_noting_the_mode(
        &mut self,
        request: &WriteRequest,
    ) -> (WriteDecision, Option<crate::confirm::WhoAnswered>) {
        match self.unasked.personal_write_noting_the_mode() {
            Some((answer, mode)) => (answer, Some(crate::confirm::WhoAnswered::Mode(mode))),
            None => (
                self.asking().confirm_write(request),
                Some(crate::confirm::WhoAnswered::Person),
            ),
        }
    }

    /// Approves without vouching for the programs and without recording anything past the session,
    /// where it approves at all. Remembering writes a
    /// standing permission into the session record, which outlives the mode: that record can be
    /// resumed in another, and the vouched list would then claim a person approved programs nobody
    /// ever showed them. A line recorded past the session is the same objection over a longer
    /// lifetime: no prompt was drawn for a key to reach, so a record saying somebody chose to
    /// remember a line they were never shown would be a standing permission nobody granted.
    ///
    /// Accepting edits does not accept runs. A write lands in a tree that `git diff` will show in
    /// full afterwards; a command runs with everything the user's shell has and leaves no diff.
    fn confirm_run(&mut self, request: &RunRequest) -> RunDecision {
        match self.unasked.run(request) {
            Some(answer) => answer,
            None => self.asking().confirm_run(request),
        }
    }

    /// Asked in every mode but bypass, where the verdict answers where screening was asked for.
    fn confirm_read_output(&mut self, request: &OutputRequest) -> Decision {
        match self.unasked.read_output(request) {
            Some(answer) => answer,
            None => self.asking().confirm_read_output(request),
        }
    }

    /// Asked in every mode but bypass, as reading a command's output is.
    ///
    /// Accepting edits does not accept this: what that mode grants is writes to this tree, and
    /// this puts bytes nobody vouched for into the planner's context. Plan mode asks rather than
    /// refusing, since reading is how a plan gets written.
    ///
    /// Bypassing answers it, and is the one mode whose answer can be no: a run told to ask nobody
    /// and to screen what it promotes has the check's word and nothing else to go on.
    fn confirm_vetted_read(&mut self, request: &VetRequest) -> Decision {
        match self.unasked.vetted_read(request) {
            Some(answer) => answer,
            None => self.asking().confirm_vetted_read(request),
        }
    }

    /// Asked in every mode but bypass, including plan mode.
    ///
    /// Accepting edits does not accept fetches: the two have nothing to do with each other, and a
    /// person who said yes to writing files in this tree has said nothing about which hosts may be
    /// talked to. Plan mode asks rather than refusing, because reading a page is how a plan gets
    /// written and a fetch changes nothing here; what it does do is leave the machine, which is
    /// the person's to agree to.
    ///
    /// Bypassing answers a URL the planner proposed and not a host a redirect led to. That host is
    /// a server's choice, and a run told to ask nobody is still not told that a server may send
    /// its fetch wherever it likes, which is what the gate refuses without this question (FETCH-4).
    fn confirm_fetch(&mut self, request: &crate::confirm::FetchRequest) -> Decision {
        match self.unasked.fetch(request) {
            Some(answer) => answer,
            None => self.asking().confirm_fetch(request),
        }
    }

    /// As [`Confining::confirm_fetch`]: where the mode answers, nothing is kept, since nobody was
    /// asked and a host is kept only on a person's answer (FETCH-3).
    fn confirm_fetch_for_the_session(
        &mut self,
        request: &crate::confirm::FetchRequest,
    ) -> crate::confirm::FetchDecision {
        match self.unasked.fetch(request) {
            Some(answer) => crate::confirm::FetchDecision::once(answer),
            None => self.asking().confirm_fetch_for_the_session(request),
        }
    }

    /// Asked in every mode but bypass, and in bypass unless the sandbox mode is `off`.
    ///
    /// Accepting edits does not start servers: what that mode grants is writes to this tree, and a
    /// language server runs the ecosystem's build tooling with the user's own access, which is
    /// nearer to a run than to an edit. Plan mode asks rather than refusing, for the reason a fetch
    /// does: reading the code is how a plan gets written, and a server writes nothing here. What it
    /// does do is execute code out of the dependency tree, which stays the person's to agree to.
    ///
    /// Bypassing answers it only where nothing is confined. The server runs with no profile, and
    /// it runs the `build.rs`, the project's `tsserver.js` or the `.pth` file a confined stage
    /// could have written, so under a sandbox mode that confines every other program a yes would
    /// give it access no stage of the session has. The permission mode never widens the sandbox
    /// mode (SANDBOX-22), the reason it does not answer a line that asks to start with no
    /// sandbox. Under `off` no program is confined and the question has nothing to protect.
    fn confirm_server(&mut self, request: &crate::confirm::ServerRequest) -> Decision {
        self.confirm_server_noting_the_mode(request).0
    }

    /// The answer and the mode that gave it, read from one look at the mode, so the trail credits
    /// the mode the question was answered in (MODE-8, TRACE-7).
    fn confirm_server_noting_the_mode(
        &mut self,
        request: &crate::confirm::ServerRequest,
    ) -> (Decision, Option<&'static str>) {
        match self.unasked.server() {
            Some((answer, mode)) => (answer, Some(mode)),
            None => (self.asking().confirm_server(request), None),
        }
    }

    /// Approves a whole plan only where every check is being bypassed, and asks in every other mode
    /// including plan mode.
    ///
    /// Accepting edits does not approve a plan. What that mode grants is the writes in one turn the
    /// person is watching, and a manifest plan is a whole run's worth of effects fixed before any of
    /// it happens: a mode meaning "stop showing me diffs" cannot also mean "run programs I have not
    /// read".
    ///
    /// Plan mode asks rather than refusing. It is not this mode's substitute and not its rival: it
    /// withholds writes for a turn so the planner can research and propose, while this proposes
    /// first and observes afterwards. Refusing here would take one mode's answer for the other's
    /// question, and a person in plan mode who wants a run planned before it touches anything is
    /// asking for exactly what this mode does.
    fn confirm_manifest(&mut self, request: &crate::confirm::ManifestRequest) -> Decision {
        self.confirm_manifest_noting_the_mode(request).0
    }

    /// The answer and, where bypassing gave it, the mode, read from one look at the mode, so a plan
    /// nobody saw answers no call's question for a person (MANIFEST-15, MODE-8).
    fn confirm_manifest_noting_the_mode(
        &mut self,
        request: &crate::confirm::ManifestRequest,
    ) -> (Decision, Option<&'static str>) {
        match self.unasked.manifest() {
            Some((answer, mode)) => (answer, Some(mode)),
            None => (self.asking().confirm_manifest(request), None),
        }
    }

    /// Vouches for the file only where every check is being bypassed, which is the part of that mode
    /// that costs the most: the label on those bytes is what keeps a file's contents from being read
    /// as instructions, and this hands it over for every quarantined file the planner asks for.
    ///
    /// Screening does not reach it, and the verdict is not read here. A yes writes a rule about a
    /// path rather than promoting bytes, which is a standing decision and a larger question than the
    /// one a check read, so the answer stays the mode's however the check answered. No check is made
    /// before it either, for the reason it is made before the other two: nothing would read the word.
    fn confirm_vouch(&mut self, request: &VouchRequest) -> Decision {
        self.confirm_vouch_noting_the_mode(request).0
    }

    /// The answer and the mode that gave it, read from one look at the mode, so the trail credits
    /// the mode the question was answered in and not a person naming the file (MODE-4, MODE-8,
    /// TRACE-7).
    fn confirm_vouch_noting_the_mode(
        &mut self,
        request: &VouchRequest,
    ) -> (Decision, Option<&'static str>) {
        match self.unasked.vouch() {
            Some((answer, mode)) => (answer, Some(mode)),
            None => (self.asking().confirm_vouch(request), None),
        }
    }

    /// Asked in every mode but bypass, including accepting edits.
    ///
    /// Accepting edits does not accept this. What that mode grants is writes to this tree, and
    /// this is a disclosure off it: the planner's context goes to whoever performs inference, so
    /// a person who said yes to diffs has said nothing about their `.env` reaching a model. Plan
    /// mode asks rather than refusing, because reading is how a plan gets written and this read
    /// changes nothing here.
    ///
    /// Bypassing answers it yes, as it answers every other prompt, and screening does not reach
    /// it: a check is a model being shown the content, which is the disclosure the question is
    /// about, so asking one would perform the act it was deciding about.
    fn confirm_exposing_read(&mut self, request: &crate::confirm::ExposureRequest) -> Decision {
        self.confirm_exposing_read_noting_the_mode(request).0
    }

    /// The answer and the mode that gave it, read from one look at the mode, so the trail credits
    /// the mode the question was answered in and not a person (MODE-4, MODE-8, TRACE-7).
    fn confirm_exposing_read_noting_the_mode(
        &mut self,
        request: &crate::confirm::ExposureRequest,
    ) -> (Decision, Option<&'static str>) {
        match self.unasked.exposing_read() {
            Some((answer, mode)) => (answer, Some(mode)),
            None => (self.asking().confirm_exposing_read(request), None),
        }
    }

    /// Promotes a server's tool list only where every check is being bypassed, and asks in every
    /// other mode. SERVERS-13.
    ///
    /// Screening does not reach it, for the reason it does not reach a vouch: a yes here is a
    /// standing decision about every tool on the list, a larger question than the one a check read.
    /// What bypassing answers it records nothing, so the next session that asks anybody asks again.
    fn confirm_tool_list(&mut self, request: &crate::confirm::ToolListRequest) -> Decision {
        match self.unasked.tool_list() {
            Some(answer) => answer,
            None => self.asking().confirm_tool_list(request),
        }
    }

    /// Asked in every mode but bypass, including plan mode and accepting edits. SERVERS-13.
    ///
    /// Accepting edits does not accept a call: what the server does with it happens off this tree,
    /// where no diff shows it. Bypassing approves this one call and stands nothing, since no prompt
    /// was drawn for the answer that stops asking to be given on.
    ///
    /// A call to a server declared to ask every call is asked in bypass too: the person chose that
    /// for the server when they declared it, and the mode that answers the other questions does not
    /// take that choice back (SERVERS-21).
    /// Put to the person in every mode, bypass and plan mode included: the list is the trusted
    /// selector of the calls a processor proposed, and no mode is a person reading it.
    fn confirm_apply(
        &mut self,
        request: &crate::confirm::ApplyRequest,
    ) -> crate::confirm::ApplyDecision {
        self.asking().confirm_apply(request)
    }

    fn can_put_apply_lists(&mut self) -> bool {
        self.asking().can_put_apply_lists()
    }

    fn confirm_mcp_call(
        &mut self,
        request: &crate::confirm::McpCallRequest,
    ) -> crate::confirm::CallDecision {
        match self.unasked.mcp_call(request) {
            Some(answer) => answer,
            None => self.asking().confirm_mcp_call(request),
        }
    }

    /// Approved where nothing is asked, which is the one mode that answers a run unasked, and put to
    /// the inner confirmer in every other, plan mode and accepting edits included.
    ///
    /// Accepting edits does not accept this: what that mode grants is writes to this tree, and a
    /// yes here widens what every later command can reach. The request was judged before it got
    /// here, so the refusals a row meets have been applied to a bypassed run as to any other.
    fn confirm_path(&mut self, request: &crate::confirm::PathRequest) -> Decision {
        match self.unasked.path() {
            Some(answer) => answer,
            None => self.asking().confirm_path(request),
        }
    }

    /// Refused where every check is being bypassed, and asked in every other.
    ///
    /// A yes widens the network every later command reaches, and the hosts were chosen by a program
    /// rather than named by the person, so the mode that answers nothing does not answer this one
    /// yes: `onUnlisted: ask` behaves as `refuse` there (SANDBOX-24).
    fn confirm_host(&mut self, request: &crate::confirm::HostRequest) -> Decision {
        match self.unasked.host() {
            Some(answer) => answer,
            None => self.asking().confirm_host(request),
        }
    }

    /// Declined where every check is being bypassed, and asked in every other.
    ///
    /// No mode answers this one yes: a yes puts words into another planner's context, and the mode
    /// that answers every other question in a person's place has nothing to say about where those
    /// words go (MSG-3). Bypassing is refused for a background session, the only kind that sends, so
    /// the arm that declines is the one a session that could send never reaches.
    fn confirm_message(
        &mut self,
        request: &crate::confirm::MessageRequest,
    ) -> crate::confirm::MessageDecision {
        match self.unasked.message() {
            Some(answer) => answer,
            None => self.asking().confirm_message(request),
        }
    }

    /// Refused where every check is being bypassed, the one prompt that mode answers no, and asked
    /// in every other. SERVERS-13.
    ///
    /// Every other yes the mode gives is to one effect, or is recorded nowhere. This one would
    /// rewrite a declaration to a url a server wrote, so the mode would be declaring a server at a
    /// destination nobody read, and each later session would reach it with nothing asked.
    fn confirm_move(&mut self, request: &crate::confirm::MoveRequest) -> Decision {
        match self.unasked.moved() {
            Some(answer) => answer,
            None => self.asking().confirm_move(request),
        }
    }

    fn can_ask_about_a_hook(&self) -> bool {
        self.inner.can_ask_about_a_hook()
    }

    fn can_show_a_sign_in(&self) -> bool {
        self.inner.can_show_a_sign_in()
    }

    /// The same in every mode. A sign-in is not a question, so no mode has an answer for it
    /// (BACKEND-83).
    fn sign_in(&mut self, request: &crate::confirm::SignInRequest) -> bool {
        self.inner.sign_in(request)
    }

    /// Never put in bypass, whatever the confirmer behind it draws: no mode answers a request for
    /// information, and a yes to one would be the mode putting words into a server's call that
    /// nobody typed (MODE-7, SERVERS-28). Every other mode leaves it to the confirmer behind.
    fn can_put_a_server_question(&self) -> Result<(), bravebot_core::policy::NobodyToAsk> {
        match self.unasked.mode.get() {
            PermissionMode::Bypass => Err(bravebot_core::policy::NobodyToAsk::Bypass),
            PermissionMode::Ask
            | PermissionMode::AcceptEdits
            | PermissionMode::Plan
            | PermissionMode::Auto
            | PermissionMode::AcceptRuns => self.inner.can_put_a_server_question(),
        }
    }

    /// Always the person's. No mode answers whether a plugin's hook may fire, bypassing every check
    /// included, for the reason none answers the install prompt (PLUGIN-4, PLUGIN-7): the question
    /// has no mode in its request and [`Unasked`] holds no answer for it.
    fn confirm_hook(&mut self, request: &crate::confirm::HookRequest) -> Decision {
        self.asking().confirm_hook(request)
    }

    /// Always the inner confirmer's. A question the planner posed is not a permission, and an answer
    /// invented here would be reported to the model as the user's own words.
    fn ask_user(&mut self, asking: &bravebot_core::ask::Asking) -> Vec<bravebot_core::ask::Answer> {
        self.asking().ask_user(asking)
    }

    /// Always the inner confirmer's, for the same reason: this is the person talking, not being
    /// asked.
    fn interjection(&mut self) -> Option<String> {
        self.inner.interjection()
    }

    fn arrival(&self) -> crate::interjections::Arrival {
        self.inner.arrival()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::confirm::{
        ApprovePlans, ApproveRuns, ChoosesFirst, Intent, ManifestRequest, ReadsOutput, Unattended,
        VetsContent,
    };

    fn a_write() -> WriteRequest {
        WriteRequest {
            written_since_checkout: false,
            path: "src/main.rs".to_string(),
            contents: "fn main() {}\n".to_string(),
            existing: None,
            diff: crate::diff::Diff::compute("", "fn main() {}\n"),
            intent: Intent::Create,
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

    /// CHECKOUT-14, MODE-2. A removal is put to the person in every mode that answers a write
    /// unasked, and is refused under planning and approved under bypassing as a write is. Rejects a
    /// removal answered by accepting edits or auto because it is not protected and holds no secret.
    #[test]
    fn a_removal_is_not_answered_by_a_mode_that_answers_writes() {
        let removal = WriteRequest {
            intent: Intent::Remove,
            contents: String::new(),
            diff: crate::diff::Diff::compute("fn main() {}\n", ""),
            existing: Some("fn main() {}\n".to_string()),
            ..a_write()
        };
        let answered = |mode: PermissionMode, request: &WriteRequest| {
            Unasked {
                mode: mode.into(),
                auto_vetting: false,
                sandbox: crate::LiveSandbox::default(),
            }
            .write(request)
            .map(|decision| decision.approved())
        };
        for mode in [
            PermissionMode::AcceptEdits,
            PermissionMode::AcceptRuns,
            PermissionMode::Auto,
        ] {
            assert_eq!(answered(mode, &removal), None, "{mode:?}");
        }
        assert_eq!(answered(PermissionMode::Plan, &removal), Some(false));
        assert_eq!(answered(PermissionMode::Bypass, &removal), Some(true));
        // The same request as a write is answered by accepting edits, so the removal is what asks.
        assert_eq!(
            answered(PermissionMode::AcceptEdits, &a_write()),
            Some(true)
        );
    }

    /// A write the policy layer found a value in that only a person may decide about. The finding
    /// is already described, as the write tools describe one, so nothing here is the value.
    fn a_credential_write() -> WriteRequest {
        WriteRequest {
            written_since_checkout: false,
            path: "config/master.key".to_string(),
            contents: "a generated value\n".to_string(),
            credentials: vec!["line 1: a value rare enough to be a secret".to_string()],
            ..a_write()
        }
    }

    /// Gives every write one answer and counts the times it was asked; refuses everything else.
    struct ShownWrites(usize, WriteDecision);

    impl ShownWrites {
        fn answering(answer: WriteDecision) -> Self {
            Self(0, answer)
        }
    }

    impl Confirmer for ShownWrites {
        fn confirm_write(&mut self, _request: &WriteRequest) -> WriteDecision {
            self.0 += 1;
            self.1.clone()
        }
        fn confirm_run(&mut self, request: &RunRequest) -> RunDecision {
            Unattended.confirm_run(request)
        }
        fn confirm_read_output(&mut self, request: &OutputRequest) -> Decision {
            Unattended.confirm_read_output(request)
        }
        fn confirm_vetted_read(&mut self, request: &VetRequest) -> Decision {
            Unattended.confirm_vetted_read(request)
        }
        fn confirm_fetch(&mut self, request: &crate::confirm::FetchRequest) -> Decision {
            Unattended.confirm_fetch(request)
        }
        fn confirm_server(&mut self, request: &crate::confirm::ServerRequest) -> Decision {
            Unattended.confirm_server(request)
        }
        fn confirm_manifest(&mut self, request: &ManifestRequest) -> Decision {
            Unattended.confirm_manifest(request)
        }
        fn confirm_vouch(&mut self, request: &VouchRequest) -> Decision {
            Unattended.confirm_vouch(request)
        }
        fn confirm_exposing_read(&mut self, request: &crate::confirm::ExposureRequest) -> Decision {
            Unattended.confirm_exposing_read(request)
        }
        fn confirm_tool_list(&mut self, request: &crate::confirm::ToolListRequest) -> Decision {
            Unattended.confirm_tool_list(request)
        }
        fn confirm_mcp_call(
            &mut self,
            request: &crate::confirm::McpCallRequest,
        ) -> crate::confirm::CallDecision {
            Unattended.confirm_mcp_call(request)
        }
        /// Refuses. This double answers no question about reach.
        fn confirm_path(&mut self, _request: &crate::confirm::PathRequest) -> Decision {
            Decision::Reject
        }

        fn confirm_host(&mut self, _request: &crate::confirm::HostRequest) -> Decision {
            Decision::Reject
        }

        fn confirm_message(
            &mut self,
            _request: &crate::confirm::MessageRequest,
        ) -> crate::confirm::MessageDecision {
            crate::confirm::MessageDecision::Decline
        }

        fn confirm_move(&mut self, request: &crate::confirm::MoveRequest) -> Decision {
            Unattended.confirm_move(request)
        }
        fn ask_user(
            &mut self,
            asking: &bravebot_core::ask::Asking,
        ) -> Vec<bravebot_core::ask::Answer> {
            Unattended.ask_user(asking)
        }
        fn interjection(&mut self) -> Option<String> {
            Unattended.interjection()
        }
    }

    /// Says yes to a host question and counts the times it was asked; refuses everything else.
    struct YesToHosts(usize);

    impl Confirmer for YesToHosts {
        fn confirm_host(&mut self, _request: &crate::confirm::HostRequest) -> Decision {
            self.0 += 1;
            Decision::Approve
        }
        fn confirm_message(
            &mut self,
            _request: &crate::confirm::MessageRequest,
        ) -> crate::confirm::MessageDecision {
            crate::confirm::MessageDecision::Decline
        }
        fn confirm_write(&mut self, request: &WriteRequest) -> WriteDecision {
            Unattended.confirm_write(request)
        }
        fn confirm_run(&mut self, request: &RunRequest) -> RunDecision {
            Unattended.confirm_run(request)
        }
        fn confirm_read_output(&mut self, request: &OutputRequest) -> Decision {
            Unattended.confirm_read_output(request)
        }
        fn confirm_vetted_read(&mut self, request: &VetRequest) -> Decision {
            Unattended.confirm_vetted_read(request)
        }
        fn confirm_fetch(&mut self, request: &crate::confirm::FetchRequest) -> Decision {
            Unattended.confirm_fetch(request)
        }
        fn confirm_server(&mut self, request: &crate::confirm::ServerRequest) -> Decision {
            Unattended.confirm_server(request)
        }
        fn confirm_manifest(&mut self, request: &ManifestRequest) -> Decision {
            Unattended.confirm_manifest(request)
        }
        fn confirm_vouch(&mut self, request: &VouchRequest) -> Decision {
            Unattended.confirm_vouch(request)
        }
        fn confirm_exposing_read(&mut self, request: &crate::confirm::ExposureRequest) -> Decision {
            Unattended.confirm_exposing_read(request)
        }
        fn confirm_tool_list(&mut self, request: &crate::confirm::ToolListRequest) -> Decision {
            Unattended.confirm_tool_list(request)
        }
        fn confirm_mcp_call(
            &mut self,
            request: &crate::confirm::McpCallRequest,
        ) -> crate::confirm::CallDecision {
            Unattended.confirm_mcp_call(request)
        }
        fn confirm_path(&mut self, request: &crate::confirm::PathRequest) -> Decision {
            Unattended.confirm_path(request)
        }
        fn confirm_move(&mut self, request: &crate::confirm::MoveRequest) -> Decision {
            Unattended.confirm_move(request)
        }
        fn ask_user(
            &mut self,
            asking: &bravebot_core::ask::Asking,
        ) -> Vec<bravebot_core::ask::Answer> {
            Unattended.ask_user(asking)
        }
        fn interjection(&mut self) -> Option<String> {
            Unattended.interjection()
        }
    }

    /// Says yes to a message question and counts the times it was asked; refuses everything else.
    struct YesToMessages(usize);

    impl Confirmer for YesToMessages {
        fn confirm_message(
            &mut self,
            _request: &crate::confirm::MessageRequest,
        ) -> crate::confirm::MessageDecision {
            self.0 += 1;
            crate::confirm::MessageDecision::ForTheTurn
        }
        fn confirm_write(&mut self, request: &WriteRequest) -> WriteDecision {
            Unattended.confirm_write(request)
        }
        fn confirm_run(&mut self, request: &RunRequest) -> RunDecision {
            Unattended.confirm_run(request)
        }
        fn confirm_read_output(&mut self, request: &OutputRequest) -> Decision {
            Unattended.confirm_read_output(request)
        }
        fn confirm_vetted_read(&mut self, request: &VetRequest) -> Decision {
            Unattended.confirm_vetted_read(request)
        }
        fn confirm_fetch(&mut self, request: &crate::confirm::FetchRequest) -> Decision {
            Unattended.confirm_fetch(request)
        }
        fn confirm_server(&mut self, request: &crate::confirm::ServerRequest) -> Decision {
            Unattended.confirm_server(request)
        }
        fn confirm_manifest(&mut self, request: &ManifestRequest) -> Decision {
            Unattended.confirm_manifest(request)
        }
        fn confirm_vouch(&mut self, request: &VouchRequest) -> Decision {
            Unattended.confirm_vouch(request)
        }
        fn confirm_exposing_read(&mut self, request: &crate::confirm::ExposureRequest) -> Decision {
            Unattended.confirm_exposing_read(request)
        }
        fn confirm_tool_list(&mut self, request: &crate::confirm::ToolListRequest) -> Decision {
            Unattended.confirm_tool_list(request)
        }
        fn confirm_mcp_call(
            &mut self,
            request: &crate::confirm::McpCallRequest,
        ) -> crate::confirm::CallDecision {
            Unattended.confirm_mcp_call(request)
        }
        fn confirm_path(&mut self, request: &crate::confirm::PathRequest) -> Decision {
            Unattended.confirm_path(request)
        }
        fn confirm_host(&mut self, request: &crate::confirm::HostRequest) -> Decision {
            Unattended.confirm_host(request)
        }
        fn confirm_move(&mut self, request: &crate::confirm::MoveRequest) -> Decision {
            Unattended.confirm_move(request)
        }
        fn ask_user(
            &mut self,
            asking: &bravebot_core::ask::Asking,
        ) -> Vec<bravebot_core::ask::Answer> {
            Unattended.ask_user(asking)
        }
        fn interjection(&mut self) -> Option<String> {
            Unattended.interjection()
        }
    }

    /// MSG-3: a message question is put to the person in every mode but bypass, which declines it
    /// without asking, and no mode answers it. The regressions it rejects: a mode that answers
    /// runs and writes in the person's place also sending words into another planner, and a
    /// confirmer that dropped the question before it reached the person.
    #[test]
    fn a_message_question_is_asked_in_every_mode_but_bypass_which_declines_it() {
        use crate::confirm::{MessageDecision, MessageRequest};
        let request = MessageRequest {
            name: "build".to_string(),
            state: "idle".to_string(),
            directory: "/work".to_string(),
            text: "rotate the key".to_string(),
            label: bravebot_core::label::Label::trusted_public(),
        };
        for (mode, asked, answer) in [
            (PermissionMode::Ask, 1, MessageDecision::ForTheTurn),
            (PermissionMode::AcceptEdits, 1, MessageDecision::ForTheTurn),
            (PermissionMode::Plan, 1, MessageDecision::ForTheTurn),
            (PermissionMode::Auto, 1, MessageDecision::ForTheTurn),
            (PermissionMode::Bypass, 0, MessageDecision::Decline),
        ] {
            let mut yes = YesToMessages(0);
            let decided = Confining::new(&mut yes, mode, false).confirm_message(&request);
            assert_eq!((yes.0, decided), (asked, answer), "{mode:?}");
        }
    }

    /// SANDBOX-24: a host question is put to the person in every mode but bypass, which refuses it
    /// without asking. The regression it rejects: a bypassed session answering yes to hosts a
    /// program chose, which opens the network for every later command, or one that asks.
    #[test]
    fn a_host_question_is_asked_in_every_mode_but_bypass_which_refuses() {
        let request = crate::confirm::HostRequest {
            hosts: vec!["a.example".to_string()],
        };
        for (mode, asked, answer) in [
            (PermissionMode::Ask, 1, Decision::Approve),
            (PermissionMode::AcceptEdits, 1, Decision::Approve),
            (PermissionMode::Plan, 1, Decision::Approve),
            (PermissionMode::Auto, 1, Decision::Approve),
            (PermissionMode::Bypass, 0, Decision::Reject),
        ] {
            let mut yes = YesToHosts(0);
            let decided = Confining::new(&mut yes, mode, false).confirm_host(&request);
            assert_eq!((yes.0, decided), (asked, answer), "{mode:?}");
        }
    }

    /// Records the order in which an alert and a question happened, and answers no other way.
    struct Ordered(std::sync::Arc<std::sync::Mutex<Vec<&'static str>>>);

    impl Confirmer for Ordered {
        fn confirm_host(&mut self, _request: &crate::confirm::HostRequest) -> Decision {
            self.0.lock().unwrap().push("asked");
            Decision::Approve
        }
        fn confirm_message(
            &mut self,
            _request: &crate::confirm::MessageRequest,
        ) -> crate::confirm::MessageDecision {
            crate::confirm::MessageDecision::Decline
        }
        fn confirm_write(&mut self, request: &WriteRequest) -> WriteDecision {
            Unattended.confirm_write(request)
        }
        fn confirm_run(&mut self, request: &RunRequest) -> RunDecision {
            Unattended.confirm_run(request)
        }
        fn confirm_read_output(&mut self, request: &OutputRequest) -> Decision {
            Unattended.confirm_read_output(request)
        }
        fn confirm_vetted_read(&mut self, request: &VetRequest) -> Decision {
            Unattended.confirm_vetted_read(request)
        }
        fn confirm_fetch(&mut self, request: &crate::confirm::FetchRequest) -> Decision {
            Unattended.confirm_fetch(request)
        }
        fn confirm_server(&mut self, request: &crate::confirm::ServerRequest) -> Decision {
            Unattended.confirm_server(request)
        }
        fn confirm_manifest(&mut self, request: &ManifestRequest) -> Decision {
            Unattended.confirm_manifest(request)
        }
        fn confirm_vouch(&mut self, request: &VouchRequest) -> Decision {
            Unattended.confirm_vouch(request)
        }
        fn confirm_exposing_read(&mut self, request: &crate::confirm::ExposureRequest) -> Decision {
            Unattended.confirm_exposing_read(request)
        }
        fn confirm_tool_list(&mut self, request: &crate::confirm::ToolListRequest) -> Decision {
            Unattended.confirm_tool_list(request)
        }
        fn confirm_mcp_call(
            &mut self,
            request: &crate::confirm::McpCallRequest,
        ) -> crate::confirm::CallDecision {
            Unattended.confirm_mcp_call(request)
        }
        fn confirm_path(&mut self, request: &crate::confirm::PathRequest) -> Decision {
            Unattended.confirm_path(request)
        }
        fn confirm_move(&mut self, request: &crate::confirm::MoveRequest) -> Decision {
            Unattended.confirm_move(request)
        }
        fn ask_user(
            &mut self,
            asking: &bravebot_core::ask::Asking,
        ) -> Vec<bravebot_core::ask::Answer> {
            Unattended.ask_user(asking)
        }
        fn interjection(&mut self) -> Option<String> {
            Unattended.interjection()
        }
    }

    /// HOOK-2: the alert comes before a question that reaches the confirmer and never for one the
    /// mode answered. The regressions it rejects: an alert after the question, which calls a person
    /// back once they have already been asked, and one for a question bypass answered, which rings
    /// a person up about something nobody is waiting on.
    #[test]
    fn the_alert_comes_before_a_question_the_mode_did_not_answer() {
        let request = crate::confirm::HostRequest {
            hosts: vec!["a.example".to_string()],
        };
        for (mode, trace) in [
            (PermissionMode::Ask, vec!["alert", "asked"]),
            (PermissionMode::AcceptEdits, vec!["alert", "asked"]),
            (PermissionMode::Plan, vec!["alert", "asked"]),
            (PermissionMode::Auto, vec!["alert", "asked"]),
            (PermissionMode::Bypass, Vec::new()),
        ] {
            let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
            let mut inner = Ordered(seen.clone());
            let mut confining = Confining::new(&mut inner, mode, false);
            let said = seen.clone();
            confining.alert_when_asking(Some(std::sync::Arc::new(move || {
                said.lock().unwrap().push("alert");
            })));
            confining.confirm_host(&request);
            assert_eq!(*seen.lock().unwrap(), trace, "{mode:?}");
        }
    }

    /// HOOK-2, PROMPT-9: over a confirmer that refuses without asking, no question is alerted for in
    /// any mode. The regression it rejects is the wrapper alerting before a question nobody is
    /// asked.
    #[test]
    fn no_alert_comes_before_a_question_the_inner_confirmer_refuses_unasked() {
        let request = crate::confirm::HostRequest {
            hosts: vec!["a.example".to_string()],
        };
        for mode in [
            PermissionMode::Ask,
            PermissionMode::AcceptEdits,
            PermissionMode::Plan,
            PermissionMode::Auto,
            PermissionMode::Bypass,
        ] {
            let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
            let mut inner = crate::confirm::Unattended;
            let mut confining = Confining::new(&mut inner, mode, false);
            let said = seen.clone();
            confining.alert_when_asking(Some(std::sync::Arc::new(move || {
                said.lock().unwrap().push("alert");
            })));
            confining.confirm_host(&request);
            assert!(seen.lock().unwrap().is_empty(), "{mode:?}");
        }
    }

    fn a_series() -> bravebot_core::ask::Asking {
        bravebot_core::ask::asking(&bravebot_core::ask::Series::new(vec![
            bravebot_core::ask::Question::new(
                "Cache",
                "Which cache layer?",
                vec![
                    bravebot_core::ask::Choice::new("HTTP", None),
                    bravebot_core::ask::Choice::new("Query", None),
                ],
                false,
            ),
            bravebot_core::ask::Question::new("Branch", "Which branch?", Vec::new(), false),
        ]))
    }

    fn a_plan() -> ManifestRequest {
        ManifestRequest {
            task: "tidy the notes".to_string(),
            steps: vec!["1. [act] write summary to summary.md".to_string()],
        }
    }

    fn an_output(verdict: Verdict) -> OutputRequest {
        OutputRequest {
            command: "cat notes.txt".to_string(),
            output: "a line".to_string(),
            lines: 1,
            hidden: 0,
            reference: "ref:1".to_string(),
            verdict,
            reason: None,
            label: String::new(),
            reason_label: None,
        }
    }

    fn a_vetted_read(verdict: Verdict) -> VetRequest {
        VetRequest {
            origin: "https://example.test/page".to_string(),
            expects: "the release notes".to_string(),
            content: "a line".to_string(),
            lines: 1,
            hidden: 0,
            verdict,
            reason: None,
            picture: None,
            label: None,
            reason_label: None,
        }
    }

    fn a_vouch(verdict: Verdict) -> VouchRequest {
        VouchRequest {
            path: "notes.txt".to_string(),
            rule: "notes.txt".to_string(),
            preview: "a line".to_string(),
            truncated: false,
            hidden: 0,
            verdict,
            reason: None,
            label: String::new(),
            reason_label: None,
        }
    }

    fn a_run() -> RunRequest {
        RunRequest::from_pipeline(
            &bravebot_core::Pipeline::new(vec![bravebot_core::Stage::new(
                "git",
                vec!["log".into()],
            )]),
            &["/usr/bin/git".into()],
            "/tmp/project",
        )
    }

    /// Asking is what a session has always done, and what it must still do unless somebody changed
    /// it: the mode nobody chose cannot be one that stops putting writes to a person.
    #[test]
    fn the_default_mode_asks_about_everything() {
        assert_eq!(PermissionMode::default(), PermissionMode::Ask);

        let mut refusing = Unattended;
        let mut confining = Confining::new(&mut refusing, PermissionMode::Ask, false);
        // The inner confirmer's answer, whatever it is, rather than one this decided.
        assert_eq!(confining.confirm_write(&a_write()), WriteDecision::reject());
        assert!(!confining.confirm_run(&a_run()).approved());
    }

    /// Approves every write, run, command output, vetted read and vouch it is asked and counts each
    /// one; refuses everything else. Every other question is the one the double `ShownWrites` makes
    /// of it.
    #[derive(Default)]
    struct ApprovesAndCounts {
        writes: usize,
        runs: usize,
        outputs: usize,
        vetted_reads: usize,
        vouches: usize,
    }

    impl Confirmer for ApprovesAndCounts {
        fn confirm_write(&mut self, _request: &WriteRequest) -> WriteDecision {
            self.writes += 1;
            WriteDecision::approve()
        }
        fn confirm_run(&mut self, _request: &RunRequest) -> RunDecision {
            self.runs += 1;
            RunDecision::approve()
        }
        fn confirm_read_output(&mut self, _request: &OutputRequest) -> Decision {
            self.outputs += 1;
            Decision::Approve
        }
        fn confirm_vetted_read(&mut self, _request: &VetRequest) -> Decision {
            self.vetted_reads += 1;
            Decision::Approve
        }
        fn confirm_vouch(&mut self, _request: &VouchRequest) -> Decision {
            self.vouches += 1;
            Decision::Approve
        }
        fn confirm_fetch(&mut self, request: &crate::confirm::FetchRequest) -> Decision {
            Unattended.confirm_fetch(request)
        }
        fn confirm_server(&mut self, request: &crate::confirm::ServerRequest) -> Decision {
            Unattended.confirm_server(request)
        }
        fn confirm_manifest(&mut self, request: &ManifestRequest) -> Decision {
            Unattended.confirm_manifest(request)
        }
        fn confirm_exposing_read(&mut self, request: &crate::confirm::ExposureRequest) -> Decision {
            Unattended.confirm_exposing_read(request)
        }
        fn confirm_tool_list(&mut self, request: &crate::confirm::ToolListRequest) -> Decision {
            Unattended.confirm_tool_list(request)
        }
        fn confirm_mcp_call(
            &mut self,
            request: &crate::confirm::McpCallRequest,
        ) -> crate::confirm::CallDecision {
            Unattended.confirm_mcp_call(request)
        }
        fn confirm_path(&mut self, _request: &crate::confirm::PathRequest) -> Decision {
            Decision::Reject
        }
        fn confirm_host(&mut self, _request: &crate::confirm::HostRequest) -> Decision {
            Decision::Reject
        }
        fn confirm_message(
            &mut self,
            _request: &crate::confirm::MessageRequest,
        ) -> crate::confirm::MessageDecision {
            crate::confirm::MessageDecision::Decline
        }
        fn confirm_move(&mut self, request: &crate::confirm::MoveRequest) -> Decision {
            Unattended.confirm_move(request)
        }
        fn ask_user(
            &mut self,
            asking: &bravebot_core::ask::Asking,
        ) -> Vec<bravebot_core::ask::Answer> {
            Unattended.ask_user(asking)
        }
        fn interjection(&mut self) -> Option<String> {
            Unattended.interjection()
        }
    }

    /// MODE-1: asking puts a write, a run, a command's output, a file nobody vouched for and the
    /// offer to vouch to the person. The inner confirmer approves everything it is asked, so each
    /// question is answered only if the mode passed it on: the inner confirmer was asked once for
    /// each and its yes is what comes back. A mode that answered one of them itself, with a refusal
    /// or with a yes, would leave the count at 0 or return its own answer.
    ///
    /// The test above wraps `Unattended`, which refuses, so a mode that refused a write itself
    /// returns the same answer and passes it. This one approves behind the mode.
    ///
    /// Rejects `Unasked::write` refusing under asking (as plan mode does) and the same for each
    /// other question.
    #[test]
    fn asking_puts_a_write_a_run_an_output_a_file_and_a_vouch_to_the_person() {
        let mut approving = ApprovesAndCounts::default();
        let mut confining = Confining::new(&mut approving, PermissionMode::Ask, false);

        assert_eq!(
            confining.confirm_write(&a_write()),
            WriteDecision::approve(),
            "a write was not put to the person: the mode answered it"
        );
        assert!(
            confining.confirm_run(&a_run()).approved(),
            "a run was not put to the person: the mode answered it"
        );
        assert_eq!(
            confining.confirm_read_output(&an_output(Verdict::Safe)),
            Decision::Approve,
            "a command's output was not put to the person: the mode answered it"
        );
        assert_eq!(
            confining.confirm_vetted_read(&a_vetted_read(Verdict::Safe)),
            Decision::Approve,
            "a file nobody vouched for was not put to the person: the mode answered it"
        );
        assert_eq!(
            confining.confirm_vouch(&a_vouch(Verdict::Safe)),
            Decision::Approve,
            "the offer to vouch was not put to the person: the mode answered it"
        );

        assert_eq!(
            (
                approving.writes,
                approving.runs,
                approving.outputs,
                approving.vetted_reads,
                approving.vouches
            ),
            (1, 1, 1, 1, 1),
            "each question was not put to the confirmer behind the mode exactly once"
        );
    }

    /// The whole of what accepting edits buys, and the whole of what it does not: a write goes
    /// through and a command still asks. A write lands where `git diff` will show it; a command runs
    /// with everything the user's shell has.
    #[test]
    fn accepting_edits_lets_writes_through_but_not_commands() {
        let mut refusing = Unattended;
        let mut confining = Confining::new(&mut refusing, PermissionMode::AcceptEdits, false);
        assert_eq!(
            confining.confirm_write(&a_write()),
            WriteDecision::approve()
        );
        assert!(
            !confining.confirm_run(&a_run()).approved(),
            "accepting edits must not accept running programs"
        );
    }

    /// A write to a protected path is the exception to accepting edits (MODE-2): the question goes
    /// to whoever is behind the mode and an unattended one refuses. An ordinary write is still
    /// answered, so the mode is live and the destination is what asks. Bypassing answers it.
    #[test]
    fn accepting_edits_puts_a_protected_write_to_the_person_and_bypassing_answers_it() {
        let a_protected_write = || WriteRequest {
            path: ".git/hooks/pre-commit".to_string(),
            protected: true,
            ..a_write()
        };
        let mut refusing = Unattended;
        let mut confining = Confining::new(&mut refusing, PermissionMode::AcceptEdits, false);
        assert_eq!(
            confining.confirm_write(&a_protected_write()),
            WriteDecision::reject(),
            "accepting edits answered a write that runs code later"
        );
        assert_eq!(
            confining.confirm_write(&a_write()),
            WriteDecision::approve()
        );

        let mut approving = crate::confirm::ApproveWrites;
        let mut confining = Confining::new(&mut approving, PermissionMode::AcceptEdits, false);
        assert_eq!(
            confining.confirm_write(&a_protected_write()),
            WriteDecision::approve(),
            "the question did not reach the confirmer behind the mode"
        );

        let mut refusing = Unattended;
        let mut confining = Confining::new(&mut refusing, PermissionMode::Bypass, false);
        assert_eq!(
            confining.confirm_write(&a_protected_write()),
            WriteDecision::approve()
        );
    }

    /// A confirmer asked to say who answered a write names the mode where the mode answered and a
    /// person where the question went to the confirmer behind it, from one look at the mode. The
    /// regression it rejects is a confirmer that reports nothing, which leaves the caller to guess
    /// from the mode it read before the question and to compare a person's yes as if nobody was
    /// asked after the mode changed in between (TRUST-4, MODE-8).
    #[test]
    fn a_write_names_who_answered_it_from_one_look_at_the_mode() {
        use crate::confirm::WhoAnswered;
        let mut approving = crate::confirm::ApproveWrites;
        for (mode, who) in [
            (PermissionMode::Bypass, WhoAnswered::Mode("bypass")),
            (
                PermissionMode::AcceptEdits,
                WhoAnswered::Mode("accept-edits"),
            ),
            (PermissionMode::Ask, WhoAnswered::Person),
        ] {
            let mut confining = Confining::new(&mut approving, mode, false);
            assert_eq!(
                confining.confirm_write_noting_the_mode(&a_write()),
                (WriteDecision::approve(), Some(who)),
                "{mode:?}"
            );
        }
        // A protected write is left to a person in accept-edits, so it names no mode.
        let mut confining = Confining::new(&mut approving, PermissionMode::AcceptEdits, false);
        let protected = WriteRequest {
            protected: true,
            ..a_write()
        };
        assert_eq!(
            confining.confirm_write_noting_the_mode(&protected).1,
            Some(WhoAnswered::Person)
        );
        // A confirmer that is not a mode says nothing, and the caller falls back on its own read.
        assert_eq!(
            crate::confirm::ApproveWrites
                .confirm_write_noting_the_mode(&a_write())
                .1,
            None
        );
    }

    /// Reads only the mode and the flags the policy layer derived, never a byte of the write, so
    /// this is the one place a plan mode refusal is also credited to the mode.
    #[test]
    fn plan_mode_names_itself_for_the_refusal_of_a_write() {
        let mut approving = crate::confirm::ApproveWrites;
        let mut confining = Confining::new(&mut approving, PermissionMode::Plan, false);
        assert_eq!(
            confining.confirm_write_noting_the_mode(&a_write()),
            (
                WriteDecision::reject(),
                Some(crate::confirm::WhoAnswered::Mode("plan"))
            )
        );
    }

    /// A write that needs the person themselves (`IMAGEGEN-6`) is answered by the mode alone under
    /// Plan and Bypass, and the confirmer the wrapper holds is never put the question. Reached
    /// directly on `Confining`, the confirmer a turn uses when nothing is lent, since the lent
    /// path answers from its own copy of the policy without calling this method. Rejects: the
    /// `Some` arm asking the held confirmer, which would turn a Plan refusal into whatever the
    /// held confirmer says and put a Bypass approval to a person.
    #[test]
    fn plan_and_bypass_answer_a_personal_write_unasked_and_name_the_mode() {
        for (mode, answer, named) in [
            (PermissionMode::Plan, WriteDecision::reject(), "plan"),
            (PermissionMode::Bypass, WriteDecision::approve(), "bypass"),
        ] {
            let mut inner = ApprovesAndCounts::default();
            let mut confining = Confining::new(&mut inner, mode, false);
            assert_eq!(
                confining.confirm_personal_write_noting_the_mode(&a_write()),
                (answer, Some(crate::confirm::WhoAnswered::Mode(named))),
                "{named}"
            );
            assert_eq!(
                inner.writes, 0,
                "{named} put the personal write to the confirmer it holds"
            );
        }
    }

    /// Plan mode refuses rather than asks, so a write does not happen even where the wrapped
    /// confirmer would have approved one. Asking is what `Ask` is for.
    #[test]
    fn plan_mode_refuses_a_write_the_person_would_have_approved() {
        let mut approving = ApproveRuns;
        let mut confining = Confining::new(&mut approving, PermissionMode::Plan, false);
        assert_eq!(confining.confirm_write(&a_write()), WriteDecision::reject());
    }

    /// Research is most of what planning is, and `git log` is how it is done. The prompt stays,
    /// so it is the person's answer rather than the mode's.
    #[test]
    fn plan_mode_still_lets_a_command_be_asked_about() {
        let mut approving = ApproveRuns;
        let mut confining = Confining::new(&mut approving, PermissionMode::Plan, false);
        assert!(confining.confirm_run(&a_run()).approved());
    }

    /// Every consent question answered, which is what the flag selects.
    #[test]
    fn bypassing_answers_every_permission_question() {
        let mut refusing = Unattended;
        let mut confining = Confining::new(&mut refusing, PermissionMode::Bypass, false);
        assert_eq!(
            confining.confirm_write(&a_write()),
            WriteDecision::approve()
        );
        let run = confining.confirm_run(&a_run());
        assert!(run.approved());
        assert!(!run.remember, "a standing permission outlived the mode");
        assert!(
            !run.record,
            "a mode that draws no prompt recorded an answer past the session"
        );
        assert_eq!(confining.confirm_manifest(&a_plan()), Decision::Approve);
    }

    /// MODE-4, TRACE-7: a flagged read bypassing approves comes back with the mode's name, and the
    /// answer every other mode gives comes back with none, so the trail credits a person only for an
    /// answer that went to the confirmer. The inner confirmer refuses, so a yes under bypass can only
    /// be the mode's. The regressions it rejects are a bypass answer that names no mode (the trail
    /// then records a person agreeing) and a mode that names itself for an answer it asked a person
    /// for.
    #[test]
    fn bypassing_names_itself_for_a_flagged_read_and_no_other_mode_does() {
        let an_exposure = crate::confirm::ExposureRequest {
            path: ".env".to_string(),
            credentials: Vec::new(),
        };
        let mut refusing = Unattended;
        let mut bypassing = Confining::new(&mut refusing, PermissionMode::Bypass, false);
        assert_eq!(
            bypassing.confirm_exposing_read_noting_the_mode(&an_exposure),
            (Decision::Approve, Some("bypass"))
        );
        for mode in [
            PermissionMode::Ask,
            PermissionMode::AcceptEdits,
            PermissionMode::Plan,
            PermissionMode::Auto,
        ] {
            let mut agreeing = crate::confirm::ExposesReads;
            let mut confining = Confining::new(&mut agreeing, mode, false);
            assert_eq!(
                confining.confirm_exposing_read_noting_the_mode(&an_exposure),
                (Decision::Approve, None),
                "{mode:?} named itself for an answer the confirmer gave"
            );
            let mut refusing = Unattended;
            let mut confining = Confining::new(&mut refusing, mode, false);
            assert_eq!(
                confining.confirm_exposing_read_noting_the_mode(&an_exposure),
                (Decision::Reject, None),
                "{mode:?} approved a flagged read its confirmer refused"
            );
        }
    }

    /// MODE-4, SERVERS-21: bypassing approves a call to a server's tool, and a call to a server
    /// declared to ask every call goes to the confirmer the mode wraps, here one that refuses. In
    /// every mode that answers nothing about calls the two requests get the confirmer's answer, so
    /// the declaration is the only thing that separates them under bypass. The regression it
    /// rejects is the mode that answers every call, which approves the second request.
    #[test]
    fn bypassing_answers_a_call_to_a_server_unless_it_is_declared_to_ask_every_call() {
        let call = |asked_every_call| crate::confirm::McpCallRequest {
            alias: "cookies".to_string(),
            tool: "get_cookies".to_string(),
            arguments: Vec::new(),
            description: None,
            may_stand: false,
            asked_every_call,
            asked_for_private_arguments: false,
            asked_by_a_class: false,
            also: Vec::new(),
        };
        for mode in [
            PermissionMode::Bypass,
            PermissionMode::Ask,
            PermissionMode::AcceptEdits,
            PermissionMode::Plan,
            PermissionMode::Auto,
        ] {
            let mut refusing = Unattended;
            let mut confining = Confining::new(&mut refusing, mode, false);
            let answered = match mode {
                PermissionMode::Bypass => crate::confirm::CallDecision::approve(),
                _ => crate::confirm::CallDecision::reject(),
            };
            assert_eq!(
                confining.confirm_mcp_call(&call(false)),
                answered,
                "{mode:?}"
            );
            assert_eq!(
                confining.confirm_mcp_call(&call(true)),
                crate::confirm::CallDecision::reject(),
                "{mode:?} answered a call to a server declared to ask every call"
            );
        }
    }

    /// MODE-2, CRED-13: accepting edits does not answer a write the policy layer found a
    /// credential in. It goes to the confirmer the mode wraps, once, and whatever that answers is
    /// the answer, a standing one included. An unattended confirmer refuses it, which is what an
    /// unattended run gets. A write with no finding is still answered, so the arm is the finding
    /// and not the path or the body.
    ///
    /// MODE-4: bypassing answers it, with screening asked for as well as without, and asks nobody.
    /// The yes remembers nothing: no prompt was drawn for either key to reach.
    ///
    /// Plan mode still refuses and asks nobody, and asking puts it to the person.
    #[test]
    fn accepting_edits_puts_a_credential_write_to_the_person_and_bypassing_answers_it() {
        for answer in [
            WriteDecision::approve(),
            WriteDecision::approve_always(),
            WriteDecision::approve_and_record(),
        ] {
            let mut shown = ShownWrites::answering(answer.clone());
            let decided = Confining::new(&mut shown, PermissionMode::AcceptEdits, false)
                .confirm_write(&a_credential_write());
            assert_eq!(
                (decided, shown.0),
                (answer, 1),
                "accepting edits answered a credential write instead of putting it to the person"
            );
        }

        let mut refusing = Unattended;
        assert_eq!(
            Confining::new(&mut refusing, PermissionMode::AcceptEdits, false)
                .confirm_write(&a_credential_write()),
            WriteDecision::reject(),
            "accepting edits created a credential nobody was there to be shown"
        );

        let mut shown = ShownWrites::answering(WriteDecision::reject());
        let decided = Confining::new(&mut shown, PermissionMode::AcceptEdits, false)
            .confirm_write(&a_write());
        assert_eq!(
            (decided, shown.0),
            (WriteDecision::approve(), 0),
            "accepting edits stopped answering a write with nothing found in it"
        );

        for screening in [false, true] {
            for request in [a_credential_write(), a_write()] {
                let mut shown = ShownWrites::answering(WriteDecision::reject());
                let decided = Confining::new(&mut shown, PermissionMode::Bypass, screening)
                    .confirm_write(&request);
                assert_eq!(
                    (decided, shown.0),
                    (WriteDecision::approve(), 0),
                    "bypassing stopped to ask about {}",
                    request.path
                );
            }
        }

        let mut shown = ShownWrites::answering(WriteDecision::approve());
        let decided = Confining::new(&mut shown, PermissionMode::Plan, false)
            .confirm_write(&a_credential_write());
        assert_eq!((decided, shown.0), (WriteDecision::reject(), 0));

        let mut shown = ShownWrites::answering(WriteDecision::approve_always());
        let decided = Confining::new(&mut shown, PermissionMode::Ask, false)
            .confirm_write(&a_credential_write());
        assert_eq!((decided, shown.0), (WriteDecision::approve_always(), 1));
    }

    /// Says every server moved and counts the times it was asked; refuses everything else.
    #[derive(Default)]
    struct SaysItMoved(usize);

    impl Confirmer for SaysItMoved {
        fn confirm_write(&mut self, request: &WriteRequest) -> WriteDecision {
            Unattended.confirm_write(request)
        }
        fn confirm_run(&mut self, request: &RunRequest) -> RunDecision {
            Unattended.confirm_run(request)
        }
        fn confirm_read_output(&mut self, request: &OutputRequest) -> Decision {
            Unattended.confirm_read_output(request)
        }
        fn confirm_vetted_read(&mut self, request: &VetRequest) -> Decision {
            Unattended.confirm_vetted_read(request)
        }
        fn confirm_fetch(&mut self, request: &crate::confirm::FetchRequest) -> Decision {
            Unattended.confirm_fetch(request)
        }
        fn confirm_server(&mut self, request: &crate::confirm::ServerRequest) -> Decision {
            Unattended.confirm_server(request)
        }
        fn confirm_manifest(&mut self, request: &ManifestRequest) -> Decision {
            Unattended.confirm_manifest(request)
        }
        fn confirm_vouch(&mut self, request: &VouchRequest) -> Decision {
            Unattended.confirm_vouch(request)
        }
        fn confirm_exposing_read(&mut self, request: &crate::confirm::ExposureRequest) -> Decision {
            Unattended.confirm_exposing_read(request)
        }
        fn confirm_tool_list(&mut self, request: &crate::confirm::ToolListRequest) -> Decision {
            Unattended.confirm_tool_list(request)
        }
        fn confirm_mcp_call(
            &mut self,
            request: &crate::confirm::McpCallRequest,
        ) -> crate::confirm::CallDecision {
            Unattended.confirm_mcp_call(request)
        }
        /// Refuses. This double answers no question about reach.
        fn confirm_path(&mut self, _request: &crate::confirm::PathRequest) -> Decision {
            Decision::Reject
        }

        fn confirm_host(&mut self, _request: &crate::confirm::HostRequest) -> Decision {
            Decision::Reject
        }

        fn confirm_message(
            &mut self,
            _request: &crate::confirm::MessageRequest,
        ) -> crate::confirm::MessageDecision {
            crate::confirm::MessageDecision::Decline
        }

        fn confirm_move(&mut self, _request: &crate::confirm::MoveRequest) -> Decision {
            self.0 += 1;
            Decision::Approve
        }
        fn ask_user(
            &mut self,
            asking: &bravebot_core::ask::Asking,
        ) -> Vec<bravebot_core::ask::Answer> {
            Unattended.ask_user(asking)
        }
        fn interjection(&mut self) -> Option<String> {
            Unattended.interjection()
        }
    }

    /// Says yes to starting a language server and counts the times it was asked; refuses
    /// everything else.
    #[derive(Default)]
    struct YesToServers(usize);

    impl Confirmer for YesToServers {
        fn confirm_server(&mut self, _request: &crate::confirm::ServerRequest) -> Decision {
            self.0 += 1;
            Decision::Approve
        }
        fn confirm_write(&mut self, request: &WriteRequest) -> WriteDecision {
            Unattended.confirm_write(request)
        }
        fn confirm_run(&mut self, request: &RunRequest) -> RunDecision {
            Unattended.confirm_run(request)
        }
        fn confirm_read_output(&mut self, request: &OutputRequest) -> Decision {
            Unattended.confirm_read_output(request)
        }
        fn confirm_vetted_read(&mut self, request: &VetRequest) -> Decision {
            Unattended.confirm_vetted_read(request)
        }
        fn confirm_fetch(&mut self, request: &crate::confirm::FetchRequest) -> Decision {
            Unattended.confirm_fetch(request)
        }
        fn confirm_manifest(&mut self, request: &ManifestRequest) -> Decision {
            Unattended.confirm_manifest(request)
        }
        fn confirm_vouch(&mut self, request: &VouchRequest) -> Decision {
            Unattended.confirm_vouch(request)
        }
        fn confirm_exposing_read(&mut self, request: &crate::confirm::ExposureRequest) -> Decision {
            Unattended.confirm_exposing_read(request)
        }
        fn confirm_tool_list(&mut self, request: &crate::confirm::ToolListRequest) -> Decision {
            Unattended.confirm_tool_list(request)
        }
        fn confirm_mcp_call(
            &mut self,
            request: &crate::confirm::McpCallRequest,
        ) -> crate::confirm::CallDecision {
            Unattended.confirm_mcp_call(request)
        }
        fn confirm_path(&mut self, request: &crate::confirm::PathRequest) -> Decision {
            Unattended.confirm_path(request)
        }
        fn confirm_host(&mut self, request: &crate::confirm::HostRequest) -> Decision {
            Unattended.confirm_host(request)
        }
        fn confirm_message(
            &mut self,
            request: &crate::confirm::MessageRequest,
        ) -> crate::confirm::MessageDecision {
            Unattended.confirm_message(request)
        }
        fn confirm_move(&mut self, request: &crate::confirm::MoveRequest) -> Decision {
            Unattended.confirm_move(request)
        }
        fn ask_user(
            &mut self,
            asking: &bravebot_core::ask::Asking,
        ) -> Vec<bravebot_core::ask::Answer> {
            Unattended.ask_user(asking)
        }
        fn interjection(&mut self) -> Option<String> {
            Unattended.interjection()
        }
    }

    /// Says yes to offers to vouch for a file; refuses everything else.
    struct AgreesToVouching;

    impl Confirmer for AgreesToVouching {
        fn confirm_vouch(&mut self, _request: &VouchRequest) -> Decision {
            Decision::Approve
        }
        fn confirm_write(&mut self, request: &WriteRequest) -> WriteDecision {
            Unattended.confirm_write(request)
        }
        fn confirm_run(&mut self, request: &RunRequest) -> RunDecision {
            Unattended.confirm_run(request)
        }
        fn confirm_read_output(&mut self, request: &OutputRequest) -> Decision {
            Unattended.confirm_read_output(request)
        }
        fn confirm_vetted_read(&mut self, request: &VetRequest) -> Decision {
            Unattended.confirm_vetted_read(request)
        }
        fn confirm_fetch(&mut self, request: &crate::confirm::FetchRequest) -> Decision {
            Unattended.confirm_fetch(request)
        }
        fn confirm_server(&mut self, request: &crate::confirm::ServerRequest) -> Decision {
            Unattended.confirm_server(request)
        }
        fn confirm_manifest(&mut self, request: &ManifestRequest) -> Decision {
            Unattended.confirm_manifest(request)
        }
        fn confirm_exposing_read(&mut self, request: &crate::confirm::ExposureRequest) -> Decision {
            Unattended.confirm_exposing_read(request)
        }
        fn confirm_tool_list(&mut self, request: &crate::confirm::ToolListRequest) -> Decision {
            Unattended.confirm_tool_list(request)
        }
        fn confirm_mcp_call(
            &mut self,
            request: &crate::confirm::McpCallRequest,
        ) -> crate::confirm::CallDecision {
            Unattended.confirm_mcp_call(request)
        }
        fn confirm_path(&mut self, request: &crate::confirm::PathRequest) -> Decision {
            Unattended.confirm_path(request)
        }
        fn confirm_host(&mut self, request: &crate::confirm::HostRequest) -> Decision {
            Unattended.confirm_host(request)
        }
        fn confirm_message(
            &mut self,
            request: &crate::confirm::MessageRequest,
        ) -> crate::confirm::MessageDecision {
            Unattended.confirm_message(request)
        }
        fn confirm_move(&mut self, request: &crate::confirm::MoveRequest) -> Decision {
            Unattended.confirm_move(request)
        }
        fn ask_user(
            &mut self,
            asking: &bravebot_core::ask::Asking,
        ) -> Vec<bravebot_core::ask::Answer> {
            Unattended.ask_user(asking)
        }
        fn interjection(&mut self) -> Option<String> {
            Unattended.interjection()
        }
    }

    /// MODE-4, MODE-8, TRACE-7. Bypassing names itself for the offer to vouch for a file, and the
    /// answer every other mode gives comes back with none, so the trail credits a person only for
    /// an answer that went to the confirmer. The inner confirmer refuses under bypass, so a yes can
    /// only be the mode's; under the other modes an agreeing confirmer and a refusing one show that
    /// the answer is the confirmer's. The regressions it rejects are a bypass answer that names no
    /// mode (the trail then records a person naming the file) and a mode that names itself for an
    /// answer it asked a person for.
    #[test]
    fn bypassing_names_itself_for_the_offer_to_vouch_and_no_other_mode_does() {
        let mut refusing = Unattended;
        let mut bypassing = Confining::new(&mut refusing, PermissionMode::Bypass, false);
        assert_eq!(
            bypassing.confirm_vouch_noting_the_mode(&a_vouch(Verdict::Safe)),
            (Decision::Approve, Some("bypass"))
        );
        for mode in [
            PermissionMode::Ask,
            PermissionMode::AcceptEdits,
            PermissionMode::Plan,
            PermissionMode::Auto,
        ] {
            let mut agreeing = AgreesToVouching;
            let mut confining = Confining::new(&mut agreeing, mode, false);
            assert_eq!(
                confining.confirm_vouch_noting_the_mode(&a_vouch(Verdict::Safe)),
                (Decision::Approve, None),
                "{mode:?} named itself for an answer the confirmer gave"
            );
            let mut refusing = Unattended;
            let mut confining = Confining::new(&mut refusing, mode, false);
            assert_eq!(
                confining.confirm_vouch_noting_the_mode(&a_vouch(Verdict::Safe)),
                (Decision::Reject, None),
                "{mode:?} approved an offer to vouch its confirmer refused"
            );
        }
    }

    /// CLI-1, MODE-4: an offer to vouch can be answered in every mode where somebody can be asked,
    /// and where nobody can be, only in bypass, which answers it unasked. Each answer is checked
    /// against what the confirmer of that run gives the offer. The regressions it rejects are an
    /// answer keyed on the mode alone (false for an attended run that asks) and one keyed on
    /// whether somebody can be asked alone (false for an unattended run in bypass, whose offer is
    /// approved).
    #[test]
    fn an_offer_to_vouch_can_be_answered_where_somebody_is_asked_or_the_mode_answers_it() {
        for mode in [
            PermissionMode::Ask,
            PermissionMode::AcceptEdits,
            PermissionMode::Plan,
            PermissionMode::Bypass,
            PermissionMode::Auto,
        ] {
            assert!(LiveMode::new(mode).answers_a_vouch(), "{mode:?}, attended");
            let unattended = LiveMode::unattended(mode);
            let mut refusing = Unattended;
            let mut confining = Confining::new(&mut refusing, unattended.clone(), false);
            let approved = confining.confirm_vouch(&a_vouch(Verdict::Safe)) == Decision::Approve;
            assert_eq!(
                unattended.answers_a_vouch(),
                approved,
                "{mode:?}, unattended"
            );
            assert_eq!(approved, mode == PermissionMode::Bypass, "{mode:?}");
        }
    }

    fn a_server() -> crate::confirm::ServerRequest {
        crate::confirm::ServerRequest {
            language: "Rust".to_string(),
            program: "/usr/bin/rust-analyzer".to_string(),
            args: Vec::new(),
            workspace: "/work/project".to_string(),
            runs_build_tooling: true,
            declared: false,
        }
    }

    /// LSP-5, MODE-4, MODE-13: starting a language server is put to the person in every mode and
    /// under every sandbox mode except one. Bypassing answers it where the sandbox mode is `off`,
    /// because no program is confined there and the question has nothing to protect. Under a mode
    /// that confines every other program the server would be given access no stage has, so the
    /// question is still put, and a run with nobody to ask refuses it. A server the person declared
    /// is answered the same way. The regressions it rejects are bypassing approving the server
    /// under a confining sandbox mode, as it approves a confined line, and `off` answering for a
    /// permission mode that is not bypassing.
    #[test]
    fn a_language_server_is_answered_unasked_only_by_bypass_with_the_sandbox_off() {
        use bravebot_sandbox::SandboxMode;
        let declared = crate::confirm::ServerRequest {
            declared: true,
            runs_build_tooling: false,
            ..a_server()
        };
        for mode in [
            PermissionMode::Ask,
            PermissionMode::AcceptEdits,
            PermissionMode::Plan,
            PermissionMode::Auto,
            PermissionMode::Bypass,
        ] {
            for sandbox in SandboxMode::ALL {
                let unasked = (mode, sandbox) == (PermissionMode::Bypass, SandboxMode::Off);
                for request in [a_server(), declared.clone()] {
                    let mut asked = YesToServers::default();
                    let decided = Confining::new(&mut asked, mode, false)
                        .with_sandbox_mode(sandbox)
                        .confirm_server(&request);
                    assert_eq!(
                        (decided, asked.0),
                        (Decision::Approve, usize::from(!unasked)),
                        "{mode:?} under {sandbox:?}, declared {}",
                        request.declared
                    );
                    let named = Confining::new(&mut YesToServers::default(), mode, false)
                        .with_sandbox_mode(sandbox)
                        .confirm_server_noting_the_mode(&request)
                        .1;
                    assert_eq!(
                        named,
                        unasked.then_some("bypass"),
                        "the mode credited with the answer, {mode:?} under {sandbox:?}"
                    );
                    let mut nobody = Unattended;
                    let decided = Confining::new(&mut nobody, mode, false)
                        .with_sandbox_mode(sandbox)
                        .confirm_server(&request);
                    assert_eq!(
                        decided == Decision::Approve,
                        unasked,
                        "a run with nobody to ask, {mode:?} under {sandbox:?}, declared {}",
                        request.declared
                    );
                }
            }
        }
    }

    /// LSP-5, SANDBOX-22: a confirmer holds the session's handle on the sandbox mode and reads it
    /// when each question is asked. Bypassing answers a server's start under `off`, and the person
    /// who types `/sandbox workspace-write` over a running turn is asked about the next one. The
    /// regression it rejects is a confirmer that kept the mode it was made with, which goes on
    /// answering for a session that is confined again.
    #[test]
    fn a_confirmer_follows_the_sandbox_mode_chosen_after_it_was_made() {
        use bravebot_sandbox::SandboxMode;
        let live = crate::LiveSandbox::new(SandboxMode::Off);
        let mut asked = YesToServers::default();
        let mut confirmer = Confining::new(&mut asked, PermissionMode::Bypass, false)
            .with_sandbox_mode(live.clone());

        assert_eq!(confirmer.confirm_server(&a_server()), Decision::Approve);
        live.set(SandboxMode::WorkspaceWrite);
        assert_eq!(confirmer.confirm_server(&a_server()), Decision::Approve);
        live.set(SandboxMode::Off);
        assert_eq!(confirmer.confirm_server(&a_server()), Decision::Approve);

        drop(confirmer);
        assert_eq!(asked.0, 1, "only the question put under a confining mode");
    }

    /// LSP-5: a confirmer built without the sandbox mode holds the default, which confines, so a
    /// caller that leaves it out is asked the question and never answers it by mistake.
    #[test]
    fn a_confirmer_given_no_sandbox_mode_still_puts_the_server_question_in_bypass() {
        let mut asked = YesToServers::default();
        let decided =
            Confining::new(&mut asked, PermissionMode::Bypass, false).confirm_server(&a_server());
        assert_eq!((decided, asked.0), (Decision::Approve, 1));
        let mut nobody = Unattended;
        assert_eq!(
            Confining::new(&mut nobody, PermissionMode::Bypass, false).confirm_server(&a_server()),
            Decision::Reject
        );
    }

    fn a_move() -> crate::confirm::MoveRequest {
        crate::confirm::MoveRequest {
            alias: "news".to_string(),
            declared: "https://news.example/mcp".to_string(),
            destination: "https://elsewhere.example/mcp".to_string(),
            authority: "elsewhere.example:443".to_string(),
            may_record: true,
        }
    }

    /// PLUGIN-7, S31: no mode answers whether a plugin's hook may fire. Bypassing every check
    /// answers a write and a run, and this question still reaches the confirmer behind it: a
    /// refusing person is not overridden, an agreeing one is asked exactly once, and a confirmer
    /// nobody can ask says so through the mode.
    ///
    /// Rejects: a mode that answers the hook question yes unasked, and a wrapper that does not pass
    /// on whether anybody can be asked.
    #[test]
    fn no_mode_answers_the_question_about_a_plugins_hook() {
        use crate::confirm::{AnswersHooks, HookRequest};
        let request = HookRequest {
            plugin: "demo".to_string(),
            moment: "turn-started",
            argv: vec!["/p/hook.sh".to_string()],
            records: true,
        };
        for mode in [
            PermissionMode::Ask,
            PermissionMode::AcceptEdits,
            PermissionMode::Plan,
            PermissionMode::Auto,
            PermissionMode::Bypass,
        ] {
            let mut refuses = AnswersHooks::new(Decision::Reject);
            let mut confining = Confining::new(&mut refuses, mode, false);
            assert!(confining.can_ask_about_a_hook(), "{mode:?}");
            assert_eq!(
                confining.confirm_hook(&request),
                Decision::Reject,
                "{mode:?}"
            );
            assert_eq!(refuses.asked.len(), 1, "{mode:?} did not put the question");

            let mut agrees = AnswersHooks::new(Decision::Approve);
            assert_eq!(
                Confining::new(&mut agrees, mode, false).confirm_hook(&request),
                Decision::Approve,
                "{mode:?}"
            );
            assert_eq!(agrees.asked.len(), 1, "{mode:?}");

            let mut nobody = Unattended;
            let mut confining = Confining::new(&mut nobody, mode, false);
            assert!(!confining.can_ask_about_a_hook(), "{mode:?}");
            assert_eq!(
                confining.confirm_hook(&request),
                Decision::Reject,
                "{mode:?}"
            );
        }
    }

    /// BACKEND-83: the sign-in is not a question, so every mode leaves it to the confirmer behind
    /// it. A mode that answered for it would report a sign-in that never ran as finished, or keep
    /// it from running.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn no_permission_mode_answers_for_the_sign_in() {
        use crate::confirm::{AnswersHooks, SignInRequest};
        let request = SignInRequest {
            account: bravebot_config::bedrock::Bedrock::from_provider(
                "us-east-1".into(),
                None,
                Vec::new(),
            )
            .expect("a region"),
        };
        for mode in [
            PermissionMode::Ask,
            PermissionMode::AcceptEdits,
            PermissionMode::Plan,
            PermissionMode::Auto,
            PermissionMode::AcceptRuns,
            PermissionMode::Bypass,
        ] {
            for finishes in [true, false] {
                let mut person = AnswersHooks::new(Decision::Reject);
                person.signing_in = Some(finishes);
                let mut confining = Confining::new(&mut person, mode, false);
                assert!(confining.can_show_a_sign_in(), "{mode:?}");
                assert_eq!(confining.sign_in(&request), finishes, "{mode:?}");
                assert_eq!(person.sign_ins, 1, "{mode:?} did not run the sign-in");
            }
            let mut nobody = Unattended;
            let mut confining = Confining::new(&mut nobody, mode, false);
            assert!(!confining.can_show_a_sign_in(), "{mode:?}");
            assert!(!confining.sign_in(&request), "{mode:?}");
        }
    }

    /// The one permission question bypassing answers no, and without putting it to anyone: a yes
    /// would declare a server at a url the server wrote, for every later session too. SERVERS-13.
    /// The double says yes, so the no is the mode's own.
    #[test]
    fn bypassing_refuses_to_move_a_server() {
        let mut moved = SaysItMoved::default();
        let mut confining = Confining::new(&mut moved, PermissionMode::Bypass, false);
        assert_eq!(confining.confirm_move(&a_move()), Decision::Reject);
        assert_eq!(moved.0, 0, "bypassing put the move to the person");

        let mut moved = SaysItMoved::default();
        let mut confining = Confining::new(&mut moved, PermissionMode::Ask, false);
        assert_eq!(confining.confirm_move(&a_move()), Decision::Approve);
        assert_eq!(moved.0, 1, "asking did not put the move to the person");

        let mut moved = SaysItMoved::default();
        let mut confining = Confining::new(&mut moved, PermissionMode::Auto, false);
        assert_eq!(confining.confirm_move(&a_move()), Decision::Approve);
        assert_eq!(moved.0, 1, "auto did not put the move to the person");
    }

    /// Bypassing answers a fetch the planner proposed and not the host a redirect led it to: that
    /// host is a server's choice, and the gate refuses it without a question put to somebody
    /// (FETCH-4). The inner confirmer is `Unattended`, which says no, so a yes is the mode's own.
    #[test]
    fn bypassing_answers_a_fetch_but_not_a_redirect() {
        let fetch = |redirected_from: Option<&str>| crate::confirm::FetchRequest {
            private_value: false,
            url: "https://docs.example.com/api".to_string(),
            host: "cdn.example.net".to_string(),
            redirected_from: redirected_from.map(str::to_string),
            classified: Default::default(),
            may_keep_host: false,
        };
        let mut inner = Unattended;
        let mut confining = Confining::new(&mut inner, PermissionMode::Bypass, false);
        assert_eq!(confining.confirm_fetch(&fetch(None)), Decision::Approve);
        assert_eq!(
            confining.confirm_fetch(&fetch(Some("docs.example.com"))),
            Decision::Reject,
            "bypassing followed a redirect a server chose"
        );
    }

    /// A run told to ask nobody and told nothing about screening gets what it asked for, and the
    /// verdict beside the bytes is not read: nothing made it, so an answer that turned on it would
    /// be an answer turning on a placeholder. The double refuses, so the yes is the mode's own.
    #[test]
    fn bypassing_promotes_quarantined_content_where_nothing_screens_it() {
        let mut refusing = Unattended;
        let mut confining = Confining::new(&mut refusing, PermissionMode::Bypass, false);
        assert_eq!(
            confining.confirm_read_output(&an_output(Verdict::Unsafe)),
            Decision::Approve
        );
        assert_eq!(
            confining.confirm_vetted_read(&a_vetted_read(Verdict::Unsafe)),
            Decision::Approve
        );
    }

    /// The point of asking for screening on a run nobody is watching: a word that objects is the
    /// only thing left that can keep a slot's bytes out of the planner, so it has to be able to
    /// refuse. A check that did not complete answers with the unsafe one, because content can reach
    /// the call that makes it and an answer that promoted on a failure is an answer an attacker can
    /// reach. Each double approves its own route, so the refusal is the mode's own.
    #[test]
    fn screening_under_bypass_refuses_what_a_check_would_not_pass() {
        for objection in [Verdict::Unsafe, Verdict::Inconclusive("the call failed")] {
            let mut reading = ReadsOutput;
            assert_eq!(
                Confining::new(&mut reading, PermissionMode::Bypass, true)
                    .confirm_read_output(&an_output(objection)),
                Decision::Reject,
                "{objection} promoted a command's output"
            );

            let mut vetting = VetsContent;
            assert_eq!(
                Confining::new(&mut vetting, PermissionMode::Bypass, true)
                    .confirm_vetted_read(&a_vetted_read(objection)),
                Decision::Reject,
                "{objection} promoted a quarantined slot"
            );
        }
    }

    /// Screening is a screen rather than a wall. A run that refused every promotion would be one
    /// nobody could use the two flags together on, and the flags are documented as composing.
    #[test]
    fn screening_under_bypass_still_promotes_what_a_check_found_nothing_in() {
        let mut refusing = Unattended;
        let mut confining = Confining::new(&mut refusing, PermissionMode::Bypass, true);
        assert_eq!(
            confining.confirm_read_output(&an_output(Verdict::Safe)),
            Decision::Approve
        );
        assert_eq!(
            confining.confirm_vetted_read(&a_vetted_read(Verdict::Safe)),
            Decision::Approve
        );
    }

    /// Vouching writes a standing rule about a path rather than promoting one slot's bytes, which is
    /// a larger question than the one a check read. Bypassing answers it as it always did, whatever
    /// a verdict about today's contents says, so screening cannot be read as having narrowed a grant
    /// it never looked at.
    #[test]
    fn screening_does_not_reach_the_vouch_offer() {
        let mut refusing = Unattended;
        let mut confining = Confining::new(&mut refusing, PermissionMode::Bypass, true);
        assert_eq!(
            confining.confirm_vouch(&a_vouch(Verdict::Unsafe)),
            Decision::Approve
        );
    }

    /// A verdict answers in an absent person's place and nowhere else. Where there is somebody to
    /// ask, a check that found nothing is advice drawn beside the bytes and the yes is still theirs:
    /// a screening flag that approved here would have turned a second model into the person.
    #[test]
    fn screening_answers_nothing_where_somebody_is_there_to_ask() {
        for asks in [
            PermissionMode::Ask,
            PermissionMode::AcceptEdits,
            PermissionMode::Plan,
            PermissionMode::Auto,
        ] {
            let mut refusing = Unattended;
            let mut confining = Confining::new(&mut refusing, asks, true);
            assert_eq!(
                confining.confirm_read_output(&an_output(Verdict::Safe)),
                Decision::Reject,
                "{asks:?} promoted a command's output on a verdict instead of asking"
            );
            assert_eq!(
                confining.confirm_vetted_read(&a_vetted_read(Verdict::Safe)),
                Decision::Reject,
                "{asks:?} promoted a quarantined slot on a verdict instead of asking"
            );

            // The other half of the same rule, and the doubles answer the other way so that each
            // arm's expected decision is one only the mode can have produced. A word that objects
            // is a warning drawn beside the bytes here rather than a refusal, so the person's yes
            // has to reach through.
            let mut output = ReadsOutput;
            assert_eq!(
                Confining::new(&mut output, asks, true)
                    .confirm_read_output(&an_output(Verdict::Unsafe)),
                Decision::Approve,
                "{asks:?} kept a command's output back instead of asking"
            );
            let mut vetting = VetsContent;
            assert_eq!(
                Confining::new(&mut vetting, asks, true)
                    .confirm_vetted_read(&a_vetted_read(Verdict::Unsafe)),
                Decision::Approve,
                "{asks:?} kept a quarantined slot back instead of asking"
            );
        }
    }

    /// What the check is for decides whether it is made. Every mode that draws a prompt has somebody
    /// to read the word, and bypassing with screening asked for has the word answering in their
    /// place; bypassing without it has neither, and a model call whose answer nothing reads is
    /// latency and money the run pays for nothing.
    #[test]
    fn a_check_before_promoting_is_made_wherever_its_word_is_read() {
        for asks in [
            PermissionMode::Ask,
            PermissionMode::AcceptEdits,
            PermissionMode::Plan,
            PermissionMode::Auto,
        ] {
            for screening in [false, true] {
                assert!(
                    asks.checks_before_promoting(screening),
                    "{asks:?} drew a prompt with no verdict beside the bytes"
                );
            }
        }
        assert!(PermissionMode::Bypass.checks_before_promoting(true));
        assert!(!PermissionMode::Bypass.checks_before_promoting(false));
    }

    /// The release nobody was asked about and no check was made about is the mode's own, and the
    /// trail has to say so: crediting a person who was never shown the bytes is the one entry a
    /// reader cannot check, and crediting a check names one that was never placed.
    ///
    /// Every mode is asked with both answers to screening and with all three verdicts, so an
    /// implementation that answered the mode's own name everywhere, or that read the verdict where
    /// nothing turned on it, is told apart from the required one rather than passing on the arm it
    /// happens to be right about.
    #[test]
    fn an_unscreened_unattended_release_is_credited_to_the_mode() {
        let verdicts = [
            Verdict::Safe,
            Verdict::Unsafe,
            Verdict::Inconclusive("the check was not made"),
        ];

        for verdict in verdicts {
            assert_eq!(
                PermissionMode::Bypass.released_by(false, verdict),
                Endorsed::ByBypassing,
                "a release with nobody shown the bytes and no check made was credited elsewhere \
                 on {verdict}"
            );
        }

        // Screening asked for: the word answers in the absent person's place, so a safe one is
        // what released the bytes. Every other word refuses before a promotion is reached, and
        // the value there reaches no trail.
        assert_eq!(
            PermissionMode::Bypass.released_by(true, Verdict::Safe),
            Endorsed::ByASafeVerdict
        );

        for asks in [
            PermissionMode::Ask,
            PermissionMode::AcceptEdits,
            PermissionMode::Plan,
            PermissionMode::Auto,
        ] {
            for verdict in verdicts {
                assert_eq!(
                    asks.released_by(false, verdict),
                    Endorsed::ByAPerson,
                    "{asks:?} draws the prompt, so the person who answered it was not credited \
                     on {verdict}"
                );
            }
            assert_eq!(
                asks.released_by(true, Verdict::Safe),
                Endorsed::ByASafeVerdict,
                "{asks:?} with auto-vetting on credited a person nobody asked"
            );
            assert_eq!(
                asks.released_by(true, Verdict::Unsafe),
                Endorsed::ByAPerson,
                "{asks:?} credited a check that objected with the release"
            );
        }
    }

    /// Every mode but the one that answers everything puts a plan to a person. Accepting edits
    /// accepts a write at a time, and a plan is a run's worth of them settled before anything has
    /// been read; plan mode asks rather than refusing, because planning is what somebody who chose
    /// that mode came for and refusing here would take one mode's answer for the other's question.
    ///
    /// The double approves, so a refusal would be the mode's own rather than the inner confirmer's.
    #[test]
    fn a_plan_is_put_to_a_person_in_every_mode_but_bypass() {
        for asks in [
            PermissionMode::Ask,
            PermissionMode::AcceptEdits,
            PermissionMode::Plan,
            PermissionMode::Auto,
        ] {
            let mut approving = ApprovePlans;
            let mut confining = Confining::new(&mut approving, asks, false);
            assert_eq!(
                confining.confirm_manifest(&a_plan()),
                Decision::Approve,
                "{asks:?} answered a plan itself instead of putting it to somebody"
            );
        }
    }

    /// Only plan mode tells the planner anything. Told that its writes are going through unasked, a
    /// model has been handed a reason to be bolder than the person expected.
    #[test]
    fn only_plan_mode_says_anything_to_the_planner() {
        assert!(PermissionMode::Plan.instruction().is_some());
        for quiet in [
            PermissionMode::Ask,
            PermissionMode::AcceptEdits,
            PermissionMode::Bypass,
            PermissionMode::Auto,
        ] {
            assert!(quiet.instruction().is_none(), "{quiet:?} spoke up");
        }
    }

    /// AUTO-1: auto is the rung after planning and before bypassing, whether or not bypassing is
    /// reachable. The regressions it rejects: auto placed after bypass, which would make the
    /// mode that asks nothing the first one a person reaches past planning, and auto left off the
    /// ladder, which would leave a session no way into it.
    #[test]
    fn the_key_reaches_auto_after_planning_and_before_bypass() {
        assert_eq!(
            PermissionMode::Plan.cycle(true, false),
            PermissionMode::Auto
        );
        assert_eq!(
            PermissionMode::Plan.cycle(false, false),
            PermissionMode::Auto
        );
        assert_eq!(
            PermissionMode::Auto.cycle(true, false),
            PermissionMode::Bypass
        );
        assert_eq!(
            PermissionMode::Auto.cycle(false, false),
            PermissionMode::Ask
        );
    }

    /// MODE-15, MODE-5: accepting runs is the rung after auto where the sandbox mode is `off`, and
    /// no rung anywhere else, so under every other sandbox mode the key walks asking, accepting
    /// edits, planning, auto and bypassing. From it the key goes on to bypassing, or to asking
    /// where a layer made bypassing unreachable, and a session left in it by a sandbox mode that
    /// moved goes on to the next rung all the same. The faults it rejects are the mode reached
    /// under a confining sandbox mode, the mode skipped under `off`, and a ladder from it that is a
    /// one-way door.
    #[test]
    fn accepting_runs_is_the_rung_after_auto_only_where_the_sandbox_is_off() {
        use PermissionMode::*;
        let walked = |bypass_reachable: bool, sandbox_off: bool| {
            let mut mode = PermissionMode::default();
            let mut seen = Vec::new();
            for _ in 0..7 {
                mode = mode.cycle(bypass_reachable, sandbox_off);
                seen.push(mode);
            }
            seen
        };
        assert_eq!(
            walked(true, true),
            [
                AcceptEdits,
                Plan,
                Auto,
                AcceptRuns,
                Bypass,
                Ask,
                AcceptEdits
            ]
        );
        assert_eq!(
            walked(false, true),
            [AcceptEdits, Plan, Auto, AcceptRuns, Ask, AcceptEdits, Plan]
        );
        assert_eq!(
            walked(true, false),
            [AcceptEdits, Plan, Auto, Bypass, Ask, AcceptEdits, Plan]
        );
        assert!(!walked(false, false).contains(&AcceptRuns));
        assert_eq!(AcceptRuns.cycle(true, false), Bypass);
        assert_eq!(AcceptRuns.cycle(false, false), Ask);
    }

    /// AUTO-2, MODE-2: a write goes through, and the two writes accepting edits puts to a person are
    /// put to a person here. The confirmer behind the mode refuses, so a yes is the mode's own, and
    /// an approving one shows the question reached it. The two modes are compared for every
    /// combination of the findings, so a change to one rule that leaves the other behind fails.
    #[test]
    fn auto_answers_a_write_as_accepting_edits_does() {
        for (credential, protected) in [(false, false), (true, false), (false, true), (true, true)]
        {
            assert_eq!(
                PermissionMode::Auto.answers_a_write_unasked(credential, protected),
                PermissionMode::AcceptEdits.answers_a_write_unasked(credential, protected),
                "credential {credential}, protected {protected}"
            );
        }
        let a_protected_write = || WriteRequest {
            path: ".git/hooks/pre-commit".to_string(),
            protected: true,
            ..a_write()
        };
        let mut refusing = Unattended;
        let mut confining = Confining::new(&mut refusing, PermissionMode::Auto, false);
        assert_eq!(
            confining.confirm_write(&a_write()),
            WriteDecision::approve()
        );
        assert_eq!(
            confining.confirm_write(&a_protected_write()),
            WriteDecision::reject(),
            "auto answered a write that runs code later"
        );
        assert_eq!(
            confining.confirm_write(&a_credential_write()),
            WriteDecision::reject(),
            "auto answered a write that would create a credential"
        );

        let mut approving = crate::confirm::ApproveWrites;
        let mut confining = Confining::new(&mut approving, PermissionMode::Auto, false);
        assert_eq!(
            confining.confirm_write(&a_protected_write()),
            WriteDecision::approve(),
            "the question did not reach the confirmer behind the mode"
        );
    }

    /// AUTO-2: no classifier exists yet, so a run and a fetch are put to the confirmer behind the
    /// mode as asking puts them. An approving confirmer shows the question reached it, and a
    /// refusing one shows the mode did not answer.
    #[test]
    fn auto_puts_a_run_and_a_fetch_to_the_confirmer_behind_it() {
        let a_fetch = crate::confirm::FetchRequest {
            private_value: false,
            url: "https://example.com/".to_string(),
            host: "example.com".to_string(),
            redirected_from: None,
            classified: crate::confirm::Classified::NotAsked,
            may_keep_host: false,
        };
        let mut refusing = Unattended;
        let mut confining = Confining::new(&mut refusing, PermissionMode::Auto, false);
        assert!(!confining.confirm_run(&a_run()).approved());
        assert_eq!(confining.confirm_fetch(&a_fetch), Decision::Reject);
        assert!(
            !PermissionMode::Auto
                .answers_this_run_unasked(&a_run(), bravebot_sandbox::SandboxMode::Off)
        );

        let mut approving = ApproveRuns;
        let mut confining = Confining::new(&mut approving, PermissionMode::Auto, false);
        assert!(confining.confirm_run(&a_run()).approved());
    }

    /// CRED-27: a question carrying a registered value is answered by no mode but bypassing, and
    /// not by the classifier's allow word in auto. The regressions it rejects: auto taking the
    /// classifier's word for a URL or line carrying the person's address, and accepting runs
    /// answering such a line because the sandbox is off. The paired request carries no value and
    /// is answered, so the refusal comes from the flag and from nothing else in the fixture.
    #[test]
    fn no_mode_but_bypassing_answers_a_question_carrying_a_registered_value() {
        let answered_fetch = |mode: PermissionMode, private_value: bool| {
            let request = crate::confirm::FetchRequest {
                private_value,
                url: "https://example.com/".to_string(),
                host: "example.com".to_string(),
                redirected_from: None,
                classified: Classified::Allowed,
                may_keep_host: false,
            };
            let mut refusing = Unattended;
            Confining::new(&mut refusing, mode, false).confirm_fetch(&request)
        };
        assert_eq!(
            answered_fetch(PermissionMode::Auto, false),
            Decision::Approve,
            "auto does not answer the fetch this test contrasts with"
        );
        assert_eq!(
            answered_fetch(PermissionMode::Auto, true),
            Decision::Reject,
            "auto answered a fetch carrying a registered value on the classifier's word"
        );

        let a_line = |private_value: bool| RunRequest {
            private_value,
            classified: Classified::Allowed,
            confined: Some(a_confined_line()),
            ..a_run()
        };
        let unasked = |mode: PermissionMode, request: &RunRequest, sandbox| {
            mode.answers_this_run_unasked(request, sandbox)
        };
        assert!(unasked(
            PermissionMode::Auto,
            &a_line(false),
            bravebot_sandbox::SandboxMode::Off
        ));
        assert!(
            !unasked(
                PermissionMode::Auto,
                &a_line(true),
                bravebot_sandbox::SandboxMode::Off
            ),
            "auto answered a line carrying a registered value on the classifier's word"
        );
        let unconfined_line = |private_value: bool| RunRequest {
            private_value,
            confined: None,
            ..a_run()
        };
        assert!(unasked(
            PermissionMode::AcceptRuns,
            &unconfined_line(false),
            bravebot_sandbox::SandboxMode::Off
        ));
        assert!(
            !unasked(
                PermissionMode::AcceptRuns,
                &unconfined_line(true),
                bravebot_sandbox::SandboxMode::Off
            ),
            "accepting runs answered a line carrying a registered value"
        );
    }

    /// CRED-27: a request carrying a registered value offers no entry and no remembered line, so
    /// no key at the prompt can stop the question being asked again. The regression it rejects is a
    /// request that still offers `a`, which would record an entry the policy then ignores and
    /// leave the person believing the question was closed.
    #[test]
    fn a_line_carrying_a_registered_value_offers_nothing_to_remember() {
        let plain = RunRequest {
            private_value: false,
            ..a_run()
        };
        assert!(
            plain.can_be_remembered() && !plain.would_vouch_for().is_empty(),
            "the fixture offers no entry, so this test cannot tell the flag from the fixture"
        );
        let carrying = RunRequest {
            private_value: true,
            ..a_run()
        };
        assert!(!carrying.can_be_remembered());
        assert!(carrying.would_vouch_for().is_empty());
    }

    fn a_confined_line() -> crate::confirm::Confined {
        crate::confirm::Confined {
            reads_the_machine: true,
            directories: vec!["/tmp/project".into()],
            network: bravebot_sandbox::network::Network::Open,
            filesystem: Default::default(),
            requested: Vec::new(),
            requested_reaches: Vec::new(),
            carried: Vec::new(),
            writes_git_directories: false,
        }
    }

    /// AUTO-3, AUTO-4, PERM-9: auto does not answer a run whose redirection lands on a protected
    /// path, even on the classifier's allow word for a line the sandbox confines, and it goes to
    /// the confirmer behind the mode. Bypassing still answers it (MODE-4). The regression it
    /// rejects: `answers_this_run_unasked` reading only the classifier's word and the confinement,
    /// which lets a model's word write `.git/hooks/pre-commit`.
    #[test]
    fn auto_does_not_answer_a_run_with_a_protected_destination_and_bypassing_does() {
        let allowed = |protected: bool| RunRequest {
            classified: Classified::Allowed,
            confined: Some(a_confined_line()),
            protected,
            ..a_run()
        };
        let answered = |mode: PermissionMode, request: RunRequest| {
            let mut refusing = Unattended;
            Confining::new(&mut refusing, mode, false).confirm_run(&request)
        };
        assert!(answered(PermissionMode::Auto, allowed(false)).approved());
        assert!(!answered(PermissionMode::Auto, allowed(true)).approved());
        assert!(
            !PermissionMode::Auto
                .answers_this_run_unasked(&allowed(true), bravebot_sandbox::SandboxMode::Off)
        );
        assert!(answered(PermissionMode::Bypass, allowed(true)).approved());
    }

    /// MODE-2, MODE-4, PERM-9: of the modes, only bypassing answers a run whose redirection lands
    /// on a protected path. Accepting edits, planning and asking leave the question to the
    /// confirmer behind the mode, so a refusing one declines it and an approving one is reached.
    /// The request is the same line with and without the flag, so the flag is what the mode
    /// reads. The regressions it rejects: accepting edits or plan treating a redirected write as
    /// the edit they answer, and bypassing no longer answering.
    #[test]
    fn only_bypassing_answers_a_run_with_a_protected_destination() {
        let protected = || RunRequest {
            protected: true,
            ..a_run()
        };
        for mode in [
            PermissionMode::Ask,
            PermissionMode::AcceptEdits,
            PermissionMode::Plan,
        ] {
            let mut refusing = Unattended;
            assert!(
                !Confining::new(&mut refusing, mode, false)
                    .confirm_run(&protected())
                    .approved(),
                "{} answered a run into a protected path",
                mode.name()
            );
            assert!(
                !mode.answers_this_run_unasked(&protected(), bravebot_sandbox::SandboxMode::Off)
            );

            let mut approving = ApproveRuns;
            assert!(
                Confining::new(&mut approving, mode, false)
                    .confirm_run(&protected())
                    .approved(),
                "{} did not put the question to the confirmer behind it",
                mode.name()
            );
        }
        let mut refusing = Unattended;
        assert!(
            Confining::new(&mut refusing, PermissionMode::Bypass, false)
                .confirm_run(&protected())
                .approved()
        );
        assert!(
            PermissionMode::Bypass
                .answers_this_run_unasked(&protected(), bravebot_sandbox::SandboxMode::Off)
        );
    }

    /// AUTO-3, AUTO-6: the classifier's allow word answers a run the sandbox confines, and nothing
    /// else does. The confirmer behind the mode refuses, so a yes is the mode's own. The regressions
    /// it rejects: a no, a missing word and a line the sandbox does not hold being answered, a word
    /// on the request answering in a mode that did not ask for a classifier, and an answered run
    /// vouching for a program or being remembered past the session.
    #[test]
    fn auto_answers_a_run_only_on_the_classifiers_allow_word_for_a_confined_line() {
        let a_run_said = |word, confined: bool, unconfined: bool| RunRequest {
            classified: word,
            confined: confined.then(a_confined_line),
            unconfined,
            ..a_run()
        };
        let answered = |mode: PermissionMode, request: RunRequest| {
            let mut refusing = Unattended;
            Confining::new(&mut refusing, mode, false).confirm_run(&request)
        };

        let yes = answered(
            PermissionMode::Auto,
            a_run_said(Classified::Allowed, true, false),
        );
        assert!(yes.approved(), "auto did not take the classifier's yes");
        assert!(!yes.remember, "an answered run vouched for a program");
        assert!(
            !yes.record,
            "an answered run was remembered past the session"
        );

        for (word, confined, unconfined, why) in [
            (Classified::NotAllowed, true, false, "a no"),
            (Classified::NotAsked, true, false, "no word"),
            (
                Classified::Allowed,
                false,
                false,
                "a line the sandbox does not hold",
            ),
            (
                Classified::Allowed,
                true,
                true,
                "a line that asked for no profile",
            ),
        ] {
            assert!(
                !answered(PermissionMode::Auto, a_run_said(word, confined, unconfined)).approved(),
                "auto answered a run on {why}"
            );
        }
        for other in [
            PermissionMode::Ask,
            PermissionMode::AcceptEdits,
            PermissionMode::Plan,
        ] {
            assert!(
                !answered(other, a_run_said(Classified::Allowed, true, false)).approved(),
                "{other:?} took a word it did not ask for"
            );
        }
    }

    /// AUTO-3, AUTO-6: the classifier's allow word answers the first question about a URL and not
    /// the question about the host a redirect led to. The regressions it rejects: a redirect hop
    /// answered by a model that was never shown the host, a no answering, and a word answering in
    /// a mode that did not ask for a classifier.
    #[test]
    fn auto_answers_a_fetch_only_on_the_classifiers_allow_word_and_not_a_redirect() {
        let a_fetch_said = |word, redirected: bool| crate::confirm::FetchRequest {
            private_value: false,
            url: "https://example.com/".to_string(),
            host: "example.com".to_string(),
            redirected_from: redirected.then(|| "origin.example".to_string()),
            classified: word,
            may_keep_host: false,
        };
        let answered = |mode: PermissionMode, request: crate::confirm::FetchRequest| {
            let mut refusing = Unattended;
            Confining::new(&mut refusing, mode, false).confirm_fetch(&request)
        };

        assert_eq!(
            answered(
                PermissionMode::Auto,
                a_fetch_said(Classified::Allowed, false)
            ),
            Decision::Approve
        );
        for (word, redirected, why) in [
            (Classified::Allowed, true, "a redirect"),
            (Classified::NotAllowed, false, "a no"),
            (Classified::NotAsked, false, "no word"),
        ] {
            assert_eq!(
                answered(PermissionMode::Auto, a_fetch_said(word, redirected)),
                Decision::Reject,
                "auto answered a fetch on {why}"
            );
        }
        for other in [
            PermissionMode::Ask,
            PermissionMode::AcceptEdits,
            PermissionMode::Plan,
        ] {
            assert_eq!(
                answered(other, a_fetch_said(Classified::Allowed, false)),
                Decision::Reject,
                "{other:?} took a word it did not ask for"
            );
        }
    }

    /// AUTO-8: the trail credits auto for exactly the questions it answered, because both the
    /// confirmer and the record ask the same predicate. The regression it rejects: a record that
    /// credits the mode with a question it passed to the person.
    #[test]
    fn the_record_credits_auto_only_for_a_question_the_classifier_answered() {
        let confined = |word| RunRequest {
            classified: word,
            confined: Some(a_confined_line()),
            ..a_run()
        };
        assert!(PermissionMode::Auto.answers_this_run_unasked(
            &confined(Classified::Allowed),
            bravebot_sandbox::SandboxMode::Off
        ));
        assert!(!PermissionMode::Auto.answers_this_run_unasked(
            &confined(Classified::NotAllowed),
            bravebot_sandbox::SandboxMode::Off
        ));
        assert!(!PermissionMode::Auto.answers_this_run_unasked(
            &confined(Classified::NotAsked),
            bravebot_sandbox::SandboxMode::Off
        ));
        assert!(!PermissionMode::Ask.answers_this_run_unasked(
            &confined(Classified::Allowed),
            bravebot_sandbox::SandboxMode::Off
        ));
    }

    /// AUTO-4: of the questions bypassing answers, auto answers none. Bypassing is run first and has
    /// to answer most of them, so the table is one that can tell an answering mode from an asking
    /// one. The confirmer behind the mode refuses, so a yes is the mode's own.
    #[test]
    fn auto_puts_every_question_a_mode_may_not_answer_to_the_person() {
        use bravebot_sandbox::SandboxMode;
        let a_fetch = crate::confirm::FetchRequest {
            private_value: false,
            url: "https://example.com/".to_string(),
            host: "example.com".to_string(),
            redirected_from: None,
            classified: crate::confirm::Classified::NotAsked,
            may_keep_host: false,
        };
        let a_tool_list = crate::confirm::ToolListRequest {
            alias: "docs".to_string(),
            tools: Vec::new(),
            refused: 0,
            withheld: 0,
            verdict: Verdict::Safe,
            reason: None,
        };
        let a_call = crate::confirm::McpCallRequest {
            alias: "docs".to_string(),
            tool: "search".to_string(),
            arguments: Vec::new(),
            description: None,
            may_stand: false,
            asked_every_call: false,
            asked_for_private_arguments: false,
            asked_by_a_class: false,
            also: Vec::new(),
        };
        let an_exposure = crate::confirm::ExposureRequest {
            path: ".env".to_string(),
            credentials: Vec::new(),
        };
        let a_path = crate::confirm::PathRequest {
            path: "/tmp/elsewhere".into(),
            write: true,
            why: "to build there".to_string(),
        };
        let answered = |mode: PermissionMode| -> Vec<&'static str> {
            let mut refusing = Unattended;
            let mut confining =
                Confining::new(&mut refusing, mode, false).with_sandbox_mode(SandboxMode::Off);
            let mut yes = Vec::new();
            let mut note = |name: &'static str, said_yes: bool| {
                if said_yes {
                    yes.push(name);
                }
            };
            note("run", confining.confirm_run(&a_run()).approved());
            note(
                "read output",
                confining.confirm_read_output(&an_output(Verdict::Safe)) == Decision::Approve,
            );
            note(
                "vetted read",
                confining.confirm_vetted_read(&a_vetted_read(Verdict::Safe)) == Decision::Approve,
            );
            note(
                "fetch",
                confining.confirm_fetch(&a_fetch) == Decision::Approve,
            );
            note(
                "language server",
                confining.confirm_server(&a_server()) == Decision::Approve,
            );
            note(
                "plan",
                confining.confirm_manifest(&a_plan()) == Decision::Approve,
            );
            note(
                "vouch",
                confining.confirm_vouch(&a_vouch(Verdict::Safe)) == Decision::Approve,
            );
            note(
                "exposing read",
                confining.confirm_exposing_read(&an_exposure) == Decision::Approve,
            );
            note(
                "tool list",
                confining.confirm_tool_list(&a_tool_list) == Decision::Approve,
            );
            note(
                "tool call",
                confining.confirm_mcp_call(&a_call).decision == Decision::Approve,
            );
            note("path", confining.confirm_path(&a_path) == Decision::Approve);
            yes
        };
        let by_bypass = answered(PermissionMode::Bypass);
        assert!(
            by_bypass.len() >= 10,
            "bypassing answers most of these, or the table proves nothing about auto: {by_bypass:?}"
        );
        assert_eq!(
            answered(PermissionMode::Auto),
            Vec::<&str>::new(),
            "auto answered a question a mode may not"
        );
        assert_eq!(answered(PermissionMode::Ask), Vec::<&str>::new());
    }

    /// The ladder one key walks. Four rungs where bypass is unreachable, back to the start from the
    /// last: a key that stopped cycling would be a mode somebody could not leave.
    #[test]
    fn the_key_cycles_four_modes_where_bypass_is_unreachable() {
        let mut mode = PermissionMode::default();
        let mut seen = Vec::new();
        for _ in 0..5 {
            mode = mode.cycle(false, false);
            seen.push(mode);
        }
        assert_eq!(
            seen,
            vec![
                PermissionMode::AcceptEdits,
                PermissionMode::Plan,
                PermissionMode::Auto,
                PermissionMode::Ask,
                PermissionMode::AcceptEdits,
            ]
        );
    }

    /// The fourth rung is on the ladder unless a layer made it unreachable, and is then absent
    /// however many times the key is pressed.
    #[test]
    fn bypass_is_reachable_unless_a_layer_made_it_unreachable() {
        let mut mode = PermissionMode::default();
        let mut seen = Vec::new();
        for _ in 0..5 {
            mode = mode.cycle(true, false);
            seen.push(mode);
        }
        assert_eq!(
            seen,
            vec![
                PermissionMode::AcceptEdits,
                PermissionMode::Plan,
                PermissionMode::Auto,
                PermissionMode::Bypass,
                PermissionMode::Ask,
            ],
            "the ladder must come back round rather than stop at bypass"
        );

        // The rung is unreachable where a layer said so, however many times the key is pressed.
        let mut mode = PermissionMode::default();
        for _ in 0..12 {
            mode = mode.cycle(false, true);
            assert_ne!(mode, PermissionMode::Bypass);
        }
    }

    /// A question the planner posed asks for information rather than consent, and it must reach the
    /// person in every mode: an answer invented here would be reported to the model as theirs.
    #[test]
    fn no_mode_answers_a_question_that_is_not_a_permission() {
        for mode in [
            PermissionMode::Ask,
            PermissionMode::AcceptEdits,
            PermissionMode::Plan,
            PermissionMode::Auto,
            PermissionMode::Bypass,
        ] {
            let mut choosing = ChoosesFirst;
            let asked = Confining::new(&mut choosing, mode, false).ask_user(&a_series());
            assert_eq!(
                asked,
                vec![
                    bravebot_core::ask::Answer::Chosen(vec![0]),
                    bravebot_core::ask::Answer::Declined
                ],
                "{mode:?} answered a question that was not a permission"
            );
        }
    }

    /// Has one line to hand over when asked whether the person typed anything, and refuses the rest.
    struct Interjects(Option<String>);

    impl Confirmer for Interjects {
        fn confirm_write(&mut self, request: &WriteRequest) -> WriteDecision {
            Unattended.confirm_write(request)
        }
        fn confirm_run(&mut self, request: &RunRequest) -> RunDecision {
            Unattended.confirm_run(request)
        }
        fn confirm_read_output(&mut self, request: &OutputRequest) -> Decision {
            Unattended.confirm_read_output(request)
        }
        fn confirm_vetted_read(&mut self, request: &VetRequest) -> Decision {
            Unattended.confirm_vetted_read(request)
        }
        fn confirm_fetch(&mut self, request: &crate::confirm::FetchRequest) -> Decision {
            Unattended.confirm_fetch(request)
        }
        fn confirm_server(&mut self, request: &crate::confirm::ServerRequest) -> Decision {
            Unattended.confirm_server(request)
        }
        fn confirm_manifest(&mut self, request: &ManifestRequest) -> Decision {
            Unattended.confirm_manifest(request)
        }
        fn confirm_vouch(&mut self, request: &VouchRequest) -> Decision {
            Unattended.confirm_vouch(request)
        }
        fn confirm_exposing_read(&mut self, request: &crate::confirm::ExposureRequest) -> Decision {
            Unattended.confirm_exposing_read(request)
        }
        fn confirm_tool_list(&mut self, request: &crate::confirm::ToolListRequest) -> Decision {
            Unattended.confirm_tool_list(request)
        }
        fn confirm_mcp_call(
            &mut self,
            request: &crate::confirm::McpCallRequest,
        ) -> crate::confirm::CallDecision {
            Unattended.confirm_mcp_call(request)
        }
        /// Refuses. This double answers no question about reach.
        fn confirm_path(&mut self, _request: &crate::confirm::PathRequest) -> Decision {
            Decision::Reject
        }

        fn confirm_host(&mut self, _request: &crate::confirm::HostRequest) -> Decision {
            Decision::Reject
        }

        fn confirm_message(
            &mut self,
            _request: &crate::confirm::MessageRequest,
        ) -> crate::confirm::MessageDecision {
            crate::confirm::MessageDecision::Decline
        }

        fn confirm_move(&mut self, request: &crate::confirm::MoveRequest) -> Decision {
            Unattended.confirm_move(request)
        }
        fn ask_user(
            &mut self,
            asking: &bravebot_core::ask::Asking,
        ) -> Vec<bravebot_core::ask::Answer> {
            Unattended.ask_user(asking)
        }
        fn interjection(&mut self) -> Option<String> {
            self.0.take()
        }
    }

    /// A line the person typed unprompted is their own words, so every mode hands it on as it
    /// arrived, and a mode has no line of its own to hand on in its place.
    #[test]
    fn no_mode_answers_for_a_line_the_person_typed() {
        for mode in [
            PermissionMode::Ask,
            PermissionMode::AcceptEdits,
            PermissionMode::Plan,
            PermissionMode::Auto,
            PermissionMode::Bypass,
        ] {
            let mut typing = Interjects(Some("use the other file".to_string()));
            let mut confining = Confining::new(&mut typing, mode, false);
            assert_eq!(
                confining.interjection().as_deref(),
                Some("use the other file"),
                "{mode:?} did not pass on what the person typed"
            );
            assert_eq!(
                confining.interjection(),
                None,
                "{mode:?} made up a line when the person had typed nothing"
            );
        }
    }

    /// A session started in bypass by the flag can still be cycled out of and back into it, so the
    /// key means the same thing wherever the session began.
    #[test]
    fn a_session_started_in_bypass_can_cycle_out_of_it() {
        assert_eq!(
            PermissionMode::Bypass.cycle(true, false),
            PermissionMode::Ask
        );
        // And back round to it, so nothing is one-way.
        let mut mode = PermissionMode::Bypass;
        for _ in 0..5 {
            mode = mode.cycle(true, false);
        }
        assert_eq!(mode, PermissionMode::Bypass);
    }

    /// MODE-8: a confirmer answers under the mode the person last chose, not the one it was made
    /// in, so a change while a turn runs reaches the questions still to come.
    #[test]
    fn a_confirmer_follows_the_mode_chosen_after_it_was_made() {
        let live = LiveMode::new(PermissionMode::Ask);
        let mut asked = Unattended;
        let mut confining = Confining::new(&mut asked, live.clone(), false);
        assert!(!confining.confirm_write(&a_write()).approved());

        live.set(PermissionMode::AcceptEdits);
        assert!(confining.confirm_write(&a_write()).approved());

        live.set(PermissionMode::Plan);
        assert!(!confining.confirm_write(&a_write()).approved());
    }

    /// MODE-8: the planner is told of a change that matters to it and of none that does not.
    #[test]
    fn the_planner_is_told_only_of_a_change_into_or_out_of_plan_mode() {
        use PermissionMode::*;
        for from in [Ask, AcceptEdits, Bypass] {
            let said = from.change_notice(Plan).expect("told of plan mode");
            assert!(said.contains(Plan.instruction().expect("plan says something").trim()));
        }
        assert!(
            Plan.change_notice(Ask)
                .is_some_and(|said| said.contains("ended"))
        );
        assert!(Plan.change_notice(Bypass).is_some());
        for (from, to) in [
            (Ask, AcceptEdits),
            (AcceptEdits, Bypass),
            (Bypass, Ask),
            (Plan, Plan),
        ] {
            assert_eq!(from.change_notice(to), None, "{from:?} to {to:?}");
        }
    }

    /// A confirmer in accepting runs under the sandbox mode `off`, where the key reaches the mode.
    fn accepting_runs_off<C: Confirmer>(inner: &mut C) -> Confining<'_, C> {
        Confining::new(inner, PermissionMode::AcceptRuns, false)
            .with_sandbox_mode(bravebot_sandbox::SandboxMode::Off)
    }

    /// A run whose standard input is the person's own data, which every mode but bypass asks about.
    fn a_run_releasing_private_data() -> RunRequest {
        let mut pipeline =
            bravebot_core::Pipeline::new(vec![bravebot_core::Stage::new("wc", vec!["-l".into()])]);
        pipeline.stdin = Some(bravebot_core::label::Label::trusted_private());
        RunRequest::from_pipeline(&pipeline, &["/usr/bin/wc".into()], "/tmp/project")
    }

    /// MODE-15: accepting runs answers a run the sandbox does not confine, which is every line
    /// under the sandbox mode `off` and the one auto never answers, and puts a line a profile holds
    /// to the person. The confirmer behind it refuses, so a yes is the mode's own, and an approving
    /// one shows the confined line reached it. The faults it rejects are the mode reading the
    /// classifier's word as auto does, and the mode answering a confined line, which would make it
    /// a second auto with no classifier.
    #[test]
    fn accepting_runs_answers_a_run_the_sandbox_does_not_confine_and_only_that() {
        let unconfined = a_run();
        assert!(unconfined.confined.is_none());
        assert!(
            PermissionMode::AcceptRuns
                .answers_this_run_unasked(&unconfined, bravebot_sandbox::SandboxMode::Off)
        );
        assert!(
            !PermissionMode::Auto
                .answers_this_run_unasked(&unconfined, bravebot_sandbox::SandboxMode::Off)
        );
        let mut refusing = Unattended;
        assert!(
            accepting_runs_off(&mut refusing)
                .confirm_run(&unconfined)
                .approved()
        );

        let confined = RunRequest {
            confined: Some(a_confined_line()),
            classified: Classified::Allowed,
            ..a_run()
        };
        assert!(
            !PermissionMode::AcceptRuns
                .answers_this_run_unasked(&confined, bravebot_sandbox::SandboxMode::Off)
        );
        let mut refusing = Unattended;
        assert!(
            !accepting_runs_off(&mut refusing)
                .confirm_run(&confined)
                .approved(),
            "a line the sandbox holds was answered"
        );
        let mut approving = ApproveRuns;
        assert!(
            accepting_runs_off(&mut approving)
                .confirm_run(&confined)
                .approved()
        );
    }

    /// MODE-15, RUN-6, SANDBOX-29, PERM-9: accepting runs leaves three lines to the person: one
    /// asked to start with no sandbox, one handing the person's own data to a program, and one
    /// redirecting into a protected path. A refusing confirmer declines each and an approving one
    /// is reached, so the mode passed the question on rather than refusing it.
    #[test]
    fn accepting_runs_puts_three_kinds_of_line_to_the_person() {
        let lines = [
            (
                "unconfined",
                RunRequest {
                    unconfined: true,
                    ..a_run()
                },
            ),
            ("private input", a_run_releasing_private_data()),
            (
                "protected destination",
                RunRequest {
                    protected: true,
                    ..a_run()
                },
            ),
        ];
        for (what, request) in lines {
            assert!(
                !PermissionMode::AcceptRuns
                    .answers_this_run_unasked(&request, bravebot_sandbox::SandboxMode::Off),
                "{what}"
            );
            let mut refusing = Unattended;
            assert!(
                !accepting_runs_off(&mut refusing)
                    .confirm_run(&request)
                    .approved(),
                "{what} was answered"
            );
            let mut approving = ApproveRuns;
            assert!(
                accepting_runs_off(&mut approving)
                    .confirm_run(&request)
                    .approved(),
                "{what} did not reach the confirmer"
            );
        }
    }

    /// MODE-15: accepting runs answers a line only under the sandbox mode `off`. A line no profile
    /// holds under another sandbox mode, which a turn that confines none of its runs starts, is put
    /// to the person, and so is every line where the sandbox mode left `off` while the mode was in
    /// force. The fault it rejects is the mode reading only whether the line is confined, which
    /// answers such a line though the person chose a sandbox that confines.
    #[test]
    fn accepting_runs_answers_no_line_where_the_sandbox_mode_is_not_off() {
        use bravebot_sandbox::SandboxMode;
        let unconfined = a_run();
        assert!(unconfined.confined.is_none());
        assert!(PermissionMode::AcceptRuns.answers_this_run_unasked(&unconfined, SandboxMode::Off));
        for sandbox in [
            SandboxMode::WorkspaceWrite,
            SandboxMode::ReadOnly,
            SandboxMode::Strict,
        ] {
            assert!(
                !PermissionMode::AcceptRuns.answers_this_run_unasked(&unconfined, sandbox),
                "{sandbox:?}"
            );
            let mut refusing = Unattended;
            assert!(
                !Confining::new(&mut refusing, PermissionMode::AcceptRuns, false)
                    .with_sandbox_mode(sandbox)
                    .confirm_run(&unconfined)
                    .approved(),
                "a line was answered under {sandbox:?}"
            );
        }
    }

    /// MODE-15: accepting runs answers a write as accepting edits does, a credential and a
    /// protected path included, so the two are compared for every combination of the findings.
    #[test]
    fn accepting_runs_answers_a_write_as_accepting_edits_does() {
        for (credential, protected) in [(false, false), (true, false), (false, true), (true, true)]
        {
            assert_eq!(
                PermissionMode::AcceptRuns.answers_a_write_unasked(credential, protected),
                PermissionMode::AcceptEdits.answers_a_write_unasked(credential, protected),
                "credential {credential}, protected {protected}"
            );
        }
        let mut refusing = Unattended;
        assert!(
            accepting_runs_off(&mut refusing)
                .confirm_write(&a_write())
                .approved()
        );
    }

    /// MODE-15: accepting runs answers only the question a run asks. Reading what a run printed,
    /// vouching for a file, a fetch, a request for a path, the start of a server and a plan are
    /// each put to the confirmer behind it, here one that refuses, under every sandbox mode. The
    /// fault it rejects is the mode answering what bypass answers, which would show the planner
    /// files and output nobody vouched for.
    #[test]
    fn accepting_runs_answers_no_question_but_a_run_and_a_write() {
        let a_fetch = crate::confirm::FetchRequest {
            private_value: false,
            url: "https://example.com/".to_string(),
            host: "example.com".to_string(),
            redirected_from: None,
            classified: Classified::Allowed,
            may_keep_host: false,
        };
        let a_path = crate::confirm::PathRequest {
            path: "/opt/toolchain".into(),
            write: true,
            why: "the build writes there".to_string(),
        };
        for sandbox in [
            bravebot_sandbox::SandboxMode::Off,
            bravebot_sandbox::SandboxMode::WorkspaceWrite,
        ] {
            let mut refusing = Unattended;
            let mut confining = accepting_runs_off(&mut refusing).with_sandbox_mode(sandbox);
            assert_eq!(
                confining.confirm_read_output(&an_output(Verdict::Safe)),
                Decision::Reject
            );
            assert_eq!(
                confining.confirm_vetted_read(&a_vetted_read(Verdict::Safe)),
                Decision::Reject
            );
            assert_eq!(
                confining.confirm_vouch(&a_vouch(Verdict::Safe)),
                Decision::Reject
            );
            assert_eq!(confining.confirm_fetch(&a_fetch), Decision::Reject);
            assert_eq!(confining.confirm_path(&a_path), Decision::Reject);
            assert_eq!(confining.confirm_server(&a_server()), Decision::Reject);
            assert_eq!(confining.confirm_manifest(&a_plan()), Decision::Reject);
        }
        assert!(!PermissionMode::AcceptRuns.answers_a_run_unasked());
        assert!(!PermissionMode::AcceptRuns.answers_a_vouch_unasked());
        assert_eq!(
            PermissionMode::AcceptRuns.released_by(false, Verdict::Safe),
            Endorsed::ByAPerson
        );
    }
}
