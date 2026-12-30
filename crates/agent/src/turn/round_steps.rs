//! The steps of a turn's round loop that decide from the turn's own state: a status, a count, a
//! flag the driver set, the category of an error.
//!
//! None reads a file's content, labels anything or declassifies anything, which is why they can
//! live apart from the blocks of `one_turn` that present a tool's result and record the planner's
//! own turn. Each moves a block of the loop unchanged and takes what the block used as parameters.
//!
//! This file holds a `t!` lookup for the person (`limit_the_tools`) beside text for the planner,
//! so it stays off `PLANNER_FACING` in `tests/audience.rs`.

use bravebot_aichat::protocol::{ChatRequest, Effort, Message, Tool, ToolCall};
use bravebot_config::Config;
use bravebot_core::cancel::Cancel;
use bravebot_core::event::Sink;
use bravebot_core::policy::{AfterCeilingStop, Policy};
use bravebot_i18n::t;
use bravebot_net::Egress;
use std::time::Instant;

use super::{
    Inputs, LimitReached, Plan, ROUNDS_AFTER_WRITING_BEFORE_RUNNING, ROUNDS_BEFORE_LIST_REMINDER,
    ROUNDS_BEFORE_WRITING, ReadOutputIs, Running, State, TOOL_BUDGET_SPENT, Task, TurnError,
    Worked, Working, adopt_and_say, collect_delegates, collect_jobs, fire_hooks,
    narrate_between_calls, note_rules_added, record_answer, rule_notices, say_prompt_notices,
    show_what_running_jobs_have_printed, stopped_at, take_interjections, take_session_messages,
    take_team_messages, tell_of_kept_jobs, time_limit_reached, token_limit_reached,
    wait_for_a_wake,
};
use crate::backend::BackendError;
use crate::confirm::Confirmer;
use crate::conversation::{Composed, Conversation};
use crate::outcome::Work;
use crate::report::{DelegateId, Phase, Reporter};
use crate::request_view::{Prompt, Provenance, RequestView};
use crate::timing::Elapsed;
use crate::tools;
use crate::workspace::Workspace;
use bravebot_aichat::{Completion, Subscription};

/// What a round sends in place of a request where the run is a replay: the next answer recorded for
/// this delegate, or the refusal where the record holds none, and `None` where the run is no replay
/// and the request goes to its model as always (BRAVEBOT_SWARM_REPLAY).
///
/// The recorded answer is handed back as a completion carrying the transport's label, so the round
/// adopts it through `adopt_model_output` as it does a real one and the kernel computes its label.
/// The label the record stored first bounds the context that computation reads, so the answer is
/// never labelled better than the recorded one was (LABEL-7).
///
/// Decided from the delegate's id and whether an answer is left, never from what an answer says.
pub(crate) fn replayed_reply<S: Sink>(
    record: Option<&crate::swarm_record::SwarmRecord>,
    sent_to: &mut Option<(String, String)>,
    policy: &mut Policy<'_, S>,
    model: &str,
) -> Result<Option<Completion>, TurnError> {
    use crate::swarm_record::Replayed;
    match crate::swarm_record::next_replayed(record, policy) {
        Replayed::Off => Ok(None),
        Replayed::Exhausted => Err(TurnError::Precommit(t!(swarm_replay_exhausted).to_string())),
        Replayed::Unusable => Err(TurnError::Precommit(t!(swarm_replay_unusable).to_string())),
        Replayed::Answer(recorded) => {
            *sent_to = Some((recorded.provider.clone(), recorded.model.clone()));
            policy.bound_replayed_answer_by(recorded.label);
            Ok(Some(recorded.as_completion(model)))
        }
    }
}

/// What the person is told when a reply reached the output ceiling and the planner is asked again
/// (TURN-7). A turn with no tools left is asked for a shorter answer rather than for the work, and
/// a request sent at a lower effort level after a thinking stop names both levels.
pub(super) fn ceiling_stop_narration(
    cut_off: &bravebot_aichat::CutOff,
    may_call_tools: bool,
    lowered: Option<Lowered>,
) -> String {
    use bravebot_aichat::OpenCall;
    let tokens = cut_off.ceiling;
    if !may_call_tools {
        return t!(ceiling_stop_answer_now, tokens = tokens);
    }
    match (&cut_off.call, cut_off.thought) {
        (
            Some(OpenCall {
                tool: Some(tool), ..
            }),
            _,
        ) => {
            t!(ceiling_stop_in_call, tokens = tokens, tool = tool.as_str())
        }
        (Some(OpenCall { tool: None, .. }), _) => t!(ceiling_stop_in_a_call, tokens = tokens),
        (None, true) => match lowered {
            Some(Lowered { from, to }) => t!(
                ceiling_stop_thinking_lower,
                tokens = tokens,
                level = from.as_str(),
                lower = to.as_str()
            ),
            None => t!(ceiling_stop_thinking, tokens = tokens),
        },
        (None, false) => t!(ceiling_stop_silent, tokens = tokens),
    }
}

/// What the person is told when a reply the output ceiling stopped is the turn's answer. A call it
/// was writing is named, since the text reads as though the work it announces was done.
pub(super) fn answer_stopped_narration(cut_off: &bravebot_aichat::CutOff) -> String {
    use bravebot_aichat::OpenCall;
    let tokens = cut_off.ceiling;
    match &cut_off.call {
        Some(OpenCall {
            tool: Some(tool), ..
        }) => t!(
            ceiling_stop_ends_in_call,
            tokens = tokens,
            tool = tool.as_str()
        ),
        Some(OpenCall { tool: None, .. }) => t!(ceiling_stop_ends_in_a_call, tokens = tokens),
        None => "the model reached its output limit, so this answer stops where it did. \
                 What it wrote is kept; raise BRAVEBOT_OUTPUT_BUDGET or ask for less in one turn"
            .to_string(),
    }
}

/// Put a reply the output ceiling stopped in the trail, with what the turn did about it (TURN-7).
pub(super) fn record_ceiling_stop<S: Sink>(
    policy: &mut Policy<'_, S>,
    round: usize,
    cut_off: &bravebot_aichat::CutOff,
    then: AfterCeilingStop,
) {
    policy.record_ceiling_stop(
        round,
        cut_off.ceiling,
        cut_off
            .call
            .as_ref()
            .map(|call| (call.tool.as_deref(), call.arguments)),
        cut_off.thought,
        then,
    );
}

/// What the planner is told after a reply of its own reached the output ceiling (TURN-7).
///
/// Made from the stop's structure and the request's own spelling of a tool it offered, so nothing
/// the reply wrote reaches the line. The remedy follows from what the reply was writing: a file
/// too big for one reply is written in parts, with the write tools `request` offered, and a reply
/// that spent the ceiling thinking is asked to act sooner.
pub(super) fn after_a_ceiling_stop(
    cut_off: &bravebot_aichat::CutOff,
    request: &ChatRequest,
    may_call_tools: bool,
) -> String {
    use bravebot_aichat::OpenCall;
    let ceiling = cut_off.ceiling;
    let stopped = match (&cut_off.call, cut_off.thought) {
        (
            Some(OpenCall {
                tool: Some(tool), ..
            }),
            _,
        ) => {
            format!("while writing a call to {tool}, so the call was not made")
        }
        (Some(OpenCall { tool: None, .. }), _) => {
            "while writing a tool call, so the call was not made".to_string()
        }
        (None, true) => "while thinking, before it said or did anything".to_string(),
        (None, false) => "before it said or did anything".to_string(),
    };
    let next = match &cut_off.call {
        _ if !may_call_tools => "Answer now, in fewer words.".to_string(),
        Some(OpenCall {
            tool: Some(tool), ..
        }) if tools::writes_a_file(tool) => format!(
            "Nothing was written. Make the same change {}",
            in_smaller_calls(request)
        ),
        Some(_) => {
            "Make it again with less in it, in smaller calls each well under the limit.".to_string()
        }
        // A reply that thought until the ceiling may have been planning a file too big for one
        // reply, so it is told how to write one, where the request offered a tool that writes.
        None if cut_off.thought
            && (request.offered("write_file").is_some()
                || request.offered("edit_file").is_some()) =>
        {
            format!(
                "Think less before you act: make the next call now. Write a large file {}",
                in_smaller_calls(request)
            )
        }
        None if cut_off.thought => "Think less before you act: make the next call now.".to_string(),
        None => "Make the next call now, or give a shorter answer.".to_string(),
    };
    format!(
        "{TOOL_BUDGET_SPENT} Your last reply reached the output limit of {ceiling} tokens \
         {stopped}. {next}"
    )
}

/// How a file too big for one reply is written instead, naming only the write tools `request`
/// offered, so a planner is never told of a tool it does not have.
fn in_smaller_calls(request: &ChatRequest) -> &'static str {
    match (
        request.offered("write_file").is_some(),
        request.offered("edit_file").is_some(),
    ) {
        (true, true) => {
            "in smaller calls, each well under the limit: split it across several files, or write \
             the first part and add the rest with edit_file."
        }
        (true, false) => {
            "in smaller calls, each well under the limit: split it across several files."
        }
        _ => "in smaller calls, each well under the limit.",
    }
}

/// The effort level a request was going to be sent at and the one below it that the next request
/// is sent at instead, after a reply that thought until the ceiling (TURN-7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Lowered {
    pub(super) from: Effort,
    pub(super) to: Effort,
}

/// The level the request after this stop goes out at in place of `effort`, where it is lowered:
/// after a reply that thought until the ceiling with no call open, one level below `effort`.
/// Nothing where no level was asked for, where it is already the lowest, or where the level the
/// model is sent does not follow the request's ([`level_is_fixed`]), since the person and the
/// trail would then be told of a lower level no service was sent.
///
/// One level lower rather than no level: on Anthropic and Bedrock a request with no level turns
/// thinking off or to the model's default, which is a larger change than the stop asks for. Not
/// the way BACKEND-22 gives a level up, so nothing is remembered as refused.
///
/// Decided from the stop's structure and the turn's own level, so nothing the reply wrote is read.
pub(super) fn lowered_after(
    cut_off: &bravebot_aichat::CutOff,
    effort: Option<Effort>,
    level_is_fixed: bool,
) -> Option<Lowered> {
    if cut_off.call.is_some() || !cut_off.thought || level_is_fixed {
        return None;
    }
    let from = effort?;
    Some(Lowered {
        from,
        to: one_level_lower(Some(from))?,
    })
}

/// Whether the level `model` is sent stays what it is whatever a request asks for: the ChatGPT
/// account, which is sent the level its session began with (CHATGPT-10), and a model sent no level
/// at all, one that refused the field or the xAI account, which is never sent one (BACKEND-22,
/// XAI-16). Both are the configuration's and the transport's own state, not content.
pub(super) fn level_is_fixed(config: &Config, model: &str) -> bool {
    config.chatgpt_model(model).is_some() || crate::backend::refused_a_level(config, model)
}

/// What the trail records the turn did about a stop it asks about again.
pub(super) fn asked_again(lowered: Option<Lowered>) -> AfterCeilingStop {
    match lowered {
        Some(Lowered { from, to }) => AfterCeilingStop::AskedAgainAtLowerEffort {
            from: from.as_str(),
            to: to.as_str(),
        },
        None => AfterCeilingStop::AskedAgain,
    }
}

/// Tell the person and the planner of a ceiling stop the turn asks about again (TURN-7), and set
/// the level the next request goes out at where `lowered_after` lowered it.
///
/// The one implementation for a stop that wrote nothing and a stop after text, so both ask alike.
pub(super) fn ask_after_a_ceiling_stop<R: Reporter>(
    conversation: &mut Conversation,
    reporter: &mut R,
    retries: &mut Retries,
    cut_off: &bravebot_aichat::CutOff,
    request: &ChatRequest,
    may_call_tools: bool,
    lowered: Option<Lowered>,
) {
    reporter.narration(ceiling_stop_narration(cut_off, may_call_tools, lowered));
    conversation.push_composed_from(
        Message::user(after_a_ceiling_stop(cut_off, request, may_call_tools)),
        Composed::Notice,
        Provenance::Driver,
    );
    retries.effort_for_the_next_request = lowered.map(|lowered| lowered.to);
}

/// The level below `effort`, or none where no level was asked for or it is already the lowest.
///
/// `max` steps to `high`, not to `xhigh`. Nothing in the clients or the specs shows that a model
/// taking `max` takes `xhigh`: the Anthropic and Bedrock clients send the word as it is, and the
/// levels BACKEND-22 records OpenAI's models taking differ by model. A model that refused the
/// lowered level would be remembered as refusing every level for the process (BACKEND-22), which
/// TURN-7 rules out. `high` is a level each reasoning model BACKEND-22 records took.
fn one_level_lower(effort: Option<Effort>) -> Option<Effort> {
    match effort? {
        Effort::Max | Effort::Xhigh => Some(Effort::High),
        Effort::High => Some(Effort::Medium),
        Effort::Medium => Some(Effort::Low),
        Effort::Low => None,
    }
}

/// What a round does before its request goes out: stop if the turn was stopped, say a change of
/// mode, bring in a rule a file matched, take back what finished while the last round ran, hold
/// to the budgets and the limits, and compact when the conversation is due for it.
///
/// Each step decides from the turn's own state or hands what it carries to an effect. The
/// system prompt a rule grows stays in `grown`, which the caller reads to build the request.
#[expect(
    clippy::too_many_arguments,
    reason = "the arguments are the turn's inputs and plan, its state, and each collaborator the steps before a request lend to an effect"
)]
#[expect(
    clippy::too_many_lines,
    reason = "the steps before a request are taken in order from one state, and were one block of run_rounds"
)]
pub(super) fn before_a_request<S: Sink, C: Confirmer, R: Reporter>(
    inputs: Inputs<'_>,
    plan: &Plan<'_>,
    state: &mut State<'_>,
    policy: &mut Policy<'_, S>,
    conversation: &mut Conversation,
    reporter: &mut R,
    confirmer: &mut C,
    delegates: &mut Vec<Working<'_>>,
    waits: &mut crate::timing::DelegateWait,
    grown: &mut Option<(Prompt, String)>,
) -> Result<(), TurnError> {
    let Inputs {
        config,
        egress,
        workspace,
        task,
        cancel,
        hooks,
        plugin_hooks,
        ..
    } = inputs;
    let read_output_is = || super::setup::read_output_is(task, plan.offers_read_output);
    // Checked before each request rather than mid-flight: a request already on the wire has
    // to finish, but nothing new needs to start.
    if cancel.is_cancelled() {
        return Err(TurnError::Cancelled { attempts: Some(0) });
    }

    // The mode the person last chose applies to this turn as it runs (MODE-8). The
    // prompt was written in the one the turn started in, so a change that matters to
    // the planner is said to it before the next request. The first request of a turn also
    // retracts a plan-mode notice an earlier turn left in the conversation, since the prompt
    // says nothing for a mode other than plan.
    let chosen = task.permission_mode.get();
    // In the order they were made, once each, before the notice that follows from them (TRACE-12).
    if task.delegate.is_none() {
        task.permission_mode
            .record_into(policy, task.quarantine_off);
    }
    if let Some(notice) = state.told_mode.change_notice(chosen) {
        // A notice is only ever into plan mode or out of it, so the conversation now says plan
        // mode is on exactly when the mode chosen is plan. The tag carries that, so the record is
        // dropped with the notice.
        conversation.push_composed_from(
            Message::user(&notice),
            Composed::ModeNotice {
                plan: chosen == crate::permission_mode::PermissionMode::Plan,
            },
            Provenance::Driver,
        );
    }
    state.told_mode = chosen;

    // The sandbox mode the person last chose applies to this turn as it runs (SANDBOX-22). The
    // `run` description was written in the one the turn started in, so a change is said to the
    // planner before the next request, in words the driver wrote from the two modes.
    let sandbox = task.sandbox.get();
    if let Some(notice) = crate::confine::change_notice_for(
        state.told_sandbox,
        sandbox,
        crate::confine::RunStatement {
            confine_runs: task.confine_runs,
            requests_offered: tools::requests_are_accepted(
                task.confine_runs,
                sandbox,
                tools::workspace_is_trusted(policy, workspace),
            ) && task.permission_mode.answers_requests(),
            request_path_listed: state.beside.holds(tools::Named::RequestPath),
            askable: crate::confine::Askable::nobody_when(task.permission_mode.nobody_to_ask()),
        },
    ) {
        conversation.push_composed_from(
            Message::user(&notice),
            Composed::Notice,
            Provenance::Driver,
        );
    }
    state.told_sandbox = sandbox;

    // A file the last round read or wrote may match the paths of a rule held back. The rule is
    // appended to the system prompt before this request goes out, after every byte the last
    // one carried, and the person is told which file brought it (INSTR-16).
    //
    // Not on the first request of a turn whose system prompt is its parent's (DELEGATE-35). That
    // prompt is the parent's as it stood when the call started this turn, and until this turn has
    // run a call of its own the only files in the touch record it shares with the parent are ones
    // the parent touched, in the round that started this turn. A rule taken from one of those here
    // would be in this request exactly when the parent's round landed the touch first, which is a
    // race between the two threads. The take is skipped rather than the rule dropped, so the next
    // request of this turn, after it has run a round of its own, takes it as any turn does.
    let inherited_first_request = task.inherited.is_some() && state.steps == 0;
    let loaded = match inherited_first_request {
        true => Vec::new(),
        false => state.held_rules.take_for(workspace),
    };
    if !loaded.is_empty() {
        let (system, system_text) =
            grown.get_or_insert_with(|| (plan.system.clone(), plan.system_text.clone()));
        for loaded in &loaded {
            for (provenance, text) in crate::preamble::rule_pieces(loaded) {
                system.push(provenance, text);
            }
        }
        *system_text = system.text();
        for notice in rule_notices(workspace, task.delegate.is_none(), &loaded) {
            reporter.notice(notice.message.clone());
            state.notices.push(notice);
        }
        note_rules_added(workspace, &loaded);
    }

    // Whatever finished while the last round was running, before the planner is asked what to
    // do next. Waiting for none of them: one that is still working is left working, which is
    // the whole of what starting them separately buys.
    collect_delegates(
        delegates,
        policy,
        conversation,
        reporter,
        &mut state.account,
        false,
        waits,
        &mut state.spent,
        state.hook_notices,
        &mut state.worked,
        state.steps,
        state.beside,
    )?;

    // After the collection above, which adds what a finished delegate spent, so a delegate
    // whose child took it past its budget goes to the planner's next request without tools.
    stop_at_token_budget(
        &mut state.may_call_tools,
        task,
        state.account.budgeted_tokens,
        reporter,
        conversation,
    );

    // Once, after that stop, from the same counts (DELEGATE-29): a delegate the stop just left
    // with no tools is not also told it is near the end. Here rather than after the round so that
    // what a child spent, collected above, counts toward it as well.
    warn_near_token_budget(
        state.may_call_tools,
        &mut state.warned_of_token_budget,
        task,
        state.steps,
        state.account.budgeted_tokens,
        state.account.context_tokens,
        conversation,
    );

    reporter.spent(crate::outcome::Spent {
        timing: state.spent.finish(&state.account),

        ..state.account
    });

    // And whatever exited while it was running, for the same reason and in the same place:
    // the finish of a background job is news the turn is told rather than something the
    // planner has to remember to ask about (CMDLINE-14). A job whose latest look asked to read
    // has its account released as that look was (RUN-22), with the check's cost the turn's.
    let mut stopped = None;
    collect_jobs(
        &|| procedure_change(workspace),
        state.jobs,
        task.output_cap.unwrap_or(tools::OUTPUT_CAP),
        !task.permission_mode.get().answers_a_run_unasked(),
        read_output_is(),
        state.beside,
        policy,
        conversation,
        reporter,
        &mut state.worked,
        state.steps,
        &mut |policy, slots, reporter, slot| {
            let mut chat = crate::processor::Chat::new(config, egress, task.account_session())
                .spending(state.subscription.as_mut())
                .on(state.turn_model.as_deref())
                .stoppable_by(cancel);
            let released = tools::read_in_the_result(
                policy,
                slots,
                task.permission_mode.get(),
                task.auto_vetting,
                &mut *confirmer,
                &mut chat,
                reporter,
                &mut state.objections,
                slot,
            );
            if let Some(interval) = released.waited {
                reporter.inference_interval(interval);
                state.spent.inference += interval.duration();
            }
            state.account.add_unbudgeted_call(
                crate::outcome::Purpose::Check,
                released.usage,
                released.completed,
            );
            crate::swarm_record::note_spend(
                state.swarm_record.as_ref(),
                policy,
                state.steps,
                crate::outcome::Purpose::Check,
                released.usage,
                released.completed,
            );
            if released.stopped.is_some() {
                stopped = released.stopped;
            }
            reporter.spent(crate::outcome::Spent {
                timing: state.spent.finish(&state.account),
                ..state.account
            });
            released.text
        },
    )?;
    // A stop during the check ends the turn once the account is in the conversation, as one
    // during a run's release does. The slot stays quarantined and unrefused.
    if let Some(stopped) = stopped {
        return Err(TurnError::Cancelled {
            attempts: stopped.attempts,
        });
    }

    show_what_running_jobs_have_printed(state.jobs, policy, reporter);

    // Once, after the finishes above, so what is left is what is still going: a job
    // the session kept from an earlier turn is something the planner has no other way
    // to know is there (RUN-15).
    if !std::mem::replace(&mut state.told_of_kept_jobs, true) {
        tell_of_kept_jobs(state.jobs, state.beside, conversation);
    }

    // Once, beside the jobs and for the same reason: what earlier turns left open is gone from
    // what the planner reads once it is compacted away (OPEN-4). The running jobs are the ones
    // still running now, after the finishes above, so a job whose finish was just told is not
    // also named as running, and a set left with nothing open tells nothing.
    if let Some(mut loops) = state.open_loops.take() {
        loops.running_jobs = state
            .jobs
            .running_now()
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        if let Some(said) = loops.to_the_planner() {
            conversation.push_composed_from(
                Message::user(format!("{TOOL_BUDGET_SPENT} {said}")),
                Composed::Notice,
                Provenance::Driver,
            );
        }
    }

    // And whatever another session sent, in the same place and for the same reason: it
    // reaches the planner at the start of a request, so a session with no turn running
    // keeps it until a person starts one (MSG-6).
    take_session_messages(task, policy, conversation, reporter)?;
    take_team_messages(task, policy, conversation)?;

    // Before anything new is sent, compaction included, since a summary is a request that
    // spends tokens (TURN-8). A delegate's own task carries no limit: what it spends
    // reaches this total when it is collected, and the person is asked once, here.
    {
        let mut asking = crate::confirm::Timed::new(confirmer);
        let held = crate::spend_limit::hold(
            &task.spend_limit,
            task.spent_before.saturating_add(state.account.tokens),
            state.steps,
            policy,
            &mut asking,
            reporter,
        );
        state.spent.stalled += asking.waited();
        if held == crate::spend_limit::Held::Stop {
            return Err(TurnError::Cancelled { attempts: Some(0) });
        }
    }

    // The person's own limit on the run, which ends it where the session limit above asks
    // (TURN-14). Nobody is asked: a run that has one has nobody to ask, and raising a limit
    // the person set is theirs to do by running it again.
    if let Some(reached) =
        token_limit_reached(task, state).or_else(|| time_limit_reached(task, state))
    {
        return Err(stopped_at(policy, state.steps, reached));
    }

    let shortened = compact_if_due(
        config,
        egress,
        task.account_session(),
        cancel,
        policy,
        conversation,
        reporter,
        state.subscription.as_mut(),
        state.turn_model.as_deref(),
        state.steps,
        &mut state.account,
        &mut state.spent,
        &mut state.may_compact,
        &mut state.retries,
        // A delegate's conversation is its own, and the vectors are of the session's record.
        match (&task.retriever, &task.delegate) {
            (Some(retriever), None) => Some(Retrieving {
                retriever: retriever.as_ref(),
                query: &task.prompt,
            }),
            _ => None,
        },
        // A delegate summarises a conversation of its own, which is not the session's (HOOK-2).
        match task.delegate {
            None => Some(AfterCompacting {
                hooks,
                plugin_hooks,
                asker: &mut *confirmer,
                workspace,
                said: &mut *state.hook_notices,
                cancel,
            }),
            Some(_) => None,
        },
        state.swarm_record.as_ref(),
        task.delegate
            .as_ref()
            .and_then(bravebot_core::delegate::DelegateSpec::temperature),
    )?;
    // The size the last reply reported is of the conversation before it was shortened. Kept, the
    // projection below would count a request that is no longer the one that will be sent. The
    // next reply reports a size of its own, and no projection is made until then (TURN-14).
    if shortened {
        state.last_request_tokens = 0;
    }

    // Again, because the summary a compaction asks for spends tokens of its own, and the
    // request that follows it is the one this limit is meant to hold back (TURN-14).
    if let Some(reached) =
        token_limit_reached(task, state).or_else(|| time_limit_reached(task, state))
    {
        return Err(stopped_at(policy, state.steps, reached));
    }

    // After both stops above, so a limit already reached ends the run as it always did, and after
    // the compaction, which spends tokens of its own (TURN-14).
    wrap_up_before_token_limit(task, state, policy, reporter, conversation);

    // Again after the one the opening made: a compaction may have removed it, and a skill may have
    // moved the turn to another model since.
    state_the_model(config, task, state.turn_model.as_deref(), conversation);

    // Last, after every step above that can end the turn: a line taken here is in the request that
    // follows, and one taken before a stop or a failed summary would be recorded as delivered and
    // be in no request, and not returned to the person either (DELEGATE-52).
    super::take_guidance(task, policy, conversation);
    Ok(())
}

