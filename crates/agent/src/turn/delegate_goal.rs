//! The judge a delegate with a goal answers to before it may finish.
//!
//! A delegate's goal is a condition its parent or its definition set. When the delegate answers,
//! the driver puts the condition and the delegate's own transcript to the same judge `/goal` uses.
//! Where the condition holds the delegate finishes. Where it does not, the judge's reason goes
//! back as a user turn and the delegate runs another round, up to
//! [`crate::goal::DELEGATE_GOAL_MAX_ROUNDS`] times. The judge's tokens count against the
//! delegate's own budget. Where the run is a replay (BRAVEBOT_SWARM_REPLAY) no judge is asked, the
//! delegate is sent back while answers are still recorded for it and finishes when none are, and
//! the goal reports no outcome.
//!
//! Which of the six endings happened is the driver's decision from the verdict and the budget.
//! The judge's reason goes to the planner's sentence alone: it is never in the person's note and
//! never written to the audit trail.

use bravebot_aichat::Completion;
use bravebot_aichat::protocol::Message;
use bravebot_core::event::Sink;
use bravebot_core::policy::Policy;
use bravebot_core::value::Labelled;

use super::{Inputs, State, TurnError, record_answer};
use crate::conversation::{Composed, Conversation};
use crate::goal::{self, DelegateGoalResult, GoalOutcome, Settled};
use crate::request_view::Provenance;

/// The goal of the delegate this turn is, and what became of it.
pub(super) struct DelegateGoal {
    /// The condition and the rounds sent back so far.
    running: goal::Running,
    /// The answer, once it has been put into the conversation for the judge to read and the turn is
    /// over, so the end of the turn does not record it a second time.
    pub(super) recorded: Option<Labelled<String>>,
    /// How the goal ended, once it has.
    pub(super) result: Option<DelegateGoalResult>,
    /// The tool calls the delegate has made since it was last judged, a count the driver holds.
    /// Taken at each judgement, so a round that made none is idle (GOAL-20).
    pub(super) calls: usize,
}

impl DelegateGoal {
    /// The goal a delegate was given, if it was given one.
    pub(super) fn of(task: &super::Task) -> Option<Self> {
        let condition = task.delegate.as_ref()?.goal()?;
        Some(Self {
            running: goal::Running::begin_capped(
                condition.to_string(),
                0,
                goal::DELEGATE_GOAL_MAX_ROUNDS,
            ),
            recorded: None,
            result: None,
            calls: 0,
        })
    }

    fn end(&mut self, outcome: GoalOutcome) {
        self.result = Some(DelegateGoalResult {
            outcome,
            rounds: self.running.rounds(),
        });
    }

    /// The ending where no verdict was read: the last reason the judge gave where it gave one, so
    /// the delegate that was sent back with it is told it again, and otherwise that the judge was
    /// unavailable. A reason that is empty is the judge's own bare `NOT MET`, and stays one.
    fn without_a_verdict(&self) -> GoalOutcome {
        match self.running.last_reason() {
            Some(reason) => GoalOutcome::GaveUp {
                reason: reason.to_string(),
            },
            None => GoalOutcome::JudgeUnavailable,
        }
    }

    /// The ending where no judge is asked because no tools are left: the judge's last reason
    /// where there is one, and the sentence for no tools where there is none, so no sentence says
    /// a judge was unreachable that was never asked.
    fn without_tools(&self) -> GoalOutcome {
        match self.running.last_reason() {
            Some(reason) => GoalOutcome::GaveUp {
                reason: reason.to_string(),
            },
            None => GoalOutcome::NoToolsLeft,
        }
    }
}

/// Whether the delegate was stopped, by a cancelled turn or by a person's stop of this delegate.
fn stopped(inputs: &Inputs<'_>) -> bool {
    inputs.cancel.is_cancelled()
        || inputs
            .task
            .stop
            .as_ref()
            .is_some_and(|stop| stop.is_requested())
}

