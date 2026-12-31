//! The fixed validation a delegate's work answers to before it may finish (DELEGATE-75).
//!
//! A definition of the person's own names one command line. When its delegate answers, the driver
//! runs that line through `run`, with the rules, the confinement and the question any `run` call
//! gets, at the root of the delegate's checkout. A pass finishes the delegate. A failure sends it
//! back with a fixed sentence and the output as a reference, a bounded number of times.
//!
//! Which of those happens is decided from how the line ended, as the driver's own record of the
//! call holds it, and from counts the driver keeps. The output is carried into quarantine and
//! never read, and nothing the delegate answered is read either.

use bravebot_aichat::Completion;
use bravebot_aichat::protocol::{Message, ToolCall, ToolCallFunction};
use bravebot_core::delegate::{Validation, ValidationEnded};
use bravebot_core::event::Sink;
use bravebot_core::policy::Policy;
use bravebot_core::reference::Presentation;
use bravebot_i18n::t;

use super::{
    Inputs, Plan, State, TOOL_BUDGET_SPENT, TurnError, Worked, delegate_end, provenance_of,
    record_answer, round_steps, told_and_drawn_report,
};
use crate::confirm::Confirmer;
use crate::conversation::{Composed, Conversation};
use crate::delegate::{Review, Reviewed, Validated};
use crate::report::{Outcome, Reporter};
use crate::request_view::Provenance;
use crate::tools;

/// The validation of the delegate this turn is, and what became of it.
pub(super) struct DelegateValidation {
    validation: Validation,
    /// The repair rounds started, a count the driver holds.
    repairs: u8,
    /// The attempts made, passed or not.
    attempts: u32,
    /// How it ended, once it has.
    result: Option<Validated>,
}

impl DelegateValidation {
    /// What the delegate's turn reports. A delegate that ended without reaching the command, as
    /// one stopped or out of rounds does, was not validated, and is not reported as having no
    /// validation.
    pub(super) fn into_result(self) -> Validated {
        self.result.unwrap_or(Validated {
            ended: ValidationEnded::NotRun,
            repairs: self.repairs,
        })
    }

    /// The validation a delegate's definition declared, if it declared one.
    pub(super) fn of(task: &super::Task) -> Option<Self> {
        let validation = task.delegate.as_ref()?.validation()?.clone();
        Some(Self {
            validation,
            repairs: 0,
            attempts: 0,
            result: None,
        })
    }
}

/// What to do about an answer.
pub(super) enum Step {
    /// The delegate is finished: take this answer as its report.
    Finish,
    /// The validation failed and a repair round is left: ask the delegate again.
    SendBack,
}

/// What one run of the line came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Attempt {
    Passed,
    Failed,
    /// The line reached no exit status of its own: it was refused, declined, could not start, or
    /// was stopped before it ended.
    NotRun,
}

/// Read one attempt from how the line ended, which `run` records from exit codes and the clock.
fn attempt_of(outcome: Option<&Outcome>) -> Attempt {
    match outcome {
        Some(Outcome::Succeeded | Outcome::Closed { .. } | Outcome::Handled { .. }) => {
            Attempt::Passed
        }
        Some(Outcome::Failed { .. }) => Attempt::Failed,
        _ => Attempt::NotRun,
    }
}

/// Whether there is a validation and it passed, which is what starts a reviewer (DELEGATE-77).
pub(super) fn passed(validated: Option<Validated>) -> bool {
    validated.is_some_and(|validated| validated.ended.passed())
}

/// Whether a delegate with a validation ended without passing it, so its work is not finished.
pub(super) fn not_passed(validated: Option<Validated>) -> bool {
    validated.is_some_and(|validated| !validated.ended.passed())
}

/// What the person and the planner are told of how a validation ended (DELEGATE-76). The driver's
/// words and counts, and nothing the command printed or the delegate answered.
pub(super) fn sentences(validated: Validated) -> (String, String) {
    let repairs = validated.repairs;
    let said = match validated.ended {
        ValidationEnded::Passed => t!(delegate_validation_passed, repairs = repairs),
        ValidationEnded::OutOfRepairs => t!(delegate_validation_out_of_repairs, repairs = repairs),
        ValidationEnded::OutOfRounds => t!(delegate_validation_out_of_rounds).to_string(),
        ValidationEnded::NotRun => t!(delegate_validation_not_run).to_string(),
        ValidationEnded::RunEnded => t!(delegate_validation_run_ended).to_string(),
    };
    let rest = match validated.ended.passed() {
        true => "",
        false => INCOMPLETE,
    };
    let told = format!(
        " {}, after {repairs} repair rounds.{rest}",
        validated.ended.words()
    );
    (said, told)
}