/// Say which model the next request goes to, where the planner has not been told, or no longer
/// holds the message that told it, or was last told of another (INSTR-9).
///
/// A change made with `/model` between turns, or by a skill's file in this one, leaves the earlier
/// model's messages in the conversation, and the planner has no other way to learn that the ones
/// above were not its own. Names come from the person's configuration, never a reply. Not for a
/// delegate, whose conversation is its own and whose model its definition set.
pub(super) fn state_the_model(
    config: &Config,
    task: &Task,
    turn_model: Option<&str>,
    conversation: &mut Conversation,
) {
    if task.delegate.is_some() {
        return;
    }
    let request_name = turn_model.unwrap_or(&config.default_model);
    let shown = config.model_display_name(request_name);
    let said = match conversation.model_told() {
        Some((told_request, told_shown)) if told_request != request_name => {
            Some(crate::preamble::model_change_notice(told_shown, &shown))
        }
        Some(_) if conversation.states_the_model() => None,
        _ => Some(crate::preamble::serving_model_note(&shown)),
    };
    if let Some(said) = said {
        conversation.tell_model(said, request_name, &shown);
    }
}

/// What `run_rounds` does next once a round's reply has been received and recovered.
pub(super) enum AfterReply {
    /// A target edit interrupted the wait without a new report or line.
    Reschedule,
    /// Ask again: the reply was dealt with and the round starts over.
    Continue,
    /// The reply is the turn's answer.
    Answer,
    /// The reply asks for a round of tool calls, which is within every limit.
    RunTheCalls,
}

/// What a round does with a reply that came back: account for what it spent, deal with a reply the
/// output ceiling stopped, finish the turn when the budget is spent or the planner answered, and
/// refuse a round past the most the person allowed (TURN-14).
///
/// Decided from the turn's own counters and from whether the reply carries calls and was cut off.
/// What the reply says is only recorded and handed to the effects that show it.
#[expect(
    clippy::too_many_arguments,
    reason = "the arguments are the turn's inputs and state, each collaborator the steps lend to an effect, and the request and reply of the round"
)]
#[expect(
    clippy::too_many_lines,
    reason = "the steps after a reply are taken in order from one state, and were one block of run_rounds"
)]
pub(super) fn after_a_reply<S: Sink, C: Confirmer, R: Reporter>(
    inputs: Inputs<'_>,
    state: &mut State<'_>,
    policy: &mut Policy<'_, S>,
    conversation: &mut Conversation,
    reporter: &mut R,
    confirmer: &mut C,
    delegates: &mut Vec<Working<'_>>,
    waits: &mut crate::timing::DelegateWait,
    request: &ChatRequest,
    interval: crate::timing::Interval,
    completion: &mut Completion,
) -> Result<AfterReply, TurnError> {
    let Inputs { task, cancel, .. } = inputs;
    state.retries.asked_after_an_empty_reply = false;
    state.retries.asked_after_a_reply_refused_it = false;
    // The backend carries no call out of a reply the ceiling stopped (BACKEND-42),
    // and one that did would be a call nobody finished writing.
    if completion.cut_off.is_some() {
        completion.calls.clear();
    }
    state.account.add_request_excluding(
        crate::outcome::Purpose::Planner,
        completion.usage,
        completion.uncacheable,
    );
    state.last_request_tokens = completion.usage.total();
    // Attributed to what the request was sent to, which the round set from the configuration
    // before sending and no reply can change (SESSION-42).
    if let Some((provider, model)) = &state.sent_to {
        let served = crate::outcome::Served::of(provider, model, completion.usage);
        crate::swarm_record::note_request(
            state.swarm_record.as_ref(),
            policy,
            state.steps,
            &served,
            completion.usage.usage_stated,
            false,
        );
        policy.record_request_served(
            state.steps,
            &served.provider,
            &served.model,
            served.tokens,
            served.input_tokens,
            served.output_tokens,
        );
        reporter.request_served(served);
    }
    state.account.context_tokens = completion.context_tokens;
    conversation.measured(state.account.context_tokens);
    reporter.request_spent(
        crate::report::Request {
            usage: completion.usage,
            from: None,
            interval: Some(interval),
            since_previous_request_ms: None,
        },
        crate::outcome::Spent {
            timing: state.spent.finish(&state.account),
            ..state.account
        },
    );

    // A reply the ceiling stopped part way through a call, after text. The text is
    // the planner's and goes into the conversation as any answer does; the call was
    // never made, and the planner is told so and asked for the work in parts.
    if let Some(cut_off) = completion
        .cut_off
        .as_ref()
        .filter(|cut_off| cut_off.call.is_some())
        && state.may_call_tools
        && state.retries.asked_after_a_ceiling_stop.ask_about(cut_off)
    {
        // Only a stop with a call open arrives here, and a level is lowered only after a stop
        // with none, so this ask lowers nothing.
        let lowered = None;
        record_ceiling_stop(policy, state.steps, cut_off, asked_again(lowered));
        record_answer(
            policy,
            conversation,
            &completion.content,
            state.answering(&completion.calls),
        )?;
        narrate_between_calls(policy, reporter, &completion.content);
        ask_after_a_ceiling_stop(
            conversation,
            reporter,
            &mut state.retries,
            cut_off,
            request,
            state.may_call_tools,
            lowered,
        );
        return Ok(AfterReply::Continue);
    }
    if completion.cut_off.is_none() {
        state.retries.asked_after_a_ceiling_stop.answered();
    }
    // A reply the ceiling stopped is kept for what it says, so the person has to be
    // told that it stops short: the text arrives looking like an answer, and an answer
    // that ends mid-sentence is worth nothing if it is read as a whole one. It carries
    // no calls, so this round is the last.
    if let Some(cut_off) = &completion.cut_off {
        record_ceiling_stop(policy, state.steps, cut_off, AfterCeilingStop::KeptTheText);
        reporter.narration(answer_stopped_narration(cut_off));
    }

    // The budget is spent, so this round is the answer whatever it holds. A planner that
    // asked for a tool anyway does not get one: a request that offered none is not one a
    // call can be answering, and running them would put the turn back in the loop the
    // budget exists to end.
    if !state.may_call_tools {
        if !completion.calls.is_empty() {
            reporter
                .narration("the tool budget was spent, so the last calls were not run".to_string());
        }
        // Nothing more is started, so what waits for another is dropped and said so
        // (DELEGATE-78).
        drop_waiting_entries(
            state,
            conversation,
            reporter,
            "the turn has spent its tool budget.",
        );
        // Waited for even here, where the planner will not read what they say. They are
        // writing to a person's workspace, and a turn that reported itself finished while
        // that was still going would be reporting something untrue.
        collect_delegates(
            delegates,
            policy,
            conversation,
            reporter,
            &mut state.account,
            true,
            waits,
            &mut state.spent,
            state.hook_notices,
            &mut state.worked,
            state.steps,
            state.beside,
        )?;
        return Ok(AfterReply::Answer);
    }

    if completion.calls.is_empty() {
        // The planner has answered while something it started is still working. The turn
        // asked for that work, so what the delegate says is part of what the turn was for:
        // the answer so far goes into the conversation, the reports follow it, and the
        // planner answers once more knowing what came back.
        if !delegates.is_empty() || state.team_pools.has_tickets() {
            // Between-calls text rather than the reply: the round is not the
            // turn's last, and left as the reply in progress it would be cleared
            // when the next round starts and never reach the transcript.
            narrate_between_calls(policy, reporter, &completion.content);
            record_answer(
                policy,
                conversation,
                &completion.content,
                state.answering(&completion.calls),
            )?;
            // A question the planner was shown and left unanswered is declined, so its delegate
            // goes on rather than waiting on a wake that cannot come (DELEGATE-72).
            super::decline_seen_questions(delegates);
            // Asked again when the first delegate ends or a line is typed, while the others
            // keep working (DELEGATE-17). A stop falls back to joining every delegate, so the
            // turn still does not end while one works.
            // A slot given to one of this turn's tasks since the start pass last looked at its
            // tickets is a reason to start it, including one given while the request was in flight.
            // The pass is the baseline, and a pass that returns without starting anything notes the
            // slots it did not use, so the wake is a rise that happens once.
            if wait_for_a_wake(
                delegates,
                task,
                cancel,
                confirmer,
                reporter,
                waits,
                state.scheduled_target.map(|n| (conversation.board(), n)),
                state.team_pools.has_tickets(),
                &|| state.team_pools.granted_since_start_pass(),
                an_entry_is_ready(state),
            ) {
                return Ok(AfterReply::Reschedule);
            }
            collect_delegates(
                delegates,
                policy,
                conversation,
                reporter,
                &mut state.account,
                cancel.is_cancelled(),
                waits,
                &mut state.spent,
                state.hook_notices,
                &mut state.worked,
                state.steps,
                state.beside,
            )?;
            // A wake by a typed line collected nobody, and its window still belongs to the
            // delegates' requests that ran inside it.
            waits.end_wait();
            // A round the planner spent waiting is still a round, and the wait is when a
            // person watching a turn go somewhere they did not ask for is most likely to
            // say so. This is the boundary their line was aimed at. Reaching the next
            // request without asking would put the delegate's report to the planner and
            // none of what the person made of it, and the turn can end on that request.
            //
            // Guarded on the stop for the reason the boundary below is: Escape during the
            // wait ends this turn, and a line typed after it belongs to the next one.
            if !cancel.is_cancelled() {
                take_interjections(task, confirmer, policy, conversation, reporter);
            }
            return Ok(AfterReply::Continue);
        }
        if state
            .scheduled_target
            .is_some_and(|n| conversation.board().target() != n)
            && conversation.board().target() > 0
            && conversation.board().next_ready().is_some()
        {
            narrate_between_calls(policy, reporter, &completion.content);
            record_answer(
                policy,
                conversation,
                &completion.content,
                state.answering(&completion.calls),
            )?;
            return Ok(AfterReply::Reschedule);
        }
        // The planner has answered with tasks still open in the list the panel keeps. The
        // answer goes into the conversation as it does above, and the planner is asked once
        // for the list to be brought up to date, so the answer and the panel agree when the
        // turn ends. A turn the person stopped as the answer arrived is not asked anything
        // further, since the next request would end it as stopped and lose the answer. Nor is
        // a reply the ceiling stopped, which is the turn's answer as it stands.
        if completion.cut_off.is_none()
            && !cancel.is_cancelled()
            && let Some((open, waiting)) =
                open_tasks_to_ask_about(policy, conversation, state, task)
        {
            // The answer is shown ahead of the reply the planner gives after the list, so it is
            // held and not drawn between the calls, where the person would see it twice. A run
            // whose reply is held to a schema or to the quiet marker is shown that reply alone,
            // so the planner writes it whole and the answer is drawn between the calls.
            let holds = task.output_schema.is_none() && !task.check_quiet_marker;
            if holds {
                state.held_answer = Some(completion.content.clone());
            } else {
                narrate_between_calls(policy, reporter, &completion.content);
            }
            record_answer(
                policy,
                conversation,
                &completion.content,
                state.answering(&completion.calls),
            )?;
            ask_about_open_tasks(conversation, &mut state.reminded, open, waiting, holds);
            // The line a person typed as the answer arrived is meant for the turn they are
            // watching, and the request this goes on to make is its next round.
            take_interjections(task, confirmer, policy, conversation, reporter);
            return Ok(AfterReply::Continue);
        }
        return Ok(AfterReply::Answer);
    }

    // The planner asked for a round past the most the person allowed. Stopped before that
    // round runs, so nothing it would have done has happened (TURN-14). A run that answered
    // after its last allowed round never gets here, since it asked for no further round.
    if let Some(most) = task.limits.rounds
        && state.steps >= most
    {
        return Err(stopped_at(
            policy,
            state.steps,
            LimitReached::Rounds { most },
        ));
    }
    Ok(AfterReply::RunTheCalls)
}

/// Whether the endpoint answered with a different model from the one this turn asked for.
///
/// The endpoint substitutes rather than refuses a name it will not serve, so the answer's model
/// is compared with the name as the backend sends it. A backend that does not report the model it
/// was asked for is never counted as substituted.
pub(super) fn model_was_substituted(config: &Config, resolved: &str, answered: &str) -> bool {
    let asked = crate::backend::Backend::name_as_asked(config, resolved);
    crate::backend::Backend::reports_the_model_it_was_asked_for(config, resolved)
        && asked != answered
}

/// Which of the reminders a turn has already put to the planner. Each is said once.
#[derive(Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is one reminder the turn has or has not yet said, and each is set on its own"
)]
pub(super) struct Reminded {
    /// Whether the driver has already said this turn that no write has been asked for. Whether one
    /// has is the conversation's, since a turn continuing a stopped one inherits its writes. A
    /// requested write counts rather than a completed one: a write the user refused is a planner
    /// that tried to deliver, and telling it to start delivering would be answering something
    /// nobody asked.
    pub(super) nothing_written: bool,
    /// Set once the reminder that files changed and nothing was run has been put, so it is said once
    /// a turn and a planner that keeps not running anything is not nagged every round.
    pub(super) nothing_run: bool,
    /// Set once the planner has been asked to bring its task list up to date. Set where the answer
    /// is handled rather than by [`nudges`], and read where a task list's result is recorded: a list
    /// written after the question is its answer to it, and the conversation does not count it.
    pub(super) open_tasks: bool,
    /// The round the planner's latest accepted list was written in, or 0 for a list an earlier turn
    /// left. The rounds since it are what the reminder that the list may be behind counts.
    list_round: usize,
    /// What the turn had done when the latest list was accepted, so the writes and programs since it
    /// can be counted. Nothing for a list an earlier turn left.
    list_work: Work,
    /// Set once the planner has been told that the list it last wrote may be behind. Cleared by the
    /// next accepted list, so each list is reminded about at most once.
    list_reminded: bool,
}

impl Reminded {
    /// Record that the planner's list was accepted in round `steps`, which restarts the count of
    /// rounds since it and allows a reminder about the new list.
    pub(super) fn list_accepted(&mut self, steps: usize, work: Work) {
        self.list_round = steps;
        self.list_work = work;
        self.list_reminded = false;
    }

    /// Whether a list accepted now answers the question or the reminder put this turn. It is then
    /// not asked about unless the turn does work after it.
    pub(super) fn list_answers_a_question(&self) -> bool {
        self.open_tasks || self.list_reminded
    }

    /// Whether the turn has done work since the latest list was accepted, or since the start of the
    /// turn for a list an earlier turn left: [`ROUNDS_BEFORE_LIST_REMINDER`] rounds, or a call that
    /// changed a file, or a call that ran a program. The driver's own counts, never what a call
    /// returned.
    fn work_since_list(&self, steps: usize, worked: &Worked) -> bool {
        steps >= self.list_round + ROUNDS_BEFORE_LIST_REMINDER
            || worked.work.writes > self.list_work.writes
            || worked.work.commands > self.list_work.commands
    }
}

/// What a turn whose files changed and nothing has been run is told, naming `spawn_agent` only
/// where offered (TOOL-6).
fn nothing_run_nudge(spawn_agent_offered: bool) -> String {
    let checker = if spawn_agent_offered {
        " Where the log is long and what you want from it is which test failed, hand it to a \
         checker with spawn_agent instead."
    } else {
        ""
    };
    format!(
        "{TOOL_BUDGET_SPENT} Files have changed this turn and nothing has been run. A change \
         that has not been built is a guess about whether it builds, so find how this project \
         builds and tests, and run that.{checker} If there is nothing here to build, carry on."
    )
}

