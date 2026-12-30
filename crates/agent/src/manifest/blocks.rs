//! A stored recipe's `parallel` block ([RECIPE-10](../../../../docs/specs/recipes.md#RECIPE-10)).
//!
//! The model requests are the slow part, so they alone run at the same time. The run's own thread
//! reads and stores; each transform in flight gets a thread, a branch of the policy and the slots
//! to read, and nothing it can change. The gates of its request run on that branch, and what the
//! branches record is replayed into the trail in branch order once they are all back.

use std::collections::{BTreeSet, VecDeque};
use std::ops::Range;

use bravebot_config::Config;
use bravebot_core::cancel::Cancel;
use bravebot_core::event::{RecordingSink, Sink};
use bravebot_core::manifest::{Join, Manifest};
use bravebot_core::policy::Policy;
use bravebot_core::slot::{SlotId, SlotStore};
use bravebot_core::value::Labelled;
use bravebot_net::Egress;

use super::{
    Accounting, Attempt, Done, REGISTRY, account_for, handler_for, run_read, shown_only,
    slot_to_fill, store_transform, transform,
};
use crate::processor::Chat;
use crate::report::{Activity, Reporter};
use crate::shared::{Lent, Spending};
use crate::turn::TurnError;
use crate::workspace::Workspace;

/// What a slot of a failed branch holds under `allSettled`. The driver's own words, so that what a
/// step reads there depends on nothing but which branch failed (RECIPE-11).
const UNFILLED: &str = "No result: the branch that fills this failed.";

/// What a transform on a thread of its own is called with.
pub(super) struct Beside<'a> {
    pub(super) config: &'a Config,
    pub(super) egress: &'a Egress,
    pub(super) session: &'a crate::chatgpt::AccountSession,
    pub(super) model: Option<&'a str>,
    pub(super) cancel: &'a Cancel,
    pub(super) key: Option<&'a Lent<'a, crate::PremiumKey>>,
}

/// The block being run.
pub(super) struct Parallel<'a> {
    pub(super) join: Join,
    pub(super) at_once: usize,
    pub(super) branches: &'a [Range<usize>],
}

/// A branch that has started and not ended.
struct Running {
    range: Range<usize>,
    at: usize,
}