const INCOMPLETE: &str = " Its work is incomplete: do not treat it as done.";

/// Record and tell how the validation of a delegate whose run failed ended: it handed back no
/// result, so it did not pass, and no count of repair rounds came back to say (DELEGATE-76).
pub(super) fn ended_in_error<S: Sink>(
    id: bravebot_core::delegate::DelegateId,
    policy: &mut Policy<'_, S>,
) -> (String, String) {
    let ended = ValidationEnded::RunEnded;
    policy.record_validation_ended(id, ended);
    (
        t!(delegate_validation_run_ended).to_string(),
        format!(" {}.{INCOMPLETE}", ended.words()),
    )
}

/// Validate a delegate's work when it answers, where its definition declares a validation.
///
/// A delegate with none finishes, with nothing run and nothing recorded.
#[expect(
    clippy::too_many_arguments,
    reason = "the turn's inputs, plan and state, the policy, the conversation, the two channels a run asks and reports through, and the answer"
)]
pub(super) fn after_an_answer<S: Sink, C: Confirmer, R: Reporter>(
    inputs: Inputs<'_>,
    plan: &Plan<'_>,
    state: &mut State<'_>,
    policy: &mut Policy<'_, S>,
    conversation: &mut Conversation,
    confirmer: &mut C,
    reporter: &mut R,
    completion: &Completion,
) -> Result<Step, TurnError> {
    let Some(mut held) = state.validation.take() else {
        return Ok(Step::Finish);
    };
    let step = validate(
        inputs,
        plan,
        state,
        policy,
        conversation,
        confirmer,
        reporter,
        completion,
        &mut held,
    );
    state.validation = Some(held);
    step
}

#[expect(
    clippy::too_many_arguments,
    reason = "the arguments of after_an_answer and the validation taken out of the state"
)]
#[expect(
    clippy::too_many_lines,
    reason = "one attempt, run and recorded in order"
)]
fn validate<S: Sink, C: Confirmer, R: Reporter>(
    inputs: Inputs<'_>,
    plan: &Plan<'_>,
    state: &mut State<'_>,
    policy: &mut Policy<'_, S>,
    conversation: &mut Conversation,
    confirmer: &mut C,
    reporter: &mut R,
    completion: &Completion,
    held: &mut DelegateValidation,
) -> Result<Step, TurnError> {
    let task = inputs.task;
    let Some(id) = task.delegate.as_ref().map(|spec| spec.id()) else {
        return Ok(Step::Finish);
    };
    let end = |held: &mut DelegateValidation, policy: &mut Policy<'_, S>, ended| {
        policy.record_validation_ended(id, ended);
        held.result = Some(Validated {
            ended,
            repairs: held.repairs,
        });
        Ok(Step::Finish)
    };
    // Stopped by a person: the run ends as it is, and nothing more is run for it.
    let stopped =
        inputs.cancel.is_cancelled() || task.stop.as_ref().is_some_and(|stop| stop.is_requested());
    if stopped {
        return end(held, policy, ValidationEnded::NotRun);
    }

    let output = run_the_line(
        inputs,
        plan,
        state,
        policy,
        conversation,
        confirmer,
        reporter,
        held.validation.command(),
    );
    if let Some(cancelled) = output.cancelled {
        return Err(TurnError::Cancelled {
            attempts: cancelled.attempts,
        });
    }
    let attempt = attempt_of(output.printed_by.as_ref().map(|command| &command.outcome));
    held.attempts += 1;
    policy.record_validation_attempt(
        id,
        held.attempts,
        match attempt {
            Attempt::Passed => Some(true),
            Attempt::Failed => Some(false),
            Attempt::NotRun => None,
        },
    );
    match attempt {
        Attempt::Passed => return end(held, policy, ValidationEnded::Passed),
        Attempt::NotRun => return end(held, policy, ValidationEnded::NotRun),
        Attempt::Failed => {}
    }
    if held.repairs >= held.validation.repairs() {
        return end(held, policy, ValidationEnded::OutOfRepairs);
    }
    // A repair is a round of the delegate's own bound and budget (DELEGATE-6, DELEGATE-29), so
    // none is started where no round with tools is left.
    let spent = task
        .delegate
        .as_ref()
        .and_then(|spec| spec.budget())
        .is_some_and(|most| state.account.budgeted_tokens >= most);
    let replay_is_over = crate::swarm_record::replays(state.swarm_record.as_ref(), policy)
        && !crate::swarm_record::answers_remain(state.swarm_record.as_ref(), policy);
    // Sending it back counts a round, so where that round reaches the bound the request after it
    // carries no tools and no repair could be made in it.
    let last_round = task
        .rounds
        .is_some_and(|most| state.steps.saturating_add(1) >= most);
    if !state.may_call_tools || last_round || spent || replay_is_over {
        return end(held, policy, ValidationEnded::OutOfRounds);
    }

    record_answer(
        policy,
        conversation,
        &completion.content,
        state.answering(&[]),
    )?;
    // Always a reference, whatever the label: the repair is asked for by the driver's sentence,
    // and the delegate reads the output the way it reads any other output (LABEL-3).
    let slot = conversation.next_reference();
    let reference = policy
        .quarantine(
            "run",
            slot,
            "the output of the validation command",
            &output.text,
            conversation.quarantine(),
        )
        .map_err(|d| TurnError::Precommit(d.to_string()))?;
    if let Some(command) = &output.printed_by {
        policy.came_from_command(&reference.slot, &command.line, conversation.quarantine());
    }
    held.repairs += 1;
    let mut prompt = format!(
        "The validation of your work failed. The command was `{}`, run at the root of your \
         checkout. What it printed is {}. Change the work so that the command succeeds, then answer \
         again. This is repair {} of at most {}.",
        held.validation.command(),
        reference.describe(),
        held.repairs,
        held.validation.repairs(),
    );
    // What the person typed beside their answer to the question the run asked (PROMPT-12).
    if let Some(told) = &output.told
        && let Ok(presented) = policy.present(
            "tool_result",
            bravebot_core::SlotId::new("note"),
            "the user's note",
            told,
            conversation.quarantine(),
        )
        && presented.is_visible()
    {
        prompt.push_str("\n\n");
        prompt.push_str(&presented.for_context());
    }
    conversation.push_composed_from(Message::user(prompt), Composed::Notice, Provenance::Driver);
    Ok(Step::SendBack)
}