/// The three reminders put to the planner after a round's results and any interjection.
#[expect(
    clippy::too_many_arguments,
    reason = "the conversation and `reminded` are exclusive borrows and the rest is read-only state of the round, so a bundle would hold both kinds at once"
)]
pub(super) fn nudges<S: Sink>(
    policy: &mut Policy<'_, S>,
    conversation: &mut Conversation,
    offered: &[Tool],
    task: &Task,
    may_write: bool,
    may_run: bool,
    may_call_tools: bool,
    steps: usize,
    worked: &Worked,
    delegates: &[Working<'_>],
    reminded: &mut Reminded,
) {
    // Said after the round's results and any interjection, which is where a message from
    // the driver belongs: the planner reads what its calls returned, then what it is being
    // told about them. Between the calls and their results it would break the pairing.
    //
    // Once per turn. A planner that has been told and carried on reading has either
    // decided it has nothing to write yet, which is allowed, or is not going to be talked
    // out of it, and repeating the line every round would spend a request each time to say
    // something already in the conversation.
    //
    // Conditional in its wording rather than in its firing. The driver cannot tell a task
    // that asks for a change from one that asks a question, and it must not try: what it
    // knows is that rounds have gone by and nothing was written, and the planner is the
    // one that knows whether that is wrong.
    //
    // Plan mode offers the write tools and refuses every call to them, so no write
    // is possible while it is in force. Read as the round ends rather than once per
    // turn, since the person can change the mode while the turn runs (MODE-8).
    // The sandbox mode `read-only` does the same for the whole turn (SANDBOX-22).
    if may_write
        && !task.permission_mode.get().refuses_writes()
        && !tools::sandbox_refuses_writes(task.confine_runs, task.sandbox.get())
        && !conversation.asked_to_write()
        // A delegate that wrote in this workspace has delivered: its changes are on disk, and
        // the planner's own write calls are not the only way a turn writes (TURN-3).
        && worked.changed_at.is_none()
        // A run line that may change files is a write tried, as a write tool's request is, and a
        // delegate's is counted when it is taken back (TURN-3).
        && !worked.run_may_change_files
        && !reminded.nothing_written
        && steps >= ROUNDS_BEFORE_WRITING
    {
        reminded.nothing_written = true;
        conversation.push_composed_from(
            Message::user(format!(
                "{TOOL_BUDGET_SPENT} That is {steps} rounds of tools and nothing written yet. \
     If the task asks for a change and any part of it is settled, write that part \
     now and keep looking only for the parts that are not. If it asks for no \
     change, carry on."
            )),
            Composed::Notice,
            Provenance::Driver,
        );
    }

    // The other half of the same problem. A change nobody built is a guess about whether
    // it builds, and the turn that edited eighteen files without compiling one of them
    // did not decide against building: it never got there, and the person watching could
    // not tell that from the summary.
    //
    // Counted from the write, since before that there is nothing to run, and said once
    // for the reason the line above is. A delegate is named because this is the case it
    // exists for: a build log is long, what is wanted from it is one sentence, and a
    // checker reads the one and reports the other.
    //
    // Not while a delegate working in this workspace is still out. It may be the
    // checker this line points at, part way through the build, and what it ran is
    // counted only once it is taken back.
    if may_run
        && !worked.ran_a_program
        && !reminded.nothing_run
        && worked
            .changed_at
            .is_some_and(|at| steps >= at + ROUNDS_AFTER_WRITING_BEFORE_RUNNING)
        && delegates.iter().all(|working| working.checkout.is_some())
    {
        reminded.nothing_run = true;
        conversation.push_composed_from(
            Message::user(nothing_run_nudge(
                tools::Beside::on(offered).holds(tools::Named::SpawnAgent),
            )),
            Composed::Notice,
            Provenance::Driver,
        );
    }

    // The planner's list goes stale in the other direction: it wrote the list, did the work, and
    // never marked any of it. The question put when the planner answers comes too late for a person
    // watching the panel during a long turn.
    //
    // Counted in rounds since the list was accepted, which are the driver's own, and in how many
    // tasks the list leaves open, which the kernel counted and the driver reads only through
    // `Policy::read_trusted_content`. The line carries that number and nothing the list said, and is
    // said once for each list. Conditional in its wording for the reason the reminders above are:
    // the planner knows whether the list is behind. The count is left in place, so the question put
    // when the planner answers is still asked.
    //
    // Not where every open task is marked waiting, which is the rule the question at the end of the
    // turn applies (TURN-12): each of those tasks is open on purpose, so the list is not behind.
    //
    // Not where the planner cannot send a list: a turn not offered `todo_write`, or one whose next
    // request carries no tools.
    if may_call_tools
        && !reminded.list_reminded
        && steps >= reminded.list_round + ROUNDS_BEFORE_LIST_REMINDER
        && task.delegate.is_none()
        && offered
            .iter()
            .any(|tool| tool.function.name == "todo_write")
        && let Some(open) = open_count(policy, conversation)
        && let waiting = waiting_count(policy, conversation, open)
        && waiting < open
    {
        reminded.list_reminded = true;
        let rounds = steps - reminded.list_round;
        let tasks = if open == 1 { "task" } else { "tasks" };
        conversation.push_composed_from(
            Message::user(format!(
                "{TOOL_BUDGET_SPENT} It has been {rounds} rounds since you last wrote your task \
                 list, which has {open} {tasks} not marked completed or cancelled ({waiting} of \
                 them marked waiting), so the list may be behind the work. Send the whole list \
                 again with todo_write, marking a task completed where it is done and cancelled \
                 where it was dropped. If the list is accurate, carry on."
            )),
            Composed::Notice,
            Provenance::Driver,
        );
    }
}

/// How many tasks the conversation's latest list leaves open, read through
/// `Policy::read_trusted_content`, which refuses a count that is not trusted. `None` where there is
/// no list, none is open, or the gate refused the count.
///
/// The count is left in the conversation. Whether to say something about the list is a decision, so
/// the count is never read any other way. The conversation records a count only where the planner
/// was shown its list, and a list at any other label is held back from it.
pub(super) fn open_count<S: Sink>(
    policy: &mut Policy<'_, S>,
    conversation: &Conversation,
) -> Option<usize> {
    conversation.open_tasks().and_then(|count| {
        policy
            .read_trusted_content("todo_write", count)
            .ok()
            .filter(|open| *open > 0)
    })
}

/// How many of the open tasks in the conversation's latest list are waiting, read through
/// `Policy::read_trusted_content` as [`open_count`] is, and never more than `open`. Zero where there
/// is no count or the gate refused it.
///
/// Carried into the question as a number and compared with nothing but `open`, which bounds it.
pub(super) fn waiting_count<S: Sink>(
    policy: &mut Policy<'_, S>,
    conversation: &Conversation,
    open: usize,
) -> usize {
    conversation
        .waiting_tasks()
        .and_then(|count| policy.read_trusted_content("todo_write", count).ok())
        .map_or(0, |waiting| waiting.min(open))
}

/// How many tasks the planner's latest list leaves open, where the planner is to be asked about
/// them before the turn ends with its answer (TURN-12), and how many of those are marked waiting.
/// `None` where it is not: no list, none open, every open task marked waiting, the planner already
/// asked this turn, no way to send a list this turn, or a list the planner was asked about that
/// this turn did no work after.
///
/// A list whose open tasks are all waiting is left alone: each of them is open on purpose, and the
/// planner has said so. The only comparison is the waiting count against the open count, both read
/// through `Policy::read_trusted_content`.
///
/// A list the planner was asked about is asked about again only by a turn that did work after it
/// ([`Reminded::work_since_list`]), and at most once in that turn. A turn that cannot send a list
/// leaves the list for one that can.
pub(super) fn open_tasks_to_ask_about<S: Sink>(
    policy: &mut Policy<'_, S>,
    conversation: &Conversation,
    state: &State,
    task: &Task,
) -> Option<(usize, usize)> {
    if state.reminded.open_tasks
        || task.delegate.is_some()
        || !state
            .offered
            .iter()
            .any(|tool| tool.function.name == "todo_write")
        || (conversation.open_tasks_asked()
            && !state.reminded.work_since_list(state.steps, &state.worked))
    {
        return None;
    }
    let open = open_count(policy, conversation)?;
    let waiting = waiting_count(policy, conversation, open);
    (waiting < open).then_some((open, waiting))
}

/// Ask the planner to bring its task list up to date, saying how many tasks it leaves open, how
/// many of those are marked waiting, and nothing about any of them.
///
/// Conditional in its wording rather than in its firing, as the reminders above are. The driver
/// cannot tell a list the planner finished from one it left open for a reason, such as a question
/// it put to the person, and must not try: it knows only how many tasks are open, and the planner
/// knows whether that is wrong. The line names `waiting` as the way to keep a task open that waits
/// on a person or an outside event.
pub(super) fn ask_about_open_tasks(
    conversation: &mut Conversation,
    reminded: &mut Reminded,
    open: usize,
    waiting: usize,
    answer_is_held: bool,
) {
    reminded.open_tasks = true;
    conversation.open_tasks_were_asked_about();
    let tasks = if open == 1 { "task" } else { "tasks" };
    let closing = if answer_is_held {
        "Your answer is kept and shown to the person as the start of your reply, so do not \
         write it again. After the list, write only one short closing line, such as what is \
         left."
    } else {
        "If work remains, leave those tasks open and say in your answer what is left. Then \
         give your answer again in full, since the person is shown the last one as your \
         reply."
    };
    conversation.push_composed_from(
        Message::user(format!(
            "{TOOL_BUDGET_SPENT} Your task list still has {open} {tasks} not marked completed \
             or cancelled ({waiting} of them marked waiting). Send the whole list again with \
             todo_write, marking a task completed where it is done and cancelled where it was \
             dropped. A task that is open because it waits on a person or an outside event is \
             marked waiting. If work remains, leave those tasks open. {closing}"
        )),
        Composed::Notice,
        Provenance::Driver,
    );
}

/// Take the tools away from the next request once this delegate has spent its token budget, and
/// say so to the person and to the planner. Whether it did.
///
/// The delegate's own total, from the usage its backend reported for its rounds and the delegates
/// it has collected, and not from the checks it made over content nobody vouched for or the
/// processors it called, against a figure its spec fixed: no reply or tool result is read, and no
/// check's or processor's reply is counted
/// (DELEGATE-29). Not `spend_limit::hold`, which asks a person, and a delegate has none. Called
/// after a round and again once a delegate's spend has been collected, so a child's spend counts
/// against its parent before the parent's next request.
pub(super) fn stop_at_token_budget<R: Reporter>(
    may_call_tools: &mut bool,
    task: &Task,
    tokens: u64,
    reporter: &mut R,
    conversation: &mut Conversation,
) -> bool {
    let Some(budget) = task
        .delegate
        .as_ref()
        .and_then(bravebot_core::delegate::DelegateSpec::budget)
        .filter(|budget| tokens >= *budget && *may_call_tools)
    else {
        return false;
    };
    *may_call_tools = false;
    reporter.narration(t!(delegate_budget_narration, budget = budget));
    conversation.push_composed_from(
        Message::user(format!(
            "{TOOL_BUDGET_SPENT} You have spent your budget of {budget} tokens and have no more \
             tool calls. Answer now with what you know. If the work is not finished, say what \
             you found and what is left to do."
        )),
        Composed::Notice,
        Provenance::Driver,
    );
    true
}

/// Take the tools away from the next request of a run whose token limit that request is projected
/// to reach, so the run ends with an answer and reports the limit (TURN-14).
///
/// The projection is the tokens the run has spent plus what the planner's latest request came to,
/// both as the backends reported them: the next request sends the conversation again with the reply
/// and the tool results added, so it costs at least that. Nothing a reply or a tool result says is
/// read, and a size is never measured. No projection is made before a request has reported, from a
/// backend that reported nothing, or once the limit is spent, which the hard stop decides. A run
/// whose tools are already gone, as a bound on rounds takes them, is already on its last request.
/// The seconds limit is not projected: it stops a run at the instant it is reached (TURN-14).
pub(super) fn wrap_up_before_token_limit<S: Sink, R: Reporter>(
    task: &Task,
    state: &mut State<'_>,
    policy: &mut Policy<'_, S>,
    reporter: &mut R,
    conversation: &mut Conversation,
) {
    let Some(most) = task.limits.tokens else {
        return;
    };
    let spent = state.account.tokens;
    if !state.may_call_tools
        || state.wrapped_up_at.is_some()
        || state.last_request_tokens == 0
        || spent >= most
        || spent.saturating_add(state.last_request_tokens) < most
    {
        return;
    }
    state.may_call_tools = false;
    state.wrapped_up_at = Some(most);
    policy.record_run_wrap_up(state.steps, "tokens", spent, most);
    reporter.narration(t!(run_limit_wrap_up_narration, spent = spent, most = most));
    conversation.push_composed_from(
        Message::user(format!(
            "{TOOL_BUDGET_SPENT} You have spent {spent} of the {most} tokens this run may spend, \
             and another request like your last would pass that. This request is your last and \
             has no tool calls. Answer now with what you know. If the work is not finished, say \
             what you found and what is left to do."
        )),
        Composed::Notice,
        Provenance::Driver,
    );
}

/// Whether `tokens` of a `budget` leave a delegate near the end of it: four fifths spent, or
/// fewer tokens left than two requests at the current context size cost, since every request
/// counts the whole context again. False once the budget is spent, which
/// [`stop_at_token_budget`] decides.
pub(super) fn near_token_budget(budget: u64, tokens: u64, context_tokens: u64) -> bool {
    tokens < budget
        && (tokens.saturating_mul(5) >= budget.saturating_mul(4)
            || budget - tokens < context_tokens.saturating_mul(2))
}

/// What a delegate is told when it is near its token budget (DELEGATE-29).
///
/// Made of two counts and fixed words, so nothing a tool returned or the delegate wrote reaches
/// it. It asks what the rounds warning asks, since the tools go in the same way.
pub(super) fn token_budget_notice(budget: u64, tokens: u64) -> String {
    format!(
        "{TOOL_BUDGET_SPENT} You have spent {tokens} of your {budget} tokens. Every request counts \
         the whole conversation again, so you may have only a few requests left. After them you have \
         no tools and can only answer. Finish what you have started or undo it, so that the \
         working tree is consistent when your tools go: complete or abort a rebase, merge or \
         cherry-pick that is in progress, and commit or discard edits you have made. Then \
         answer with what you did, what is left, and the state you left the tree in."
    )
}

/// Warn a delegate once that it is near its token budget, after at least one round of its own.
///
/// Compares the delegate's token total, its context size and the figure its spec fixed; no reply
/// or tool result is read and no check's or processor's reply is counted (DELEGATE-29). Nothing is
/// sent to a run
/// that is not a delegate, that has no budget, or that has no tools left.
pub(super) fn warn_near_token_budget(
    may_call_tools: bool,
    warned: &mut bool,
    task: &Task,
    steps: usize,
    tokens: u64,
    context_tokens: u64,
    conversation: &mut Conversation,
) {
    if !may_call_tools || *warned || steps == 0 {
        return;
    }
    let Some(budget) = task
        .delegate
        .as_ref()
        .and_then(bravebot_core::delegate::DelegateSpec::budget)
        .filter(|budget| near_token_budget(*budget, tokens, context_tokens))
    else {
        return;
    };
    *warned = true;
    conversation.push_composed_from(
        Message::user(token_budget_notice(budget, tokens)),
        Composed::Notice,
        Provenance::Driver,
    );
}

/// The most rounds a delegate is warned ahead of its limit, when its limit leaves room for that
/// many.
pub(super) const WARNED_ROUNDS_AHEAD: usize = 10;

/// How many rounds before its limit a delegate is warned: [`WARNED_ROUNDS_AHEAD`], or one fewer
/// than the limit where the limit is smaller, so a delegate always has a round of its own before
/// the warning. Zero for a limit of one, which has no round to warn in.
pub(super) fn rounds_warned_ahead(limit: usize) -> usize {
    WARNED_ROUNDS_AHEAD.min(limit.saturating_sub(1))
}

/// What a delegate is told when `left` rounds remain before its limit of `limit` (DELEGATE-6).
///
/// Made of the two counts and fixed words, so nothing a tool returned or the delegate wrote
/// reaches it. It asks for the working tree to be left consistent because the limiting round
/// removes the tools, and a rebase, merge or edit still open then stays open.
pub(super) fn rounds_left_notice(limit: usize, left: usize) -> String {
    let rounds = if left == 1 { "round" } else { "rounds" };
    format!(
        "{TOOL_BUDGET_SPENT} You have {left} {rounds} left of your {limit}. A round is one \
         reply of yours with its tool calls, however many calls it holds. After the last you \
         have no tools and can only answer. Finish what you have started or undo it, so that \
         the working tree is consistent when your tools go: complete or abort a rebase, merge \
         or cherry-pick that is in progress, and commit or discard edits you have made. Then \
         answer with what you did, what is left, and the state you left the tree in."
    )
}

/// Take the tools away from the next request once the budget is spent or a person has stopped this
/// delegate, and say so to the person and to the planner. Before the limit on rounds, warn a
/// delegate once that it is near, from the two counts and nothing else (DELEGATE-6).
pub(super) fn limit_the_tools<R: Reporter>(
    may_call_tools: &mut bool,
    task: &Task,
    steps: usize,
    tokens: u64,
    reporter: &mut R,
    conversation: &mut Conversation,
) {
    // An unwatched turn with no bound on it does not stop being a turn, it stops being
    // anything: an agent that cannot make progress asks for one more tool call for as long as
    // anyone lets it. Where a person is watching there is a better bound than any number, and
    // `rounds` is `None`. See [`Task::rounds`] and [`MAX_TOOL_ROUNDS`].
    //
    // The budget is spent on tools, so the last word is taken away rather than the turn:
    // the next request carries no tools at all, and the planner answers with what it has.
    // Ending here instead would throw away the work and tell the user only that something
    // went round in circles.
    //
    // A person stopping this one delegate is the same ending reached early: the round
    // the planner just asked for runs, and the request after it carries no tools
    // (DELEGATE-25).
    if *may_call_tools && let Some(stop) = task.stop.as_ref().filter(|stop| stop.is_requested()) {
        *may_call_tools = false;
        stop.honour();
        // Said as whose ask it was (DELEGATE-67): a delegate told a person stopped it, when the
        // planner that started it did, would report the wrong party. Read from a flag the ask set.
        let (narration, who) = if stop.was_asked_by_planner() {
            (
                t!(delegate_stopped_by_planner_narration).to_string(),
                "The planner that started you stopped you",
            )
        } else {
            (
                t!(delegate_stopped_narration).to_string(),
                "The person stopped you",
            )
        };
        reporter.narration(narration);
        conversation.push_composed_from(
            Message::user(format!(
                "{TOOL_BUDGET_SPENT} {who}, and you have no more tool \
             calls. Answer now with what you know. If the work is not finished, say \
             what you found and what is left to do."
            )),
            Composed::Notice,
            Provenance::Driver,
        );
    } else if stop_at_token_budget(may_call_tools, task, tokens, reporter, conversation) {
        // Said by the call itself.
    } else if let Some(limit) = task
        .rounds
        .filter(|limit| steps >= *limit && *may_call_tools)
    {
        *may_call_tools = false;
        reporter.narration(t!(delegate_rounds_narration, rounds = limit));
        conversation.push_composed_from(
            Message::user(format!(
                "{TOOL_BUDGET_SPENT} You have used all {limit} of your rounds and have no more \
                 tool calls. Answer now with what you know. If the work is not finished, say \
                 what you found, what stopped you, and what would let you finish, such as a \
                 file named or a directory trusted."
            )),
            Composed::Notice,
            Provenance::Driver,
        );
    } else if task.delegate.is_some()
        && *may_call_tools
        && let Some(limit) = task.rounds
        && let ahead = rounds_warned_ahead(limit)
        && ahead > 0
        && limit.saturating_sub(steps) == ahead
    {
        conversation.push_composed_from(
            Message::user(rounds_left_notice(limit, ahead)),
            Composed::Notice,
            Provenance::Driver,
        );
    }
}

/// The delegates the turn has started whose threads are still working, with the token the driver
/// reads each one's counts from (DELEGATE-67). A delegate whose thread has ended is left out: its
/// report is the answer to a question about it.
pub(super) fn running_of(
    delegates: &[Working<'_>],
) -> Vec<(DelegateId, bravebot_core::cancel::DelegateStop)> {
    delegates
        .iter()
        .filter(|working| !working.handle.is_finished())
        .map(|working| (working.id, working.stop.clone()))
        .collect()
}

/// Start the delegates a call asked for, each on a thread of the turn's scope.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the arguments are the turn's scope, the delegates to start and each collaborator a delegate thread borrows, and the body is one pass that seeds each thread and records it as working"
)]
pub(super) fn start_delegates<'scope, 'env, S, C, R>(
    scope: &'scope std::thread::Scope<'scope, 'env>,
    started: Vec<(DelegateId, crate::delegate::Seeded)>,
    batch: &super::Batch,
    delegates: &mut Vec<Working<'scope>>,
    servers: Option<&crate::lsp::LanguageServers>,
    confirming: &'scope crate::shared::Lent<'_, C>,
    reporting: &'scope crate::shared::Lent<'_, R>,
    recording: &'scope crate::shared::Lent<'_, S>,
    config: &'scope Config,
    egress: &'scope Egress,
    workspace: &'scope Workspace,
    task: &'scope Task,
    cancel: &'scope Cancel,
    premium_key: Option<&'scope dyn crate::shared::Spends>,
    turn_model: &Option<String>,
    effort: Option<Effort>,
    inherited: &super::Inherited,
    swarm_record: Option<&crate::swarm_record::SwarmRecord>,
) where
    S: Sink + ?Sized + Send,
    C: Confirmer + ?Sized + Send,
    R: Reporter + ?Sized + Send,
{
    // Started here rather than inside the call. A delegate outlives the call that asked
    // for one: that call has already answered, and what is still here when the work
    // finishes is the turn.
    // The turn's, not the session's: an addressed turn runs on its definition's.
    //
    // Copied rather than borrowed. A delegate outlives the round that started it,
    // so a `&str` into the turn's model would hold that variable borrowed for as
    // long as the delegate lives, and a skill loaded later in the turn could then
    // never change it. What each delegate carries is the model in force when it
    // started, which is the one its parent was asking at the time.
    let spawning_model = turn_model.clone();
    let spawning_effort = effort;
    // One call's delegates are one batch, named by the first of them (DELEGATE-17). An entry
    // that started late keeps the batch of its call (DELEGATE-78).
    // The first delegate's first request goes out at once and the others' wait for it, so they
    // read the prefix it wrote (DELEGATE-35). From how many start together alone.
    let orders = crate::delegate::FirstRequest::for_call(started.len());
    for ((id, mut seeded), order) in started.into_iter().zip(orders) {
        seeded.first_request = order;
        // What this turn gives a delegate it starts, and the reviewer of its work alike.
        let prepare = |seeded: &mut crate::delegate::Seeded| {
            // What the turn that started it says its context has met, met with what it starts
            // from: a constant the caller chose, so nothing here reads a byte of anything a
            // delegate saw.
            seeded.context = seeded.context.meet(task.delegates_have_met);
            // The turn's own switch, which only its caller sets, so a delegate holds back what
            // the turn that started it holds back (TOOL-8).
            seeded.every_tool_in_full = task.every_tool_in_full;
            // What the delegate's own commands may name for the list the person reads, from the
            // turn's own settings (PANEL-16). References only: the session's link is never set
            // from them.
            seeded.keeps_links = tools::keeps_links(task.keeps_links);
            seeded.default_repository = task.default_repository.clone();
            // The one file every delegate of this run writes its lines to.
            seeded.swarm_record = swarm_record.cloned();
            // The tool list and system prompt the turn's own next request sends, so this
            // delegate's request begins with the same bytes (DELEGATE-35). Copied from the turn's
            // lists.
            seeded.inherited = Some(inherited.clone());
        };
        prepare(&mut seeded);
        if let Some(reviewer) = seeded.reviewer.as_mut() {
            prepare(&mut reviewer.seeded);
        }
        let vouched = seeded.vouched.clone();
        let checkout = seeded
            .workspace
            .as_ref()
            .and_then(crate::workspace::Workspace::checkout_handle);
        let shared = match checkout {
            Some(_) => None,
            None => servers.map(crate::lsp::LanguageServers::share),
        };
        let spawning_model = spawning_model.clone();
        let rounds = seeded.spec.rounds();
        let budget = seeded.spec.budget();
        let validated = seeded.spec.validation().is_some();
        let lent = seeded
            .reviewer
            .as_ref()
            .map(|reviewer| (reviewer.seeded.spec.id(), reviewer.seeded.spec.budget()));
        let kind = seeded.spec.definition().to_string();
        let stop = seeded.stop.clone();
        // Before the thread starts, so no call sees the delegate without it.
        if seeded.spec.worker().is_some() {
            crate::external::mark_a_worker(&stop);
        }
        // Counted as running from here, where the driver starts the thread, until the thread ends
        // by any route (the guard drops on a return and on an unwind).
        let running = seeded
            .swarm_record
            .as_ref()
            .map(crate::swarm_record::SwarmRecord::delegate_running);
        let handle = scope.spawn(move || {
            let _running = running;
            let reviewer = seeded.reviewer.take();
            let run_one = |seeded: &crate::delegate::Seeded,
                           id: DelegateId,
                           shared: Option<crate::lsp::LanguageServers>| {
                // Made as the delegate starts and removed as this thread ends, whichever way it ends
                // (the guard drops on a return and on an unwind). Named from the delegate's number,
                // which the kernel minted, and from nothing a model wrote. A delegate in a checkout
                // and a delegate of a delegate are given one the same way, each beside the others in
                // the session's directory. Where it cannot be made the delegate keeps the session's.
                let parent = seeded.workspace.as_ref().unwrap_or(workspace);
                let own = parent
                    .scratch_made()
                    .and_then(|session| crate::scratch::DelegateScratch::within(session, id).ok());
                let delegate_workspace = parent
                    .clone()
                    .with_delegate_scratch(own.as_ref().map(|own| own.directory().clone()));
                // A first delegate that ends, fails or panics before its first request returns still
                // lets the others go.
                let _opens = crate::delegate::OpensWhenDropped(
                    seeded
                        .first_request
                        .as_ref()
                        .and_then(crate::delegate::FirstRequest::lead),
                );
                let mut confirmer = confirming.delegate_stoppable(id, seeded.stop.clone());
                let mut reporter = reporting.delegate(id);
                let mut sink = recording.delegate(id);
                let mut ended = crate::delegate::run(
                    seeded,
                    config,
                    egress,
                    &delegate_workspace,
                    task.home.as_deref(),
                    task.profile.as_deref(),
                    spawning_model.as_deref(),
                    spawning_effort,
                    task.permission_mode.clone(),
                    task.auto_vetting,
                    &task.attribution,
                    task.system_prompts.appending.as_deref(),
                    task.output_cap,
                    task.deadlines,
                    task.confine_runs,
                    task.sandbox.clone(),
                    task.mcp.as_ref(),
                    cancel,
                    &mut confirmer,
                    &mut reporter,
                    &mut sink,
                    premium_key,
                    shared,
                );
                // Whether the driver made this delegate a directory of its own, which `own` removes as
                // this thread ends (DELEGATE-34). From the result of making it, not from anything the
                // delegate did.
                ended.worked.own_scratch = own.is_some();
                // What the driver recorded this delegate writing, from its own workspace, so it is the
                // same for a delegate in a checkout and one in its parent's workspace (GROUND-2).
                ended.worked.written = delegate_workspace.own_writes();
                (
                    ended,
                    reporter.last_spent(),
                    reporter.take_inference(),
                    // Every span this delegate (and the delegates it joined) was blocked at the
                    // boundary, each still named by the tool it was blocked inside, for the parent to
                    // clip to its join windows and read by tool (`crate::timing::share_by_tool`).
                    seeded.file_authority.all_waits(),
                )
                // `own` is dropped here, after the run and its report are done with the directory.
            };
            let (mut ended, spent, mut requests, mut blocked) = run_one(&seeded, id, shared);
            if let Some(reviewer) = reviewer {
                let crate::delegate::Reviewer {
                    seeded: review,
                    announce,
                } = *reviewer;
                // Decided by the validation command's exit status, as the driver recorded it, and
                // by the person's own stop and cancel. Nothing the delegate reported is read.
                let passed = ended.delegated.as_ref().is_ok_and(|delegated| {
                    super::delegate_validation::passed(delegated.validation)
                });
                let review = if passed && !seeded.stop.is_requested() && !cancel.is_cancelled() {
                    let reviewer_id = review.spec.id();
                    reporting.delegate(id).delegate_started(announce);
                    let (reviewed, reviewer_spent, asked, waited) =
                        run_one(&review, reviewer_id, None);
                    requests.extend(asked);
                    blocked.extend(waited);
                    crate::delegate::Review::Ran(Box::new(crate::delegate::Reviewed {
                        id: reviewer_id,
                        of: id,
                        seeded: review.vouched.clone(),
                        rounds: review.spec.rounds(),
                        budget: review.spec.budget(),
                        stop: review.stop.clone(),
                        spent: reviewer_spent,
                        ended: reviewed,
                    }))
                } else {
                    crate::delegate::Review::NotStarted(review.spec.id())
                };
                ended.reviewed = Some(review);
            }
            (ended, spent, requests, blocked)
        });
        delegates.push(Working {
            validated,
            #[cfg(test)]
            join_started: None,
            id,
            reviewer: lent,
            kind,
            seeded: vouched,
            checkout,
            rounds,
            budget,
            stop,
            batch: batch.clone(),
            handle,
        });
    }
}

