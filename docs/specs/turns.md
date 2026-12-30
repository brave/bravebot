---
id: TURN
title: What bounds a turn
status: normative
governs:
  - crates/agent/src/turn.rs
  - crates/agent/src/turn/hooked.rs
  - crates/agent/src/turn/result.rs
  - crates/agent/src/conversation.rs
  - crates/agent/src/turn/delegate_end.rs
  - crates/agent/src/turn/setup.rs
  - crates/agent/src/turn/round_steps.rs
  - crates/agent/src/turn/prompts.rs
  - crates/agent/src/turn/task.rs
  - crates/agent/src/turn/sentences.rs
  - crates/agent/src/spend_limit.rs
  - crates/agent/src/repeated_call.rs
documented-by:
  - docs/website/docs/customize/configuration.md
  - docs/website/docs/troubleshooting.md
  - docs/website/docs/reference/cli.md
  - docs/website/docs/using/transcript.md
  - docs/website/docs/reference/tools.md
---

## Scope

How long a turn may go on, what happens when it does not stop, and what is said when it goes on
without producing anything or ends without checking anything. What completed requests cost survives
a later failure or stop. What happens when the model's reply says nothing at all, and when it runs
into its output ceiling. What a session does when it has spent as many tokens as the person said
it may. What a turn does when the planner asks for the same call three times running, which is to refuse it. How the reads of one
round are run when the planner asks for several together. What the note under a finished turn says
about refusals. What a turn that answers with tasks still open in the planner's list does about
them. What the planner is told when a turn ends in a failure. What a limit a person gave a run does to it.
What the prompt tells a person-watched turn about asking only what the request itself does not already answer.
What the prompt tells a planner about reading a whole file against reading a range of it.

## Clauses

<a id="TURN-1"></a>
### TURN-1: a bounded turn loses its tools rather than ending

A turn carries a round limit or carries none. On the limiting round the next request offers no
tools, the planner is told it has none left, and it answers with what it has. A call it asks for
anyway is dropped rather than run.

**Not a safety property.** A gate refuses on the thousandth round what it refuses on the first.
This is a bound on futility: in a directory nobody vouched for, a planner looking for a file it
cannot name will try glob after glob for as long as anyone lets it. Do not cite this clause as a
containment measure.

**Compaction is not this bound.** Compaction bounds how full the context is, not how long a turn
runs. The glob loop above stays under any budget indefinitely, so compaction is what lets it run
forever rather than what stops it. The two cover opposite failures: compaction stops a turn dying,
this stops a turn never dying.

`verified-by: bravebot_agent::turn::a_turn_that_keeps_calling_tools_is_made_to_answer`
`verified-by: bravebot_agent::turn::calls_made_after_the_budget_is_spent_are_not_run`
`verified-by: bravebot_agent::turn::a_turn_is_not_cut_off_after_a_fixed_number_of_rounds`

<a id="TURN-2"></a>
### TURN-2: the bound belongs to the caller, and an interactive turn has none

Who is watching decides the limit, so the caller sets it. Every caller with a person in front of
it passes none: the terminal, the line-mode session, and the desktop window. That person sees what
a turn is doing and their stop reaches it mid-round, so any number would only interrupt work that
was going fine. A one-shot `-p` run and a manifest run pass the default 200, because an unwatched
loop has nothing else to end it.

The default is bounded, because a default cannot know whether anybody is watching and being wrong
that way is the cheaper mistake. This was 40 everywhere, which interrupted real work in a large
repository. So an interactive caller states its bound rather than leaving it to the default:
silence is the answer for a caller nobody is watching, and a watched turn takes it by omission.

`verified-by: bravebot_agent::turn::an_unbounded_turn_is_never_made_to_answer`
`verified-by: bravebot_agent::turn::a_turn_that_keeps_calling_tools_is_made_to_answer`
`verified-by: bravebot_ui_bridge::rounds::a_desktop_turn_is_not_cut_off_at_the_bound_an_unwatched_run_carries`
`verified-by: bravebot_cli::running::a_one_shot_run_is_held_to_the_default_bound`
`verified-by: bravebot_cli::running::a_session_in_lines_is_not_cut_off_at_the_bound_an_unwatched_run_carries`

<a id="TURN-3"></a>
### TURN-3: a turn that has written nothing for long enough is told so

Where a write is possible, a turn has gone a set number of rounds, and no write has been asked for
since a turn last ended with an answer, the driver says so once, at the end of a round, and the
turn carries on with its tools. The line is a nudge, not a bound: nothing is taken away, nothing is
refused, and a planner that keeps reading keeps reading.

**The number is measured, not chosen.** It was fifteen, and a run with the prompt and the line
together wrote its first file on round sixteen: the line working, and the paragraph asking for the
same thing not. Where a planner is reading past the point it could have written, the number is too
high.