/// Run the definition's line as a `run` call of the driver's own, and count what it did.
///
/// It is `run` itself, so the permission rules, the confinement and the question are the ones any
/// line of the delegate's gets. The delegate's `tools:` line is not applied: it bounds what the
/// model may call, and this call is not the model's.
#[expect(
    clippy::too_many_arguments,
    reason = "what a dispatched call works with, and the line"
)]
fn run_the_line<S: Sink, C: Confirmer, R: Reporter>(
    inputs: Inputs<'_>,
    plan: &Plan<'_>,
    state: &mut State<'_>,
    policy: &mut Policy<'_, S>,
    conversation: &mut Conversation,
    confirmer: &mut C,
    reporter: &mut R,
    command: &str,
) -> tools::Output {
    let call = ToolCall {
        id: None,
        function: ToolCallFunction {
            name: "run".to_string(),
            arguments: Some(
                serde_json::json!({ "command": command, "why": t!(delegate_validation_why).to_string() })
                    .to_string(),
            ),
        },
        extra_content: None,
    };
    // A delegate whose `tools:` line names no tool that runs a program holds no `run`, and the
    // kernel lends it to this call alone (DELEGATE-75).
    let holds = inputs
        .task
        .delegate
        .as_ref()
        .map(|spec| spec.validation_call_holds());
    // At the checkout's root, wherever the delegate's last line left the carried directory.
    let carried = std::mem::replace(
        &mut state.run_directory,
        tools::RunDirectory::at(inputs.workspace.root()),
    );
    let typed = match inputs.task.permission_mode.get() == crate::PermissionMode::Auto {
        true => conversation.typed_by_the_person(),
        false => Vec::new(),
    };
    policy.call_began();
    let started = std::time::Instant::now();
    let mut asking = crate::confirm::Timed::new(confirmer);
    let output = {
        let (quarantine, reads) = conversation.for_a_tool();
        let mut with = round_steps::tools_for_a_call(
            inputs,
            plan,
            &mut *state,
            quarantine,
            reads,
            &[],
            &typed,
            &crate::interjections::Arrival::never(),
            false,
            false,
            None,
            0,
            Vec::new(),
        );
        with.confined_to = None;
        if let (Some(delegate), Some(holds)) = (with.delegate.as_mut(), holds.as_ref()) {
            delegate.capabilities = holds;
        }
        policy.during_the_validation_line(|policy| {
            tools::dispatch_with(policy, &mut with, &mut asking, reporter, &call, None)
        })
    };
    policy.call_ended("run");
    state.run_directory = carried;
    state.spent.tools += started.elapsed().saturating_sub(asking.waited());

    match output.usage_is_unbudgeted {
        true => state
            .account
            .add_unbudgeted_call(output.purpose, output.usage, output.requested()),
        false => state
            .account
            .add_call(output.purpose, output.usage, output.requested()),
    }
    crate::swarm_record::note_spend(
        state.swarm_record.as_ref(),
        policy,
        state.steps,
        output.purpose,
        output.usage,
        output.requested(),
    );
    state.worked.count(
        state.steps,
        output.changed_a_file,
        output.ran_a_program,
        output.command_failed,
        output.left_running,
    );
    if let Some(stop) = &inputs.task.stop {
        stop.note_work(state.worked.work.commands, state.worked.work.writes);
    }
    if (output.changed_a_file || output.started_a_program)
        && let Some(checkout) = inputs.workspace.checkout()
    {
        checkout.mark_worked_in();
    }
    if output.run_may_change_files {
        state.worked.count_run_that_may_change_files();
        conversation.write_requested();
    }
    output
}