/// What the loop does after a request that may have failed.
pub(super) enum Recovery {
    /// Ask again: a message was added, a compaction is waiting, or the turn moved to its fallback.
    Retry,
    /// The request was answered.
    Proceed(Box<Completion>),
}

/// What a turn has already done about a request that did not succeed. Each is done once, which is
/// what stops a model with nothing to say from costing a request per round.
#[derive(Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is a separate fact about what the turn has already done about a refused request, set and read on its own"
)]
pub(super) struct Retries {
    /// Set once the turn has moved to the fallback model, so the move happens once, and so that
    /// the model that answered is not compared with the session's, which is the one that failed.
    pub(super) fell_back: bool,
    /// Whether a request the service refused has already been answered with a compaction this turn
    /// (COMPACT-14). Once, and not reset: a second refusal is the turn's failure.
    pub(super) compacted_after_a_refusal: bool,
    /// Whether a request the service refused has already been answered this turn by leaving the
    /// older pictures and PDFs out of it (COMPACT-20). Once, and not reset, and apart from the
    /// compaction's flag: the compaction that follows a second refusal is still the turn's one.
    pub(super) left_media_out_after_a_refusal: bool,
    /// The refusal waiting on a compaction, which the next pass of the loop makes before it asks
    /// again, and which is the turn's failure if there turns out to be nothing to cut.
    pub(super) refused: Option<BackendError>,
    /// Whether the last request went out because the one before it came back empty (TURN-6).
    pub(super) asked_after_an_empty_reply: bool,
    /// Whether the last request went out because the one before it was refused in the body of a
    /// reply the service had already answered (TURN-19). Cleared by an answered request, so a long
    /// turn can come back from more than one, and a second refusal in a row is the turn's failure.
    pub(super) asked_after_a_reply_refused_it: bool,
    /// Whether a sign-in has been run for the request now failing (BACKEND-83).
    /// Cleared by an answered request, so a second refusal in a row is the turn's failure.
    pub(super) signed_in: bool,
    /// Which kinds of ceiling stop the run of stops this request belongs to has asked about
    /// (TURN-7). Each kind is asked about once, so a run of stops costs at most two more requests.
    pub(super) asked_after_a_ceiling_stop: AskedAfterCeilingStops,
    /// The level the next request goes out at in place of the turn's, after a reply that thought
    /// until the ceiling (TURN-7). Taken by the request it is for, so the one after it is sent the
    /// turn's own level.
    pub(super) effort_for_the_next_request: Option<Effort>,
}

/// The kinds of ceiling stop a run of them has asked about: one with no call open, which thought
/// or wrote nothing, and one part way through a call (TURN-7).
#[derive(Default)]
pub(super) struct AskedAfterCeilingStops {
    with_no_call_open: bool,
    in_a_call: bool,
}

impl AskedAfterCeilingStops {
    /// Whether a stop of this kind may be asked about, noting that it has been where it may.
    /// Decided from whether a call was open, which is the stop's structure and not its content.
    pub(super) fn ask_about(&mut self, cut_off: &bravebot_aichat::CutOff) -> bool {
        let asked = match cut_off.call {
            Some(_) => &mut self.in_a_call,
            None => &mut self.with_no_call_open,
        };
        !std::mem::replace(asked, true)
    }

    /// An answered request ends the run of stops, so the next one is asked about again.
    pub(super) fn answered(&mut self) {
        *self = Self::default();
    }
}

/// Sign the person in to AWS again where this request's credentials were refused before anything
/// was sent, and say whether the same request is to be sent again (BACKEND-83).
///
/// Decided from the closed values the driver put in the diagnosis and from the configuration, so
/// nothing the CLI or a service wrote reaches it. A refusal the service sent back counts an attempt
/// and runs no sign-in.
fn sign_in_again<C: Confirmer + ?Sized>(
    completion: &Result<Completion, BackendError>,
    config: &Config,
    model: &str,
    retries: &mut Retries,
    confirmer: Option<&mut C>,
    cancel: &Cancel,
    waited: &mut std::time::Duration,
) -> Result<bool, TurnError> {
    let Err(error) = completion else {
        // The next refusal can be signed in for once a request has been answered, and a long
        // turn can outlive more than one session.
        retries.signed_in = false;
        return Ok(false);
    };
    if !retries.signed_in
        && !cancel.is_cancelled()
        && let Some(confirmer) = confirmer
        && confirmer.can_show_a_sign_in()
        && let diagnosis = error.diagnosis()
        && diagnosis.aws_sign_in
        && diagnosis.attempts == Some(0)
        && let Some(account) = crate::backend::Backend::aws_account_to_sign_in(config, model)
    {
        retries.signed_in = true;
        let started = Instant::now();
        let finished = confirmer.sign_in(&crate::confirm::SignInRequest {
            account: account.clone(),
        });
        *waited += started.elapsed();
        // A stop pressed during the sign-in is the person ending the turn.
        if cancel.is_cancelled() {
            return Err(TurnError::Cancelled { attempts: Some(0) });
        }
        return Ok(finished);
    }
    Ok(false)
}

/// Settle a request's result: retry it after a failure the turn may answer for, fail the turn, or
/// hand back the completion.
///
/// Decided from the error's category and status and from the turn's own flags. No reply text is
/// read.
#[expect(
    clippy::too_many_arguments,
    reason = "the arguments are the failed completion and request, the turn's collaborators and counters, and three flags"
)]
pub(super) fn recover_from_failed_request<S: Sink, R: Reporter, C: Confirmer + ?Sized>(
    completion: Result<Completion, BackendError>,
    request: &ChatRequest,
    config: &Config,
    policy: &mut Policy<'_, S>,
    conversation: &mut Conversation,
    reporter: &mut R,
    steps: usize,
    turn_model: &mut Option<String>,
    retries: &mut Retries,
    may_fall_back: bool,
    may_compact: bool,
    may_call_tools: bool,
    confirmer: Option<&mut C>,
    cancel: &Cancel,
    waited: &mut std::time::Duration,
) -> Result<Recovery, TurnError> {
    let model = turn_model.as_deref().unwrap_or(&config.default_model);
    if sign_in_again(
        &completion,
        config,
        model,
        retries,
        confirmer,
        cancel,
        waited,
    )? {
        return Ok(Recovery::Retry);
    }
    // A failure the person's fallback model may answer for: the same request goes to it
    // and the rest of the turn runs on it (BACKEND-53). Decided from the category the
    // driver derived from the status, which no reply wrote.
    if let Err(error) = &completion
        && may_fall_back
        && let Some((to, category)) = crate::backend::fallback_after(config, model, error)
    {
        policy.record_model_fallback(steps, model, &to, category.name());
        // The reason is handed on as the closed value it is, so that where it is the ChatGPT
        // account's the person is told that failure and not only its category.
        reporter.fell_back(model, &to, crate::report::Why::of(error.diagnosis()));
        *turn_model = Some(to);
        retries.fell_back = true;
        return Ok(Recovery::Retry);
    }
    // The service would not take the request as written, or said it was too large, and the turn
    // holds more than one picture or PDF it has not yet left out: the newer half go again and the
    // older half are sent as a fixed sentence (COMPACT-20). Decided from the status, the turn's own
    // flag and a count of the conversation's parts, so nothing the refusal said reaches it. It is
    // tried before the compaction below. With at most one picture or PDF, `leave_out_older_media`
    // returns `None` and changes nothing, so the refusal goes on to the compaction and the flag is
    // set only by a request that was changed.
    if let Err(error) = &completion
        && (error.refused_the_body() || error.refused_as_too_large())
        && !retries.left_media_out_after_a_refusal
        && conversation.leave_out_older_media().is_some()
    {
        retries.left_media_out_after_a_refusal = true;
        reporter.narration(t!(media_left_out_narration).to_string());
        return Ok(Recovery::Retry);
    }
    // An empty reply is the planner's own output saying nothing, so deciding on it
    // reads nothing untrusted. The same request sent again tends to stay empty, so the
    // turn adds a line and asks once. Two in a row is a model with nothing to say here,
    // and asking a third time would only spend another request finding that out.
    let completion = match completion {
        // The service would not take the request as written, and this turn has not yet
        // answered one that way. Decided from the status and from the turn's own state,
        // so nothing the refusal said reaches it. A refusal for some other reason costs
        // one summary, which COMPACT-5 bounds, and is then reported as it was.
        Err(error)
            if error.refused_the_body() && may_compact && !retries.compacted_after_a_refusal =>
        {
            retries.compacted_after_a_refusal = true;
            retries.refused = Some(error);
            return Ok(Recovery::Retry);
        }
        // A refusal the service reported in the body of a reply it had begun, which no status told
        // and which a transient failure's retry does not cover. Asked again once, as a request that
        // failed in transit is, and not again until a request has been answered: a turn that has
        // done hours of work should not end on the first one, and one the service keeps refusing
        // costs one more request (TURN-19). Decided from the closed failure the client compared the
        // code with, so nothing the reply wrote reaches it. The level the refused request went
        // out at goes again, so a request lowered after a thinking stop (TURN-7) is not sent at
        // the turn's own level by the next pass, which has already taken the lowered one.
        Err(error) if error.refused_in_the_reply() && !retries.asked_after_a_reply_refused_it => {
            retries.asked_after_a_reply_refused_it = true;
            retries.effort_for_the_next_request = request.effort;
            return Ok(Recovery::Retry);
        }
        Err(error) if error.is_empty_reply() && !retries.asked_after_an_empty_reply => {
            retries.asked_after_an_empty_reply = true;
            conversation.push_composed_from(
                Message::user(format!(
                    "{TOOL_BUDGET_SPENT} Your last reply was empty. Carry on from where \
             you were: make the next call, or if the work is done, say what you \
             found."
                )),
                Composed::Notice,
                Provenance::Driver,
            );
            return Ok(Recovery::Retry);
        }
        // A reply that reached the ceiling having written nothing: part way through
        // a call, thinking, or neither. Decided from the stop's structure, which says
        // nothing the reply wrote, and asked once for each kind of stop for the same
        // reason TURN-6 asks once. `ask_about` notes the kind as asked about only where it
        // returns true, which is where this arm is taken, so a guard that fails changes nothing.
        Err(error)
            if error
                .cut_off()
                .is_some_and(|cut_off| retries.asked_after_a_ceiling_stop.ask_about(cut_off)) =>
        {
            // A reply that ran out wrote something, so it was not empty.
            retries.asked_after_an_empty_reply = false;
            if let Some(cut_off) = error.cut_off() {
                let lowered = lowered_after(
                    cut_off,
                    // The level the stopped request carried, which is the turn's own: a
                    // lowered request that stops thinking again is the second stop of that
                    // kind, which ends the turn rather than lowering further.
                    request.effort,
                    level_is_fixed(config, model),
                );
                record_ceiling_stop(policy, steps, cut_off, asked_again(lowered));
                ask_after_a_ceiling_stop(
                    conversation,
                    reporter,
                    retries,
                    cut_off,
                    request,
                    may_call_tools,
                    lowered,
                );
            }
            return Ok(Recovery::Retry);
        }
        // A second stop of a kind already asked about in this run, and it wrote nothing:
        // the stop is the turn's failure.
        Err(error) if error.cut_off().is_some() => {
            if let Some(cut_off) = error.cut_off() {
                record_ceiling_stop(policy, steps, cut_off, AfterCeilingStop::Ended);
            }
            return Err(error.into());
        }
        other => other?,
    };
    Ok(Recovery::Proceed(Box::new(completion)))
}

