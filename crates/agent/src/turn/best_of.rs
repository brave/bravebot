//! A `/best-of` turn: one worker per named model, and no request of the parent's own (CMD-39).
//!
//! The reports are shown to the person and are not put in front of a planner. That is the
//! exception to the wake that would otherwise present them (DELEGATE-17).

use std::time::{Duration, Instant};

use bravebot_config::Config;
use bravebot_core::delegate::{CheckoutRefusal, Kind};
use bravebot_core::event::Sink;
use bravebot_core::policy::Policy;
use bravebot_core::slash_word::{BestOf, BestOfRefusal};
use bravebot_core::value::Labelled;
use bravebot_i18n::t;

use crate::confirm::Confirmer;
use crate::report::{Reported, Reporter};
use crate::tools;
use crate::workspace::Workspace;

use super::delegate_end;
use super::round_steps;
use super::{Channels, Inputs, Outcome, Plan, State, TurnError, Working};

/// What the argument needs, said before anything is started.
fn line_needs(reason: BestOfRefusal) -> &'static str {
    match reason {
        BestOfRefusal::NoSeparator => {
            "/best-of needs a model name, then --, then a prompt; nothing was started"
        }
        BestOfRefusal::NoModel => "/best-of needs a model name before --; nothing was started",
        BestOfRefusal::NoPrompt => "/best-of needs a prompt after --; nothing was started",
        BestOfRefusal::UnclosedQuote => {
            "/best-of needs every quoted model name closed; nothing was started"
        }
        BestOfRefusal::EmptyName => {
            "/best-of needs a model name inside the quotes; nothing was started"
        }
        BestOfRefusal::DuplicateName => "/best-of needs each model name once; nothing was started",
    }
}

/// The sentence a bound gives when the line asks for more than the turn can start.
fn too_many(asked: usize, left: usize, why: &str) -> String {
    format!(
        "refused: this line asks for {asked} workers and {why}; this turn can still start {left}"
    )
}

/// Why a resolved model may not run, in the words a definition's model is refused with.
fn model_may_not_run(config: &Config, written: &str) -> Option<String> {
    let resolved = config.model_named(written);
    if let Some((file, why)) = config.model_refused(&resolved) {
        return Some(
            t!(
                delegate_model_refused,
                definition = "worker",
                model = written,
                reason = crate::backend::refusal_reason(file, why)
            )
            .to_string(),
        );
    }
    if let Some(id) = config.unconfigured_service(&resolved) {
        return Some(
            t!(
                delegate_model_unconfigured,
                definition = "worker",
                model = written,
                id = id
            )
            .to_string(),
        );
    }
    if crate::backend::Backend::needs_sign_in(config, &resolved) {
        return Some(
            t!(
                delegate_model_needs_sign_in,
                definition = "worker",
                model = written
            )
            .to_string(),
        );
    }
    None
}

/// Whether the sandbox or the workspace already forbids a checkout, before any is made.
fn checkout_blocked(
    workspace: &Workspace,
    task: &super::Task,
) -> Option<(CheckoutRefusal, String)> {
    if workspace.checkout().is_some() {
        return Some((
            CheckoutRefusal::AlreadyInCheckout,
            "refused: you already work in a checkout, which the delegates you start share"
                .to_string(),
        ));
    }
    if tools::sandbox_refuses_writes(task.confine_runs, task.sandbox.get()) {
        return Some((
            CheckoutRefusal::ReadOnlySandbox,
            "refused: the sandbox mode is read-only, and making a checkout writes into the \
             repository's .git, so no checkout was made; only the user can choose another sandbox \
             mode"
                .to_string(),
        ));
    }
    None
}