/// Take back what a reviewer's run decided, on both of the ways a run can end, and record how it
/// ended. Nothing here reads its report (DELEGATE-77).
pub(super) fn take_back_review<S: Sink>(
    review: &mut Review,
    checkout: Option<&crate::workspace::CheckoutInfo>,
    policy: &mut Policy<'_, S>,
    notices: &mut Vec<String>,
    worked: &mut Worked,
) {
    let reviewed = match review {
        Review::Ran(reviewed) => reviewed,
        Review::NotStarted(id) => {
            policy.record_reviewer_not_started(*id);
            return;
        }
    };
    policy.adopt_from_delegate(&reviewed.seeded, &reviewed.ended.vouched);
    notices.append(&mut reviewed.ended.notices);
    // It reads the delegate's checkout, so what it ran counts against this turn's change where
    // that checkout was given the change (CHECKOUT-23).
    if checkout
        .and_then(crate::workspace::CheckoutInfo::carried)
        .is_some_and(|carried| carried.changed_anything())
    {
        worked.adopt_run(&reviewed.ended.worked);
    }
    let ran = Some((reviewed.ended.took, reviewed.ended.rounds));
    let tokens = reviewed.budgeted_tokens();
    let finish = delegate_end::finish_of(&reviewed.ended.delegated, ran);
    policy.record_delegate_end_within(
        reviewed.id,
        reviewed.rounds,
        reviewed.budget.map(|budget| (budget, tokens)),
        finish,
        reviewed.ended.ran_on.as_ref(),
    );
}