/// The request for one round: the conversation under the system prompt, the turn's effort and
/// output schema, and the tools where the budget allows them.
#[expect(
    clippy::too_many_arguments,
    reason = "the reporter is an exclusive borrow and the rest is read-only per-turn input held by the turn, which has no struct for them"
)]
pub(super) fn build_request<R: Reporter>(
    model: &str,
    conversation: &Conversation,
    system: &Prompt,
    system_text: &str,
    effort: Option<Effort>,
    task: &Task,
    may_call_tools: bool,
    offered: &[Tool],
    read_output_is: impl Fn() -> ReadOutputIs,
    reporter: &mut R,
) -> ChatRequest {
    let (messages, marks) = conversation.with_system_marked(system_text);
    let request = ChatRequest::new(model, messages)
        .with_effort(effort)
        // A delegate's spawn call may name a sampling temperature (AGENT-10). Nothing else sets
        // one, so every other request sends none and each service keeps its own default.
        .with_temperature(
            task.delegate
                .as_ref()
                .and_then(bravebot_core::delegate::DelegateSpec::temperature),
        )
        .with_variant(task.variant.clone());
    let request = match &task.output_schema {
        Some(schema) => request.with_response_format(Some(
            bravebot_aichat::protocol::ResponseFormat::json_schema(schema.value().clone()),
        )),
        None => request,
    };
    let request = if may_call_tools {
        // Who answers `read_output` is stated on this request's copy, since the
        // person can change the mode while the turn runs (RUN-14).
        let mut listed = offered.to_vec();
        tools::state_read_output_answer(&mut listed, read_output_is().stated());
        // Offered on the list or not at all, so the tool being there is the offering. Asked of
        // the mode again for the same reason as above.
        tools::state_vet_content_answer(
            &mut listed,
            super::setup::read_output_is(task, true).stated_for_vet_content(),
        );
        // Which lines may hold an expansion in an assignment is asked of the mode again, for the
        // same reason (CMDLINE-17).
        tools::state_run_expansions(
            &mut listed,
            crate::cmdline::Expansions::of(task.permission_mode.get()),
        );
        request.with_tools(listed)
    } else {
        request
    };
    if task.delegate.is_none() && reporter.wants_request_view() {
        reporter.request_built(RequestView::of(&request, system, &marks));
    }
    if task.delegate.is_none() && reporter.wants_fork() {
        reporter.exchange_forked(crate::aside::Fork::of(conversation));
    }
    request
}

/// What a compaction a turn made fires: the hooks, where they run, and where what they say goes.
///
/// Given for the turn a person asked for and not for a delegate, whose conversation is its own and
/// not the session's.
pub(super) struct AfterCompacting<'a> {
    pub hooks: &'a bravebot_config::hooks::Hooks,
    /// The hooks enabled plugins carry, asked about before one fires (PLUGIN-7).
    pub plugin_hooks: &'a crate::plugin_hooks::PluginHooks,
    /// Where the question about a plugin's hook is put.
    pub asker: &'a mut dyn Confirmer,
    pub workspace: &'a Workspace,
    /// The sentences the hooks said went wrong, for the turn's account of itself (HOOK-7).
    pub said: &'a mut Vec<String>,
    /// The turn's cancel, which ends a hook that is running (HOOK-7).
    pub cancel: &'a Cancel,
}

/// What a turn that may retrieve retrieves with, and for what.
#[derive(Clone, Copy)]
pub(super) struct Retrieving<'a> {
    pub retriever: &'a dyn crate::retrieval::Retriever,
    /// The turn's prompt, which the excerpts are found for.
    pub query: &'a str,
}

/// What one try at retrieving came to.
enum Retrieval {
    /// The cut moved, and the excerpts it found, drawn from these messages, are in front of the
    /// prompt.
    Cut(crate::report::Retrieved),
    /// The cut has nowhere worth moving to yet.
    NoStep,
    /// The excerpts could not be found, for this reason.
    Unavailable(crate::retrieval::Unavailable),
}

/// The most tokens of excerpts a round sends, whatever the window. Past this, more excerpts
/// mostly repeat what the best ones say.
const EXCERPT_CEILING: u64 = 6_000;

/// What the excerpts may cost when `kept` tokens of messages are sent whole: half of what those
/// leave of the budget, never more than a quarter of it, and never more than the ceiling, so the
/// request sits below the budget with room for the turn to run (RETRIEVE-19).
fn excerpt_budget(context_budget: u64, kept: u64) -> u64 {
    (context_budget.saturating_sub(kept) / 2)
        .min(context_budget / 4)
        .min(EXCERPT_CEILING)
}

/// Move the retrieval cut a step and keep the excerpts found for the prompt in front of it.
///
/// The trail gets one line of counts (RETRIEVE-12). Where the vectors are still being built, the
/// cut moves all the same and nothing is put in front of the prompt: the messages it passes stay
/// in the record to be indexed, and the prompt is owed its excerpts until a later round finds them
/// (RETRIEVE-31).
fn retrieve<S: Sink>(
    retrieving: Retrieving<'_>,
    context_budget: u64,
    policy: &mut Policy<'_, S>,
    conversation: &mut Conversation,
    steps: usize,
) -> Retrieval {
    let Some(cut) = conversation.retrieval_boundary(context_budget) else {
        return Retrieval::NoStep;
    };
    let budget = excerpt_budget(context_budget, conversation.tokens_from(cut));
    let recalled = match retrieving.retriever.retrieve(
        conversation,
        retrieving.query,
        conversation.ordinal_at(cut),
        usize::try_from(budget).unwrap_or(usize::MAX),
    ) {
        Ok(recalled) => Some(recalled),
        Err(crate::retrieval::Unavailable::NotReady | crate::retrieval::Unavailable::Stale) => None,
        Err(why) => return Retrieval::Unavailable(why),
    };
    let passed = cut - conversation.retrieval_cut();
    conversation.cut_for_retrieval(cut);
    let Some(recalled) = recalled else {
        policy.record_retrieval_deferred(steps, passed);
        return Retrieval::Cut(crate::report::Retrieved {
            used: Vec::new(),
            tokens: 0,
            fell_back: None,
        });
    };
    let sent = recalled.excerpts.len();
    let ordinals: Vec<u32> = recalled
        .excerpts
        .iter()
        .map(|&(ordinal, _)| ordinal)
        .collect();
    let drawn_on = crate::report::Retrieved {
        used: conversation.places(&ordinals),
        tokens: recalled.tokens,
        fell_back: None,
    };
    if sent > 0 {
        conversation.insert_retrieved(
            recalled.text,
            crate::conversation::Excerpts {
                sent: recalled.excerpts,
                context: recalled.context,
            },
            recalled.model,
        );
    }
    conversation.set_recall_fallback_said(false);
    policy.record_retrieval(
        steps,
        sent,
        recalled.considered,
        recalled.tokens,
        passed,
        u64::try_from(recalled.latency.as_millis()).unwrap_or(u64::MAX),
    );
    Retrieval::Cut(drawn_on)
}

/// Find excerpts for a prompt given after the cut and keep them in front of it, leaving the cut
/// where it is (RETRIEVE-30).
///
/// For a turn within its budget, so a failure only means the prompt goes without excerpts: the
/// request fits, and nothing is summarised.
fn recall<S: Sink, R: Reporter>(
    retrieving: Retrieving<'_>,
    context_budget: u64,
    policy: &mut Policy<'_, S>,
    conversation: &mut Conversation,
    steps: usize,
    reporter: &mut R,
) {
    if !conversation.excerpts_owed() {
        return;
    }
    let cut = conversation.retrieval_cut();
    let budget = excerpt_budget(context_budget, conversation.tokens_from(cut));
    if budget == 0 {
        return;
    }
    let recalled = match retrieving.retriever.retrieve(
        conversation,
        retrieving.query,
        conversation.ordinal_at(cut),
        usize::try_from(budget).unwrap_or(usize::MAX),
    ) {
        Ok(recalled) => recalled,
        Err(why) => {
            policy.record_retrieval_skipped(steps, why.word());
            return;
        }
    };
    let sent = recalled.excerpts.len();
    let ordinals: Vec<u32> = recalled
        .excerpts
        .iter()
        .map(|&(ordinal, _)| ordinal)
        .collect();
    let drawn_on = crate::report::Retrieved {
        used: conversation.places(&ordinals),
        tokens: recalled.tokens,
        fell_back: None,
    };
    if sent > 0 {
        conversation.insert_recalled(
            recalled.text,
            crate::conversation::Excerpts {
                sent: recalled.excerpts,
                context: recalled.context,
            },
            recalled.model,
        );
    }
    conversation.set_recall_fallback_said(false);
    policy.record_retrieval(
        steps,
        sent,
        recalled.considered,
        recalled.tokens,
        0,
        u64::try_from(recalled.latency.as_millis()).unwrap_or(u64::MAX),
    );
    reporter.retrieved(drawn_on);
}

/// How hard a request presses on its context budget.
#[derive(Clone, Copy)]
struct Pressure {
    budget: u64,
    /// Past the budget, or refused, with compaction allowed.
    due: bool,
    /// The service refused the last request, so something has to be cut.
    refused: bool,
}

/// What retrieving before a request left to do.
enum Retrieved {
    /// The cut shortened the conversation.
    Cut,
    /// The request goes as it is, with nothing to compact.
    AsItIs,
    /// Compaction decides, told why retrieval could not where it could not.
    Compact(Option<crate::retrieval::Unavailable>),
}

/// What the person is told once a summary is adopted. The fallback is said once, and again only
/// after retrieval has worked in between.
fn say_compacted<R: Reporter>(
    reporter: &mut R,
    conversation: &mut Conversation,
    fell_back: Option<crate::retrieval::Unavailable>,
    (summarised, kept): (usize, usize),
) {
    match fell_back {
        Some(why) if !conversation.recall_fallback_said() => {
            conversation.set_recall_fallback_said(true);
            reporter.narration(crate::retrieval::fallback_narration(why));
        }
        _ => reporter.narration(format!(
            "the conversation was getting long, so {summarised} earlier messages were summarised \
             and the last {kept} kept as they are"
        )),
    }
}

/// Retrieve rather than summarise, for a bot's turn with the setting on (RETRIEVE-13), leaving
/// compaction to where it could not (RETRIEVE-7). Within the budget there is nothing to cut, but a
/// prompt past the cut still needs excerpts of its own (RETRIEVE-30).
fn retrieve_if_due<S: Sink, R: Reporter>(
    retrieving: Retrieving<'_>,
    pressure: Pressure,
    policy: &mut Policy<'_, S>,
    conversation: &mut Conversation,
    steps: usize,
    reporter: &mut R,
    (account, spent): (&crate::outcome::Spent, &Elapsed),
) -> Retrieved {
    if !pressure.due {
        recall(
            retrieving,
            pressure.budget,
            policy,
            conversation,
            steps,
            reporter,
        );
        return Retrieved::Compact(None);
    }
    match retrieve(retrieving, pressure.budget, policy, conversation, steps) {
        Retrieval::Cut(drawn_on) => {
            reporter.retrieved(drawn_on);
            reporter.spent(crate::outcome::Spent {
                context_tokens: 0,
                timing: spent.finish(account),
                ..*account
            });
            Retrieved::Cut
        }
        // The cut would pass too little to be worth a new prefix (RETRIEVE-8). Summarising
        // instead would send twice what the excerpts already carry, so the request goes as it
        // is, unless the service refused it and something has to be cut.
        Retrieval::NoStep if !pressure.refused => {
            recall(
                retrieving,
                pressure.budget,
                policy,
                conversation,
                steps,
                reporter,
            );
            Retrieved::AsItIs
        }
        Retrieval::NoStep => Retrieved::Compact(None),
        Retrieval::Unavailable(why) => {
            policy.record_retrieval_fallback(steps, why.word());
            reporter.retrieved(crate::report::Retrieved {
                used: Vec::new(),
                tokens: 0,
                fell_back: Some(why),
            });
            Retrieved::Compact(Some(why))
        }
    }
}

/// Run the hooks declared for `compacted`, the person's own and the plugins' that were answered
/// yes, and say which plugin's files no longer match the install (HOOK-2, HOOK-11).
fn fire_compacted<R: Reporter>(
    after: AfterCompacting<'_>,
    session: &crate::chatgpt::AccountSession,
    reporter: &mut R,
) {
    let joined = after.plugin_hooks.joined_with(
        after.hooks,
        bravebot_config::hooks::Moment::Compacted,
        None,
        session.plugin_hook_answers(),
        after.asker,
    );
    after.said.extend(super::fire_hooks(
        &joined,
        bravebot_config::hooks::Moment::Compacted,
        None,
        after.workspace,
        reporter,
        Some(after.cancel),
    ));
    after.said.extend(super::say_stopped_plugins(
        session.plugin_hook_answers(),
        reporter,
    ));
}

/// Shorten the conversation before a request when it is past the budget, or when the service
/// refused the last one and there may be something to cut.
///
/// Decided from token counts and the turn's own flags.
///
/// Once a summary has been adopted, the hooks declared for `compacted` run (HOOK-2). They read
/// nothing of the summary and decide nothing about the turn, which goes on as it would have.
///
/// Returns whether the conversation was made shorter, by dropping old tool results, by a cut or by
/// a summary. A measurement of its size taken before that no longer describes it.
#[expect(
    clippy::too_many_arguments,
    reason = "the arguments are the turn's collaborators, its spend and step counters, the compaction flag and the hooks"
)]
#[expect(
    clippy::too_many_lines,
    reason = "the steps of one compaction share the turn's counters and are read in order"
)]
pub(super) fn compact_if_due<S: Sink, R: Reporter, T: Subscription>(
    config: &Config,
    egress: &Egress,
    session: &crate::chatgpt::AccountSession,
    cancel: &Cancel,
    policy: &mut Policy<'_, S>,
    conversation: &mut Conversation,
    reporter: &mut R,
    subscription: Option<&mut T>,
    turn_model: Option<&str>,
    steps: usize,
    account: &mut crate::outcome::Spent,
    spent: &mut Elapsed,
    may_compact: &mut bool,
    retries: &mut Retries,
    retrieving: Option<Retrieving<'_>>,
    afterwards: Option<AfterCompacting<'_>>,
    record: Option<&crate::swarm_record::SwarmRecord>,
    // The delegate's sampling temperature, which its summary request asks for too (AGENT-10).
    temperature: Option<f64>,
) -> Result<bool, TurnError> {
    // Before the request rather than after the reply that overflowed. The figure being
    // compared is the last round's, so this is one round late by construction, which is why
    // the budget sits below any window rather than at it.
    let mut shortened = false;
    let mut masked = false;
    // The cheaper step first (COMPACT-18): drop what old tool results hold, and summarise only
    // if that was not enough. A refused request has no figure to lower, so it goes straight on.
    if retries.refused.is_none()
        && *may_compact
        && account.context_tokens >= config.context_budget
        && conversation.mask_old_results().is_some()
    {
        masked = true;
        account.context_tokens = conversation.last_request_tokens();
        reporter.spent(crate::outcome::Spent {
            timing: spent.finish(&*account),
            ..*account
        });
    }
    let due = |account: &crate::outcome::Spent, may_compact: bool, retries: &Retries| {
        retries.refused.is_some() || may_compact && account.context_tokens >= config.context_budget
    };
    let mut fell_back = None;
    if let Some(retrieving) = retrieving {
        let pressure = Pressure {
            budget: config.context_budget,
            due: due(account, *may_compact, retries),
            refused: retries.refused.is_some(),
        };
        match retrieve_if_due(
            retrieving,
            pressure,
            policy,
            conversation,
            steps,
            reporter,
            (account, spent),
        ) {
            Retrieved::Cut => shortened = true,
            Retrieved::AsItIs => return Ok(masked),
            Retrieved::Compact(why) => fell_back = why,
        }
    }
    if !shortened && due(account, *may_compact, retries) {
        reporter.phase(Phase::Compacting);
        let mut chat = crate::processor::Chat::new(config, egress, session)
            .spending(subscription)
            .on(turn_model)
            .sampled_at(temperature)
            .stoppable_by(cancel);
        // A summary is a model call, so it belongs in the inference figure for the same reason
        // its tokens belong in the total: the turn was waiting on the endpoint for it.
        let summarising = Instant::now();
        let summary = crate::compact::compact(policy, &mut chat, conversation, steps, None);
        let interval = crate::timing::Interval::since(summarising);
        spent.inference += interval.duration();
        reporter.inference_interval(interval);
        if let Err(error) = &summary
            && let Some(usage) = error.completed_usage()
        {
            account.add_request(crate::outcome::Purpose::Compaction, usage);
            crate::swarm_record::note_spend(
                record,
                policy,
                steps,
                crate::outcome::Purpose::Compaction,
                usage,
                false,
            );
            reporter.spent(crate::outcome::Spent {
                timing: spent.finish(&*account),
                ..*account
            });
        }
        match summary {
            Ok(Some(done)) => {
                shortened = true;
                account.add_request(crate::outcome::Purpose::Compaction, done.usage);
                crate::swarm_record::note_spend(
                    record,
                    policy,
                    steps,
                    crate::outcome::Purpose::Compaction,
                    done.usage,
                    true,
                );
                spent.compactions += 1;
                // The figure measured the conversation the summary replaced.
                reporter.spent(crate::outcome::Spent {
                    context_tokens: 0,
                    timing: spent.finish(&*account),
                    ..*account
                });
                say_compacted(
                    reporter,
                    conversation,
                    fell_back,
                    (done.summarised, done.kept),
                );
                if let Some(after) = afterwards {
                    fire_compacted(after, session, reporter);
                }
            }
            // Nothing to shorten yet, which is the ordinary answer and not worth a word.
            // Nothing was sent, so asking again next round is free, and a round or two later
            // there usually is something.
            //
            // Said nothing rather than saying so. Once a conversation is past the budget and
            // cannot get under it, this is the answer on nearly every round of every turn for
            // the rest of the session, and a line the user can do nothing about, repeated
            // forever, buries the ones they can. What it was there to prevent, a session
            // running out of room with no warning, is the context gauge's job, and the gauge
            // does it better: it is always on screen, and it says nothing twice.
            Ok(None) => {}
            // The conversation is untouched, so the turn carries on with the history it had.
            // Failing the turn over this would turn a request that might still have fit into
            // one that certainly does not happen.
            Err(crate::compact::CompactError::Chat(error)) if error.is_cancelled() => {
                return Err(error.into());
            }
            Err(error) => {
                *may_compact = false;
                reporter.summary_failed(crate::report::Why::of_summary(&error));
            }
        }
    }

    // A request the service refused, and nothing to cut: the refusal is reported as it
    // always was, with no second request to repeat it (COMPACT-14).
    if let Some(error) = retries.refused.take()
        && !shortened
    {
        return Err(error.into());
    }
    Ok(shortened || masked)
}

/// A change other than a foreground run's, since each check last failed (PROCMEM-3). A delegate's
/// writes in its own checkout change nothing the checks here run against.
fn procedure_change(workspace: &Workspace) {
    if workspace.checkout().is_none() {
        workspace.procedure_checks().changed();
    }
}

/// What the turn does once its rounds have returned, whatever way they ended: end the jobs it
/// does not keep, hand the counts to the caller, report what the turn spent, and say when files
/// changed and no command was run.
///
/// Decided from the turn's own counters and flags. No reply or tool result is read.
#[expect(
    clippy::too_many_arguments,
    reason = "the turn's own counters and where they are handed back, each a separate value the caller holds, and the workspace whose checks a stopped job's change counts for"
)]
pub(super) fn close_the_rounds<S: Sink, R: Reporter>(
    workspace: &Workspace,
    policy: &mut Policy<'_, S>,
    reporter: &mut R,
    state: &mut State<'_>,
    began: Instant,
    may_run: bool,
    rounds_taken: &mut usize,
    worked_out: &mut Worked,
) {
    // Whatever way the rounds ended, a stop and a failed request included: each leaves the jobs
    // to die with the turn, and the person is told which ones before they do.
    //
    // Except where the session keeps them: those are left running for the next turn to find, and
    // are ended by the session ending (RUN-15).
    if !state.jobs.is_kept() {
        // What the stopped jobs left is counted, as each one's end would have been (GROUND-1).
        for _ in 0..state.jobs.stop_all(policy, reporter) {
            state.worked.count_job_write(state.steps);
            procedure_change(workspace);
        }
    }
    *rounds_taken = state.steps;
    *worked_out = state.worked.clone();
    // A ChatGPT sign-in renewed by a call that is not a round's request, such as the goal check or a
    // processor, and not said yet (CHATGPT-7).
    crate::chatgpt::say_an_unsaved_renewal(reporter);
    crate::xai::say_an_unsaved_renewal(reporter);
    state.spent.wall = began.elapsed();
    reporter.spent(crate::outcome::Spent {
        timing: state.spent.finish(&state.account),
        ..state.account
    });

    // Said to the person, not to the planner, which gets its own question while the turn is still
    // going and can still act on it. They are the one about to act on a diff, and nothing the turn
    // leaves behind distinguishes a change that was compiled from one that was never tried. Not a
    // reproach: plenty of turns have nothing to build, and this says what happened rather than
    // what should have.
    //
    // Above the unwrap, so a stop and a failed request say it too: either leaves the same changed
    // files on disk as an answer does, and being stopped with none of it compiled is the state a
    // person is least able to spot for themselves. Both are the round loop's own record, settled
    // by whatever it and the delegates it took back did before it ended, and every delegate is
    // taken back before the rounds return.
    //
    // Only where a run was possible, the state the planner's question is asked in. A definition
    // or a delegate whose tools leave out `run` could not have built what it wrote, so the line
    // would report something it had no way to do.
    if may_run && state.worked.changed_at.is_some() && !state.worked.ran_a_program {
        reporter.narration(
            "files changed this turn and no command was run, so none of it has been \
         built or tested"
                .to_string(),
        );
    }
}