/// Where a checkout of this turn is made: under the state directory, or a temporary one.
fn checkout_for<S: Sink>(
    workspace: &Workspace,
    policy: &mut Policy<'_, S>,
    home: Option<&std::path::Path>,
    id: bravebot_core::delegate::DelegateId,
) -> Result<Workspace, (CheckoutRefusal, String)> {
    let reader = "the repository reader";
    match home {
        Some(state) if !bravebot_core::incognito::engaged() => {
            workspace.checkout_for_cause_as(policy, state, id, reader)
        }
        _ => workspace.checkout_in_temporary_directory_cause_as(policy, id, reader),
    }
}

/// The person's note for one worker, from the spec the driver holds.
fn person_note(model: &str, rounds: usize, stopped: bool, at_limit: bool) -> String {
    match (stopped, at_limit) {
        (true, _) => t!(
            best_of_answered_stopped,
            kind = "worker",
            model = model,
            rounds = rounds
        ),
        (false, true) => t!(
            best_of_answered_at_limit,
            kind = "worker",
            model = model,
            rounds = rounds
        ),
        (false, false) => t!(
            best_of_answered,
            kind = "worker",
            model = model,
            rounds = rounds
        ),
    }
}

/// Show one worker's report to the person.
///
/// Released for the screen rather than presented: a presentation would admit the report into the
/// planner's context, and this turn has no planner to hand it to (DELEGATE-17).
fn show_report<S: Sink, R: Reporter>(
    policy: &mut Policy<'_, S>,
    reporter: &mut R,
    joined: &delegate_end::Joined,
    model: &str,
) {
    let id = joined.id;
    let rounds = joined.ran.map_or(0, |(_, rounds)| rounds);
    let at_limit = rounds >= joined.limit.rounds;
    let stopped = joined.stop.was_honoured();
    match &joined.delegated {
        Ok(delegated) => {
            let mut note = person_note(model, rounds, stopped, at_limit);
            let proof = policy.authorise_display_release("a best-of worker report");
            let text = delegated.report.clone().declassify(&proof);
            if let Some((work, session_writes, in_checkout)) = joined.work {
                let (said, _) = delegate_end::work_sentences(work, session_writes, in_checkout);
                note = delegate_end::joined_by_semicolon(note, &said);
            }
            reporter.delegate_finished(id, note, false, Some(Reported::Said(text)));
        }
        Err(_) => {
            let (note, _) = delegate_end::unfinished_account(
                &joined.finish,
                joined.ran,
                joined.limit.rounds,
                id,
                delegate_end::StoppedBy::of(stopped),
            );
            reporter.delegate_finished(
                id,
                delegate_end::joined_by_semicolon(
                    note,
                    &person_note(model, rounds, stopped, at_limit),
                ),
                true,
                None,
            );
        }
    }
}

/// One worker approved and given a checkout, waiting to start.
///
/// `model` is the name the spec holds. The report line is written from it, so a change to the
/// report cannot change the model the person is shown.
struct Ready {
    seeded: crate::delegate::Seeded,
    checkout: std::sync::Arc<crate::workspace::CheckoutInfo>,
    model: String,
}