/// Put a reviewer's report in the conversation, as its own notice.
///
/// The report is held as a reference whatever its label, and no branch here or after reads it:
/// it chooses no repair, no destination and no completion (DELEGATE-77). Beside it are the driver's
/// sentences any collected delegate gets: its budget where it spent it (DELEGATE-29), and what it
/// did and how long it took (GROUND-2, DELEGATE-9).
#[expect(
    clippy::too_many_lines,
    reason = "one notice for each of the two ways a reviewer's run ends"
)]
pub(super) fn present_review<S: Sink, R: Reporter>(
    review: Review,
    in_checkout: bool,
    waits: &crate::timing::DelegateWait,
    policy: &mut Policy<'_, S>,
    conversation: &mut Conversation,
    reporter: &mut R,
    account: &mut crate::outcome::Spent,
) -> Result<(), TurnError> {
    let Review::Ran(reviewed) = review else {
        return Ok(());
    };
    let Reviewed {
        id,
        of,
        rounds: limit,
        budget,
        stop,
        spent,
        ended,
        ..
    } = *reviewed;
    let ran = Some((ended.took, ended.rounds));
    let worked = ended.worked;
    // What it did, then the directory that went with it, then the time, after whatever the notice
    // already says of how it ended.
    let did = |note: String, told: String| {
        let (said, work) =
            delegate_end::work_sentences(worked.work, worked.session_writes, in_checkout);
        let mut note = delegate_end::joined_by_semicolon(note, &said);
        let mut told = format!(
            "{told}{work}{}",
            delegate_end::written_sentences(worked.work, &worked.written)
        );
        if let Some((said, removed)) = delegate_end::scratch_sentences(worked.own_scratch) {
            note = delegate_end::joined_by_semicolon(note, &said);
            told.push_str(&removed);
        }
        told.push_str(&delegate_end::time_sentences(
            ran.map(|(took, _)| waits.delegate_ran(took)),
            waits.turn_elapsed(),
        ));
        (note, told)
    };
    let finish = delegate_end::finish_of(&ended.delegated, ran);
    let (note, body, failed, reported, from) = match ended.delegated {
        Ok(delegated) => {
            account.add_unbudgeted_counted(
                crate::outcome::Purpose::Delegate,
                delegated.usage,
                delegated.cache_misses,
            );
            account.budgeted_tokens = account
                .budgeted_tokens
                .saturating_add(delegated.budgeted_tokens);
            account.requests = account.requests.saturating_add(delegated.requests);
            let kind = delegated.kind;
            let (mut note, stopped, mut bound) = delegate_end::answered_sentences(
                &kind,
                id,
                ended.rounds,
                limit,
                stop.was_honoured(),
                stop.was_asked_by_planner(),
            );
            if !stop.was_honoured() {
                let (said, told) =
                    delegate_end::budget_sentences(budget, delegated.budgeted_tokens, true);
                if !said.is_empty() {
                    note = delegate_end::joined_by_semicolon(note, &said);
                }
                bound.push_str(&told);
            }
            let (note, bound) = did(note, bound);
            let slot = conversation.next_reference();
            let presented = match policy.quarantine(
                "delegate",
                slot,
                &format!("a {kind} delegate"),
                &delegated.report,
                conversation.quarantine(),
            ) {
                Ok(reference) => Presentation::Quarantined(reference),
                Err(refused) => {
                    reporter.delegate_finished(id, note, true, None);
                    return Err(TurnError::Precommit(refused.to_string()));
                }
            };
            let opening = format!(
                "{TOOL_BUDGET_SPENT} {stopped}The {kind} delegate {id}, which reviewed the work \
                 of {of}, has finished.{bound}"
            );
            let (body, reported) =
                told_and_drawn_report(policy, &presented, &delegated.report, &kind, &opening);
            let from = provenance_of(&presented, "delegate report");
            (note, body, false, Some(reported), from)
        }
        Err(_) => {
            let tokens = spent.budgeted_tokens;
            account.add_spent(&spent.under(crate::outcome::Purpose::Delegate));
            let (mut note, body) = delegate_end::unfinished_account(
                &finish,
                ran,
                limit,
                id,
                delegate_end::StoppedBy::of(stop.was_honoured(), stop.was_asked_by_planner()),
            );
            let (said, told) = delegate_end::budget_sentences(budget, tokens, false);
            if !said.is_empty() {
                note = delegate_end::joined_by_comma(note, &said);
            }
            let (note, told) = did(note, told);
            let body = format!("{body}{told}");
            (note, body, true, None, Provenance::Driver)
        }
    };
    reporter.delegate_finished(id, note, failed, reported);
    conversation.push_composed_from(Message::user(body), Composed::Notice, from);
    conversation.observed(policy.context_label());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rejects: a refused, unstarted or stopped line counted as a pass or as a failure that asks
    /// for a repair, and a success not counted as one.
    #[test]
    fn a_line_with_no_exit_status_is_not_a_pass() {
        assert_eq!(attempt_of(None), Attempt::NotRun);
        assert_eq!(attempt_of(Some(&Outcome::Succeeded)), Attempt::Passed);
        let stopped = Outcome::Stopped(std::time::Duration::from_secs(1));
        assert_eq!(attempt_of(Some(&stopped)), Attempt::NotRun);
    }

    /// Rejects: a line that exited non-zero counted as a pass, or as one that did not run and so
    /// sends the delegate back to nothing.
    #[test]
    fn a_line_that_exited_non_zero_is_a_failure() {
        let failed = Outcome::Failed {
            detail: "step 1 exited 1".to_string(),
            confinement: None,
            hardened_python: false,
            carried_directory: None,
        };
        assert_eq!(attempt_of(Some(&failed)), Attempt::Failed);
    }

    /// Rejects: an ending other than a pass treated as finished, and a validation the delegate
    /// never reached reported as absent or passed.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn only_a_pass_leaves_the_work_finished() {
        for ended in [
            ValidationEnded::OutOfRepairs,
            ValidationEnded::OutOfRounds,
            ValidationEnded::NotRun,
            ValidationEnded::RunEnded,
        ] {
            assert!(not_passed(Some(Validated { ended, repairs: 0 })));
        }
        assert!(!not_passed(Some(Validated {
            ended: ValidationEnded::Passed,
            repairs: 0
        })));
        assert!(!not_passed(None));
        let unreached = DelegateValidation {
            validation: Validation::new("test -f done.txt", 2).expect("a validation"),
            repairs: 0,
            attempts: 0,
            result: None,
        }
        .into_result();
        assert_eq!(unreached.ended, ValidationEnded::NotRun);
    }
}