/// Say so, to the person and in the turn's notices, when the endpoint answered with a different
/// model from the one a definition named or a loaded skill moved the turn onto.
///
/// Compared by name from the turn's own record of what it asked for. The answering model's name is
/// only compared, as in [`model_was_substituted`]; the reply is not read.
pub(super) fn note_substituted_models<R: Reporter>(
    config: &Config,
    reporter: &mut R,
    state: &mut State<'_>,
    addressed: Option<&bravebot_core::delegate::Addressed>,
    definition_model: Option<&(String, String)>,
    answered: &str,
) {
    // Compared the way a delegate's model is, because the endpoint substitutes rather than refuses
    // a name it will not serve. The sentence names the definition and the model it named, and
    // never the one that answered (ADDRESS-11).
    if let (Some(addressed), Some((written, resolved))) = (addressed, definition_model)
        && model_was_substituted(config, resolved, answered)
    {
        let said = t!(
            delegate_model_substituted,
            definition = addressed.name(),
            model = written
        );
        reporter.notice(said.clone());
        state
            .notices
            .push(crate::skills::Notice::from_message(said));
    }
    // The same comparison for a model a loaded skill moved the turn onto, naming the skill and
    // the model as its file wrote it (SKILL-15). A delegate's turn is covered here too.
    if let Some((skill, written)) = &state.switched_by {
        let resolved = state.turn_model.as_deref().unwrap_or(&config.default_model);
        if model_was_substituted(config, resolved, answered) {
            let said = t!(skill_model_substituted, skill = skill, model = written);
            reporter.notice(said.clone());
            state
                .notices
                .push(crate::skills::Notice::from_message(said));
        }
    }
}

/// What the delegates this turn has started and not yet collected may still spend between them,
/// which is the sum of the budgets they were started with (DELEGATE-29).
///
/// What a delegate spent is added to the turn's account only when the turn collects it, so until
/// then the account does not show it and a later `spawn_agent` call would hand out the same
/// tokens again. A delegate started under a budget always carries one, so a delegate with none
/// reserves nothing. Counts the driver holds, never a reply.
pub(super) fn reserved_by(delegates: &[Working<'_>]) -> u64 {
    delegates
        .iter()
        .flat_map(|delegate| {
            let reviewer = delegate.reviewer.and_then(|(_, budget)| budget);
            [delegate.budget, reviewer]
        })
        .flatten()
        .fold(0, u64::saturating_add)
}

/// The part of what a delegate has left that the delegates it starts may carry between them, as
/// a numerator over [`CHILDREN_SHARE_DENOMINATOR`]: three quarters. The rest stays with the
/// delegate, so after it collects them it can still make its edits and write its report
/// (DELEGATE-29). The figure is chosen and not measured, as `INTEGRATION_RESERVE` is for time.
const CHILDREN_SHARE_NUMERATOR: u64 = 3;
const CHILDREN_SHARE_DENOMINATOR: u64 = 4;

/// What a delegate's budget leaves for the delegates it starts: three quarters of the budget less
/// what the delegate has spent, less `reserved`, the budgets of the delegates it started and has
/// not collected (DELEGATE-29). The quarter kept is taken from what the delegate has not spent,
/// so delegates started in one call, in several calls of a round or in later rounds never hold
/// more than three quarters of it between them. `None` for a run that is not a delegate or has
/// no budget. Counts only.
fn budget_left(task: &Task, spent: u64, reserved: u64) -> Option<u64> {
    task.delegate
        .as_ref()
        .and_then(bravebot_core::delegate::DelegateSpec::budget)
        .map(|budget| children_share(budget.saturating_sub(spent)).saturating_sub(reserved))
}

/// Three quarters of `left`, rounded down, so a delegate with one token left has none to share.
/// Saturating, so a count near `u64::MAX` cannot wrap.
///
/// `bravebot-agent` is not read by Verus, so no contract states the properties (VER-001). A
/// contract would state that the result is never above `left`, that it equals `left * 3 / 4`
/// computed without overflow for every `left`, and that `budget_left` is never above three
/// quarters of what is unspent.
fn children_share(left: u64) -> u64 {
    // Divide first for a count that multiplication would overflow, and add back the remainder's
    // share, so the result is the same as `left * 3 / 4` where that does not overflow.
    let whole = (left / CHILDREN_SHARE_DENOMINATOR).saturating_mul(CHILDREN_SHARE_NUMERATOR);
    let rest =
        (left % CHILDREN_SHARE_DENOMINATOR) * CHILDREN_SHARE_NUMERATOR / CHILDREN_SHARE_DENOMINATOR;
    whole.saturating_add(rest)
}

/// Everything a tool works with for one call of a round: the turn's inputs, what the plan settled,
/// the counters and handles the tools change, and the conversation's quarantine and shown reads.
///
/// Every field comes from the turn's own settings, plan and state. `messages` is the request the
/// advisor is shown. No result is read.
#[expect(
    clippy::too_many_arguments,
    reason = "the turn's inputs, plan and state, the conversation's two stores, the request, the lines typed and the arrival handle are each a separate borrow of a separate owner"
)]
pub(super) fn tools_for_a_call<'a>(
    inputs: Inputs<'a>,
    plan: &'a Plan<'_>,
    state: &'a mut State<'_>,
    quarantine: &'a mut bravebot_core::slot::SlotStore,
    reads: &'a mut crate::conversation::ShownReads,
    messages: &'a [Message],
    typed: &'a [String],
    arrival: &crate::interjections::Arrival,
    delegate_may_delegate: bool,
    board_running: bool,
    board: Option<bravebot_core::board::Board>,
    reserved: u64,
    running_delegates: Vec<(
        bravebot_core::delegate::DelegateId,
        bravebot_core::cancel::DelegateStop,
    )>,
) -> tools::Tools<'a> {
    let Inputs {
        config,
        egress,
        workspace,
        task,
        cancel,
        advisor,
        image_model,
        ..
    } = inputs;
    tools::Tools {
        workspace,
        output_cap: task.output_cap.unwrap_or(tools::OUTPUT_CAP),
        download_cap: task.download_cap.unwrap_or(tools::DOWNLOAD_CAP),
        deadlines: task.deadlines,
        skills: &plan.catalogue,
        slots: quarantine,
        reads,
        chat: crate::processor::Chat::new(config, egress, task.account_session())
            .spending(state.subscription.as_mut())
            .on(state.turn_model.as_deref())
            .stoppable_by(cancel),
        cancel,
        // A delegate takes no lines, so a line the person typed is not one its wait could end for
        // (INPUT-10).
        arrival: if task.delegate.is_none() {
            arrival.clone()
        } else {
            crate::interjections::Arrival::never()
        },
        scheduling: plan.scheduling,
        arming: plan.arming,
        running: plan.running,
        beside: state.beside,
        armed: &mut state.armed,
        home: task.home.as_deref(),
        profile: task.profile.as_deref(),
        cache: task.cache.as_deref(),
        remembering: task.remembering.as_deref(),
        deadline: state.deadline,
        budget_left: budget_left(task, state.account.budgeted_tokens, reserved),
        advising: advisor.map(|model| crate::advisor::Advising {
            model,
            context: messages,
            asked: &mut state.advice_asked,
        }),
        image_model,
        // Only a session the person has typed to, and never a delegate: its task is a sentence the
        // driver composed, so there is nothing of the person's for the classifier to read (AUTO-3).
        classifying: (task.delegate.is_none()
            && !typed.is_empty()
            && task.permission_mode.get() == crate::PermissionMode::Auto)
            .then_some(crate::classifier::Classifying {
                typed,
                environment: task.permissions.auto_environment(),
            }),
        typed: if task.delegate.is_none() { typed } else { &[] },
        messaging: task
            .courier
            .as_deref()
            .filter(|_| task.delegate.is_none())
            .map(|courier| crate::messages::Messaging {
                courier,
                ledger: &mut state.messages_sent,
            }),
        delegated: task.delegate.is_some(),
        keeping_links: task.keeps_links,
        ctr: super::setup::keeps_ctr(config.ctr_memory, task),
        procedures: super::setup::keeps_procedures(config.procedure_memory, task),
        default_repository: task
            .default_repository
            .as_ref()
            .map(|(owner, repo)| (owner.as_str(), repo.as_str())),
        found: Vec::new(),
        confined_to: task.confined_to(plan.addressed.as_ref()),
        delegate: task.delegate.as_ref().map(|spec| tools::DelegateCall {
            capabilities: spec.capabilities(),
            may_delegate: delegate_may_delegate,
            in_checkout: workspace.checkout().is_some(),
            kind: spec.kind().as_str(),
            id: spec.id(),
        }),
        offered: Some(&state.offered),
        servers: state.servers.as_deref_mut(),
        mcp: state.mcp.as_ref().map(|(offer, _)| offer),
        deferred: Some(&state.deferred),
        jobs: &mut *state.jobs,
        permission_mode: task.permission_mode.clone(),
        vouched_channel: task.vouched_channel,
        auto_vetting: task.auto_vetting,
        run_directory: &mut state.run_directory,
        confined_failures: &mut state.confined_failures,
        objections: &mut state.objections,
        confine_runs: task.confine_runs,
        // Read as the call is built, so a mode the person chose while the turn ran is the one this
        // call is decided under, in every one of its decisions (SANDBOX-22).
        sandbox: task.sandbox.get(),
        asks_about_unconfined: task.asks_about_unconfined,
        board_running,
        board,
        running_delegates,
        team: task.team.clone(),
        stop: task.stop.clone(),
    }
}

/// Add `found` to what the turn has named and report what was new. Appends to a list for the
/// person to read and decides nothing.
fn keep_references<P: Reporter + ?Sized>(
    state: &mut State<'_>,
    reporter: &mut P,
    found: &[crate::links::Reference],
) {
    let new = crate::links::merge(&mut state.references, found, crate::links::PER_TURN);
    if !new.is_empty() {
        reporter.references(&new);
    }
}

/// A task the board has ready: its place, id, kind, isolation, pool, instruction and the reports it
/// depends on.
type ReadyTask = (
    usize,
    String,
    String,
    Option<String>,
    Option<String>,
    String,
    Vec<(String, bravebot_core::value::Labelled<String>)>,
);

/// A task started in one pass: its place, id and the delegates it was started as.
type StartedTask = (usize, String, Vec<(DelegateId, crate::delegate::Seeded)>);

/// Start every task of the board that the driver's own record says may start (DELEGATE-38).
///
/// Reads the board's dependency lists and statuses, which only driver code sets, and nothing a
/// report or a message says. Each starts through the path `spawn_agent` uses, so the ceiling on
/// running delegates, the depth, the budget and the held set bound it as they bound any delegate
/// (DELEGATE-7, DELEGATE-29, DELEGATE-4). A task the gate refuses because the turn already has as
/// many delegates running as its ceiling allows stays `waiting` and ends the pass, so it and the
/// tasks after it start when one ends, in the order the board lists them. A task refused for any
/// other reason is set to `failed`, which the driver sets from the gate's own answer and no text,
/// the pass goes on to the tasks after it, and the refusal is kept for
/// [`tell_of_refused_tasks`]. The dependency reports go to the new delegate with the labels they
/// have.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the arguments are the turn's scope, inputs, plan, state and policy, the conversation holding the board, the delegates and the three shared channels a started delegate borrows, and the body is one pass that reads the ready tasks, starts them and hands each its team"
)]
pub(super) fn start_ready_tasks<'scope, 'env, S, C, R, P, K>(
    scope: &'scope std::thread::Scope<'scope, 'env>,
    inputs: Inputs<'scope>,
    plan: &Plan<'scope>,
    state: &mut State<'_>,
    system: &Prompt,
    policy: &mut Policy<'_, K>,
    conversation: &mut Conversation,
    reporter: &mut P,
    delegates: &mut Vec<Working<'scope>>,
    confirming: &'scope crate::shared::Lent<'_, C>,
    reporting: &'scope crate::shared::Lent<'_, R>,
    recording: &'scope crate::shared::Lent<'_, S>,
) where
    S: Sink + ?Sized + Send,
    C: Confirmer + ?Sized + Send,
    R: Reporter + ?Sized + Send,
    P: Reporter,
    K: Sink,
{
    let Inputs {
        config,
        egress,
        workspace,
        task,
        cancel,
        ..
    } = inputs;
    // Only the turn the person is watching writes a board, and a board with nothing ready starts
    // nothing and costs nothing.
    if task.delegate.is_some() || !policy.swarm() {
        return;
    }
    let target = conversation.board().control();
    let scheduled = target.get();
    if state
        .scheduled_target
        .replace(scheduled)
        .is_some_and(|old| old != scheduled)
    {
        reporter.save_board(conversation.stored_board());
        reporter.board_changed(conversation.board().snapshot());
    }
    let running = conversation.board().running_count();
    if running >= scheduled {
        if scheduled == 0 {
            // A board held at a target of 0 starts nothing, so it holds no place in a pool and its
            // turn ends as it does without pools. The tasks queue again when the hold is lifted.
            state
                .team_pools
                .keep_only(&std::collections::BTreeSet::new());
        } else {
            // The delegates running fill the target. Nothing is started or asked about, so the
            // slots the tickets hold now are noted as seen, and a slot given after this wakes the
            // wait once.
            state.team_pools.mark_start_pass();
        }
        return;
    }
    let ready: Vec<ReadyTask> = conversation
        .board()
        .ready()
        .into_iter()
        .filter(|&at| {
            state
                .retry_scope
                .as_ref()
                .is_none_or(|ids| ids.contains(conversation.board().tasks()[at].id()))
        })
        .map(|at| {
            let task = &conversation.board().tasks()[at];
            (
                at,
                task.id().to_string(),
                task.kind().to_string(),
                task.isolation().map(str::to_string),
                task.pool().map(str::to_string),
                task.brief().to_string(),
                conversation.board().reports_for(at),
            )
        })
        .collect();
    // A task that started, failed or left the board gives up its place in a pool's queue. A task
    // that is ready and names a pool takes its place the first time it is seen ready, so the queue
    // of a pool is in the order tasks became ready, across every board of the process
    // (DELEGATE-63). Read from the ready tasks' ids and pools, which the driver holds.
    // Only a task that names a pool keeps a place, so a board that replaces another and reuses an id
    // for a task with no pool gives the old place up.
    let ready_ids: std::collections::BTreeSet<&str> = ready
        .iter()
        .filter(|(_, _, _, _, pool, _, _)| pool.is_some())
        .map(|(_, id, ..)| id.as_str())
        .collect();
    state.team_pools.keep_only(&ready_ids);
    if ready.is_empty() {
        return;
    }
    let mut undeclared: Vec<(usize, String, String)> = Vec::new();
    let mut slotted: Vec<ReadyTask> = Vec::with_capacity(ready.len());
    for entry in ready {
        let (at, id, _, _, pool, _, _) = &entry;
        let Some(pool) = pool else {
            slotted.push(entry);
            continue;
        };
        // A restored or edited board can name a pool the settings no longer declare. The task is
        // set aside as one the gate refuses for good.
        let Some(capacity) = config.resource_pools.get(pool).copied() else {
            undeclared.push((
                *at,
                id.clone(),
                format!(
                    "The pool '{pool}' is not declared by the settings, so a task cannot take a \
                     slot of it."
                ),
            ));
            continue;
        };
        if state.team_pools.holds(id, pool, capacity) {
            slotted.push(entry);
        }
    }
    let ready = slotted;
    for (task_id, pool, in_use) in state.team_pools.take_to_tell() {
        policy.record_team_wait(&task_id, &pool);
        state.pool_waits.push((task_id, pool, in_use));
    }
    // The team's delegates are offered `message_session` for the other tasks of the board in place
    // of the planner's own (DELEGATE-42). The list is the same for every task of the team.
    let mut team_tools = state.offered.clone();
    tools::offer_team_tools(
        &mut team_tools,
        conversation.board().shared_goal(),
        conversation.board().open_work(),
        policy.team_message_characters(),
        conversation.board().message_fields(),
    );
    let inherited = super::Inherited {
        parent_may_answer: state.kind_may_answer && super::Inherited::may_answer(&state.offered),
        tools: team_tools,
        system: system.clone().without_trusted("kept facts"),
    };
    let may_delegate = false;
    let board_running = conversation.board().has_running();
    let mut started: Vec<StartedTask> = Vec::new();
    let refused_now: Vec<(usize, String, String)>;
    {
        let (quarantine, reads) = conversation.for_a_tool();
        let mut tools = tools_for_a_call(
            inputs,
            plan,
            &mut *state,
            quarantine,
            reads,
            &[],
            &[],
            &crate::interjections::Arrival::never(),
            may_delegate,
            board_running,
            None,
            reserved_by(delegates),
            running_of(delegates),
        );
        let mut refused: Vec<(usize, String, String)> = std::mem::take(&mut undeclared);
        for (at, id, kind, isolation, _, instruction, reports) in ready {
            // Refusals leave the place free. A lower target never withdraws a start.
            if running + started.len() >= target.get() {
                break;
            }
            match tools::start_task(
                policy,
                &mut tools,
                reporter,
                &kind,
                isolation.as_deref(),
                &instruction,
                &reports,
            ) {
                tools::TaskStart::Started(seeded, _) => started.push((at, id, seeded)),
                // The ceiling lifts when a running delegate ends, so the pass stops and the task
                // and the ones after it keep their places for the next. A task that holds a slot
                // of a pool keeps it until it starts.
                tools::TaskStart::WaitsForAPlace => break,
                // Nothing a running delegate does lifts this one, so the task is set aside and the
                // tasks after it are tried.
                tools::TaskStart::Refused(refusal) => refused.push((at, id, refusal)),
            }
        }
        refused_now = refused;
    }
    for (at, task_id, refusal) in refused_now {
        // A task set aside for good gives up its place in a pool.
        state.team_pools.release(&task_id);
        let settled = conversation.board_mut().refused(at);
        policy.record_dependency_progress(settled);
        reporter.save_board(conversation.stored_board());
        state.refused_tasks.push((task_id, refusal));
    }
    let mail = std::sync::Arc::clone(conversation.mail());
    for (at, task_id, mut seeded) in started {
        if let Some((id, first)) = seeded.first_mut() {
            let (rounds, mut tokens) = conversation.board().tasks()[at].remaining();
            // The checker of its work spends from the same remainder, so each is held to half of
            // it (DELEGATE-77).
            if let (Some(left), Some(reviewer)) = (tokens, first.reviewer.as_mut()) {
                reviewer.seeded.spec.restrict_attempt(None, Some(left / 2));
                tokens = Some(left - left / 2);
            }
            first.spec.restrict_attempt(rounds, tokens);
            // `spawn_agent` says this in its result, which a board's start has no use for, so it
            // is queued to be said before the next request (DELEGATE-77).
            if first.spec.validation().is_some() && first.reviewer.is_none() {
                state.unchecked_tasks.push((task_id.clone(), *id));
            }
            conversation.board_mut().started(at, *id);
            reporter.save_board(conversation.stored_board());
            policy.record_team_start(&task_id, *id);
            mail.started(&task_id, *id);
            // The delegate holds the slot until its thread ends, by any route (DELEGATE-63).
            first.pool_ticket = state.team_pools.take(&task_id);
            first.team = Some(crate::messages::Team::new(
                std::sync::Arc::clone(&mail),
                task_id,
                *id,
            ));
        }
        let Some((lead, _)) = seeded.first().map(|(id, seeded)| (*id, seeded)) else {
            continue;
        };
        let batch = super::Batch::of_call(lead, seeded.len(), 1);
        let record = crate::swarm_record::for_run(
            &mut state.swarm_record,
            &mut state.swarm_record_tried,
            &mut state.swarm_record_unopened,
            config.swarm,
            task.delegate.is_some(),
            workspace.state_directory(),
            state.swarm_began,
        )
        .cloned();
        crate::swarm_record::trace_an_unopened_record(&mut state.swarm_record_unopened, policy);
        start_delegates(
            scope,
            seeded,
            &batch,
            delegates,
            state.servers.as_deref(),
            confirming,
            reporting,
            recording,
            config,
            egress,
            workspace,
            task,
            cancel,
            plan.premium_key,
            &state.turn_model,
            state.effort,
            &inherited,
            record.as_ref(),
        );
    }
    reporter.board_changed(conversation.board().snapshot());
}