/// Approve every name and make every checkout, or refuse the line before any worker starts.
#[expect(
    clippy::too_many_lines,
    reason = "each refusal returns before a checkout is kept, and splitting it would hide that order"
)]
fn prepare<S: Sink>(
    policy: &mut Policy<'_, S>,
    workspace: &Workspace,
    config: &Config,
    task: &super::Task,
    parsed: &BestOf,
    bound: u32,
    time_left: Option<Duration>,
) -> Result<Vec<Ready>, String> {
    let asked = parsed.models.len();
    let time_blocks =
        time_left.is_some_and(|left| left <= bravebot_core::policy::INTEGRATION_RESERVE);
    let left = if time_blocks {
        0
    } else {
        (bound as usize).min(tools::MAX_FANOUT)
    };
    if time_blocks {
        return Err(too_many(
            asked,
            0,
            "this run has too little of its time limit left to start a worker and still \
             integrate its result",
        ));
    }
    if asked > tools::MAX_FANOUT {
        return Err(too_many(
            asked,
            left,
            &format!("one line may name at most {} models", tools::MAX_FANOUT),
        ));
    }
    if asked > bound as usize {
        return Err(too_many(
            asked,
            left,
            &format!("this turn may have {bound} delegates running at once"),
        ));
    }
    let allowed = policy.model_names_a_call_may_name();
    for named in &parsed.models {
        if !allowed.iter().any(|name| name == named) {
            return Err(format!(
                "there is no model called '{named}' that a call may name; the names are {}",
                allowed.join(", ")
            ));
        }
    }
    for named in &parsed.models {
        if let Some(said) = model_may_not_run(config, named) {
            return Err(said);
        }
    }
    if let Some((_, said)) = checkout_blocked(workspace, task) {
        return Err(format!("{said}; this turn can still start {left}"));
    }

    let mut approved: Vec<Ready> = Vec::new();
    for named in &parsed.models {
        let kind = Labelled::trusted(Kind::Worker.as_str().to_string());
        let asked_task = Labelled::trusted(parsed.prompt.clone());
        let spec = match policy.before_delegate_or_wait(
            &kind,
            &asked_task,
            None,
            bravebot_core::policy::DelegateChoices {
                model: Some(&Labelled::trusted(named.clone())),
                ..bravebot_core::policy::DelegateChoices::default()
            },
            None,
            time_left,
        ) {
            Ok(spec) => spec,
            Err(unapproved) => {
                withdraw_ready(policy, &mut approved);
                return Err(format!(
                    "refused: {}; this turn can still start {left}",
                    unapproved.denial
                ));
            }
        };
        let made = match checkout_for(workspace, policy, task.home.as_deref(), spec.id()) {
            Ok(made) => made,
            Err((cause, said)) => {
                policy.withdraw_delegate(spec, &cause, parsed.models.len() - approved.len());
                withdraw_ready(policy, &mut approved);
                return Err(format!("{said}; this turn can still start {left}"));
            }
        };
        let Some(checkout) = made.checkout_handle() else {
            policy.withdraw_delegate(
                spec,
                &CheckoutRefusal::RepositoryRefused,
                parsed.models.len() - approved.len(),
            );
            withdraw_ready(policy, &mut approved);
            return Err(format!(
                "No checkout was made: the repository could not be read; this turn can still \
                 start {left}"
            ));
        };
        crate::workspace::record_checkout(
            policy.sink(),
            crate::workspace::Happened::Made,
            checkout.path(),
        );
        let model = spec
            .model()
            .map(str::to_string)
            .unwrap_or_else(|| named.clone());
        let mut seeded = crate::delegate::seed(policy, spec, None);
        seeded.workspace = Some(made);
        seeded.file_authority = seeded.file_authority.rooted_at(checkout.key());
        seeded.deadline = task.spawn_deadline;
        approved.push(Ready {
            seeded,
            checkout,
            model,
        });
    }
    Ok(approved)
}

/// Give back every place this line took, newest first, because only the last approval returns.
fn withdraw_ready<S: Sink>(policy: &mut Policy<'_, S>, approved: &mut Vec<Ready>) {
    while let Some(ready) = approved.pop() {
        policy.withdraw_delegate(
            ready.seeded.spec,
            &CheckoutRefusal::RepositoryRefused,
            approved.len() + 1,
        );
    }
}