**A different futility from [TURN-1](#TURN-1).** That one is about a turn which never ends. This
one is about a turn which ends having only understood: a planner that maps a repository before
changing anything is doing real work, and it still leaves nothing behind when somebody stops it,
which is the ordinary way a person finds out a turn went wrong.

**Said once, and conditionally worded.** Repeating it every round spends a request to say what is
already in the conversation. The driver cannot tell a task that asks for a change from one that
asks a question, and must not try: it knows only that rounds have gone by with nothing written,
so the line says what to do if a change was wanted and to carry on if it was not.

**A requested write counts, not a completed one.** A write the user refused is a planner that
tried to deliver, and telling it to start delivering would answer something nobody asked.

**Plan mode is a turn where no write is possible.** It offers the write tools and refuses every
call to them ([MODE-3](permission-modes.md#MODE-3)), so the line is not said while it is in force.
The mode is read when the round ends, because the person can change it while the turn runs
([MODE-8](permission-modes.md#MODE-8)), and rounds read in plan mode count toward the number once
it has ended. The sandbox mode `read-only` is the same kind of turn: the file tools refuse every
write in it ([SANDBOX-22](sandboxing.md#SANDBOX-22)), so the line is not said. The sandbox mode
does not change during a turn.

**A delegate's write counts.** A worker delegate that changed a file in the turn's workspace has
written: the files are on disk and its report says which, so the line is not said once the delegate
is taken back. Saying it would contradict the work just done and could send the planner to write the
same change twice. It is the same record [TURN-4](#TURN-4) reads.

**A run the table does not prove read-only counts.** A `run` line is a way to write, so the
planner asking for one that nothing establishes leaves every file alone has tried to deliver, the
same as a write tool request, and the line is not said. The question is the one the approval
answer is built on: the line counts unless the audited table of read-only programs
([CMDLINE-8](tools/command-line.md#CMDLINE-8)) answers for every step, so `touch`, `cp`, a build, a
redirection and an environment assignment count and `wc -l notes.txt` does not. It is asked once
the line has compiled and the person's rules have let it through, of the plan with each pattern
left as the line wrote it, so the names a pattern matched in a directory nobody vouched for never
decide it ([CMDLINE-4](tools/command-line.md#CMDLINE-4)). It is the request and not the outcome, as
for a write tool: a line the person declined counts, and a line refused before it compiled does not.
It does not feed [TURN-4](#TURN-4) or the work record's writes ([GROUND-1](grounding.md#GROUND-1)),
which count a call that changed a file, and a `run` line only when the workspace tree measurably
differs after it: a line the table does not prove read-only is often a build or a test run, so
counting the request as a write would leave "a command ran after the last write" false for every
build. A call that ran a program is already a command for TURN-4, so a turn whose edits all go
through `run` is not told that files changed and nothing was run. A worker delegate that asked for
such a line has delivered, and the parent counts it when it takes the delegate back.

The line is the same whatever the program is and however the turn is shaped: a turn that makes a
worktree, applies a patch with `git apply` and copies files with `cp`, with lines that only read
between them, is not told after eight rounds that nothing is written, because `git` and `cp` are
not in the table. A turn whose every `run` line the table proves read-only is told, and the work
record counts no write for it.

**Counted since the last answer, not since the turn began.** A stop is usually not the end of a
task: the next prompt is `continue`, and a change the stopped turn asked to write is the change
being continued. An answer usually is the end of one, so the turn after it starts from nothing
written. The count belongs to the conversation, so a session resumed after a stop keeps it. A
fork cut in front of one of the parent's prompts starts from nothing written, because the count
describes the parent's last turns rather than the ones in front of the cut: starting clear costs
at most a nudge the kept turns did not need, where starting set could withhold one they did.

`verified-by: bravebot_agent::turn::a_turn_that_writes_nothing_for_long_enough_is_told_so`
`verified-by: bravebot_agent::turn::a_turn_that_has_written_is_not_told_to_write`
`verified-by: bravebot_agent::turn::a_turn_whose_worker_delegate_wrote_is_not_told_nothing_is_written`
`verified-by: bravebot_agent::turn::a_turn_whose_run_line_may_change_files_is_not_told_nothing_is_written`
`verified-by: bravebot_agent::turn::a_turn_whose_run_line_was_refused_before_it_compiled_is_still_told_to_write`
`verified-by: bravebot_agent::turn::a_turn_whose_background_run_line_may_change_files_is_not_told_nothing_is_written`
`verified-by: bravebot_agent::turn::a_turn_that_delivers_its_change_through_run_lines_is_not_told_nothing_is_written`
`verified-by: bravebot_agent::turn::a_turn_whose_only_git_apply_changed_nothing_is_not_told_nothing_is_written`
`verified-by: bravebot_agent::turn::a_turn_that_only_reads_through_run_lines_is_told_nothing_is_written`
`verified-by: bravebot_agent::turn::a_turn_whose_worker_delegate_ran_a_line_that_may_change_files_is_not_told_nothing_is_written`
`verified-by: bravebot_agent::turn::a_turn_after_a_stopped_turn_that_ran_a_writing_line_is_not_told_to_write`
`verified-by: bravebot_agent::turn::a_turn_after_a_completed_turn_that_ran_a_writing_line_is_still_told_to_write`
`verified-by: bravebot_core::policy::a_plan_may_change_files_unless_the_table_proves_it_reads_only`
`verified-by: bravebot_agent::turn::a_turn_in_plan_mode_is_not_told_to_write`
`verified-by: bravebot_agent::turn::a_turn_under_read_only_is_not_told_to_write`
`verified-by: bravebot_agent::turn::a_turn_moved_into_plan_mode_is_not_told_to_write`
`verified-by: bravebot_agent::turn::a_turn_moved_out_of_plan_mode_is_told_to_write`
`verified-by: bravebot_agent::turn::a_turn_after_a_stopped_turn_that_wrote_is_not_told_to_write`
`verified-by: bravebot_agent::turn::a_turn_after_a_completed_turn_that_wrote_is_still_told_to_write`
`verified-by: bravebot_agent::conversation::a_restored_conversation_remembers_a_write_asked_for_since_the_last_answer`
`verified-by: bravebot_ui_bridge::fork::a_write_the_parent_asked_for_does_not_survive_a_cut`

<a id="TURN-4"></a>
### TURN-4: a turn that changed files and ran nothing says so, to both parties

Where a run is possible, files have changed and no program has been run, the planner is asked once
whether any of it runs, a set number of rounds after its first write, and pointed at a checker
delegate for a long log. When the turn ends in that state the person is told plainly that nothing
was built or tested.

**Two audiences, two moments.** The planner can still act, so it is asked while the turn is going;
the person is about to act on a diff, so they are told at the end. Neither is a reproach: plenty of
turns have nothing to build, and both lines say what happened rather than what should have.

**Counted from the write.** Before a file changes there is nothing to run, so a turn that spends
twenty rounds reading is not asked about a build it has no reason to have done.

**However the turn ended.** A stop and a failed request leave the same changed files on disk as an
answer does, so the person is told on all three endings. Being stopped with nothing compiled is the
ending a person is least able to spot for themselves: no outcome is drawn to read it out of.

**What happened, not what was asked for.** Both lines are about the workspace, so both count a
write that landed and a program that started, never the call the planner made. A write the person
declined and a write plan mode refused leave nothing to build, and a run the person declined
builds nothing. A line refused for a credential it left behind counts, since a program in it put
the credential there, and so does a line stopped with the turn, which is stopped only once its
programs have started. A line that ended in any other error does not, since the error does not
say whether a program in it had started. This is the opposite of [TURN-3](#TURN-3)'s nudge and for
the opposite reason:
that line is about what the planner tried to do, and these two are about what the person is
about to act on. A `run` line that [TURN-3](#TURN-3) counts as a write tried is a changed file here
only when the workspace tree differs after it ([GROUND-1](grounding.md#GROUND-1)), and is a program
run only when one started, so a line the person declined counts for TURN-3 and not for this. For a
line in the background, "after it" is when the turn learns the job has ended, so its change counts
from that round. A turn that counts the write of a background job started in an earlier turn has
run a program, since that job's program made the change. A write
that landed in the session's own directory leaves nothing to build either: that directory is for
the turn's own use, outside the project and gone when the session ends. The write is not counted,
and a turn whose only writes landed there is neither asked the question nor told the closing line.
The work record's writes ([GROUND-1](grounding.md#GROUND-1)) leave it out as well. For a write
call it is decided on where the write landed, so a link in the project that lands in that
directory is not counted. Applying a kept checkout writes into the source tree and counts. A turn
whose only changes were made by `run` lines has run a program, so it is neither asked the
question nor told the closing line: both are about a turn that ran no program.

**Work a delegate did.** A delegate working in the turn's own workspace writes and runs there, so
a file it changed and a program it ran count as the turn's from the round the turn takes it back
in, whether it answered, stopped or failed. While one is still working the question waits, since
it may be part way through the build. A delegate in a checkout of its own
([CHECKOUT-7](checkouts.md#CHECKOUT-7)) builds the commit the checkout holds, which has none of
the turn's changes in it, so nothing it does counts. That includes a write it makes in a directory
the person opened beside the working directory, which a checkout leaves reachable, since the
driver's record of a delegate's work does not say where a write landed. A checkout that was given
at least one of the working directory's changes ([CHECKOUT-23](checkouts.md#CHECKOUT-23)) holds the
turn's changes as they were when it was made, so a program the delegate ran there counts, whether or
not every changed path was carried, and what it wrote does not. One that was given none holds the
commit, as a checkout made without changes does, and nothing the delegate does there counts.

The record also counts writes and commands, and whether a command came after the last write
([GROUND-1](grounding.md#GROUND-1)). The question is unchanged.

In the terminal app and the desktop app the person's line is the open-loops line of [OPEN-3](open-loops.md#OPEN-3), which says the same across turns. The question to the planner is unchanged.

`verified-by: bravebot_agent::turn::a_turn_that_writes_without_running_is_asked_about_it`
`verified-by: bravebot_agent::turn::a_turn_that_wrote_and_ran_is_not_asked_about_it`
`verified-by: bravebot_agent::turn::a_turn_that_only_writes_in_the_session_directory_leaves_nothing_unbuilt`
`verified-by: bravebot_agent::turn::a_write_the_person_refused_is_not_reported_as_a_change_that_was_never_built`
`verified-by: bravebot_agent::turn::a_write_plan_mode_refused_is_not_reported_as_a_change_that_was_never_built`
`verified-by: bravebot_agent::turn::a_run_the_person_refused_leaves_the_change_reported_as_never_built`
`verified-by: bravebot_agent::turn::a_turn_offered_no_run_is_not_reported_as_a_change_that_was_never_built`
`verified-by: bravebot_agent::turn::a_turn_stopped_before_any_write_is_not_told_a_change_was_never_built`
`verified-by: bravebot_agent::turn::a_turn_whose_only_edit_is_a_run_line_is_not_told_nothing_was_run`
`verified-by: bravebot_agent::turn::a_run_line_that_changes_a_file_is_recorded_as_a_write`
`verified-by: bravebot_agent::turn::a_turn_stopped_after_a_write_is_told_the_change_was_never_built`
`verified-by: bravebot_agent::turn::a_turn_that_failed_after_a_write_is_told_the_change_was_never_built`
`verified-by: bravebot_agent::turn::a_program_a_delegate_ran_in_the_workspace_counts_as_the_turns_own`
`verified-by: bravebot_agent::turn::a_file_a_delegate_changed_in_the_workspace_is_reported_by_the_turn_as_never_built`
`verified-by: bravebot_agent::turn::a_file_a_delegate_changed_before_it_failed_is_reported_by_the_turn_as_never_built`
`verified-by: bravebot_agent::turn::a_file_a_worker_delegate_changed_through_a_run_line_is_a_write_of_the_turn`
`verified-by: bravebot_agent::turn::a_file_a_delegate_in_a_checkout_changed_through_a_run_line_is_not_a_write_of_the_turn`
`verified-by: bravebot_agent::turn::a_program_a_delegate_ran_in_its_own_checkout_leaves_the_change_reported_as_never_built`
`verified-by: bravebot_agent::turn::a_program_a_delegate_ran_in_a_checkout_holding_the_changes_counts_as_the_turns_own`
`verified-by: bravebot_agent::turn::a_program_a_delegate_ran_in_a_checkout_given_none_of_the_changes_leaves_the_change_reported_as_never_built`
`verified-by: bravebot_agent::turn::the_question_waits_for_a_delegate_still_working_in_the_workspace`
`verified-by: bravebot_agent::turn::a_line_refused_for_a_credential_it_left_counts_as_run`
`verified-by: bravebot_agent::turn::a_line_that_failed_before_its_program_started_leaves_the_change_reported_as_never_built`
`verified-by: bravebot_agent::turn::a_line_stopped_with_the_turn_counts_as_run`

<a id="TURN-5"></a>
### TURN-5: completed work remains charged when a turn fails or stops

The turn reports cumulative usage after completed planner, processor and compaction calls, and
when delegates are collected. Each report replaces the previous total. While a delegate runs, each
report of its own adds to the parent's total, so the total includes the requests it has completed
and never drops to the delegate's alone. Collection adds either its successful outcome or its
retained progress on failure, and the total counts that usage once. A failed or stopped parent collects
outstanding delegates before returning and reports the resulting total and elapsed timing.

A completed reply also contributes valid reported usage when its content is rejected by the
backend, or when cancellation arrives after protocol completion but before transport EOF.
Planner, processor and compaction errors carry that usage into the cumulative total exactly once.
Known usage from the final planner attempt also updates the last measured prompt size, even when
its reply is rejected. Costs retained from earlier completed retry attempts enter the cumulative
total once, but do not replace the final prompt size or supply a measurement for an unfinished
attempt.
The turn's totals of tokens, budgeted tokens, output tokens and requests, and a delegate's figures
added to them, stop at the largest number a count holds, since a gateway states the counts and a
delegate's figures come from one. The output figure reported while a reply arrives stops there
too. A sum that passes it neither wraps nor stops the program.
Unknown usage adds nothing, and that covers a reply's stated cost ([SESSION-43](sessions.md#SESSION-43)):
a cost is added only with the usage it was stated beside, so a failed or unfinished request adds no
cost and a retried request's cost is added once. No estimate is made for a failed or unfinished
request. A stated cost is display only: no total above, no limit and no stop reads it
([TURN-8](turns.md#TURN-8)). A later call
cannot inherit a previous call's retained usage. These totals use the existing session storage
and resume path.

Timing measures elapsed time: overlapping delegate requests count once and only during parent
collection waits. [delegation.md](delegation.md) defines the wait accounting.
Raw backend errors remain outside planner context and user-facing history.

**Why.** A later error or stop does not undo the cost of requests that already finished.

`verified-by: bravebot_agent::turn::planner_and_processor_progress_survives_failure`
`verified-by: bravebot_agent::turn::planner_and_processor_progress_survives_cancellation`
`verified-by: bravebot_agent::turn::compaction_progress_survives_failure`
`verified-by: bravebot_agent::turn::compaction_progress_survives_cancellation`
`verified-by: bravebot_agent::turn::successful_parents_collect_outstanding_delegate_usage_once`
`verified-by: bravebot_agent::turn::failed_parents_collect_outstanding_delegate_usage_once`
`verified-by: bravebot_agent::turn::stopped_parents_collect_outstanding_delegate_usage_once`
`verified-by: bravebot_agent::turn::the_last_request_keeps_elapsed_time_on_failure_and_cancellation`
`verified-by: bravebot_agent::shared::what_a_running_delegate_has_spent_is_added_to_the_turns_total_as_it_goes`
`verified-by: bravebot_agent::shared::every_running_delegates_spend_is_in_the_total`
`verified-by: bravebot_agent::shared::a_collected_delegates_spend_is_in_the_total_once`
`verified-by: bravebot_agent::shared::a_delegates_context_reading_is_not_the_turns`
`verified-by: bravebot_agent::outcome::a_stated_cost_is_summed_with_the_usage_and_through_a_delegate`
`verified-by: bravebot_agent::outcome::a_stated_cost_moves_no_figure_a_limit_or_budget_reads`
`verified-by: bravebot_aichat::protocol::adding_usage_adds_the_costs`
`verified-by: bravebot_agent::shared::a_nested_delegates_spend_reaches_the_turns_total`
`verified-by: bravebot_agent::turn::the_token_total_moves_while_a_delegate_works_and_counts_it_once`
`verified-by: bravebot_agent::turn::a_report_the_policy_refuses_ends_its_delegate_and_leaves_its_spend_in_the_total_once`
`verified-by: bravebot_agent::outcome::add_usage_stated_at_the_largest_number_saturates_both_totals`
`verified-by: bravebot_agent::outcome::add_unbudgeted_stated_at_the_largest_number_saturates_the_total`
`verified-by: bravebot_agent::outcome::add_unbudgeted_stated_at_the_largest_number_saturates_the_output_tokens`
`verified-by: bravebot_agent::outcome::add_spent_stated_at_the_largest_number_saturates_every_figure`
`verified-by: bravebot_agent::turn::a_delegates_figures_stated_at_the_largest_number_saturate_in_the_turns_account`
`verified-by: bravebot_agent::turn::a_live_output_figure_past_the_largest_number_is_reported_as_the_largest`
`verified-by: bravebot_agent::manifest::a_planning_output_figure_past_the_largest_number_is_reported_as_the_largest`

`verified-by: bravebot_agent::turn::planner_retry_costs_do_not_replace_the_last_prompt_measurement`
`verified-by: bravebot_agent::turn::completed_empty_reply_keeps_reported_usage_on_failure`
`verified-by: bravebot_agent::turn::rejected_subrequests_are_counted_once_when_the_parent_succeeds`
`verified-by: bravebot_agent::turn::rejected_processor_keeps_completed_usage_when_the_parent_fails`
`verified-by: bravebot_agent::turn::rejected_compaction_keeps_completed_usage_when_the_parent_fails`
`verified-by: bravebot_agent::turn::completed_stream_keeps_usage_when_cancelled_before_socket_closes`
`verified-by: bravebot_tui::sessions::malformed_completed_usage_survives_turn_storage_and_resume`

<a id="TURN-6"></a>
### TURN-6: an empty reply is asked about once before it ends a turn

When the planner finishes a reply with no text and no calls, the driver adds a line to the
conversation saying so and asks again, and the person is told nothing. A second empty reply in a
row ends the turn as a failure. An answered request in between starts the count again, so a long
turn can come back from more than one.

**Asked with a line, not sent again unchanged.** An empty reply comes from the conversation rather
than the connection: the model read the request and ended its reply without writing anything, which
is seen most often after tool results with text following them. The same request sent again tends
to come back empty too, and a line saying so gives the model something to answer. The line is marked
as the system's, like every other line the driver adds, so it does not read as the person changing
the task.

**Once, because twice is an answer.** A model that says nothing when asked to carry on has nothing
to say here, and asking a third time would spend a request per round finding that out.

**Only a finished reply with nothing in it.** A reply that was cut off, could not be decoded, or
was refused is not this. Each has its own ending, one cut off at the ceiling has
[TURN-7](#TURN-7), and asking a model to carry on from something it never finished saying would
answer the wrong failure.

**Deciding on it reads nothing untrusted.** The reply is the planner's own output, and the
planner's context holds nothing untrusted, so what it produced is trusted
([LABEL-8](labels.md#LABEL-8)). The driver already decides from that reply whether the turn goes
on, by whether it asked for a call, and whether it said anything at all is the same kind of fact.

An ordinary ending does not discard session decisions. After child cleanup, the engine returns
current file decisions, exact command approvals, live command advice and live credential-exposure
answers alongside either an outcome or an error. The plain CLI, terminal worker and desktop bridge
adopt these before handling the ending. Early context-loading errors follow the same rule.
Cancellation before effects keeps existing decisions. Delegates return exact command approvals
on ordinary endings; file authority remains shared and child advice remains local.

`verified-by: bravebot_agent::turn::retention::early_loading_errors_return_current_decisions`
`verified-by: bravebot_agent::turn::retention::cancellation_before_effect_keeps_existing_decisions`
`verified-by: bravebot_agent::turn::ordinary_parent_endings_retain_delegate_file_and_program_decisions`
`verified-by: bravebot_tui::undo_tests::ordinary_tui_endings_keep_exact_approvals_advice_and_exposure`

`verified-by: bravebot_agent::turn::an_empty_reply_is_asked_about_and_the_turn_carries_on`
`verified-by: bravebot_agent::turn::two_empty_replies_in_a_row_end_the_turn`
`verified-by: bravebot_agent::turn::completed_empty_reply_keeps_reported_usage_on_failure`
`verified-by: bravebot_agent::backend::only_a_finished_reply_with_nothing_in_it_is_an_empty_reply`
`verified-by: bravebot_agent::turn::the_person_is_told_nothing_when_an_empty_reply_is_asked_about`

<a id="TURN-7"></a>
### TURN-7: a reply the output ceiling stopped is told why and asked again once for each kind of stop

When a reply reaches its output ceiling part way through a tool call, or before it wrote anything,
the driver adds a line to the conversation naming the ceiling and what the reply was doing, and asks
again. Text the reply wrote before the call is kept as its answer so far. The line says what to do
instead: a file too big for one reply is written in smaller calls with the write tools the request
offered; any other call is made again with less in it; a reply that thought until the ceiling is
asked to act; and a turn with no tools left is asked for a shorter answer. A reply that thought
until the ceiling is also told to write a large file in smaller calls, with the write tools the
request offered, and where the turn asked for an effort level the request asking again goes out one
level lower, the request after it at the turn's level again. The person is told the reply stopped
and what it is being asked for, and of a lower level, both levels by name. Each kind of stop is
asked about once in a run of them: a stop with no call open, which thought or wrote nothing, and a
stop part way through a call. A second stop of a kind already asked about in the run ends the turn:
as the failure naming the ceiling when nothing was written, and with its text when something was,
the person told of any call it was writing that was not made. An answered request in between starts
the count again. A stop wrote something, so it is not an empty reply ([TURN-6](#TURN-6)) and breaks
a run of them.

**The call it was writing is never made.** Its arguments stopped where the ceiling did, so running
it would write half a file or run half a command. The backend returns no call from a reply the
ceiling stopped ([BACKEND-42](backends.md#BACKEND-42)), and the driver drops any that reach it.

**Told why, not sent again unchanged.** A task that asks for one long script has the model spend
the whole ceiling on one `write_file` argument. Sent the same request again it writes the same call
again, and ending the turn there leaves nothing written. Told the size of the ceiling and that the
file can be written in parts, it has a way through.

**A reply cut off in its prose is not asked about.** One that stopped part way through its answer,
with no call open, ends the turn with what it wrote, and the person is told it stopped short. Asked
to carry on, a model tends to start the answer again from the top.

**Once for each kind, for the reason an empty reply is asked about once** ([TURN-6](#TURN-6)): a
model that runs out again after being told how to do the work in parts cannot do it in parts here.
The two kinds are counted apart because a reply told to think less tends to spend the next ceiling
on the call it was planning, and that stop is the one the line about parts answers. Counting by kind,
rather than asking whenever the kind differs from the stop before, keeps the run bounded: stops that
alternate end the turn at the third, so a run costs at most two more requests.

**One level lower, for one request.** A model that spends the ceiling thinking at a level tends to
do it again at the same level, so the request asking again goes out at the level below the turn's:
`medium` for `high`, `low` for `medium`, and `high` for both `xhigh` and `max`. `max` goes to `high`
rather than to `xhigh` because nothing shows that a model taking `max` takes `xhigh`, and a refused
level would be remembered for the process. The level is lowered and not dropped: on Anthropic and
Bedrock a request with no level turns thinking off or leaves it to the model's default, which is a
larger change than the stop asks for. A turn that asked for no level, or for the lowest, is sent
what it would have been. So is a turn on the ChatGPT account, which is sent the level its session
began with for the whole session ([CHATGPT-10](chatgpt-sign-in.md#CHATGPT-10)), and a turn on a
model that is sent no level, because it refused the field or is the xAI account
([BACKEND-22](backends.md#BACKEND-22), [XAI-16](xai-sign-in.md#XAI-16)). There the person is told
the reply is asked again, with no level named. The lowered level is not one the service refused, so it is not
remembered as refused ([BACKEND-22](backends.md#BACKEND-22)), and the level the turn and the
session hold does not change. A lowered request that stops thinking again is the second stop of
that kind, which ends the turn rather than lowering further.

**Deciding on it reads nothing untrusted.** Where the reply stopped is the planner's own output
([LABEL-8](labels.md#LABEL-8)). The tool the line names is the request's own copy of the name,
found by matching what the reply was writing against the tools the request offered, so a name the
reply made up is never repeated back to it.

**Every stop is recorded.** The trail gets a line for each: the ceiling, the tool-calling round it
landed on, the offered tool of the call that was open and how many bytes of its arguments had
arrived, whether any reasoning arrived, and whether the turn asked again, asked again at a lower
effort level (naming both levels), kept the text as its answer, or ended. Counts, the request's own
tool name and the words a level is chosen by, so the line carries no content
([TRACE-2](trace.md#TRACE-2)). A turn that went on past a stop leaves nothing else saying it
happened, and one that ended on a stop is read back to ask what the ceiling was spent on, which is
what says whether the work wanted splitting.

`verified-by: bravebot_agent::turn::a_reply_cut_off_while_writing_a_call_is_told_so_and_the_turn_carries_on`
`verified-by: bravebot_agent::turn::a_reply_cut_off_after_text_keeps_the_text_and_the_turn_carries_on`
`verified-by: bravebot_agent::turn::two_ceiling_stops_in_a_row_end_the_turn`
`verified-by: bravebot_agent::turn::a_round_between_two_ceiling_stops_starts_the_count_again`
`verified-by: bravebot_agent::turn::a_call_cut_off_at_the_ceiling_is_never_run`
`verified-by: bravebot_agent::turn::a_reply_cut_off_in_its_prose_ends_the_turn_and_says_it_stopped_short`
`verified-by: bravebot_agent::turn::the_line_after_a_ceiling_stop_says_what_to_do_about_it`
`verified-by: bravebot_agent::turn::the_person_is_told_what_a_ceiling_stop_asked_for`
`verified-by: bravebot_agent::turn::a_ceiling_stop_between_two_empty_replies_is_not_two_empty_replies_in_a_row`
`verified-by: bravebot_agent::turn::the_trail_says_what_each_ceiling_stop_was_writing_and_what_the_turn_did`
`verified-by: bravebot_agent::turn::a_thinking_stop_then_a_stop_in_a_call_is_asked_again_and_the_file_is_written`
`verified-by: bravebot_agent::turn::alternating_stops_end_the_turn_at_the_third`
`verified-by: bravebot_agent::turn::the_request_after_a_thinking_stop_carries_a_lower_level_and_the_next_one_the_turns_level`
`verified-by: bravebot_agent::turn::a_thinking_stop_at_a_level_tells_the_person_and_the_trail_both_levels`
`verified-by: bravebot_agent::turn::a_thinking_stop_on_a_model_sent_no_level_names_no_lower_level`
`verified-by: bravebot_agent::turn::a_lowered_request_reaches_the_service_and_the_client_remembers_no_refusal`
`verified-by: bravebot_agent::turn::a_thinking_stop_on_the_account_asks_again_at_the_sessions_level`
`verified-by: bravebot_agent::turn::a_thinking_stop_then_a_stop_in_a_call_after_text_is_asked_again`
`verified-by: bravebot_tui::app::tests::backends_effort::a_thinking_stop_leaves_the_panel_and_the_record_at_the_sessions_level`

<a id="TURN-8"></a>
### TURN-8: a session that has spent its limit asks before the next request

A session may carry a limit, a number of tokens or a number of premium requests counted as credits,
from the `limit` setting or from `/limit`. Before a turn sends a request, the driver compares what the session has
spent, in the unit the limit counts, with it. Tokens are what earlier turns were charged, plus what
this turn's completed requests reported ([TURN-5](#TURN-5)). Credits are the premium requests the session
has made, one for each request that asks for the premium key ([PREM-12](premium-credentials.md#PREM-12)),
those of a delegate it started included. Once the spent total is at or over the limit, the request is not sent and the person is asked one question
with three answers: stop, go on without a limit, or go on under a new limit, typed in their own
words. A new limit has to be in the unit the limit counts and above what is spent. A figure that is not asks again, up to three
times in all, and then the turn stops.

**Stopping is the default.** A stop, a declined question, an answer that is none of the three, and
an interface that cannot ask all end the turn as a stop. The first row of the question is the stop,
so a bare Enter is the safe answer. A loop ends and a goal stays set, as they do for any stop, so a
`/loop` or `/goal` run ends at the limit and the person is told so.

**No rule and no mode answers it.** The question goes to the person through the same channel as a
question the planner asks, and every permission mode passes it on, bypassing included: a mode that
asks about nothing still stops here, unless the person set no limit. A new limit or going on without
one is the session's from then on, including for a turn already running when `/limit` is typed.

**A checkout cannot set the person's limit aside.** The person has set no limit only if their own
settings file and the file `--settings` names state none. A `limit` in a project or local settings
file is read as a limit only where it takes nothing from the person's: it states one where they
stated none, or a smaller figure in the same unit. A checkout's `null`, zero, figure that is not a
count, larger figure or figure in the other unit (credits for tokens, or tokens for credits) is not
obeyed, the question stays at the figure the person wrote, and `doctor` and the desktop settings
view name the file ([BACKEND-24](backends.md#BACKEND-24)). A person's own `null` or zero is how
they state no limit. A question about spending is one the driver puts to a person who has to be
there, so what sets the figure is the person's own file and no repository
([ASK-9](tools/ask-user.md#ASK-9)).

**The figure is a count and the stop depends on no content.** Tokens are the sum of the usage the
backends reported ([BACKEND-31](backends.md#BACKEND-31), [BACKEND-40](backends.md#BACKEND-40)). A
request that reported nothing adds nothing, so a backend that reports no usage is never stopped by
a limit in tokens. Credits are counted as each request asks for the premium key, whichever request it is, so a
session that holds no premium key, and so asks none, is never stopped by a limit in credits, and
tokens spent do not reach one. The question is built from that count, the limit and fixed words, and reads no reply or tool
result.

**A delegate's own budget is separate.** A delegate is never asked this question. What it spends
reaches the session's total when it is collected, and a token budget of its own
([DELEGATE-29](delegation.md#DELEGATE-29)) stops it by removing its tools, with nobody asked. The
checks it makes on content nobody vouched for and the processors it calls count toward what it
spends and not toward that budget.

**Asked each time.** The question carries a key of its own on every ask, because an interface may
remember an answer by key, and the same figures can come back after a stop.

**Recorded.** The trail gets a line with the round, the spent total, the limit and what the person
chose, which carries no content ([TRACE-2](trace.md#TRACE-2)).

**Only where a person is in front of it.** The terminal session and the desktop window set the
limit on the turns they start. Each reads it from the `limit` setting when a session is opened,
created, forked or resumed. The terminal changes it with `/limit`, and the desktop window with the
bridge's `session.limit` method ([HOST-3](local-host.md#HOST-3)). In the desktop window the question
reaches the person as any question the planner asks does. A one-shot run and a manifest run set
none, for the reason [TURN-2](#TURN-2) gives, so neither of them is asked. The session limit is not
the round bound: the desktop window still passes no round bound ([TURN-2](#TURN-2)) and no run
limit ([TURN-14](#TURN-14)).

**Asked once before the limit, where the person set a share.** The `limitAskPercentLeft` setting is
a whole number from 1 to 99, the share of the limit that is left when the person is asked. Where it
is set and the session is still under its limit, the driver puts one question before the request
that finds what is left at or under that share of the limit (`left * 100 <= limit * share`, taken
in 128 bits). The question names what is spent, the limit and what is left, and has two rows: stop,
and go on under this limit. A new limit typed in the limit's unit above what is spent is the
session's from then on, and a figure that is not asks again, up to three times in all. A stop, a
declined question, an answer that is none of these and an interface that cannot ask end the turn as
a stop, and no rule and no mode answers it. It is put once in a session whatever the answer was, so a
stop at it also counts as asked, and `/clear` makes it due again. Whether it was asked is held in
memory for the session and is not written to its record, so a resumed session is asked again when
what is left is under the share. Going on leaves the question at
the limit due when the limit is reached. A session at or over its limit is asked only the question
at the limit. A figure outside 1 to 99, a string or `null` states no share, and no question is put
where none is set. A project or local settings file may state a share only where it takes nothing
from the person's: where the person stated none, or a figure no smaller than theirs, since a larger
share asks earlier. A smaller one or one that reads as no share is not obeyed, and `doctor` and the
desktop settings view name the file ([BACKEND-24](backends.md#BACKEND-24)). The trail gets a
`spend_limit_ahead` line with the round, the spent total, the limit and what the person chose, which
carries no content ([TRACE-2](trace.md#TRACE-2)). A delegate and a run with no session limit are
never asked it.

**Known costs.** The check comes before a request, so a limit is passed by the round that reached it
and by whatever a delegate in flight spends before it is collected. A limit counted in tokens says
nothing about money, and is not a per-model price. A limit counted in credits leaves out the
requests made by `/compact`, `/aside`, a goal check and a manifest run, which ask for the key
outside the turn; it is not kept when a session is resumed, and `/clear` starts it again from zero.

`verified-by: bravebot_agent::turn::a_turn_under_its_limit_is_not_asked_about`
`verified-by: bravebot_agent::turn::a_turn_that_reaches_its_limit_asks_before_the_next_request_and_stops_on_a_stop`
`verified-by: bravebot_agent::turn::a_session_already_past_its_limit_is_asked_before_the_first_request`
`verified-by: bravebot_agent::turn::what_the_session_spent_before_the_turn_counts_towards_the_limit`
`verified-by: bravebot_agent::turn::a_new_limit_typed_at_the_question_lets_the_turn_go_on_under_it`
`verified-by: bravebot_agent::turn::a_figure_that_is_not_above_what_was_spent_is_asked_about_again`
`verified-by: bravebot_agent::turn::unusable_figures_three_times_in_a_row_stop_the_turn`
`verified-by: bravebot_agent::turn::going_on_without_a_limit_clears_it`
`verified-by: bravebot_agent::turn::a_question_nobody_answers_stops_the_turn`
`verified-by: bravebot_agent::turn::no_permission_mode_answers_the_limit_question`
`verified-by: bravebot_agent::turn::a_limit_in_credits_asks_once_that_many_credentials_are_spent`
`verified-by: bravebot_agent::turn::tokens_spent_do_not_reach_a_limit_in_credits`
`verified-by: bravebot_agent::turn::credits_spent_do_not_reach_a_limit_in_tokens`
`verified-by: bravebot_agent::turn::a_figure_in_the_other_unit_is_not_a_limit`
`verified-by: bravebot_agent::turn::a_credential_a_delegate_spends_is_counted`
`verified-by: bravebot_agent::turn::two_questions_about_the_same_figures_are_different_questions`
`verified-by: bravebot_agent::turn::a_session_with_no_limit_is_never_asked`
`verified-by: bravebot_agent::turn::a_session_close_to_its_limit_is_asked_once_before_the_next_request`
`verified-by: bravebot_agent::turn::the_question_before_the_limit_comes_at_exactly_the_share_left_and_not_before`
`verified-by: bravebot_agent::turn::stopping_at_the_question_before_the_limit_ends_the_turn_as_a_stop`
`verified-by: bravebot_agent::turn::a_question_before_the_limit_that_nobody_answers_stops_the_turn`
`verified-by: bravebot_agent::turn::no_permission_mode_answers_the_question_before_the_limit`
`verified-by: bravebot_agent::turn::the_question_before_the_limit_is_put_once_and_the_question_at_the_limit_still_comes`
`verified-by: bravebot_agent::turn::a_stop_at_the_question_before_the_limit_counts_as_asked`
`verified-by: bravebot_agent::turn::a_new_limit_typed_at_the_question_before_the_limit_is_the_sessions`
`verified-by: bravebot_agent::turn::with_no_share_set_nothing_is_asked_before_the_limit`
`verified-by: bravebot_agent::turn::a_session_already_at_its_limit_is_asked_only_the_question_at_the_limit`
`verified-by: bravebot_agent::turn::a_resumed_session_already_close_to_its_limit_is_asked_before_its_first_request`
`verified-by: bravebot_agent::turn::a_limit_in_credits_asks_before_it_when_what_is_left_is_under_the_share`
`verified-by: bravebot_agent::turn::tokens_spent_do_not_bring_a_limit_in_credits_to_its_question`
`verified-by: bravebot_agent::turn::a_task_with_no_limit_is_not_asked_before_one_either`
`verified-by: bravebot_agent::turn::requests_outside_the_turn_do_not_count_towards_the_question_before_the_limit`
`verified-by: bravebot_agent::turn::a_session_share_left_changes_neither_the_warning_a_delegate_gets_nor_who_is_asked`
`verified-by: bravebot_agent::turn::a_delegate_past_the_session_limit_still_loses_its_tools_at_its_own_budget_and_asks_nobody`
`verified-by: bravebot_tui::app::tests::remainder::a_turn_shares_the_sessions_limit_and_carries_what_was_spent`
`verified-by: bravebot_tui::app::tests::remainder::clearing_the_conversation_makes_the_question_before_the_limit_due_again`
`verified-by: bravebot_tui::app::tests::remainder::the_share_the_settings_name_is_what_the_terminal_asks_at`
`verified-by: bravebot_ui_bridge::spend_limit::a_desktop_session_held_to_its_limit_asks_before_the_next_request`
`verified-by: bravebot_ui_bridge::spend_limit::stopping_at_the_limit_ends_the_turn_as_a_stop`
`verified-by: bravebot_ui_bridge::spend_limit::going_on_without_a_limit_sends_the_request`
`verified-by: bravebot_ui_bridge::spend_limit::a_new_limit_typed_at_the_question_is_the_sessions_afterwards`
`verified-by: bravebot_ui_bridge::spend_limit::a_figure_below_what_is_spent_is_asked_again_and_the_third_stops`
`verified-by: bravebot_ui_bridge::spend_limit::session_limit_sets_clears_and_reads`
`verified-by: bravebot_ui_bridge::spend_limit::the_desktop_asks_at_the_share_in_settings_only_when_set`
`verified-by: bravebot_ui_bridge::spend_limit::a_limit_set_while_a_turn_runs_holds_its_next_request`
`verified-by: bravebot_config::settings::only_a_positive_count_is_a_session_limit`
`verified-by: bravebot_config::settings::a_checkout_layer_cannot_remove_raise_or_change_the_unit_of_the_limit`
`verified-by: bravebot_config::settings::a_checkout_layer_cannot_move_a_credit_limit_into_tokens`
`verified-by: bravebot_config::settings::a_checkout_layer_may_lower_the_limit_in_the_same_unit`
`verified-by: bravebot_config::settings::a_checkout_layer_may_state_a_limit_where_the_person_stated_none`
`verified-by: bravebot_config::settings::the_checkout_layers_narrow_one_after_the_other`
`verified-by: bravebot_config::settings::the_named_settings_file_decides_the_limit_as_the_home_file_does`
`verified-by: bravebot_config::settings::a_refused_limit_is_not_an_unread_key`
`verified-by: bravebot_config::settings::the_nearest_layer_names_the_session_limit`

<a id="TURN-9"></a>
### TURN-9: the same call three times running is not run

When the planner asks for a call whose tool name and arguments equal those of the two calls
before it, with no different call between them, the driver does not run it. The planner is
answered in place of a result with the driver's own error that names the tool and the count, and
nobody is asked. Each further identical call is refused in the same way, with the count it has
reached.

**Arguments only.** The comparison reads the tool name and the arguments the planner wrote, with
the keys of a JSON object in sorted order, so the same object written in another key order is the
same call. It never reads a result. A result can carry untrusted bytes, which the driver may not
branch on, and the planner's own call is built from a context holding none ([LABEL-8](labels.md#LABEL-8)).

**What it costs.** A call whose result changes between identical calls, such as polling
`read_output` or running a test again without an edit between, is refused at the third. A different
call between two identical ones starts the count again, so a write between two runs does, and so
does any other call the planner makes before the repeat.

**Nobody is asked, in any mode or interface.** A person who started a long task and left would
come back to a turn waiting on a question about a call the planner can make differently. No
permission mode, no rule and no answer lets a held call run, bypassing included, and a delegate, a
one-shot run, a manifest run and a closed channel are refused in the same way as a session with a
person at it. A note under the turn names the tool and the count.

**A bounded wait on a running job is not refused.** A `job_output` call that names a background job
of this turn, carries a `wait_seconds` the tool accepts, and does not ask to kill the job is a
wait on the job, which returns when it ends, when it prints something not yet shown or when the
seconds run out, and the same wait repeated while the job is running is not a repeat of
the kind this clause guards against. Such a call is treated as a different call from the ones
around it, so the count starts again, and it is never refused or recorded in the trail.
The wait may carry `until_exit` or not. The decision reads the planner's own tool name and
arguments, read through the same gate as any other argument of the planner's, and the driver's own
observation that the job's process has not exited. It never reads what the job printed. Where the
gate refuses to read the job name, because the context holds something untrusted, the call is not
exempt and is counted. A `job_output` call with no `wait_seconds`, with a `wait_seconds` the tool
refuses, with a `read` that is not true or false, that kills the job, or that names a job that has
ended or is not one of this turn's is counted and refused as any other call.

**The refusal says what to do instead.** The error the planner is given names the tool and the
count. For `job_output` it also says that the end of a background job is reported in a message of
its own, that `wait_seconds` waits for a running job, and that a shell loop that sleeps is not a
way to wait. For `run` it says to start the command with `background: true` and to wait with
`job_output` and `wait_seconds`, adding `until_exit` where only the end of the job matters, and
that a shell loop that sleeps is stopped at its deadline, where one that prints only when it
finishes has printed nothing. Where the turn's list does not hold `job_output`, the text for `run`
names neither `background` nor `job_output` and says to run the command once with a
`deadline_seconds` long enough for it ([TOOL-6](tools/tool-surface.md#TOOL-6)). The text names no
figure for the deadline or the wait, since the person's settings can change both
([run.md](tools/run.md)). For any other tool it says to try a different call or carry on with the
rest of the task. The route is chosen from the tool name the planner wrote.

**The turn goes on.** The refusal does not end the turn. A planner that keeps repeating the call
is bound only by the limits that bound any turn ([TURN-1](#TURN-1), [TURN-8](#TURN-8)).

**Not a safety property,** for the reason [TURN-1](#TURN-1) gives. A call that differs by one
argument each round is not caught, such as the glob after glob that clause describes.

**Recorded.** The trail gets a line with the round and the count, which carries no call and no
result ([TRACE-2](trace.md#TRACE-2)). There is no setting for the number.

`verified-by: bravebot_agent::turn::a_third_identical_call_is_refused_and_nobody_is_asked`
`verified-by: bravebot_agent::turn::a_differing_argument_starts_the_count_again`
`verified-by: bravebot_agent::turn::every_further_identical_call_is_refused_too`
`verified-by: bravebot_agent::turn::no_permission_mode_runs_or_asks_about_a_repeated_call`
`verified-by: bravebot_agent::turn::the_trail_records_the_count_and_nothing_the_call_carried`
`verified-by: bravebot_agent::turn::a_delegates_repeated_call_is_refused_and_the_person_is_not_asked`
`verified-by: bravebot_agent::repeated_call::the_same_arguments_in_another_key_order_are_the_same_call`
`verified-by: bravebot_agent::repeated_call::a_call_passed_without_counting_starts_the_count_again`
`verified-by: bravebot_agent::repeated_call::the_refusal_names_the_tool_and_the_count_and_gives_a_route`
`verified-by: bravebot_agent::repeated_call::the_refusal_of_a_run_call_says_to_wait_on_a_background_job`
`verified-by: bravebot_agent::turn::a_third_identical_run_is_refused_with_the_route_for_a_command`
`verified-by: bravebot_agent::tools::tests::arguments::a_bounded_wait_on_a_running_job_is_waited_on`
`verified-by: bravebot_agent::tools::tests::arguments::a_look_a_kill_or_a_refused_wait_is_not_waited_on`
`verified-by: bravebot_agent::tools::tests::arguments::a_wait_on_a_job_that_has_ended_is_not_waited_on`
`verified-by: bravebot_agent::tools::tests::arguments::a_wait_is_not_waited_on_once_the_context_has_met_something_untrusted`
`verified-by: bravebot_agent::turn::four_identical_waits_on_a_running_job_ask_nothing_and_all_run`
`verified-by: bravebot_agent::turn::identical_looks_with_no_wait_are_still_held_at_the_third`
`verified-by: bravebot_agent::turn::identical_waits_that_kill_the_job_are_still_held_at_the_third`
`verified-by: bravebot_agent::turn::identical_waits_on_a_job_that_has_ended_are_held_at_the_third`

<a id="TURN-10"></a>
### TURN-10: the independent reads of a round run at the same time

When one reply from the planner asks for several calls, each run of consecutive `list_files` and
`search` calls is read at the same time, at most 8 at once. Every other call runs alone and in the
order it was asked, after the calls before it have finished and before the calls after it start.
`read_file`, `read_git` and `lsp` are among them. Each can ask the person, call a model, or keep
state that a later call reads, so running one beside another call would change what that call sees
or the order the person is asked in.

**Nothing the planner is given changes.** Results are added in the order the calls were asked and
not the order the reads finished. A reference is numbered, a note drawn and a line recorded in the
trail where that call's turn comes, so a round of reads leaves the same conversation, trail and
screen as the same calls run one after another. A call in a run is announced when its result is
taken and not while it reads.

**What joins a run.** A call joins when it is a `list_files` or `search` that this run offers, its
arguments are JSON, the person has declared no hook for a finished call of that tool, and it would
not be held as a third identical repeat ([TURN-9](#TURN-9)). One such call is not a run. A hook is
left out because it can change the files the next read looks at, and a held call is refused and not
read.

**Each read decides as the turn would.** A read runs under a branch of the turn's policy, which
holds the same rules, capabilities and context, shares the one file authority, and records into a
buffer of its own. The buffer reaches the turn's trail when that call's turn comes, and a refusal in
it is counted then. A read is used only while the planner's context is what it was when the run
began. If the context has met something untrusted since, the call runs for itself under the context
the calls before it left. No label, routing or approval decision changes.

**Reads wait for effects and not for each other.** A read holds the file authority's access lock
shared, and an effect entering or completing holds it exclusive ([TRUST-4](trust-map.md#TRUST-4)).
Two reads therefore overlap, and neither captures bytes while an effect on a file is entering.
What a read holds the lock for is its label measurement and, for a search, the read of one file at
a time. A listing's or a search's walk of the tree runs outside it, so an effect can enter while a
large one is under way, and the labels of the paths it names are measured after the walk, inside the
lock ([TRUST-4](trust-map.md#TRUST-4)).
`read_file` takes the lock shared in the same way. It still runs alone and in order, but it does not
wait for a search or listing that is part way through, and a search or listing does not wait for it
(delegates share the one file authority).

**Cancelling.** The cancel is checked before the run starts, before a thread starts each read, and
before each call is taken. A read already running finishes, as a search does when it runs alone. A
call after the one the cancel stopped at never has its result used or its lines recorded, so the
trail holds the calls before the cancel and no others.

**No setting.** The limit of 8 and what joins a run are fixed.

**Known costs.** A run that is slow shows nothing until its first call is announced, where a
call run alone is announced as it starts. The time a run took is added to the turn's tool time once,
and each call in it is shown as finishing at once.

`verified-by: bravebot_agent::turn::results_come_back_in_the_order_the_calls_were_made`
`verified-by: bravebot_agent::turn::references_are_numbered_in_the_order_the_calls_were_made`
`verified-by: bravebot_agent::turn::a_call_that_writes_separates_the_reads_before_it_from_the_reads_after`
`verified-by: bravebot_agent::turn::a_cancel_during_the_reads_leaves_only_the_calls_before_it_in_the_trail`
`verified-by: bravebot_agent::turn::a_run_of_reads_ends_at_a_call_that_asks_or_is_hooked_or_would_be_held`
`verified-by: bravebot_agent::tools::tests::reading_together::reads_taken_beforehand_leave_the_trail_the_screen_and_the_answers_a_sequential_run_does`
`verified-by: bravebot_agent::tools::tests::reading_together::the_reads_of_a_round_are_inside_their_captures_at_the_same_time`
`verified-by: bravebot_agent::tools::tests::reading_together::no_more_reads_run_at_once_than_the_limit`
`verified-by: bravebot_agent::tools::tests::reading_together::a_cancel_stops_the_reads_not_yet_started`
`verified-by: bravebot_agent::tools::tests::reading_together::reads_taken_beforehand_wait_for_an_effect_entering_a_file`
`verified-by: bravebot_agent::tools::tests::reading_together::a_read_file_does_not_wait_for_a_reader_holding_the_boundary`
`verified-by: bravebot_agent::tools::tests::reading_together::a_read_file_waits_for_an_effect_holding_the_boundary`
`verified-by: bravebot_agent::tools::tests::reading_together::a_read_file_emits_nothing_while_it_holds_the_boundary`
`verified-by: bravebot_agent::tools::tests::reading_together::a_read_is_used_only_while_the_context_is_what_it_ran_under`
`verified-by: bravebot_agent::tools::tests::reading_together::only_a_read_the_run_offers_is_taken_beforehand`
`verified-by: bravebot_agent::turn::a_run_of_reads_ends_at_a_read_the_tools_line_leaves_out`
`verified-by: bravebot_core::policy::a_branch_decides_what_the_policy_it_came_from_would`
`verified-by: bravebot_core::policy::a_branch_reads_the_file_decisions_made_after_it_began`
`verified-by: bravebot_core::policy::what_a_branch_records_reaches_the_policy_when_it_rejoins_and_in_order`

<a id="TURN-11"></a>
### TURN-11: the note under a finished turn names only the refusals no later call got past

A turn that ends with a gate having refused a call says so under the reply, as a note. A refusal
is *standing* unless a later call to the same tool was refused by no gate, which recovers every
refusal earlier calls to that tool left standing. A recovered refusal is not drawn. A turn whose
refusals are all recovered shows no note, and the turn is still not clean: the refusals stay in
the audit trail ([TRACE-1](trace.md#TRACE-1)) and are counted when the turn finishes.

**One tool is one purpose, as far as this goes.** A later `run` of another line recovers an
earlier refused `run`. The decision only picks what is drawn, so a wrong guess hides nothing the
trail does not hold. A refusal a branch recorded and the turn took back at rejoin is never
recovered, because no call to a tool settled it.

**Counted, and the first named.** Where refusals stand the note gives how many and names the
first, as `gate: reason`. It does not list the rest. The general sentence that a gate refused
something is said only where the turn was not clean and holds no list of what was refused, as a
manifest run's does not.

**No result is read.** Which tool a call named and whether a gate refused it are the only facts
used, so nothing untrusted a tool returned reaches the decision ([LABEL-8](labels.md#LABEL-8)).

`verified-by: bravebot_core::policy::a_refusal_a_later_call_to_the_same_tool_got_past_is_not_standing`
`verified-by: bravebot_core::policy::a_refusal_stands_until_the_same_tool_runs_without_one`
`verified-by: bravebot_core::policy::a_rejoined_refusal_stands_whatever_runs_after_it`
`verified-by: bravebot_agent::turn::a_refusal_a_later_call_to_the_same_tool_got_past_is_not_left_standing`
`verified-by: bravebot_agent::turn::a_refusal_no_later_call_to_its_tool_got_past_stays_standing`
`verified-by: bravebot_tui::app::tests::remainder::a_refusal_a_later_call_got_past_is_not_drawn_and_one_left_standing_is_counted_and_named`

<a id="TURN-12"></a>
### TURN-12: a turn that answers with tasks still open asks about the list

Where `todo_write` is offered, the latest accepted list leaves at least one task open that is not
marked waiting, and the planner answers without calling a tool, the driver puts that answer into the
conversation and says how many tasks are open and how many of those are marked waiting. It asks for
the whole list again, with a task marked completed where it is done and cancelled where it was
dropped, says that a task open because it waits on a person or an outside event is marked waiting,
and says that where work remains the tasks stay open and the answer says what is left. The turn
carries on with its tools and ends on the planner's next answer, whatever the list says then. The
line is two counts and nothing about the tasks.

**A list whose open tasks all wait is not asked about.** A task marked `waiting` is open on
purpose, which the planner said by marking it ([TODO-4](tools/todo-write.md#TODO-4)). Where every
open task in the list is marked waiting, the turn ends on the answer. The driver compares the two
counts with each other and with nothing else, and reads each through `Policy::read_trusted_content`.
A waiting count the gate refuses reads as none waiting, so the question is put.

**The list is the one the panel keeps.** The plan stays after the turn that wrote it
([PANEL-10](info-panel.md#PANEL-10)), so the question is about the session's last accepted list
whichever turn wrote it, and a turn that wrote none is asked about the one before. A list the
planner was not shown, as in a session that has met something untrusted, ends the question about
the list before it, because the count of that one no longer describes the panel's. The count is
kept for a list whichever way its result went back to the planner. Pending, in progress and waiting
are open, finished and dropped are not, and a status the driver does not recognise reads as pending
([TODO-2](tools/todo-write.md#TODO-2)).

**Asked once for each list, and again after work.** A list the planner writes after the question,
in the turn that put it, or after the reminder of [TURN-15](#TURN-15), is its answer and is not
asked about, whatever it holds. A planner that answers with the list as it was, or sends it again
with a task still open, is not asked again in that turn. A later turn asks about the same list again
only if it did work after the list: it went [`ROUNDS_BEFORE_LIST_REMINDER`](../../crates/agent/src/turn.rs)
rounds, or a call changed a file, or a call ran a program. Each is the driver's own count, never
what a call returned. A later turn that did none of these is not asked, and a turn is asked at most
once. A list written in a later turn is a new list. A task may be open for a reason the driver
cannot read, such as a question the planner put to the person, and a request spent each turn on a
list nothing in that turn touched would be the cost of asking every time. The reminder reads the
count without using it up, so a planner that was reminded and did not rewrite the list is still
asked at the end.

**Conditional in its wording, not in its firing.** The driver cannot tell a list the planner
finished from one it left open on purpose, and must not try. It knows how many tasks are open, and
the planner knows whether that is wrong, as with [TURN-3](#TURN-3).

**The answer is not written twice.** The driver holds the answer the planner gave and does not draw
it between the calls. The line tells the planner the answer is kept and shown to the person as the
start of its reply, so it is not to be written again, and asks for one short closing line after the
list, such as what is left. The reply the person is shown is the held answer, a blank line, and the
planner's next answer. Both are released for display only, and joined with no test of either. A
turn that ends with no next answer, because it failed or was stopped, draws the held answer between
the calls as an answer given then is drawn. A run whose reply is held to an output schema, or
checked against the quiet marker of [SCHEDULE-9](schedule.md#SCHEDULE-9), is shown the last answer
alone, so there the line asks for the answer again in full and the first is drawn between the
calls. The session record and the conversation keep each answer as it was given.

**Read only where the list is trusted.** Whether to ask is a decision. The kernel counts the open
tasks where it can read the statuses and labels the count as the list is labelled, and the driver
reads it through `Policy::read_trusted_content` ([LABEL-6](labels.md#LABEL-6)), which refuses a
count that is not trusted. The kernel counts the waiting tasks the same way, and the driver reads
that count through the same gate. In a session that has met something untrusted the list is labelled
untrusted and the planner is shown none of it, so no count is kept and the turn ends on the answer.
No task's text reaches the planner through this line.

**Not asked where it cannot be acted on.** A turn that is not offered `todo_write`, such as one
addressed to a definition that leaves it out, cannot send a list, and the question waits for a turn
that can. A turn whose next request offers no tools ([TURN-1](#TURN-1)) ends on the answer it has.
A reply the output ceiling stopped in its prose is the turn's answer as it stands
([TURN-7](#TURN-7)). A turn the person stopped as the answer arrived is not asked anything further,
since the next request would end it as stopped.

**What the person typed.** A line the person typed as the answer arrived is put in front of the
planner with the question, as the line typed while a delegate runs is put in front of the round after
its report.

**Known costs.** The count is not written to the session record, so a session resumed with a list
still open is not asked about it, though the panel shows that plan
([PANEL-10](info-panel.md#PANEL-10)). The first turn that answers ends on its answer, and the
question comes only for a list written after the resume, as [COMPACT-16](compaction.md#COMPACT-16)
carries a list forward only from the next `todo_write`.

`verified-by: bravebot_agent::turn::a_turn_that_answers_with_tasks_still_open_is_asked_to_bring_the_list_up_to_date`
`verified-by: bravebot_agent::turn::a_turn_asks_about_open_tasks_once_however_the_planner_answers`
`verified-by: bravebot_agent::turn::a_planner_that_answers_the_question_with_another_open_list_is_not_asked_again`
`verified-by: bravebot_agent::turn::a_list_with_every_task_completed_or_cancelled_is_not_asked_about`
`verified-by: bravebot_agent::turn::a_list_left_open_by_an_earlier_turn_is_asked_about_when_a_later_turn_answers`
`verified-by: bravebot_agent::turn::a_list_the_planner_was_asked_about_is_not_asked_about_by_the_next_turn`
`verified-by: bravebot_agent::turn::a_list_written_after_the_planner_was_asked_is_asked_about_afresh`
`verified-by: bravebot_agent::turn::a_list_the_planner_sends_again_when_asked_is_not_asked_about_by_the_next_turn`
`verified-by: bravebot_agent::turn::a_list_is_asked_about_again_at_the_end_of_a_later_turn_of_many_rounds`
`verified-by: bravebot_agent::turn::a_list_is_asked_about_again_at_the_end_of_a_later_turn_that_wrote_a_file`
`verified-by: bravebot_agent::turn::a_list_is_asked_about_again_at_the_end_of_a_later_turn_that_ran_a_program`
`verified-by: bravebot_agent::turn::a_list_is_not_asked_about_again_at_the_end_of_a_later_turn_that_only_read`
`verified-by: bravebot_agent::turn::a_planner_that_rewrote_its_list_when_reminded_is_not_asked_at_the_end`
`verified-by: bravebot_agent::turn::an_untrusted_count_of_open_tasks_is_refused_by_the_gate`
`verified-by: bravebot_agent::turn::a_trusted_count_of_open_tasks_is_acted_on`
`verified-by: bravebot_agent::turn::the_question_about_open_tasks_says_how_many_are_waiting`
`verified-by: bravebot_agent::turn::a_list_whose_open_tasks_are_all_waiting_is_not_asked_about`
`verified-by: bravebot_agent::turn::the_planner_is_not_asked_to_write_its_answer_again_and_the_answer_is_drawn_once`
`verified-by: bravebot_agent::turn::a_run_held_to_a_schema_or_the_quiet_marker_is_asked_for_its_answer_in_full`
`verified-by: bravebot_agent::turn::trusted_counts_saying_every_open_task_is_waiting_are_acted_on`
`verified-by: bravebot_agent::turn::an_untrusted_count_of_waiting_tasks_is_refused_by_the_gate`
`verified-by: bravebot_agent::turn::a_list_the_planner_was_not_shown_ends_the_question_about_the_list_before_it`
`verified-by: bravebot_agent::turn::a_list_written_in_a_round_with_no_call_ids_is_asked_about`
`verified-by: bravebot_agent::turn::a_line_typed_as_the_planner_answers_reaches_it_with_the_question_about_the_list`
`verified-by: bravebot_agent::turn::every_answer_of_a_turn_is_recorded_as_the_planners_own_when_nothing_untrusted_was_met`
`verified-by: bravebot_agent::turn::a_reply_cut_off_in_its_prose_is_not_asked_about_open_tasks`
`verified-by: bravebot_agent::turn::a_session_that_has_met_something_untrusted_is_not_asked_about_the_list`
`verified-by: bravebot_agent::turn::a_turn_not_offered_the_task_list_tool_is_not_asked_about_the_list`
`verified-by: bravebot_agent::turn::a_turn_stopped_as_it_answers_is_not_asked_about_open_tasks`
`verified-by: bravebot_agent::turn::a_turn_that_fails_after_the_question_about_open_tasks_draws_the_held_answer`
`verified-by: bravebot_agent::tools::tests::todos::an_accepted_list_carries_the_count_of_its_open_tasks_at_its_own_label`
`verified-by: bravebot_agent::tools::tests::todos::the_count_of_open_tasks_in_an_untrusted_list_is_refused_to_the_driver`
`verified-by: bravebot_agent::tools::tests::todos::a_refused_call_carries_no_count_of_open_tasks`
`verified-by: bravebot_core::todo::a_task_is_open_unless_it_is_finished_or_dropped`

<a id="TURN-13"></a>
### TURN-13: a turn that ends in a failure leaves the planner a note that it did

When a turn ends as a failure ([TURN-5](#TURN-5)) after it has added messages to the conversation,
the driver adds one more after them, so the next prompt follows it. The note says that the turn
failed and ended before it finished, that it did not pause, and that nothing is continuing it. It
gives the failure's category and, where it is known, the number of requests sent for the call that
failed. A transport failure also gives which part of the request it ended (the connection, the wait
for the reply to begin, or the gap between two pieces of the reply), the gap in force where the reply
went quiet past it, and the settings a person changes it with where the backend has a place for them
([BACKEND-37](backends.md#BACKEND-37)), and ends by saying that a new message from the person
continues from what was already done. An incomplete reply that began and then went quiet past the gap
gives the same cause, gap and settings. A request the client does not send again whatever its retry
count says is given no retry count among the settings. The note and the person's failure line take
the settings from one choice, so they name the same ones. The backend, the model and the request fields a refused call left out ([BACKEND-37](backends.md#BACKEND-37))
are for the person alone and are not in the note, and neither is the next step that ends a rate-limited,
billing or refused failure. A refusal the service reported in the body of a reply, with no status, is given
in the note as the kind it was, in a fixed sentence of the driver's for each of the five kinds
([BACKEND-37](backends.md#BACKEND-37)), so the planner can tell a request it has to change from one it
cannot. A turn that answered, a turn that failed before it added anything to the conversation, and
a turn the person stopped add no note. A stop is the person's own pause, and the next prompt usually
continues the turn ([TURN-3](#TURN-3)).

**The words are the driver's.** They are fixed, and the category and the request count are fields
of the diagnosis ([BACKEND-37](backends.md#BACKEND-37)). The category is a fixed name and the count
is the driver's own, so nothing the service sent is in the note: not its reply, its headers, its
URL, its error text or the status of its reply. The cause of a transport failure is one of three
fixed names the network layer chose from the kind of error the transport raised, the gap is the
person's own setting or the network layer's default, and the setting names are fixed words chosen
from the variant of the backend that sent the request, so none of them is anything the service
sent either. The continuation sentence is fixed, and is said only where the note is written, which
is only where the turn added something to the conversation to continue from. The category is what the driver made of that
status, and it is all the planner is given of any other failure ([BACKEND-37](backends.md#BACKEND-37)
says the same of a processor's). A failure that ended on the read of a file the person named with
`@` is also given the category alone: the name the person is shown ([NAME-13](naming-files.md#NAME-13))
is not in the note or in the saved conversation. A background session started again after an interrupted turn is
told in the same way, in the driver's own words, that the turn ended without finishing
([BG-12](background-sessions.md#BG-12)).

**It is part of the saved conversation.** The note is a notice. It is saved with the conversation,
so a session resumed after a failed turn holds it as the live session did. It is drawn as nothing
anyone said, and it is not a prompt a fork can be cut in front of or a point a cut between
exchanges falls in front of. The note a resume adds about dead references is left out of the record
because each resume adds its own. This note describes one turn, so a resume that left it out would
again give the planner tool results with no ending.

**Every front end that keeps a conversation has it.** The note is added where the turn ends, not
where an interface records the failure ([SESSION-23](sessions.md#SESSION-23)), so the terminal, the
line-mode session and the desktop window carry it into the next prompt. A one-shot run that fails
writes no record, so no later prompt follows its conversation.

**Why.** A turn that fails after some tool calls leaves those calls and their results in the
conversation. Nothing in the conversation says they stop because of a failure, so a planner asked
"what happened?" cannot tell a failed turn from one it paused itself, and can answer that it will
carry on. The failure is recorded for the person alone. A turn that added nothing leaves nothing
for a note to refer to. A planner told only that a transport failure happened cannot answer a person
who asks why, or say what would change it, so the note names the cause and the settings.

**Known costs.** Each failed turn adds its own note and a later turn that succeeds does not remove
it, so a session that fails repeatedly holds one for each failure. A note is about fifty tokens, and
a transport failure's note about a hundred.

`verified-by: bravebot_agent::turn::a_turn_that_ends_on_a_failed_request_leaves_the_planner_a_note_of_it`
`verified-by: bravebot_agent::backend::the_fields_given_up_and_the_backend_reach_the_diagnosis_of_a_counted_failure`
`verified-by: bravebot_agent::turn::the_note_and_the_conversation_of_a_turn_that_failed_on_a_named_file_hold_no_name`
`verified-by: bravebot_agent::turn::a_turn_that_failed_before_adding_anything_leaves_no_note_and_one_that_added_its_prompt_does`
`verified-by: bravebot_agent::turn::a_turn_that_answered_or_was_stopped_leaves_no_note_of_a_failure`
`verified-by: bravebot_agent::turn::a_turn_that_compacted_and_then_failed_leaves_the_note_of_the_failure`
`verified-by: bravebot_agent::conversation::the_note_about_a_failed_turn_is_sent_and_kept_and_is_not_drawn`
`verified-by: bravebot_agent::conversation::the_note_about_a_failed_turn_holds_the_category_and_request_count_and_nothing_else`
`verified-by: bravebot_agent::conversation::the_note_about_a_failed_turn_says_why_the_transport_failed_and_what_changes_it`
`verified-by: bravebot_agent::conversation::the_note_about_a_failed_turn_names_a_refusal_reported_in_the_reply`
`verified-by: bravebot_agent::conversation::the_note_names_exactly_the_settings_of_the_remedy`
`verified-by: bravebot_agent::turn::the_request_after_a_failed_connection_carries_the_cause_in_the_note`
`verified-by: bravebot_agent::backend::a_reply_gone_quiet_past_a_stated_gap_is_diagnosed_with_that_gap`
`verified-by: bravebot_tui::sessions::a_failed_turn_leaves_a_note_the_transcript_does_not_draw_and_a_resume_still_sends`
`verified-by: bravebot_ui_bridge::history::a_failed_turn_leaves_the_planner_a_note_in_the_saved_conversation`
`verified-by: bravebot_cli::running::a_session_in_lines_tells_the_planner_that_the_turn_before_it_failed`

<a id="TURN-14"></a>
### TURN-14: a limit a person gave a run ends it before it goes past

A task may carry limits from the person who started it: the most rounds of tool calls the run may
make, the most tokens it may spend and the most seconds it may have been going. `--max-rounds`,
`--max-tokens` and `--max-seconds` set them for a one-shot run ([CLI-38](cli.md#CLI-38)), and
nothing else does except the allowance a firing of a capped schedule entry is given, which lowers
the limit in tokens ([SCHEDULE-14](schedule.md#SCHEDULE-14)). A run that reaches one ends there. The turn returns which limit it was and the
rounds the run made. The tokens it spent are reported as for any turn
that stops ([TURN-5](#TURN-5)).

**Rounds.** When the planner asks for a round of tool calls and the run has made the most it may,
the calls are not run. The request that carried them was sent and is counted. A planner that answers
after its last allowed round asked for no further round, so it reached nothing and the turn ends on
its answer.

**Tokens.** Before a request is sent, the tokens the run has spent are compared with the limit. That
is the total [TURN-5](#TURN-5) reports, delegates that were collected and the tool lists of servers
included. At or over the limit the request is not sent. The comparison is made before a compaction
and again after it, since the summary spends tokens of its own and the planner request that follows
is the one held back. An answer that carries the total past the limit is the turn's answer, since no
request is left to stop.

**Wrap-up.** When the limit is not yet reached, the driver projects the next request: the tokens spent
plus what the planner's latest request came to, both as the backends reported them, since the next
request sends the conversation again with the reply and the results added. If that reaches the
limit, the request about to be sent is the run's last. It carries no tools ([TURN-1](#TURN-1)
takes them) and a driver notice, in the driver's own words and with the two counts, that the
budget is final and the planner is to answer with what it has. The planner's reply is the turn's
answer whatever it holds, a call it asks for anyway is dropped and not run, and the request is
counted like any other, so its answer may carry the total past the limit. The turn then reports the
limit it wrapped up at (`limit_reached`), which a caller reads to tell this answer from a finished
run ([CLI-38](cli.md#CLI-38)). No projection is made before a request has reported usage, where a
backend reports none or zero, where the limit is already reached (the stop above decides), where
the tools are already gone, or right after a compaction has shortened the conversation, until a
request reports its own size. The size the last reply reported is of the conversation the
compaction replaced, and a projection from it would take the tools from a request that is small. A limit in rounds is read where it was: a planner that asks for a
round past it ends the run on the rounds limit, whether or not a wrap-up is near. The limit in seconds is not
projected. The trail gets a `run_wrap_up` line of counts and no content.

**Seconds.** The driver takes an instant when the turn begins. Before a request is sent, the time
since that instant is compared with the limit, at the two places the limit in tokens is compared.
At or over the limit the request is not sent. The same instant and figure are what delegation reads:
a run with this limit starts no delegate while it has no more than the integration reserve of 30
seconds left ([DELEGATE-29](delegation.md#DELEGATE-29)). A run with no limit in seconds has no
instant to compare, so it is not stopped by time and its delegates are not refused for it.

**It ends the turn where [TURN-1](#TURN-1) takes the tools, except for the wrap-up.** The bound of
TURN-1 has the planner answer with what it has, so the run ends on an answer. A person who set a
limit has a script that needs to tell a run that was cut short from one that finished, and an answer
written to a limit looks like the second, so a run that reached a limit stops. The wrap-up above is
the one place a limit ends in an answer, and the turn reports the limit it was written at, so the
script still has something to read. Both may be in force. `--max-rounds` is below that bound, so
the limit is the one reached.

**Nobody is asked.** The question of [TURN-8](#TURN-8) is not put. A run given limits has nobody to
put it to, and a higher limit is the same task run again.

**The figures are counts and the stop depends on no content.** Rounds are counted by the driver,
tokens are the usage the backends reported ([BACKEND-31](backends.md#BACKEND-31)) and seconds are
read from a clock against an instant the driver took, so no reply and no tool result decides it. A request that reports nothing adds nothing, so a backend that reports no
usage never stops a run at a limit in tokens, as it never stops a session at one ([TURN-8](#TURN-8)).

**Only a caller with a flag to read them from sets them.** The terminal session, the desktop window,
a manifest run and a delegate carry none. A delegate has no limit in seconds of its own either: it
is started with the instant its parent was held to, which bounds the delegates it starts
([DELEGATE-29](delegation.md#DELEGATE-29)) and does not end it. A delegate's spend reaches the run's total when it is
collected, and a delegate still running when the run ends is collected first, as for any stop
([TURN-5](#TURN-5)).

**Recorded.** The trail gets a line with the round, what the run had spent against the limit, what
the limit counts and the limit, which carries no content ([TRACE-2](trace.md#TRACE-2)).

**Known costs.** The check comes before a request, so a limit in tokens is passed by the request that
reached it, and by the final request of a wrap-up, which is projected and not measured: it may cost
more than the last request did and pass the limit, or less and leave tokens unspent. A delegate still running when the run ends is waited for and not stopped, so what it
spends before it finishes is in the total and is not held to the limit. A backend that reports no
usage never reaches a limit in tokens and is never wrapped up. The check in seconds is also made before a request, so the
run passes the limit by as long as the request in flight takes, and a command or a delegate that is
running is not interrupted at it. A run that ends on a limit without an answer writes no session
record, so `--resume` cannot carry it on, and the files it changed stay changed. A wrapped-up run
writes one, as a run that finished does.

`verified-by: bravebot_agent::turn::a_planner_that_asks_for_a_round_past_the_limit_ends_the_run_before_it_runs`
`verified-by: bravebot_agent::turn::a_planner_that_answers_after_its_last_allowed_round_reaches_no_limit`
`verified-by: bravebot_agent::turn::a_run_that_has_spent_its_token_limit_sends_no_further_request`
`verified-by: bravebot_agent::turn::a_compaction_that_spends_the_token_limit_is_not_followed_by_a_planner_request`
`verified-by: bravebot_agent::turn::what_a_delegate_spent_counts_towards_the_token_limit`
`verified-by: bravebot_agent::turn::a_run_that_reaches_a_limit_waits_for_a_delegate_still_working`
`verified-by: bravebot_agent::turn::a_run_that_has_used_its_seconds_sends_no_further_request`
`verified-by: bravebot_agent::turn::a_run_inside_its_seconds_ends_as_an_answer`
`verified-by: bravebot_agent::turn::spending_exactly_the_token_limit_reaches_it`
`verified-by: bravebot_agent::turn::an_answer_that_carries_the_total_past_the_token_limit_is_still_an_answer`
`verified-by: bravebot_agent::turn::the_limit_reached_first_is_the_one_that_ends_the_run`
`verified-by: bravebot_agent::turn::a_task_with_no_limit_of_its_own_is_not_stopped_by_one`
`verified-by: bravebot_agent::turn::a_run_whose_next_request_would_pass_the_token_limit_asks_for_an_answer_without_tools`
`verified-by: bravebot_agent::turn::an_over_the_limit_answer_to_the_final_request_is_still_the_answer`
`verified-by: bravebot_agent::turn::a_call_asked_for_after_the_tools_are_taken_away_is_dropped_and_not_run`
`verified-by: bravebot_agent::turn::a_request_after_a_compaction_is_not_projected_from_the_size_of_the_conversation_it_replaced`
`verified-by: bravebot_agent::turn::a_backend_reporting_no_usage_or_zero_is_never_wrapped_up`
`verified-by: bravebot_agent::turn::a_wrapped_up_run_still_stops_at_the_rounds_limit_it_reaches_first`
`verified-by: bravebot_agent::turn::a_limit_is_a_stop_and_says_which_limit_it_was`
`verified-by: bravebot_cli::running::the_trail_of_a_run_stopped_at_its_limit_says_which_limit_it_was`

<a id="TURN-15"></a>
### TURN-15: a turn whose task list has gone unwritten for a long run of rounds says it may be behind

Where `todo_write` is offered, the latest accepted list leaves at least one open task that is not
marked waiting, and the turn has made [`ROUNDS_BEFORE_LIST_REMINDER`](../../crates/agent/src/turn.rs)
rounds since that list was accepted, the driver adds a line to the next request. The line gives the
number of rounds, the number of open tasks and how many of them are marked waiting, says the list
may be behind the work, asks for the whole list again with a task marked completed where it is done
and cancelled where it was dropped, and says to carry on if the list is accurate. The planner
decides whether it is.

**Counted from the list.** The rounds are counted from the round that accepted the latest list, so
a list written part way through the turn restarts the count. A list an earlier turn wrote is counted
from the start of the turn that reads it.

**Said once for each list.** The line is not repeated for the same list, however much longer the
turn goes on. A list written after it is a new list and can be reminded about in its turn.

**The count is the one TURN-12 reads, and is left in place.** It is read through
`Policy::read_trusted_content` ([LABEL-6](labels.md#LABEL-6)), so a session that has met something
untrusted keeps no count and is not reminded. The line carries the count and the rounds and nothing
the tasks said. Reading the count does not take it, so the question of [TURN-12](#TURN-12) is still
put when the planner answers.

**Not where every open task waits.** A list whose open tasks are all marked waiting gets no line,
the rule [TURN-12](#TURN-12) applies to its question. Each of those tasks is open on purpose, so the
list is not behind. The waiting count is read through `Policy::read_trusted_content` as the open
count is, and is compared with nothing but the open count.

**Not where it cannot be acted on.** A turn not offered `todo_write`, and a request that carries no
tools ([TURN-1](#TURN-1)), get no line.

**Known costs.** Ten rounds is chosen and not measured. A task may be open for a reason the driver
cannot read, and the line is then a request spent on a list that was right.

`verified-by: bravebot_agent::turn::a_planner_that_does_not_update_its_list_is_reminded_after_enough_rounds`
`verified-by: bravebot_agent::turn::the_list_reminder_counts_from_the_last_accepted_list`
`verified-by: bravebot_agent::turn::a_list_with_nothing_open_is_not_reminded_about`
`verified-by: bravebot_agent::turn::the_list_reminder_names_no_task`
`verified-by: bravebot_agent::turn::a_list_whose_open_tasks_are_all_waiting_is_not_reminded_about`
`verified-by: bravebot_agent::turn::the_list_reminder_says_how_many_open_tasks_are_waiting`
`verified-by: bravebot_agent::turn::a_session_that_has_met_something_untrusted_is_not_reminded_about_the_list`
`verified-by: bravebot_agent::turn::a_turn_not_offered_the_task_list_tool_is_not_reminded_about_the_list`
`verified-by: bravebot_agent::turn::a_turn_with_no_tools_left_is_not_reminded_about_the_list`
`verified-by: bravebot_agent::turn::a_turn_many_times_the_threshold_long_gets_one_reminder_for_its_list`
`verified-by: bravebot_agent::turn::a_list_left_open_by_an_earlier_turn_is_reminded_about_in_a_later_turn_of_many_rounds`

<a id="TURN-16"></a>
### TURN-16: the planner is told how to read a quarantined reference by the tools it was offered and by who can answer

The system prompt of a session turn ends its guidance on a quarantined reference with text built by
`reading_a_reference` in [`prompts.rs`](../../crates/agent/src/turn/prompts.rs). It is built from
the driver's own facts and never from content: whether `vet_content` is among the tools the turn
was offered, whether a check already answers for it ([`vetting::auto`](tools/vet-content.md)), and
whether the run was started where a question reaches nobody.

**`vet_content` is named only where it is offered.** A turn offered `vet_content` is told to call it
for a reference the task needs read, and to say a file needs vouching for only where it was refused.
A turn not offered it, because a definition's `tools:` line or the command line left it out, is told
nothing about it. A delegate holds its parent's system message ([DELEGATE-35](delegation.md#DELEGATE-35)),
so it holds this text where its parent does, and a call it makes to `vet_content` is refused at dispatch.

**A run nobody answers is told what to write.** A one-shot run that is not reading lines
([ASK-7](tools/ask-user.md#ASK-7)) is told not to end its reply on a question, and to say in its
reply how the person can lift the quarantine on another run: `--trust-workspace` for the whole
directory and `--file` for one file. `--vet` is added only where `vet_content` is offered and no
check already answers for it. A run that can be answered gets none of this.

Only a one-shot run is told. The terminal session, the desktop and the editor protocol
([ACP-5](acp.md#ACP-5)) end a turn with a reply a person reads, and the person answers it with the
next prompt, so a planner ending its reply there is not a dead end. A scheduled firing and a trigger
firing run as `bravebot -p` with no `--input-format lines`, so they are one-shot runs and are told.

**The shared guidance does not say the quarantine cannot be lifted.** The text every turn and every
delegate is given about a quarantined file says that another read or a search will not show what is
in it, and that the person can vouch for a file or a directory. It does not say that asking will not
show it, because a person can answer, and it sends a planner to say a file needs vouching for only
where nothing offered to it can show the file.

`verified-by: bravebot_agent::turn::the_planner_is_told_how_to_read_a_reference_by_the_tools_it_is_offered_and_who_can_answer`
`verified-by: bravebot_agent::turn::a_delegate_is_not_told_to_call_vet_content_or_to_name_the_flags`
`verified-by: bravebot_cli::running::only_a_run_nobody_answers_is_told_to_say_how_to_lift_the_quarantine`

<a id="TURN-17"></a>
### TURN-17: the paragraph that tells a person-watched turn when to decide names the request itself as a thing read before asking

`FOR_A_PERSON` in [`prompts.rs`](../../crates/agent/src/turn/prompts.rs) tells a turn a person is
watching when to decide something itself and when to ask. Its "Decide what you can decide"
paragraph names the request itself as a thing the planner reads before asking, not only the
workspace, in two sentences that both hold regardless of which tools the turn is offered.

**Whether to act is not asked.** Whether to do what the person asked is not a question either: the
request already settled it, and the planner starts the work instead of asking for a go-ahead it
was already given.

**What the request already said is not asked again.** Anything the request already told the
planner is not asked again either: asking it back costs a round and reads as though the request
went unread. This sentence stands on its own ahead of the sentence on not asking what can be found
out by looking, which only a turn offered `ask_user` reads, so a turn without it still reads this
one.

Both sentences state in the "Decide what you can decide" paragraph what
[ASK-12](tools/ask-user.md#ASK-12) already states in the `ask_user` description, so a planner
reads it once while deciding whether a question exists at all and once more from the tool it
would call to put one. Neither names a tool, a mode or a classifier, so both are read unchanged by
every turn a person watches. A delegate's own system message is never built by `for_a_person`, so a
delegate that constructs one of its own does not add either sentence, but a delegate a
person-watched turn spawns starts from its parent's exact system message, including both
sentences where the parent has them, as the shared request prefix
[DELEGATE-35](delegation.md#DELEGATE-35) describes.

`verified-by: bravebot_agent::turn::the_planner_is_told_not_to_ask_what_the_request_already_answered`

<a id="TURN-18"></a>
### TURN-18: the planner is told to read a whole file only while it is short

The batching paragraph of the system prompt, in `PLANNING` and in the copy `planning` builds for a
turn offered `read_file`, says to read a file of up to 300 lines whole, and to read a longer file, or a
log still being written, by `offset` and `limit`. It does not tell the planner to read a whole file at
any size. A turn not offered `read_file` is given neither sentence
([TOOL-6](tools/tool-surface.md#TOOL-6)).

**Why.** A page of [READ-2](tools/read-file.md#READ-2) holds up to 100,000 characters, and a
conversation is sent whole with every request, so one page read when a range would answer is paid for
again on every later round of the turn. The limit is a sentence in the prompt and not a refusal, so a
planner may still read a long file whole where it needs all of it.

**Known costs.** 300 lines is chosen and not measured. The prompt gives no size, so the planner
learns a file's length only by reading it, searching it or listing it, and may still read a long file
whole when it has not looked first.

`verified-by: bravebot_agent::turn::prompts::the_planner_is_told_to_read_a_long_file_or_a_growing_log_by_range`

<a id="TURN-19"></a>
### TURN-19: a refusal the service reported in its reply is asked for again once before it ends a turn

When a request fails because the service, having answered it with a success status, reported in the
body of the reply that it refused the request (it was not valid, too large, or named something not
found, or the service declined to write the reply), the driver sends the same request again once.
The person is told nothing. An answered request in between starts the count again, so a long turn
can come back from more than one, and a second refusal with none answered between is the turn's
failure.

**Why asked again.** The refusal says nothing about whether a second request would be refused: it
is one code of a closed list in a stream the service had already accepted. A turn that has run for
hours should not end on the first one, since the same conversation can be answered on the next
request. The cost of a wrong guess is one more request, as for [TURN-6](#TURN-6).

**Not the one that filled the window.** A reply that filled the model's window part way through is
answered by a shorter conversation ([COMPACT-14](compaction.md#COMPACT-14)) and is not sent again
unchanged. A refusal that came as a status is a refusal of the body, or not, by its status
([COMPACT-14](compaction.md#COMPACT-14)), and a failure that a second request could get past is sent
again by the client ([BACKEND-37](backends.md#BACKEND-37)).

**Deciding on it reads nothing untrusted.** The failure is one of a closed set the client chose by
comparing the service's code with a list, so nothing the reply wrote reaches the decision.

`verified-by: bravebot_agent::turn::round_steps::a_refusal_reported_in_the_reply_is_asked_again_once_until_a_request_is_answered`
`verified-by: bravebot_agent::turn::a_refusal_reported_in_the_reply_is_asked_again_and_a_later_one_after_an_answer_is_too`
`verified-by: bravebot_agent::backend::a_refusal_reported_in_the_reply_is_told_by_its_kind_and_the_window_filling_is_not_asked_again`