/// Run the branches of one block, at most `at_once` of them at a time.
///
/// Each round takes every started branch through its reads to its next transform, then asks for
/// all those transforms together. A branch whose step fails runs no further. Under `all` no branch
/// is started after that, those already started finish, and the run fails with the first failure.
/// Under `allSettled` every branch runs, and a failed one's slots are filled with [`UNFILLED`] and
/// added to `unfilled`.
#[expect(
    clippy::too_many_arguments,
    reason = "the run state execute holds, passed to the one block that walks it differently"
)]
#[expect(
    clippy::too_many_lines,
    reason = "the rounds of one block, which share its branches' state"
)]
pub(super) fn parallel<S: Sink, R: Reporter>(
    beside: &Beside<'_>,
    block: &Parallel<'_>,
    plan: &Manifest,
    policy: &mut Policy<'_, S>,
    workspace: &Workspace,
    slots: &mut SlotStore,
    unfilled: &mut BTreeSet<SlotId>,
    attempt: &mut Attempt,
    accounting: &mut Accounting,
    reporter: &mut R,
) -> Result<(), TurnError> {
    let mut waiting: VecDeque<Range<usize>> = block.branches.iter().cloned().collect();
    let mut running: Vec<Running> = Vec::new();
    let mut failed: Option<String> = None;
    loop {
        while running.len() < block.at_once && (failed.is_none() || block.join == Join::AllSettled)
        {
            let Some(range) = waiting.pop_front() else {
                break;
            };
            running.push(Running {
                at: range.start,
                range,
            });
        }
        if running.is_empty() {
            break;
        }
        if beside.cancel.is_cancelled() {
            return Err(TurnError::Cancelled { attempts: Some(0) });
        }

        // The reads, up to each branch's next transform, one branch after another.
        let mut asking: Vec<(usize, Activity)> = Vec::new();
        let mut broke: Vec<(Range<usize>, usize, String)> = Vec::new();
        for branch in &mut running {
            while branch.at < branch.range.end {
                let index = branch.at;
                let step = &plan.steps()[index];
                let entry = handler_for(REGISTRY, index, step.tool())?;
                let activity = Activity::running(
                    entry.capability,
                    plan.describe_step_spelled(index, &crate::confirm::shown_name),
                )
                .for_call(crate::report::CallId::next())
                .of_tool(step.tool());
                reporter.tool_started(activity.clone());
                let gated = match &entry.gate {
                    Some(capability) => policy
                        .before_capability(capability.clone())
                        .map_err(|d| d.to_string()),
                    None => Ok(()),
                };
                let ran = gated.and_then(|()| {
                    if step.tool() == "process" {
                        // Read here, before the request: the thread that makes it cannot.
                        crate::tools::materialise(policy, workspace, slots, "process", step.reads())
                            .map(|_| None)
                    } else {
                        run_read(policy, workspace, slots, index, step).map(Some)
                    }
                });
                match ran {
                    Ok(Some(done)) => {
                        finish(plan, index, activity, Ok(done), attempt, reporter);
                        branch.at += 1;
                    }
                    Ok(None) => {
                        asking.push((index, activity));
                        break;
                    }
                    Err(why) => {
                        finish(plan, index, activity, Err(why.clone()), attempt, reporter);
                        broke.push((branch.range.clone(), index, why));
                        branch.at = branch.range.end;
                    }
                }
            }
        }

        // The transforms, together.
        let asked_at = std::time::Instant::now();
        let mut unused = RecordingSink::new();
        let branchable = policy.branch(&mut unused);
        let answers: Vec<_> = std::thread::scope(|scope| {
            let branchable = &branchable;
            let slots = &*slots;
            let threads: Vec<_> = asking
                .iter()
                .map(|(index, _)| {
                    let index = *index;
                    scope.spawn(move || {
                        let mut record = RecordingSink::new();
                        let mut own = branchable.branch(&mut record);
                        let mut spending = beside.key.map(|key| Spending::new(key));
                        let mut chat = Chat::new(beside.config, beside.egress, beside.session)
                            .spending(spending.as_mut())
                            .on(beside.model)
                            .stoppable_by(beside.cancel);
                        let answered = transform(
                            &mut own,
                            &mut chat,
                            slots,
                            index,
                            &plan.steps()[index],
                            shown_only(plan, index),
                        );
                        drop(own);
                        (answered, record)
                    })
                })
                .collect();
            threads
                .into_iter()
                .map(|thread| {
                    thread
                        .join()
                        .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
                })
                .collect()
        });
        accounting.elapsed.inference += asked_at.elapsed();

        for ((index, activity), (answered, record)) in asking.into_iter().zip(answers) {
            policy.rejoin(record);
            let stored = account_for(answered, accounting, reporter).and_then(|answered| {
                let out_slot = slot_to_fill(&plan.steps()[index])?;
                let note = store_transform(policy, slots, &out_slot, answered)?;
                Ok(Done {
                    note,
                    ..Done::default()
                })
            });
            let Some(branch) = running
                .iter_mut()
                .find(|branch| branch.range.contains(&index))
            else {
                continue;
            };
            match stored {
                Ok(done) => {
                    finish(plan, index, activity, Ok(done), attempt, reporter);
                    branch.at += 1;
                }
                Err(why) => {
                    finish(plan, index, activity, Err(why.clone()), attempt, reporter);
                    broke.push((branch.range.clone(), index, why));
                    branch.at = branch.range.end;
                }
            }
        }

        // A stop ends the run here, so that a request it cut short is not read as a failed branch.
        if beside.cancel.is_cancelled() {
            return Err(TurnError::Cancelled { attempts: Some(0) });
        }

        for (range, index, why) in broke {
            match block.join {
                Join::All => {
                    failed.get_or_insert_with(|| format!("step {}: {why}", index + 1));
                }
                Join::AllSettled => fill(policy, slots, unfilled, &plan.steps()[range])
                    .map_err(TurnError::Precommit)?,
            }
        }
        running.retain(|branch| branch.at < branch.range.end);
    }
    match failed {
        Some(failure) => Err(TurnError::Precommit(failure)),
        None => Ok(()),
    }
}

/// Put the driver's sentence in every slot a failed branch was to fill, over whatever it had.
fn fill<S: Sink>(
    policy: &mut Policy<'_, S>,
    slots: &mut SlotStore,
    unfilled: &mut BTreeSet<SlotId>,
    steps: &[bravebot_core::manifest::Step],
) -> Result<(), String> {
    for slot in steps.iter().filter_map(|step| step.out_slot()) {
        slots.reopen(slot);
        let said = Labelled::trusted(UNFILLED.to_string());
        policy
            .quarantine("process", slot.clone(), "a failed branch", &said, slots)
            .map_err(|d| d.to_string())?;
        unfilled.insert(slot.clone());
    }
    Ok(())
}

/// Report how a step of a branch ended, and keep it in the run's record.
fn finish<R: Reporter>(
    plan: &Manifest,
    index: usize,
    activity: Activity,
    outcome: Result<Done, String>,
    attempt: &mut Attempt,
    reporter: &mut R,
) {
    match outcome {
        Ok(done) => {
            attempt.stepped(plan, index, &done.note);
            reporter.tool_finished(activity.done(done.note));
        }
        Err(failure) => {
            attempt.stepped(plan, index, &format!("FAILED, {failure}"));
            reporter.tool_finished(activity.failed(failure));
        }
    }
}