/// Count what the attempts of a failed judge request that completed cost, which is spent whether or
/// not the reply was usable, and write the line for it where the run is recorded.
fn charge_a_failed_judge<S: Sink>(
    state: &mut State<'_>,
    policy: &mut Policy<'_, S>,
    failure: &goal::GoalError,
) {
    if let goal::GoalError::Chat(backend) = failure
        && let Some(usage) = backend.completed_usage()
    {
        charge_the_judge(state, policy, usage, false);
    }
}

/// Count what a judge request cost against the delegate and write its `goal` line of the record,
/// where the run is recorded, with whether the request got a reply, of whatever kind, and not
/// whether the reply could be read.
fn charge_the_judge<S: Sink>(
    state: &mut State<'_>,
    policy: &mut Policy<'_, S>,
    usage: bravebot_aichat::protocol::Usage,
    answered: bool,
) {
    state
        .account
        .add_request(crate::outcome::Purpose::Goal, usage);
    crate::swarm_record::note_spend(
        state.swarm_record.as_ref(),
        policy,
        state.steps,
        crate::outcome::Purpose::Goal,
        usage,
        answered,
    );
}

/// What to do about an answer.
pub(super) enum Step {
    /// The delegate is finished: take this answer as its report.
    Finish,
    /// The reason went back as a user turn: ask the delegate again.
    SendBack,
}

/// Judge a delegate's answer against its goal, where it has one.
///
/// A delegate with no goal finishes, with nothing recorded and nothing asked.
pub(super) fn after_an_answer<S: Sink>(
    inputs: Inputs<'_>,
    state: &mut State<'_>,
    policy: &mut Policy<'_, S>,
    conversation: &mut Conversation,
    completion: &Completion,
) -> Result<Step, TurnError> {
    let Some(mut held) = state.goal.take() else {
        return Ok(Step::Finish);
    };
    let step = judge(inputs, state, policy, conversation, completion, &mut held);
    state.goal = Some(held);
    step
}

/// The user turn a replayed send-back pushes: a fixed sentence of the driver's, with no model text
/// and no reason, since no judge was asked. The replay sends it to no model, so it only keeps the
/// transcript in the order a live run has, an answer and then a turn that asks again.
const REPLAYED_SEND_BACK: &str = "Carry on.";

/// What a delegate answered from a replay does with an answer: it is sent back, with no judge
/// asked and no spend, while answers are still recorded for it, and it finishes where none are, with
/// no goal outcome (DELEGATE-64, DELEGATE-70). The queue is finite, so the sends back end.
fn replayed_answer<S: Sink>(
    state: &mut State<'_>,
    policy: &mut Policy<'_, S>,
    conversation: &mut Conversation,
    completion: &Completion,
) -> Result<Step, TurnError> {
    if !crate::swarm_record::answers_remain(state.swarm_record.as_ref(), policy) {
        return Ok(Step::Finish);
    }
    record_answer(
        policy,
        conversation,
        &completion.content,
        state.answering(&[]),
    )?;
    conversation.push_composed_from(
        Message::user(REPLAYED_SEND_BACK.to_string()),
        Composed::Notice,
        Provenance::Driver,
    );
    Ok(Step::SendBack)
}