/// Whether some entry's dependency has finished and the entry has not started (DELEGATE-78).
pub(super) fn an_entry_is_ready(state: &State<'_>) -> bool {
    state.chains.iter().any(|batch| {
        batch
            .chain
            .as_ref()
            .is_some_and(|chain| chain.borrow().has_ready())
    })
}

/// Every entry that still waits for another will not start, for the reason `why`.
pub(super) fn drop_waiting_entries<R: Reporter>(
    state: &mut State<'_>,
    conversation: &mut Conversation,
    reporter: &mut R,
    why: &str,
) -> bool {
    let mut dropped = false;
    for batch in &state.chains {
        let Some(chain) = &batch.chain else {
            continue;
        };
        let count = chain.borrow().unstarted();
        for said in chain.borrow_mut().drop_waiting(why) {
            conversation.push_composed_from(
                Message::user(said),
                Composed::Notice,
                Provenance::Driver,
            );
            dropped = true;
        }
        if count > 0 {
            reporter.narration(t!(delegation_entries_not_started, count = count).to_string());
        }
    }
    dropped
}

/// Start each entry of a `spawn_agent` call whose dependency has finished (DELEGATE-78).
///
/// The entry goes through the same gate as one started by the call, when it starts, with the
/// call's own arguments. Where the delegate ceiling is full it waits for one of this run's own
/// delegates to end; with none working there is nothing to wait for, so it is refused. Returns
/// whether the planner was told that an entry will not start.
#[expect(
    clippy::too_many_arguments,
    reason = "the turn's inputs, plan and state, the two stores and the delegate handles are each a separate borrow of a separate owner"
)]
#[expect(
    clippy::too_many_lines,
    reason = "one waiting entry is gated, started and recorded in order, and much of the length is the argument lists of the calls that take the turn's borrows"
)]
pub(super) fn start_waiting_entries<'scope, 'env, S, C, R, P, K>(
    scope: &'scope std::thread::Scope<'scope, 'env>,
    inputs: Inputs<'scope>,
    plan: &Plan<'scope>,
    state: &mut State<'_>,
    system: &Prompt,
    policy: &mut Policy<'_, K>,
    conversation: &mut Conversation,
    reporter: &mut P,
    delegates: &mut Vec<Working<'scope>>,
    confirming: &'scope crate::shared::Lent<'_, C>,
    reporting: &'scope crate::shared::Lent<'_, R>,
    recording: &'scope crate::shared::Lent<'_, S>,
) -> bool
where
    S: Sink + ?Sized + Send,
    C: Confirmer + ?Sized + Send,
    R: Reporter + ?Sized + Send,
    P: Reporter,
    K: Sink,
{
    let Inputs {
        config,
        egress,
        workspace,
        task,
        cancel,
        ..
    } = inputs;
    // A stopped or cancelled turn starts nothing.
    if cancel.is_cancelled() || task.stop.as_ref().is_some_and(|stop| stop.is_requested()) {
        return drop_waiting_entries(state, conversation, reporter, "the turn was stopped.");
    }
    // A limit that ends the turn's own work starts no more delegates. The report just collected
    // may be what reached it.
    if !state.may_call_tools {
        return drop_waiting_entries(
            state,
            conversation,
            reporter,
            "the turn has no more tool calls.",
        );
    }
    if token_limit_reached(task, state)
        .or_else(|| time_limit_reached(task, state))
        .is_some()
    {
        return drop_waiting_entries(
            state,
            conversation,
            reporter,
            "the run has reached its limit.",
        );
    }
    let mut refused = false;
    for batch in state.chains.clone() {
        let Some(chain) = batch.chain.clone() else {
            continue;
        };
        loop {
            let Some(ready) = chain.borrow().next_ready() else {
                break;
            };
            let at = ready.at;
            let outcome = {
                let delegate_may_delegate = task.delegate.as_ref().is_some_and(|spec| {
                    super::setup::delegate_may_delegate(spec, policy.delegates())
                });
                let (quarantine, reads) = conversation.for_a_tool();
                let mut tools = tools_for_a_call(
                    inputs,
                    plan,
                    &mut *state,
                    quarantine,
                    reads,
                    &[],
                    &[],
                    &crate::interjections::Arrival::never(),
                    delegate_may_delegate,
                    false,
                    None,
                    reserved_by(delegates),
                    running_of(delegates),
                );
                tools::start_entry(policy, &mut tools, reporter, ready)
            };
            let seeded = match outcome {
                tools::TaskStart::Started(seeded, said) => {
                    // What the call's own answer says of an entry that started with it: without
                    // this the planner never learns the number, what the delegate was started
                    // without, or what its checkout holds (DELEGATE-33, CHECKOUT-23).
                    conversation.push_composed_from(
                        Message::user(said),
                        Composed::Notice,
                        Provenance::Driver,
                    );
                    seeded
                }
                tools::TaskStart::WaitsForAPlace if !delegates.is_empty() => break,
                tools::TaskStart::WaitsForAPlace => {
                    let said = chain.borrow_mut().refused(
                        at,
                        "there is no free place for a delegate and none of yours is working.",
                    );
                    conversation.push_composed_from(
                        Message::user(said),
                        Composed::Notice,
                        Provenance::Driver,
                    );
                    refused = true;
                    continue;
                }
                tools::TaskStart::Refused(why) => {
                    let said = chain.borrow_mut().refused(at, &why);
                    conversation.push_composed_from(
                        Message::user(said),
                        Composed::Notice,
                        Provenance::Driver,
                    );
                    refused = true;
                    continue;
                }
            };
            if let Some((id, _)) = seeded.first() {
                chain.borrow_mut().started(at, *id);
            }
            let inherited = super::Inherited {
                parent_may_answer: state.kind_may_answer
                    && super::Inherited::may_answer(&state.offered),
                tools: state.offered.clone(),
                system: system.clone().without_trusted("kept facts"),
            };
            let record = crate::swarm_record::for_run(
                &mut state.swarm_record,
                &mut state.swarm_record_tried,
                &mut state.swarm_record_unopened,
                config.swarm,
                task.delegate.is_some(),
                workspace.state_directory(),
                state.swarm_began,
            )
            .cloned();
            crate::swarm_record::trace_an_unopened_record(&mut state.swarm_record_unopened, policy);
            start_delegates(
                scope,
                seeded,
                &batch,
                delegates,
                state.servers.as_deref(),
                confirming,
                reporting,
                recording,
                config,
                egress,
                workspace,
                task,
                cancel,
                plan.premium_key,
                &state.turn_model,
                state.effort,
                &inherited,
                record.as_ref(),
            );
        }
    }
    refused
}

/// A task of a checkpoint as the question names it: its id, the attempt the driver is on and the
/// label its report carries.
fn named_in_question(task: &bravebot_core::board::Task) -> crate::team_acceptance::Named<'_> {
    crate::team_acceptance::Named {
        id: task.id(),
        attempt: task.attempt(),
        label: task
            .report_label()
            .map_or_else(|| "none".to_string(), |label| label.to_string()),
    }
}

/// Put the producer and reviewer of a board's checkpoint to the person once both have finished
/// (DELEGATE-50).
///
/// Asked from the driver's own record: both statuses are `finished` and nobody has answered about
/// these attempts of the two tasks. The question is the driver's words around two task ids the
/// board accepted, so it holds no word of either report. Only the first fixed choice accepts, and
/// the answer is recorded against the attempts it was given for. A skip, a timeout, typed words
/// and a confirmer that asks nobody record nothing and leave the held-back tasks waiting. That
/// pair is not put again this turn, so an unattended run asks once rather than every round.
///
/// Only the turn the person is watching asks. A delegate has no board and no person to ask.
pub(super) fn ask_for_acceptance<S: Sink, C: Confirmer>(
    inputs: Inputs<'_>,
    state: &mut State<'_>,
    policy: &mut Policy<'_, S>,
    conversation: &mut Conversation,
    confirmer: &mut C,
) {
    use crate::team_acceptance::{Verdict, asked_afresh, question, verdict};
    use bravebot_core::ask::{self, Series};

    if inputs.task.delegate.is_some() || !policy.swarm() {
        return;
    }
    let board = conversation.board();
    let Some((producer, reviewer)) = board.awaiting_acceptance() else {
        return;
    };
    let attempts = (producer.attempt(), reviewer.attempt());
    let asked = (
        producer.id().to_string(),
        reviewer.id().to_string(),
        attempts.0,
        attempts.1,
    );
    if state.acceptance_asked.as_ref() == Some(&asked) {
        return;
    }
    let protected: Vec<String> = board
        .checkpoint()
        .map(|checkpoint| checkpoint.protected().to_vec())
        .unwrap_or_default();
    let (producer_id, reviewer_id) = (producer.id().to_string(), reviewer.id().to_string());
    let series = policy.label_model_output(
        "team_board",
        Series::new(vec![question(
            &named_in_question(producer),
            &named_in_question(reviewer),
            &protected,
        )]),
    );
    state.acceptance_asked = Some(asked);
    let canonical = policy.render_in_place("team_board", &series, |s| ask::canonical_series(&s));
    if let Err(denial) = policy.before_asking("team_board", &canonical) {
        say_the_held_back_tasks_wait(
            conversation,
            &format!(
                "A person could not be asked to accept the work of '{producer_id}' and '{reviewer_id}': {denial}."
            ),
        );
        return;
    }
    let shaped = policy.render_in_place("team_board", &series, |s| ask::asking(&s));
    let proof = policy.authorise_display_release("the acceptance of a team board");
    let mut asking = shaped.declassify(&proof);
    asked_afresh(&mut asking);
    let answers = confirmer.ask_user(&asking);
    if let Err(denial) = policy.record_answers("team_board", &series, &answers) {
        say_the_held_back_tasks_wait(
            conversation,
            &format!(
                "The answer about the work of '{producer_id}' and '{reviewer_id}' could not be recorded: {denial}."
            ),
        );
        return;
    }
    let said = match verdict(answers.first()) {
        Verdict::Accepted => Some(true),
        Verdict::Declined => Some(false),
        Verdict::Unanswered => None,
    };
    let Some(accepted) = said else {
        conversation.push_composed_from(
            Message::user(format!(
                "No person accepted the work of '{producer_id}' and '{reviewer_id}', so the tasks \
                 held back for that acceptance have not started and stay waiting."
            )),
            Composed::Notice,
            Provenance::Driver,
        );
        return;
    };
    conversation.board_mut().decide(accepted);
    policy.record_team_acceptance(
        (&producer_id, attempts.0),
        (&reviewer_id, attempts.1),
        accepted,
    );
    let sentence = if accepted {
        format!(
            "A person accepted the work of '{producer_id}' and '{reviewer_id}'. The tasks held \
             back for that acceptance start when their other dependencies have finished."
        )
    } else {
        format!(
            "A person did not accept the work of '{producer_id}' and '{reviewer_id}'. The tasks \
             held back for that acceptance stay waiting until the work is run again and accepted."
        )
    };
    conversation.push_composed_from(
        Message::user(sentence),
        Composed::Notice,
        Provenance::Driver,
    );
}

/// Tell the planner, in the driver's words, that the question about a board's checkpoint was not
/// put or not recorded and that the tasks held back for it have not started. The board is as it
/// was, so no task is marked failed. `why` holds task ids the board accepted and the policy's own
/// sentence.
fn say_the_held_back_tasks_wait(conversation: &mut Conversation, why: &str) {
    conversation.push_composed_from(
        Message::user(format!(
            "{why} The tasks held back for that acceptance have not started and stay waiting."
        )),
        Composed::Notice,
        Provenance::Driver,
    );
}

/// Tell the planner which tasks of its board the driver could not start, and why, in the sentence
/// the refusal gave, which the driver wrote (DELEGATE-38).
///
/// Said once for each refusal, before the next request, so a task the planner wrote is not left
/// `failed` with no word of it. The sentence names no task text: the id is one the board accepted
/// ([`bravebot_core::board::valid_id`]) and the reason is the one `spawn_agent` gives.
pub(super) fn tell_of_refused_tasks(state: &mut State<'_>, conversation: &mut Conversation) {
    for (task, pool, in_use) in state.pool_waits.drain(..) {
        conversation.push_composed_from(
            Message::user(format!(
                "The task '{task}' of your board is ready and waits: the pool '{pool}' has all \
                 {in_use} of its slots in use, across every board in this process. The driver \
                 starts it when a slot is free, in the order tasks became ready, and starts the \
                 tasks that need no slot meanwhile."
            )),
            Composed::Notice,
            Provenance::Driver,
        );
    }
    for (task_id, id) in state.unchecked_tasks.drain(..) {
        conversation.push_composed_from(
            Message::user(format!(
                "No checker could be started to review the work of {id}, the task '{task_id}' of \
                 your board."
            )),
            Composed::Notice,
            Provenance::Driver,
        );
    }
    for (task, refusal) in state.refused_tasks.drain(..) {
        conversation.push_composed_from(
            Message::user(format!(
                "The driver could not start the task '{task}' of your board, so it is marked failed \
                 and no task that depends on it will start. The other tasks are not held back by \
                 it. {refusal}"
            )),
            Composed::Notice,
            Provenance::Driver,
        );
    }
}