/// Run the line: every worker, or a refusal that started none.
#[expect(
    clippy::too_many_lines,
    reason = "the workers are started, joined and shown in one scope so a refusal cannot leave one running"
)]
pub(super) fn run<S, C, R>(
    inputs: Inputs<'_>,
    channels: &mut Channels<'_, '_, S, C, R>,
    policy: &mut Policy<'_, crate::shared::Borrowed<'_, '_, S>>,
    premium_key: Option<&dyn crate::shared::Spends>,
    state: &mut State<'_>,
    began: Instant,
) -> Result<(), TurnError>
where
    S: Sink + ?Sized + Send,
    C: Confirmer + ?Sized + Send,
    R: Reporter + ?Sized + Send,
{
    let argument = inputs.task.best_of.as_deref().unwrap_or_default();
    let parsed = match bravebot_core::slash_word::best_of(argument) {
        Ok(parsed) => parsed,
        Err(reason) => return Err(TurnError::Precommit(line_needs(reason).to_string())),
    };
    let bound = match inputs.config.max_running_delegates {
        Some(bound) if bound > 0 => bound,
        _ => bravebot_core::delegate::DEFAULT_MAX_RUNNING_DELEGATES,
    };
    let time_left = state
        .deadline
        .map(|deadline| deadline.saturating_duration_since(began));
    let approved = prepare(
        policy,
        inputs.workspace,
        inputs.config,
        inputs.task,
        &parsed,
        bound,
        time_left,
    )
    .map_err(|said| {
        channels.reporter.notice(said.clone());
        TurnError::Precommit(said)
    })?;

    let effort = state.effort;
    let mut joined = Vec::new();
    std::thread::scope(|scope| {
        let mut working = Vec::new();
        for mut ready in approved {
            let id = ready.seeded.spec.id();
            let stop = bravebot_core::cancel::DelegateStop::new();
            ready.seeded.stop = stop.clone();
            ready.seeded.deadline = state.deadline;
            let asked = ready.seeded.spec.task().to_string();
            channels
                .reporter
                .delegate_started(crate::report::Delegation {
                    stop: stop.clone(),
                    id,
                    kind: ready.seeded.spec.definition().to_string(),
                    task: asked,
                });
            let model = ready.model.clone();
            let vouched = ready.seeded.vouched.clone();
            let rounds = ready.seeded.spec.rounds();
            let budget = ready.seeded.spec.budget();
            let stop_for_join = ready.seeded.stop.clone();
            let seeded = ready.seeded;
            let checkout = ready.checkout;
            let confirming = channels.confirming;
            let reporting = channels.reporting;
            let recording = channels.recording;
            let config = inputs.config;
            let egress = inputs.egress;
            let workspace = inputs.workspace;
            let task = inputs.task;
            let cancel = inputs.cancel;
            let spawned_model = model.clone();
            let handle = scope.spawn(move || {
                let parent = seeded.workspace.as_ref().unwrap_or(workspace);
                let own = parent
                    .scratch_made()
                    .and_then(|session| crate::scratch::DelegateScratch::within(session, id).ok());
                let delegate_workspace = parent
                    .clone()
                    .with_delegate_scratch(own.as_ref().map(|own| own.directory().clone()));
                let mut confirmer = confirming.delegate_stoppable(id, stop);
                let mut reporter = reporting.delegate(id);
                let mut sink = recording.delegate(id);
                let mut ended = crate::delegate::run(
                    &seeded,
                    config,
                    egress,
                    &delegate_workspace,
                    task.home.as_deref(),
                    task.profile.as_deref(),
                    Some(spawned_model.as_str()),
                    effort,
                    task.permission_mode.clone(),
                    task.auto_vetting,
                    &task.attribution,
                    task.system_prompts.appending.as_deref(),
                    task.output_cap,
                    task.deadlines,
                    task.confine_runs,
                    task.sandbox.clone(),
                    None,
                    cancel,
                    &mut confirmer,
                    &mut reporter,
                    &mut sink,
                    premium_key,
                    None,
                );
                ended.worked.own_scratch = own.is_some();
                (
                    ended,
                    reporter.last_spent(),
                    reporter.take_inference(),
                    seeded.file_authority.all_waits(),
                )
            });
            working.push((
                model,
                Working {
                    #[cfg(test)]
                    join_started: None,
                    id,
                    seeded: vouched,
                    checkout: Some(checkout),
                    rounds,
                    budget,
                    stop: stop_for_join,
                    batch: super::Batch::of_call(id, 1, 1),
                    handle,
                },
            ));
        }

        let mut waits = crate::timing::DelegateWait::began_at(began)
            .reading_ahead(inputs.task.clocks_read_ahead);
        for (model, one) in working {
            let joined_one = delegate_end::join_delegate(
                one,
                policy,
                &mut channels.reporter,
                &mut waits,
                &mut state.spent,
                &mut *state.hook_notices,
                &mut state.worked,
                state.steps,
            );
            joined.push((model, joined_one));
        }
    });
    for (_, joined_one) in &joined {
        if let Ok(delegated) = &joined_one.delegated {
            state.account.add_unbudgeted_counted(
                crate::outcome::Purpose::Delegate,
                delegated.usage,
                delegated.cache_misses,
            );
            state.account.budgeted_tokens = state
                .account
                .budgeted_tokens
                .saturating_add(delegated.budgeted_tokens);
            state.account.requests = state.account.requests.saturating_add(delegated.requests);
        }
    }
    for (model, joined_one) in &joined {
        show_report(policy, &mut channels.reporter, joined_one, model);
    }
    Ok(())
}