fn judge<S: Sink>(
    inputs: Inputs<'_>,
    state: &mut State<'_>,
    policy: &mut Policy<'_, S>,
    conversation: &mut Conversation,
    completion: &Completion,
    held: &mut DelegateGoal,
) -> Result<Step, TurnError> {
    let Inputs {
        config,
        egress,
        task,
        cancel,
        ..
    } = inputs;
    // Stopped by a person: the run ends as it is, and nothing is judged or spent on it.
    if stopped(&inputs) {
        return Ok(Step::Finish);
    }
    // A delegate answered from a replay is sent to no model, and the judge is one, so no judge is
    // asked and nothing is spent on one. The delegate is sent back while answers are still
    // recorded for it, so that its later rounds replay, and finishes at its last recorded answer
    // with no goal outcome, as one that was never judged does (DELEGATE-64, DELEGATE-70). The end
    // of the turn records the answer it finishes with.
    if crate::swarm_record::replays(state.swarm_record.as_ref(), policy) {
        return replayed_answer(state, policy, conversation, completion);
    }
    let budget = task.delegate.as_ref().and_then(|spec| spec.budget());
    let spent =
        |state: &State<'_>| budget.is_some_and(|most| state.account.budgeted_tokens >= most);

    // The judge reads the answer as part of the transcript, so it goes in first. Where the delegate
    // is sent back it stays there, as any earlier answer does.
    let answer = record_answer(
        policy,
        conversation,
        &completion.content,
        state.answering(&[]),
    )?;
    if spent(state) {
        held.end(GoalOutcome::BudgetSpent);
        held.recorded = Some(answer);
        return Ok(Step::Finish);
    }
    // No judge is asked where there is no round left to send the delegate back to: its tools are
    // gone, on its limiting round or in the wrap-up before its token limit, so another request
    // would be the same answer (DELEGATE-70).
    if !state.may_call_tools {
        let outcome = held.without_tools();
        held.end(outcome);
        held.recorded = Some(answer);
        return Ok(Step::Finish);
    }

    let check = goal::Check::of(conversation, held.running.condition(), state.worked.work);
    let mut chat = crate::processor::Chat::new(config, egress, task.account_session())
        .spending(state.subscription.as_mut())
        .on(state.turn_model.as_deref())
        .stoppable_by(cancel);
    let judged = goal::assess(policy, &mut chat, check);
    let verdict = match judged {
        Ok(assessed) => {
            // The judge's request is the delegate's own spend, so its budget counts it.
            charge_the_judge(state, policy, assessed.usage, true);
            // The stop is a flag nothing signals to the request, so it normally completes. A stop
            // that landed while it was out is a stop whatever the verdict says: the delegate
            // finishes with the answer it gave and no goal outcome, and its task is `stopped`
            // (DELEGATE-70).
            if stopped(&inputs) {
                held.recorded = Some(answer);
                return Ok(Step::Finish);
            }
            assessed.verdict
        }
        Err(failure) => {
            charge_a_failed_judge(state, policy, &failure);
            // A stop that landed while the request was out is a stop, which reports no goal
            // outcome (DELEGATE-70), and not a judge that could not be reached.
            if stopped(&inputs) {
                return Err(TurnError::Cancelled { attempts: None });
            }
            // Nothing the judge could say is known, and what the failure said is not kept.
            let outcome = held.without_a_verdict();
            held.end(outcome);
            held.recorded = Some(answer);
            return Ok(Step::Finish);
        }
    };

    // The calls the delegate made since it was last judged, so that three answers in a row with
    // none stop it, as they stop `/goal` (GOAL-20).
    let tool_calls = std::mem::take(&mut held.calls);
    let mut slot = Some(held.running.clone());
    let settled = goal::settle(&mut slot, Ok(verdict), tool_calls);
    let outcome = match settled {
        Settled::Met { .. } => GoalOutcome::Met,
        Settled::Impossible { .. } => GoalOutcome::Never,
        // No verdict was read, so the delegate gave up with the last reason it was sent back with.
        Settled::Unreadable | Settled::Quarantined | Settled::Failed { .. } | Settled::Ignored => {
            held.without_a_verdict()
        }
        // A stalled delegate has no ending of its own: it gave up, with the last reason.
        Settled::Spent { reason, .. } | Settled::Stalled { reason } => {
            GoalOutcome::GaveUp { reason }
        }
        Settled::CarryOn { prompt, .. } => {
            if spent(state) {
                GoalOutcome::BudgetSpent
            } else {
                // Only a round actually sent back is counted.
                if let Some(running) = slot {
                    held.running = running;
                }
                conversation.push_composed_from(
                    Message::user(prompt),
                    Composed::Notice,
                    Provenance::Driver,
                );
                return Ok(Step::SendBack);
            }
        }
    };
    // `settle` ends a goal that was not sent back, so the rounds are the ones sent.
    held.end(outcome);
    held.recorded = Some(answer);
    Ok(Step::Finish)
}