/// What a round does once a call has returned: count what it changed, tell the hooks the call
/// finished, start the delegates it asked for, take its time and spend into the turn's figures,
/// and keep the wakeup, watch, loaded tool and loaded skill it carried back.
///
/// Decided from the counters and flags the tool set on `output`. The result's text is not read,
/// and the pieces taken out of `output` are the ones the caller does not use again.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the arguments are the turn's scope, inputs, plan and state, the three shared channels a started delegate borrows, and the call with its timings and output; the body is the steps that follow a call, in the order a round takes them"
)]
pub(super) fn after_a_call<'scope, 'env, S, C, R, P>(
    scope: &'scope std::thread::Scope<'scope, 'env>,
    inputs: Inputs<'scope>,
    plan: &Plan<'scope>,
    state: &mut State<'_>,
    system: &crate::request_view::Prompt,
    reporter: &mut P,
    delegates: &mut Vec<Working<'scope>>,
    confirming: &'scope crate::shared::Lent<'_, C>,
    reporting: &'scope crate::shared::Lent<'_, R>,
    recording: &'scope crate::shared::Lent<'_, S>,
    attached: &mut Vec<(bravebot_core::vetting::Attached, Option<String>)>,
    call: &ToolCall,
    took: std::time::Duration,
    stalled: std::time::Duration,
    file_wait: std::time::Duration,
    file_wait_by_tool: crate::timing::FileWaitByTool,
    output: &mut tools::Output,
) where
    S: Sink + ?Sized + Send,
    C: Confirmer + ?Sized + Send,
    R: Reporter + ?Sized + Send,
    P: Reporter + ?Sized,
{
    let Inputs {
        config,
        egress,
        workspace,
        task,
        cancel,
        hooks,
        plugin_hooks,
        prompt_notices,
        ..
    } = inputs;
    // What the call did, taken from the call rather than from the name the planner
    // gave it. Read at the end of the turn to say whether a change went out
    // unbuilt, and the round is the one the first change landed on, since before
    // that there was nothing to run.
    // A `job_output` look is the one call with a look, and a write it reports is a job's, which a
    // program made (TURN-4).
    if output.look.is_some() && output.changed_a_file {
        state.worked.count_job_write(state.steps);
    } else {
        state.worked.count(
            state.steps,
            output.changed_a_file,
            output.ran_a_program,
            output.command_failed,
            output.left_running,
        );
    }
    if let Some(stop) = &task.stop {
        stop.note_work(state.worked.work.commands, state.worked.work.writes);
    }
    if output.wrote_in_the_session_directory {
        state.worked.count_session_write();
    }
    // A change made by a call other than a run, or by a job's look, since each check last failed
    // (PROCMEM-3). A foreground run records its own changes where it records its exit status.
    if output.changed_a_file && (output.look.is_some() || output.printed_by.is_none()) {
        procedure_change(workspace);
    }
    if (output.changed_a_file || output.started_a_program)
        && let Some(checkout) = workspace.checkout()
    {
        checkout.mark_worked_in();
    }
    if output.run_may_change_files {
        state.worked.count_run_that_may_change_files();
    }
    // A picture `vet_content` let through has no name the planner typed, so it carries no key.
    attached.extend(output.attached.take().map(|picture| (picture, None)));

    // The call is over, whatever came of it. Fired here rather than on a successful
    // one because "the call finished" is what a person can point at: a write that was
    // refused is still a moment their formatter was told about, and a hook deciding
    // what to make of that is a hook reading nothing this turn produced.
    //
    // The name is the one dispatch just matched on, which selects the entries that
    // fire and reaches no process: what a hook is told is the moment and nothing else.
    state.hook_notices.extend(fire_hooks(
        &plugin_hooks.joined_with(
            hooks,
            bravebot_config::hooks::Moment::ToolFinished,
            Some(&call.function.name),
            task.account_session().plugin_hook_answers(),
            &mut confirming.turn(),
        ),
        bravebot_config::hooks::Moment::ToolFinished,
        Some(&call.function.name),
        workspace,
        reporter,
        Some(cancel),
    ));
    state.hook_notices.extend(super::say_stopped_plugins(
        task.account_session().plugin_hook_answers(),
        reporter,
    ));
    // What a hook on a question drawn during this call had to say, which is the person's to
    // hear about as soon as there is somewhere to say it.
    state
        .hook_notices
        .extend(say_prompt_notices(prompt_notices, reporter));

    // What the turn's next request sends as its system prompt: what it carries now, with the rules
    // the files touched so far bring in, which `before_a_request` appends before that request goes
    // out (INSTR-16). Taken on a copy of the held rules, so the turn still tells the person of each
    // rule when it adds it.
    let mut next_system = system.clone();
    if !output.delegate.is_empty() {
        let mut held = state.held_rules.clone();
        for loaded in held.take_for(workspace) {
            for (provenance, text) in crate::preamble::rule_pieces(&loaded) {
                next_system.push(provenance, text);
            }
        }
    }
    let inherited = super::Inherited {
        parent_may_answer: state.kind_may_answer && super::Inherited::may_answer(&state.offered),
        tools: state.offered.clone(),
        system: next_system.without_trusted("kept facts"),
    };
    // The record is made the first time the turn starts a delegate, so a call that starts none
    // leaves no file behind.
    let record = match output.delegate.is_empty() {
        true => None,
        false => crate::swarm_record::for_run(
            &mut state.swarm_record,
            &mut state.swarm_record_tried,
            &mut state.swarm_record_unopened,
            config.swarm,
            task.delegate.is_some(),
            workspace.state_directory(),
            state.swarm_began,
        )
        .cloned(),
    };
    let started = std::mem::take(&mut output.delegate);
    // A call with entries that wait counts them in its batch from the start, and the turn keeps
    // that batch until it ends (DELEGATE-78).
    let batch = started.first().map(|(lead, _)| {
        let lead = *lead;
        match output.chain.take() {
            Some(call) => {
                let batch = super::Batch::chained(lead, call);
                state.chains.push(batch.clone());
                batch
            }
            None => super::Batch::of_call(lead, started.len(), output.wake_after),
        }
    });
    // A call that started nothing has nothing to hand on.
    if let Some(batch) = batch {
        start_delegates(
            scope,
            started,
            &batch,
            delegates,
            state.servers.as_deref(),
            confirming,
            reporting,
            recording,
            config,
            egress,
            workspace,
            task,
            cancel,
            plan.premium_key,
            &state.turn_model,
            state.effort,
            &inherited,
            record.as_ref(),
        );
    }
    state.spent.stalled += stalled;
    // Blocked at the file-authority boundary, which is neither the call's work nor a person's
    // answer: a call is held there while another effect, or a delegate's, finishes. Clamped to
    // what is left of the call so the parts cannot exceed it.
    let file_wait = file_wait.min(took.saturating_sub(stalled));
    state.spent.file_wait += file_wait;
    state
        .spent
        .file_wait_by_tool
        .add(file_wait_by_tool.capped_to(file_wait));
    // What the model waited for inside the call, which is not what the call spent working:
    // a processor is a request, and its seconds belong with the other requests'.
    let waited = match output.inference_interval {
        Some(interval) => {
            reporter.inference_interval(interval);
            interval.duration()
        }
        None => std::time::Duration::ZERO,
    };
    state.spent.inference += waited;
    // Both taken off, so the four figures partition the turn rather than double-count the
    // parts of it that nest. Saturating because they are separate clocks: a measure of the
    // inside cannot be allowed to make the outside negative.
    state.spent.tools += took
        .saturating_sub(stalled)
        .saturating_sub(file_wait)
        .saturating_sub(waited);
    // Everything a call spent on the model is the turn's total, so a turn that did most of its work
    // in a processor, an advisor or a delegate does not report having cost almost nothing.
    // A check over content nobody vouched for and a processor are the turn's spend and no part of
    // what a delegate's budget counts: which usage it is comes from the tool that made it, never
    // from what it said (DELEGATE-29, PROC-16). An advisor's and a delegate's usage is counted in
    // both, since neither reads content nobody vouched for.
    // A request only where the call waited on the model and was not stopped; a tool that did not
    // call a model has no usage.
    match output.usage_is_unbudgeted {
        true => state
            .account
            .add_unbudgeted_call(output.purpose, output.usage, output.requested()),
        false => state
            .account
            .add_call(output.purpose, output.usage, output.requested()),
    }
    reporter.spent(crate::outcome::Spent {
        timing: state.spent.finish(&state.account),
        ..state.account
    });
    // Kept as the turn goes rather than read off the last round, and overwritten by each
    // call: a turn that says when to wake twice meant the second one, which is the answer
    // it ended on.
    if let Some(asked) = output.wakeup {
        state.wakeup = Some(asked);
    }
    // Kept rather than overwritten, unlike a wakeup: two calls naming two paths are
    // two watches, and a session that armed only the last of them would have told
    // the planner about one that does not exist.
    if let Some(armed) = output.watch.clone() {
        state.watches.push(armed);
    }
    // Kept in the order asked, so the last call for a kind is the one that stands.
    if let Some(set) = output.link.clone() {
        state.links.push(set);
    }
    // The link an item the planner's own command created gives the session, worked out from the
    // commands and never from what they printed (PANEL-18). A call is read against what an earlier
    // call created before its own creation is noted, so what a body names is not taken for it.
    // The delegate's commands are reported as references above and set no link of the session's:
    // the link belongs to the session the person is watching (PANEL-18).
    if task.delegate.is_none()
        && let Some(set) = state.inferring.named(&output.references)
    {
        state.links.push(set);
    }
    if let Some(kind) = output.created {
        state.inferring.created(kind);
    }
    // What the call's arguments named, reported as they are found so the list is current while the
    // turn runs and a turn that then fails has handed it over (PANEL-16).
    keep_references(state, reporter, &output.references);
    // A tool the planner loaded is offered from the next request on, appended after the list, so
    // what is in front of it is sent as it was, and again from the first request of each later turn
    // of the session (TOOL-8, SERVERS-16).
    if let Some(name) = output.tool_loaded.take() {
        match state.deferred.load(&name) {
            // From the next request the tool is on the list, so a result whose situation is its
            // own names it directly and no longer sends the planner to `load_tool` (TOOL-6).
            Some(tool) => {
                state.beside = state.beside.with_loaded(&tool.function.name);
                state.loaded_tools.push(name);
                state.offered.push(tool);
            }
            None => {
                if let Some((offer, _)) = &mut state.mcp
                    && let Some(tool) = offer.load(&name)
                {
                    state.loaded_tools.push(name);
                    state.offered.push(tool);
                }
            }
        }
    }
    // What a loaded skill's file asks the rounds after it to run as (SKILL-15).
    // Shown before the next round and kept in the turn's notices (SKILL-11),
    // because the switch decides what that round costs.
    if let Some((skill, runs_as)) = output.loaded.take() {
        adopt_and_say(
            reporter,
            &mut state.notices,
            Running {
                model: &mut state.turn_model,
                effort: &mut state.effort,
                switched_by: &mut state.switched_by,
            },
            config,
            (&skill, &runs_as),
            plan.pinned_by.as_deref(),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::report::{RecordingReporter, Why};
    use bravebot_aichat::anthropic::protocol::Failure;
    use bravebot_aichat::responses::protocol::Refusal;
    use bravebot_aichat::{AccountFailure, ChatError, RenewalFailure};
    use bravebot_core::capability::{Capability, CapabilitySet};
    use bravebot_core::event::RecordingSink;
    use bravebot_core::policy::{ReleasePlan, Routing};

    /// BACKEND-83: a credential export refused before anything was sent is signed in for, and a
    /// finished sign-in sends the same request again. Without the limit of one sign-in in a row,
    /// credentials that stay refused would keep running `aws sso login` and never end the turn. A
    /// sign-in that did not finish leaves nothing to send with, and a refusal that counted an
    /// attempt is the service's, where the request was already sent.
    #[test]
    fn a_refused_aws_sign_in_before_sending_runs_one_sign_in_and_sends_again() {
        let config = with_an_opus_account(None);
        let after = |attempts: u32, finishes: bool, retries: &mut Retries| {
            after_a_refused_export(
                &config,
                refused_export(),
                attempts,
                finishes,
                &Cancel::new(),
                false,
                retries,
            )
        };

        let mut retries = Retries::default();
        assert_eq!(after(0, true, &mut retries), (Recovered::SentAgain, 1));
        assert_eq!(after(0, true, &mut retries), (Recovered::Ended, 0));
        assert_eq!(
            after(0, false, &mut Retries::default()),
            (Recovered::Ended, 1)
        );
        assert_eq!(
            after(1, true, &mut Retries::default()),
            (Recovered::Ended, 0)
        );
    }

    /// BACKEND-83: a stop pressed during the sign-in cancels the turn, where reporting the refusal
    /// would tell a person who stopped it that the turn failed. A turn already stopped runs no
    /// sign-in, so no browser opens for it.
    #[test]
    fn a_stop_during_or_before_the_aws_sign_in_sends_nothing_again() {
        let config = with_an_opus_account(None);
        // A stopped sign-in does not finish, and one can finish as the stop lands.
        for finishes in [false, true] {
            assert_eq!(
                after_a_refused_export(
                    &config,
                    refused_export(),
                    0,
                    finishes,
                    &Cancel::new(),
                    true,
                    &mut Retries::default()
                ),
                (Recovered::Cancelled, 1)
            );
        }

        let stopped = Cancel::new();
        stopped.cancel();
        let (_, sign_ins) = after_a_refused_export(
            &config,
            refused_export(),
            0,
            true,
            &stopped,
            false,
            &mut Retries::default(),
        );
        assert_eq!(sign_ins, 0);
    }

    /// BACKEND-83: a profile that does not exist is not mended by signing in, so a sign-in would
    /// send a person to a browser and leave the request refused.
    #[test]
    fn a_refusal_a_sign_in_cannot_mend_runs_no_sign_in() {
        let config = with_an_opus_account(None);
        let missing = bravebot_bedrock::credentials::CredentialError::NoSuchProfile {
            profile: "wrok".to_string(),
            available: vec!["work".to_string()],
        };
        assert_eq!(
            after_a_refused_export(
                &config,
                missing,
                0,
                true,
                &Cancel::new(),
                false,
                &mut Retries::default()
            ),
            (Recovered::Ended, 0)
        );
    }

    /// BACKEND-77, BACKEND-83: an account holding a Bedrock API key has no session to sign in to,
    /// so no sign-in is run even for a failure marked as one a sign-in mends. Its client runs no
    /// export and marks no refusal of the key, so the failure is handed to the recovery here.
    #[test]
    fn a_bedrock_api_key_account_is_not_signed_in() {
        let config = with_an_opus_account(Some("a-bedrock-key"));
        assert_eq!(
            after_a_refused_export(
                &config,
                refused_export(),
                0,
                true,
                &Cancel::new(),
                false,
                &mut Retries::default()
            ),
            (Recovered::Ended, 0)
        );
    }

    #[derive(Debug, PartialEq)]
    enum Recovered {
        SentAgain,
        Cancelled,
        Ended,
    }

    /// The Opus tier on Bedrock, holding `key` as its Bedrock API key where one is given.
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn with_an_opus_account(key: Option<&str>) -> Config {
        use bravebot_config::env_var;
        Config::from_lookup(|name| match name {
            env_var::USE_BEDROCK => Some("1".into()),
            env_var::AWS_REGION => Some("us-west-2".into()),
            env_var::BEDROCK_OPUS_MODEL => Some("opus-arn".into()),
            env_var::BEDROCK_BEARER_TOKEN => key.map(str::to_string),
            "SERVICES_KEY_AICHAT" => Some("test-key".into()),
            "BRAVE_SERVICES_KEY_ID" => Some("test-id".into()),
            "BRAVE_AI_CHAT_ENDPOINT" => Some("http://127.0.0.1:9".into()),
            _ => None,
        })
        .expect("config")
    }

    /// The export the AWS CLI refuses where its session has expired.
    fn refused_export() -> bravebot_bedrock::credentials::CredentialError {
        bravebot_bedrock::credentials::CredentialError::Refused {
            detail: String::new(),
        }
    }

    /// Recover from a credential export that failed with `failure` after `attempts`, where the
    /// sign-in finishes as `finishes` says and `stops` has a stop key cancel `cancel` while it
    /// runs: what the turn does, and how many sign-ins were run.
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn after_a_refused_export(
        config: &Config,
        failure: bravebot_bedrock::credentials::CredentialError,
        attempts: u32,
        finishes: bool,
        cancel: &Cancel,
        stops: bool,
        retries: &mut Retries,
    ) -> (Recovered, u32) {
        let mut routing = Routing::new();
        routing.insert_trusted("task", "ask a model");
        let mut sink = RecordingSink::new();
        let mut policy = Policy::begin(
            routing,
            ReleasePlan::new(),
            CapabilitySet::from_iter([Capability::WebFetch]),
            &mut sink,
        )
        .expect("a policy");
        let mut confirmer = crate::confirm::AnswersHooks::new(crate::confirm::Decision::Reject);
        confirmer.signing_in = Some(finishes);
        if stops {
            let pressed = cancel.clone();
            confirmer = confirmer.before_answering(move || pressed.cancel());
        }
        let error = BackendError::from(bravebot_bedrock::BedrockError::Credentials(failure))
            .counted(attempts, None, None);
        let recovered = recover_from_failed_request(
            Err(error),
            &ChatRequest::new("opus-arn", vec![Message::user("hello")]),
            config,
            &mut policy,
            &mut Conversation::new(),
            &mut RecordingReporter::default(),
            0,
            &mut Some("opus-arn".to_string()),
            retries,
            false,
            false,
            true,
            Some(&mut confirmer),
            cancel,
            &mut std::time::Duration::default(),
        );
        let recovered = match recovered {
            Ok(Recovery::Retry) => Recovered::SentAgain,
            Err(TurnError::Cancelled { .. }) => Recovered::Cancelled,
            _ => Recovered::Ended,
        };
        (recovered, confirmer.sign_ins)
    }

    /// A reporter that keeps the closed value a move to the fallback model is handed, which is what a
    /// front end with words of its own for it is given.
    #[derive(Default)]
    struct Moves {
        why: Vec<Why>,
    }

    impl Reporter for Moves {
        fn todos(&mut self, _rows: Vec<bravebot_core::todo::Row>) {}

        fn fell_back(&mut self, _from: &str, _to: &str, why: Why) {
            self.why.push(why);
        }
    }

    /// A turn on `chatgpt/gpt-a` whose request failed with `error`, in a configuration whose fallback
    /// is `chatgpt/gpt-b`, and the model it is on afterwards and whether it asks again.
    fn after_a_failure<R: Reporter>(
        error: BackendError,
        reporter: &mut R,
    ) -> (Option<String>, bool) {
        let mut config = Config::from_lookup(|key| match key {
            "SERVICES_KEY_AICHAT" => Some("test-key".into()),
            "BRAVE_SERVICES_KEY_ID" => Some("test-id".into()),
            "BRAVE_AI_CHAT_ENDPOINT" => Some("http://127.0.0.1:9".into()),
            _ => None,
        })
        .expect("config");
        config.fallback_model = Some("chatgpt/gpt-b".to_string());
        let mut routing = Routing::new();
        routing.insert_trusted("task", "ask a model");
        let mut sink = RecordingSink::new();
        let mut policy = Policy::begin(
            routing,
            ReleasePlan::new(),
            CapabilitySet::from_iter([Capability::WebFetch]),
            &mut sink,
        )
        .expect("a policy");
        let mut turn_model = Some("chatgpt/gpt-a".to_string());
        let recovered = recover_from_failed_request(
            Err(error),
            &ChatRequest::new("chatgpt/gpt-a", vec![Message::user("hello")]),
            &config,
            &mut policy,
            &mut Conversation::new(),
            reporter,
            0,
            &mut turn_model,
            &mut Retries::default(),
            true,
            false,
            true,
            None::<&mut crate::confirm::Unattended>,
            &Cancel::new(),
            &mut std::time::Duration::default(),
        );
        (turn_model, matches!(recovered, Ok(Recovery::Retry)))
    }

    /// CHATGPT-8 and BACKEND-53: a renewal of the account's sign-in that was rate-limited or met an
    /// unavailable service moves the turn to the fallback model, and the person is told that failure
    /// in the account's sentence and not only as the name of its category. The front end is handed the
    /// closed value, so the window can say it in its own words, and a front end with none of its own
    /// narrates it in the terminal's.
    ///
    /// The regressions it rejects are the category's name for a failure of the account, the failure
    /// handed on as a sentence, and a failure of any other service worded as the account's.
    #[test]
    fn a_move_to_the_fallback_after_the_accounts_failure_says_the_accounts_sentence() {
        for (failure, said) in [
            (
                RenewalFailure::RateLimited,
                "chatgpt/gpt-a failed (the ChatGPT sign-in could not be renewed: the request was rate-limited); this turn moves to chatgpt/gpt-b",
            ),
            (
                RenewalFailure::Unavailable,
                "chatgpt/gpt-a failed (the ChatGPT sign-in could not be renewed: the request was met with an unavailable service); this turn moves to chatgpt/gpt-b",
            ),
        ] {
            let account = AccountFailure::Renewal(failure);
            let error = || BackendError::from(ChatError::Account(account));

            let mut terminal = RecordingReporter::default();
            let (model, retried) = after_a_failure(error(), &mut terminal);
            assert!(retried, "{failure:?}");
            assert_eq!(model.as_deref(), Some("chatgpt/gpt-b"), "{failure:?}");
            assert_eq!(terminal.narration, [said], "{failure:?}");

            let mut window = Moves::default();
            after_a_failure(error(), &mut window);
            assert_eq!(window.why, [Why::Account(account)], "{failure:?}");
        }

        // A 503 from the service is not the account's own failure: the category says it, as before.
        let mut terminal = RecordingReporter::default();
        let (_, retried) = after_a_failure(
            BackendError::from(ChatError::Egress(bravebot_net::EgressError::Status {
                url: "https://api.example.invalid/v1/responses".to_string(),
                status: 503,
                retry_after: None,
                body: None,
            })),
            &mut terminal,
        );
        assert!(retried);
        assert_eq!(
            terminal.narration,
            ["chatgpt/gpt-a failed as unavailable; this turn moves to chatgpt/gpt-b"]
        );

        // A refusal that names the account is a category no fallback answers for, so no move is made
        // and nothing is said of one.
        let refusal = || {
            BackendError::from(ChatError::Account(AccountFailure::Named {
                refusal: Refusal::UsageLimit,
                status: Some(429),
                retry_after: None,
            }))
        };
        let mut terminal = RecordingReporter::default();
        let (model, retried) = after_a_failure(refusal(), &mut terminal);
        assert!(!retried);
        assert_eq!(model.as_deref(), Some("chatgpt/gpt-a"));
        assert!(terminal.narration.is_empty());
        let mut window = Moves::default();
        after_a_failure(refusal(), &mut window);
        assert!(window.why.is_empty());
    }

    /// TURN-19: a refusal the service reported in the body of a reply is sent again once, and not
    /// again until a request has been answered. The window filling is not sent again, and neither is a
    /// failure that is not a refusal.
    ///
    /// Rejects no retry (a long turn ends on its first refusal), a retry every time (a service that
    /// keeps refusing costs a request a round without end), a count that an answered request does not
    /// clear (a long turn comes back from one refusal only), and a retry of a window that filled.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_refusal_reported_in_the_reply_is_asked_again_once_until_a_request_is_answered() {
        let refused = || {
            BackendError::from(ChatError::Reported {
                failure: Failure::NotFound,
            })
        };
        let mut retries = Retries::default();
        let again = |error: BackendError, retries: &mut Retries| {
            let mut config = Config::from_lookup(|key| match key {
                "SERVICES_KEY_AICHAT" => Some("test-key".into()),
                "BRAVE_SERVICES_KEY_ID" => Some("test-id".into()),
                "BRAVE_AI_CHAT_ENDPOINT" => Some("http://127.0.0.1:9".into()),
                _ => None,
            })
            .expect("config");
            config.fallback_model = None;
            let mut routing = Routing::new();
            routing.insert_trusted("task", "ask a model");
            let mut sink = RecordingSink::new();
            let mut policy = Policy::begin(
                routing,
                ReleasePlan::new(),
                CapabilitySet::from_iter([Capability::WebFetch]),
                &mut sink,
            )
            .expect("a policy");
            let recovered = recover_from_failed_request(
                Err(error),
                &ChatRequest::new("m", vec![Message::user("hello")]).with_effort(Some(Effort::Low)),
                &config,
                &mut policy,
                &mut Conversation::new(),
                &mut RecordingReporter::default(),
                0,
                &mut None,
                retries,
                false,
                false,
                true,
                None::<&mut crate::confirm::Unattended>,
                &Cancel::new(),
                &mut std::time::Duration::default(),
            );
            matches!(recovered, Ok(Recovery::Retry))
        };
        assert!(
            again(refused(), &mut retries),
            "the first refusal ended the turn"
        );
        // The request that was refused went out at the lowered level a thinking stop chose, so the
        // resend goes out at it too and a second thinking stop is still answered, not fatal.
        assert_eq!(retries.effort_for_the_next_request, Some(Effort::Low));
        assert!(
            !again(refused(), &mut retries),
            "a second refusal in a row was sent again"
        );
        // A request that was answered clears it, as after_a_reply does.
        retries.asked_after_a_reply_refused_it = false;
        assert!(
            again(refused(), &mut retries),
            "a later refusal ended the turn"
        );
        let filled = || {
            BackendError::from(ChatError::Reported {
                failure: Failure::ContextFull,
            })
        };
        assert!(
            !again(filled(), &mut Retries::default()),
            "a full window was sent again unchanged"
        );
        let unlisted = || {
            BackendError::from(ChatError::Reported {
                failure: Failure::Unknown,
            })
        };
        assert!(
            !again(unlisted(), &mut Retries::default()),
            "an unlisted failure was sent again"
        );
    }

    /// RETRIEVE-19. A large window gets no more excerpts than the ceiling; a small one gets a
    /// quarter of its budget, or half of what the kept messages leave.
    #[test]
    fn excerpts_stop_at_a_fixed_ceiling_whatever_the_window() {
        assert_eq!(excerpt_budget(200_000, 10_000), 6_000);
        assert_eq!(excerpt_budget(1_000_000, 0), 6_000);
        assert_eq!(excerpt_budget(16_000, 2_000), 4_000);
        assert_eq!(excerpt_budget(16_000, 12_000), 2_000);
        assert_eq!(excerpt_budget(16_000, 20_000), 0);
    }

    /// DELEGATE-29. The delegates a delegate starts may carry three quarters of what it has left,
    /// rounded down, so one token left shares none and a count near the largest does not wrap.
    ///
    /// Rejects: a share that is the whole of what is left, one that rounds up, and one computed by
    /// multiplying first, which overflows.
    #[test]
    fn the_delegates_of_a_delegate_share_three_quarters_of_what_it_has_left() {
        assert_eq!(children_share(0), 0);
        assert_eq!(children_share(1), 0);
        assert_eq!(children_share(2), 1);
        assert_eq!(children_share(3), 2);
        assert_eq!(children_share(4), 3);
        assert_eq!(children_share(1000), 750);
        assert_eq!(children_share(9000), 6750);
        assert_eq!(children_share(u64::MAX), u64::MAX / 4 * 3 + 3 * 3 / 4);
    }

    #[test]
    fn nothing_run_nudge_names_spawn_agent_only_where_offered() {
        let with_agent = nothing_run_nudge(true);
        let without_agent = nothing_run_nudge(false);
        assert!(with_agent.contains("spawn_agent"), "{with_agent}");
        assert!(!without_agent.contains("spawn_agent"), "{without_agent}");
        assert!(
            without_agent.contains("find how this project builds and tests"),
            "{without_agent}"
        );
    }
}