/// The outcome of a turn that sent no request: an empty reply, and no backend.
#[expect(
    clippy::too_many_arguments,
    reason = "the same pieces answer_the_turn holds when the rounds end"
)]
pub(super) fn finish<S, C, R>(
    outcome: Result<(), TurnError>,
    inputs: Inputs<'_>,
    channels: &mut Channels<'_, '_, S, C, R>,
    policy: &mut Policy<'_, crate::shared::Borrowed<'_, '_, S>>,
    _plan: Plan<'_>,
    mut state: State<'_>,
    rounds_taken: &mut usize,
    worked_out: &mut super::Worked,
    loaded_slot: &mut Vec<String>,
    links_slot: &mut Vec<crate::links::LinkSet>,
    began: Instant,
) -> Result<Outcome, TurnError>
where
    S: Sink + ?Sized + Send,
    C: Confirmer + ?Sized + Send,
    R: Reporter + ?Sized + Send,
{
    outcome?;
    if inputs.task.delegate.is_none() {
        inputs
            .task
            .permission_mode
            .record_into(policy, inputs.task.quarantine_off);
    }
    round_steps::close_the_rounds(
        policy,
        &mut channels.reporter,
        &mut state,
        began,
        false,
        rounds_taken,
        worked_out,
    );
    *links_slot = state.links.clone();
    *loaded_slot = state.loaded_tools.clone();
    let empty = Labelled::trusted(String::new());
    let proof = policy.authorise_display_release("assistant reply");
    let display = empty.clone().declassify(&proof);
    channels.conversation.turn_answered();
    let trust = policy.trust();
    let programs = policy.programs().clone();
    let asked_about = policy.asked().clone();
    let exposed = policy.exposed().clone();
    state.spent.wall = began.elapsed();
    Ok(Outcome {
        reply: empty.clone(),
        answer: empty,
        silent: false,
        model: String::new(),
        backend: None,
        steps: state.steps,
        trust,
        programs,
        asked_about,
        exposed,
        tokens: state.account.tokens,
        budgeted_tokens: state.account.budgeted_tokens,
        output_tokens: state.account.output_tokens,
        context_tokens: state.account.context_tokens,
        cached: state.account.cached,
        cache_misses: state.account.cache_misses,
        purposes: state.account.purposes,
        cost: state.account.cost,
        premium: state.subscription.is_some(),
        wakeup: state.wakeup,
        watches: state.watches,
        links: state.links,
        timing: state.spent.finish(&state.account),
        clean: false,
        standing_refusals: Vec::new(),
        worked_around: 0,
        display,
        notices: state
            .notices
            .into_iter()
            .map(|notice| notice.message)
            .collect(),
        attempt: None,
        addressed: None,
        compared_the_model_itself: false,
        limit_reached: None,
    })
}
