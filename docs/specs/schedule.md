---
id: SCHEDULE
title: Scheduled runs: pause, stop at a question, overlap, outcomes, quiet runs
status: normative
governs:
  - crates/schedule/src/allowance.rs
  - crates/schedule/src/firing.rs
  - crates/schedule/src/lib.rs
  - crates/schedule/src/schedule.rs
  - crates/schedule/src/words.rs
  - crates/tui/src/state/scheduling.rs
  - crates/ui-bridge/src/schedule_command.rs
  - crates/ui-bridge/src/schedules.rs
  - ui/src/shared/schedule.ts
  - ui/src/renderer/components/Schedules.tsx
  - ui/scripts/schedules.test.mjs
documented-by:
  - docs/website/docs/reference/cli.md
  - docs/website/docs/using/headless.md
---

## Scope

[CLI-42](cli.md#CLI-42) describes `bravebot schedule add|list|remove|run-now|history`: an entry, the
crontab line that starts it and the one-shot run that line starts. This spec covers what a stored
entry does when nobody is there: pausing it, what a firing does when the planner asks a question,
what happens when the previous firing has not ended, which expressions and flags an entry may
hold, and where the result of a run goes.

A session has `/schedule` ([SCHEDULE-8](#SCHEDULE-8)), which runs the same subcommands through the
same code for a line a person typed. A session's own repeating prompt is `/loop`
([LOOP-12](loop.md#LOOP-12)), which lasts as long as the session. A turn cannot write an entry:
only a typed line reaches the code that does ([CMD-1](commands.md#CMD-1)), and what an entry may do
is decided when it is written (see [cli.md](cli.md)).

## Clauses

<a id="SCHEDULE-1"></a>
### SCHEDULE-1: `pause` and `resume` mark an entry without touching its crontab line

`schedule pause <id>` marks the entry paused and `schedule resume <id>` takes the mark off. Both
leave the crontab line and the entry as they are. A firing of a paused entry started by `run-now`
exits with the status for a refusal, says that the entry is paused, runs nothing and records a
`skipped` outcome in the history ([SCHEDULE-10](#SCHEDULE-10)). `list` ends each row with `paused`,
`failing (<n> consecutive failures)` ([SCHEDULE-11](#SCHEDULE-11)) or `active`. Pausing an entry
that is paused, resuming one that is not, and an id that names no entry are refused with the status
for an argument. `remove` deletes the mark with the entry.

**Why.** A person who wants a job to stop for a while should not have to retype its prompt and mode
to bring it back, and editing the crontab is the one thing `schedule` otherwise keeps them from
doing by hand.

`verified-by: bravebot_cli::scheduled_runs::a_paused_entry_keeps_its_line_and_its_firing_is_skipped_until_it_is_resumed`
`verified-by: bravebot_schedule::firing::a_pause_mark_is_put_on_and_taken_off`
`verified-by: bravebot_schedule::firing::forgetting_an_entry_deletes_what_was_kept_beside_it`

<a id="SCHEDULE-2"></a>
### SCHEDULE-2: a run started for an entry stops at the first question it is asked

`run-now` starts the run with the entry's id in the environment variable `BRAVEBOT_SCHEDULE_ENTRY`.
A run that finds the variable naming a stored entry ends its turn at the first question the planner
asks, keeps that question, answers nothing and exits with the status for a refusal. A later question
in the same turn does not replace the first. A value that names no stored entry changes nothing.

The question is carried to a file beside the entry and written as the lines a terminal shows, each
cleaned of what a terminal would act on. Nothing in the driver reads those lines to decide
anything.

**Why.** Declining the question and carrying on would let the planner act on the lack of an answer.
A person reading the question later is told what the run needed.

`verified-by: bravebot_cli::main::a_scheduled_run_stops_at_the_first_question_and_keeps_it`
`verified-by: bravebot_cli::main::a_run_stopped_at_a_scheduled_question_ends_refused`
`verified-by: bravebot_schedule::firing::a_question_is_kept_replaced_read_cleaned_and_cleared`
`verified-by: bravebot_schedule::firing::an_entry_named_in_the_variable_must_be_stored`

<a id="SCHEDULE-3"></a>
### SCHEDULE-3: `pending` shows the kept question and `clear` deletes it without reading it

`schedule pending [<id>]` prints, for each entry that has one, the question its last firing stopped
at, and says so when none has. `schedule clear <id>` deletes the kept question and leaves the entry.
It takes no text and no answer: a person who wants the run to continue with an answer edits the
entry's prompt to hold it ([SCHEDULE-15](#SCHEDULE-15)).
A `run-now` of the entry that starts a run deletes a question an earlier firing kept; a firing that
starts none (a paused entry, one still running, a spent cap or an unusable ledger, [SCHEDULE-13](#SCHEDULE-13))
leaves it. An id that names no entry is
refused with the status for an argument.

`verified-by: bravebot_cli::scheduled_runs::a_stored_question_is_shown_by_pending_and_deleted_by_clear`
`verified-by: bravebot_cli::scheduled_runs::no_command_but_add_accepts_a_write_flag`

<a id="SCHEDULE-4"></a>
### SCHEDULE-4: a firing is skipped while the previous firing of the same entry still runs

`run-now` takes an exclusive lock on a file beside the entry before it starts the run, and holds it
until the run ends. A firing that cannot take the lock says that the previous one is still running,
starts nothing, records a `skipped` outcome in the history ([SCHEDULE-10](#SCHEDULE-10)) and exits
successfully. The lock belongs to the process, so a run that was killed leaves none behind. Another
entry is not held.

**Why.** A job that takes longer than its interval would otherwise pile up runs that write to the
same directory.

`verified-by: bravebot_cli::scheduled_runs::a_firing_is_skipped_while_the_previous_one_of_the_entry_still_runs`
`verified-by: bravebot_schedule::firing::a_second_hold_on_one_entry_is_refused_until_the_first_is_dropped`

<a id="SCHEDULE-5"></a>
### SCHEDULE-5: an expression is refused unless every number is inside its field's range

Each of the five fields takes `*`, a number or a range `a-b`, in a comma-separated list, each with
an optional `/step`. The minute is 0 to 59, the hour 0 to 23, the day of the month 1 to 31, the month
1 to 12 and the day of the week 0 to 7. A range runs upward, a step is a number greater than zero,
and a number is one to four digits. Anything else is refused with the status for an argument and
nothing is written.

**Why.** A value outside a range is one the scheduler rejects or reads its own way after the entry
was stored, and by then the person is not at the terminal.

`verified-by: bravebot_schedule::schedule::a_cron_field_outside_its_range_or_with_a_zero_step_is_refused`
`verified-by: bravebot_cli::scheduled_runs::a_cron_field_outside_its_range_writes_nothing`

<a id="SCHEDULE-6"></a>
### SCHEDULE-6: a stored run carries one of three modes and no other flag

The run an entry starts carries `--accept-edits`, `--dangerously-skip-permissions` or neither,
chosen on the `add` line. It never carries `--approve-input-lines`, `--auto` or the flag that also
switches off the sandbox, and `add` refuses them.

**Why.** An approval a program gives by sending a line is for a program that is there. A scheduled
run has none, so a stored entry that held the flag would approve whatever a later firing's input
said.

**Known cost: a layer that forbids the bypass mode after an entry was stored.** `add` refuses the
bypass flag where a `permissions.bypassUnreachable` layer is in force ([MODE-5](permission-modes.md#MODE-5)),
because `main` refuses the flag for every command before it dispatches. An entry stored earlier, or
edited by hand, still holds the mode. Its firing starts a run that carries the flag, and that run is
refused the same way with the status for an argument, which `history` shows. No separate check of
the entry is made at a firing.

`verified-by: bravebot_cli::scheduled_runs::a_layer_that_made_the_bypass_unreachable_refuses_it_at_add_and_at_a_firing`
`verified-by: bravebot_schedule::schedule::a_stored_run_carries_one_of_three_modes_and_never_an_approval_flag`
`verified-by: bravebot_schedule::schedule::a_typed_line_stores_no_approval_flag_whatever_mode_it_carries`
`verified-by: bravebot_cli::schedule::the_mode_is_read_only_unless_a_flag_was_typed`

<a id="SCHEDULE-7"></a>
### SCHEDULE-7: a run's result is handed to the program chosen at `add`, and to nothing else

`schedule add --deliver-to <path>` stores the absolute path of a program that exists and is a file,
with no control character in it, in the entry (`deliver=<path>`). Anything else is refused with the
status for an argument and nothing is written. `list` ends each row with `delivers to <path>` or
`delivers nowhere`, before `paused` or `active`. Only `add`, typed by a person at a terminal, sets
the destination: no run, result, pending question or later command changes it, and it is not one of
the words the job the scheduler holds is started with.

`run-now` records the run and drops the hold of SCHEDULE-4. Then, if the entry has a destination
and the run was not classified as `quiet` ([SCHEDULE-9](#SCHEDULE-9)), it starts that program once
with the run's standard output on its standard input. The bytes handed over are the `output.stdout`
the run produced, moved on and not read again. For entries without `--quiet`, the driver reads that
output once, for the session name `session_of` accepts, and whether to deliver depends on the entry
alone. For opt-in `--quiet` entries, [SCHEDULE-9](#SCHEDULE-9) restricts suppression strictly to a
status-0 run whose driver-computed top-level `"silent"` boolean is `true`. A run that failed, was
refused, or stopped at its first question (SCHEDULE-2) always hands over what it printed as any run
does. A run stopped at a question prints its `--json` result
line: `ok` false, status 4, a refusal at the `scheduled_question` gate, and the call to `ask_user`
without its text. That line is the whole of what the destination receives. The lines kept for
`pending` are not handed over, so the question and its choices do not reach the destination, and a
later firing does not hand over an earlier firing's question.

The destination is started with no argument, with the environment of the firing less this agent's
own credentials ([HOOK-4](hooks.md#HOOK-4) says the same of a hook) and the search path reduced.
It is a process group of its own, started in the person's home and not in the entry's directory,
with its standard output and error discarded. It is given 60 seconds. A program still running then
is stopped together with the programs it started, as a hook is ([HOOK-7](hooks.md#HOOK-7)). The
hold is dropped before the destination starts, so a destination
that is slow or never ends does not make the next firing look like one still running.

A destination that cannot be started, ends with a failure status or is stopped at its limit is
reported by one sentence on standard error that names the entry and the program path and carries
nothing the run or the program printed. It changes neither the line `run-now` prints, nor the
recorded run, nor the entry, nor the status `run-now` exits with. Delivery is not recorded in the
history. A paused entry (SCHEDULE-1) and a firing skipped as still running (SCHEDULE-4) start no
run and deliver nothing. A trigger firing ([triggers.md](triggers.md)) is not a scheduled run and
delivers nothing.

All three schedulers start `bravebot schedule run-now <id>`, so a cron, launchd or systemd firing
reaches the same path.

**Why.** Results were kept and listed and sent nowhere, so a person who wanted one had to go and
read it. The destination is a program the person named at `add`, so what receives the result is
decided by them and not by anything a run printed. The bytes are carried to it without being read,
so the result decides nothing. A run that failed still prints what it printed, and a person with a
notifier wants to know it failed.

**Release.** A run's text may hold content that was private in the run, and a program receives the
bytes outside the policy ([ROUTE-3](routing.md#ROUTE-3)). The release is the person's. They named
the program for this entry in words they typed at a terminal, as they name a hook
([HOOK-3](hooks.md#HOOK-3)) or a connector authority ([CONNECTOR-2](connectors.md#CONNECTOR-2)), and
no run supplies or changes it. [LABEL-6](labels.md#LABEL-6) lists the standard input of a program a
person endorsed among the places bytes may move to without being inspected. The destination is that
program: it is chosen by the person at `add`, takes no argument, and receives the standard output of a separate run of bravebot,
which the driver of `run-now` moves to its standard input without reading it.
[ROUTE-3](routing.md#ROUTE-3) speaks of content carrying a label inside a session. The captured
output carries none in the process that moves it, and the run that printed it already wrote it to
its own standard output, which the scheduler puts on the person's log or mail.
[ROUTE-5](routing.md#ROUTE-5) is about the endorsement of an effect the planner proposes, bound to
one value and used once. `run-now` and a firing are not tool calls of a planner, so the endorsement
here is the person's standing choice of program at `add`. Nothing the run printed reaches a routing
field.

**Not a hook, and not a question.** A hook is told the moment and nothing else
([HOOK-5](hooks.md#HOOK-5)) and decides nothing ([HOOK-6](hooks.md#HOOK-6)), so it cannot carry the
result. `prompt-shown` fires only for a question that reaches a person, and a scheduled run reaches
nobody ([PROMPT-9](prompting.md#PROMPT-9), [HOOK-2](hooks.md#HOOK-2)), so it does not fire for the
question a run stops at either.

**Known costs.** The result goes only to the program named at `add`, and changing it means removing
the entry and adding it again. Nothing carries a reply back to a run: no inbound path that answers
a question the run stopped at is provided. Whether a destination received the result is known only
from standard error, which the crontab line discards (`>/dev/null 2>&1`) and launchd and systemd
keep in their own logs. A destination is not confined: it runs with the person's own authority, as
a hook does. The program is checked when `add` stores it and started on every later delivery, so a
scheduled run in accept-edits or bypass mode can overwrite it, and the replacement is started with
the person's authority at the next delivery. This is accepted.

`verified-by: bravebot_schedule::schedule::the_bytes_a_run_printed_reach_the_destination_unmodified`
`verified-by: bravebot_schedule::schedule::hostile_text_changes_neither_what_is_run_nor_what_is_recorded`
`verified-by: bravebot_schedule::schedule::a_destination_that_fails_changes_nothing_but_the_notice`
`verified-by: bravebot_schedule::schedule::a_run_that_failed_hands_over_what_it_printed_as_any_run_does`
`verified-by: bravebot_schedule::schedule::the_hold_is_let_go_of_while_the_destination_runs`
`verified-by: bravebot_schedule::schedule::a_destination_that_never_ends_is_stopped_with_what_it_started`
`verified-by: bravebot_schedule::schedule::the_destination_starts_outside_the_entry_directory`
`verified-by: bravebot_schedule::schedule::nothing_a_run_printed_reaches_the_entry_or_its_destination`
`verified-by: bravebot_schedule::schedule::a_destination_must_be_an_absolute_path_to_a_file_that_exists`
`verified-by: bravebot_schedule::schedule::add_refuses_a_destination_that_is_not_usable_with_the_argument_status_before_storing`
`verified-by: bravebot_schedule::schedule::list_shows_the_destination_before_the_paused_or_active_word`
`verified-by: bravebot_cli::scheduled_runs::a_run_is_handed_to_the_destination_chosen_at_add_whichever_scheduler_started_it`
`verified-by: bravebot_cli::scheduled_runs::a_skipped_firing_delivers_nothing_and_a_failing_destination_changes_nothing`
`verified-by: bravebot_cli::scheduled_runs::an_earlier_question_is_not_delivered_again_by_the_next_firing`
`verified-by: bravebot_cli::scheduled_runs::a_run_stopped_at_a_question_delivers_its_stdout_and_not_the_kept_question`
`verified-by: bravebot_cli::scheduled_runs::the_destination_is_started_without_the_agents_own_credentials`
`verified-by: bravebot_cli::scheduled_runs::a_trigger_firing_delivers_nothing_to_a_schedule_entrys_destination`

<a id="SCHEDULE-8"></a>
### SCHEDULE-8: `/schedule` in a session runs the subcommands of `bravebot schedule` for a typed line

`/schedule list|add|edit|remove|pause|resume|pending|clear|history|run-now` typed into the terminal's or
the window's box is carried out by `bravebot_schedule::in_session`, the code `bravebot schedule`
uses, with the same arguments, the same checks and the same refusal sentences. A session also refuses
a new prompt for an entry that writes, and the window, which enters through `in_window`, refuses a
new expression too ([SCHEDULE-15](#SCHEDULE-15)). Only a line a person
typed ([CMD-1](commands.md#CMD-1)) reaches it. A reply that reads `/schedule add ...` is text, no
tool the planner is offered adds, removes or runs an entry, and `schedule.command`, the bridge method
the window sends, is denied to clients of the host.

`add` from a session stores read mode whatever mode the session is in, in the session's directory
unless `--dir` names another. A mode word on an `add` line is refused with the sentence that sends
the person to the command line, where the flags are typed ([SCHEDULE-6](#SCHEDULE-6)). The
environment variable of [SCHEDULE-2](#SCHEDULE-2) is set on the run `run-now` starts and not in the
session.

`run-now` is a background job. The session answers at once that it is running and draws the
`schedule_ran` line when the run ends. The run's result goes to the entry's destination
([SCHEDULE-7](#SCHEDULE-7)) and to nothing in the session. The lines a command answers are drawn in
the transcript as notes with control characters pictured. They are not drawn behind the quarantine
margin: a stored question, a history line or a run's result is shown only to the person who typed
the command, who asked to see it, and is never in the conversation the planner reads, so it
releases nothing and carries nothing to a decision. While a turn runs, `list`, `pending`,
`history` and the bare word are carried out as typed and every other form waits
([CMD-8](commands.md#CMD-8)). A line with an unclosed quote is refused and nothing is run.

The box completes the subcommand word: Tab after `/schedule ` finishes a started word, or carries
it as far as the words that fit it agree ([CMD-22](commands.md#CMD-22)). The words are the ones the
command line takes and come from `bravebot_schedule::words::SUBCOMMANDS`. Only those words are
completed. Nothing is read to complete one, so an entry's id or an expression is not completed.
The hold of [SCHEDULE-4](#SCHEDULE-4) that a `run-now` takes is let go when the run is recorded,
whether the session still receives the reply or has ended.

**Why.** A person in a session should not have to leave it to manage what runs while nobody is
there, and two clients that cut a line differently would disagree about what is refused. The result
of a run, the kept question and a destination's name are text a program chose, so they are shown and
never read by the driver.

**Known cost.** `add` in a session cannot store a run that writes. That needs the command line.

`verified-by: bravebot_schedule::schedule::a_session_adds_in_read_mode_in_its_own_directory`
`verified-by: bravebot_schedule::schedule::a_mode_word_in_a_session_add_is_refused_with_the_command_line_sentence`
`verified-by: bravebot_schedule::schedule::a_session_refuses_a_line_in_the_words_the_command_line_does`
`verified-by: bravebot_cli::scheduled_runs::a_session_is_refused_in_the_words_the_command_line_prints`
`verified-by: bravebot_schedule::schedule::the_firing_variable_is_set_on_the_child_only`
`verified-by: bravebot_schedule::schedule::no_tool_the_planner_is_offered_writes_a_schedule_entry`
`verified-by: bravebot_schedule::words::a_quoted_cron_expression_and_prompt_are_one_word_each`
`verified-by: bravebot_schedule::words::an_unclosed_quote_is_not_guessed_at`
`verified-by: bravebot_schedule::words::only_the_three_readers_and_the_bare_word_are_carried_out_while_a_turn_runs`
`verified-by: bravebot_tui::app::tests::commands_mid_turn::every_schedule_subcommand_reaches_the_shared_function_as_words_and_answers_in_a_note`
`verified-by: bravebot_tui::app::tests::loops_and_goals::a_refusal_from_the_shared_function_is_drawn_as_a_refusal_in_its_own_words`
`verified-by: bravebot_tui::app::tests::loops_and_goals::a_session_draws_the_sentence_the_command_line_prints_for_the_same_words`
`verified-by: bravebot_tui::app::tests::loops_and_goals::a_session_in_accept_edits_or_bypass_stores_read_and_refuses_a_mode_word`
`verified-by: bravebot_tui::app::tests::loops_and_goals::a_control_character_in_a_reply_is_pictured_in_the_note`
`verified-by: bravebot_tui::app::tests::loops_and_goals::a_reply_that_reads_schedule_add_is_text_and_reaches_nothing`
`verified-by: bravebot_tui::app::tests::loops_and_goals::run_now_answers_when_the_run_ends_and_not_before`
`verified-by: bravebot_schedule::schedule::a_run_now_from_a_session_lets_go_of_the_hold_when_it_ends_and_when_nobody_listens`
`verified-by: bravebot_tui::command_table::tab_completes_the_schedule_subcommands`
`verified-by: bravebot_schedule::words::every_reader_is_offered_for_completion_once`
`verified-by: bravebot_tui::app::tests::loops_and_goals::a_run_now_that_never_answers_is_forgotten`
`verified-by: bravebot_tui::app::tests::loops_and_goals::an_unclosed_quote_is_refused_before_anything_is_run`
`verified-by: bravebot_tui::app::tests::commands_behind_a_waiting_line::mid_turn_schedule_reads_are_answered_and_every_other_form_waits`
`verified-by: bravebot_ui_bridge::allowlist::schedule_command_is_denied_to_a_client_of_the_host`
`verified-by: bravebot_ui_bridge::schedule_command::control_characters_in_a_reply_are_pictured`
`verified-by: bravebot_ui_bridge::schedule_command::a_reply_is_shown_as_its_lines_then_its_sentence_then_its_notice`
`verified-by: bravebot_ui_bridge::schedule_command::the_outcome_marks_a_refusal_and_its_sentence_is_shown`
`verified-by: bravebot_ui_bridge::schedule_command::while_a_turn_runs_only_the_reads_are_carried_out`
`verified-by: bravebot_ui_bridge::schedule_command::an_unclosed_quote_reaches_nothing`
`verified-by: bravebot_ui_bridge::schedule_command::run_now_answers_at_once_and_reports_its_line_as_an_event`
`verified-by: by-construction (the desktop renderer is not a crate this workspace compiles, so ui/scripts/schedule-command.test.mjs holds that only the command word, alone or with an argument, is the command, that a result arriving later is drawn as a row with its lines kept, that a refused answer is marked, that the row is plain text that is not sent to the model, and that the composer asks only from text a person typed; make check-ui runs it)`

<a id="SCHEDULE-15"></a>
### SCHEDULE-15: `edit` replaces an entry's expression or prompt and keeps everything else

`schedule edit <id> [--cron "<five fields>"] [--prompt "<text>"] [--revision <n>]` names at least one
of `--cron` and `--prompt`, checked as `add` checks them. A repeated or unknown flag, a missing value,
an id that names no entry and a line with no person behind it (for the command line, no terminal on
standard input and standard error) are refused with the status for an argument, and nothing is
written.

The edit writes the entry's file, its prompt where one is named, and its scheduler's job where an
expression is named. The id, directory, mode, scheduler, destination, quiet setting, cap, zone,
pause mark, kept question, history and ledger stay as they are.

An entry is at revision 1 until it is edited, and each edit adds one. `list` shows a revision above
1. With `--revision`, an entry at any other revision is left as it is. Without it, the edit is made
whatever the revision. `edit` and `remove` take one lock, so two edits are not made from one reading
and an edit does not write a removed entry back.

The new job is installed over the old one, because each scheduler names a job by the entry's id: the
crontab line is rewritten, the launchd job unloaded and loaded again, and the systemd units written
and the timer restarted. Where the scheduler does not take it, the old job, the entry and the prompt
are put back and the status is a failure. Where the old job cannot be put back either, the sentence
says so. Unloading a launchd job stops the run it started, so the expression of a launchd entry that
is running is not changed.

A session's `/schedule edit` changes the expression of any entry and the prompt of an entry that only
reads. The prompt of an entry that writes is changed on the command line, since what it may do was
decided where the flags are typed ([SCHEDULE-8](#SCHEDULE-8)). The window's `/schedule edit` changes
no expression: a scheduler job names the program that wrote it, and the window's process does not
serve `run-now`, so the entry would stop firing.

**Why.** Removing an entry and adding it again gives it a new id and leaves its history, kept
question and pause behind.

**Known costs.** A session cannot change the prompt of an entry that writes, and the window cannot
change an expression. An edit that is killed between writing the entry and installing the job leaves
the old job with the new entry, and the same edit run again installs it, without `--revision` or
with the revision `list` now shows.

`verified-by: bravebot_cli::scheduled_runs::an_edit_replaces_only_what_it_names_under_every_scheduler`
`verified-by: bravebot_cli::scheduled_runs::a_refused_edit_changes_nothing`
`verified-by: bravebot_cli::scheduled_runs::an_edit_the_scheduler_refuses_leaves_the_old_registration_and_entry`
`verified-by: bravebot_cli::scheduled_runs::an_edit_that_cannot_restore_the_job_says_so_and_keeps_the_entry`
`verified-by: bravebot_cli::scheduled_runs::the_expression_of_a_running_launchd_entry_is_not_replaced`
`verified-by: bravebot_cli::scheduled_runs::an_edit_from_the_command_line_changes_the_prompt_of_an_entry_that_may_write`
`verified-by: bravebot_cli::scheduled_runs::a_session_edits_the_expression_of_any_entry_and_the_prompt_only_of_one_that_reads`
`verified-by: bravebot_cli::scheduled_runs::an_edit_and_a_remove_wait_for_a_change_under_way`
`verified-by: bravebot_cli::scheduled_runs::the_window_changes_no_expression`
`verified-by: bravebot_ui_bridge::schedule_window_edit::a_new_expression_typed_in_the_window_is_refused`
`verified-by: bravebot_schedule::schedule::a_session_does_not_change_the_prompt_of_an_entry_that_may_write`
`verified-by: bravebot_schedule::schedule::an_edit_with_no_person_behind_it_is_refused`
`verified-by: bravebot_schedule::schedule::an_entry_without_a_revision_line_is_at_the_first`

<a id="SCHEDULE-9"></a>
### SCHEDULE-9: `--quiet` suppresses delivery only when a trusted run exits 0 with `[SILENT]`

`schedule add --quiet` stores `quiet=true` in the entry. Entries without a `quiet=` key read as
`false` and deliver under [SCHEDULE-7](#SCHEDULE-7). A repeated `--quiet` flag is refused, and a
stored `quiet=` value other than `true` or `false` makes the entry unreadable. `schedule list`
marks a `--quiet` entry's row as `quiet` before its destination. When a `--quiet`
entry fires, its one-shot `-p` prompt tells the planner to reply with `[SILENT]` if nothing is worth
reporting, and `run-now` sets `BRAVEBOT_SCHEDULE_QUIET=1` alongside `BRAVEBOT_SCHEDULE_ENTRY` on the
child's environment (not as a command-line flag, keeping [SCHEDULE-6](#SCHEDULE-6)); non-quiet
entries strip `BRAVEBOT_SCHEDULE_QUIET`.

Inside `bravebot-agent`, only when `Task::check_quiet_marker` is enabled for a `--quiet` scheduled
firing, `is_silent_answer` checks whether `Outcome::answer` is trusted while the policy is still
open and reads only a trusted answer through `Policy::read_trusted_content` to test whether its
trimmed text is `[SILENT]`. Ordinary turns and non-quiet runs never call that gate and emit no
`quiet-marker` audit event. The one-shot `--json` result carries that driver-computed boolean as a
top-level `"silent"` field ([CLI-12](cli.md#CLI-12)), set to `true` only when the run ended cleanly
with `outcome.silent`. At firing completion, `run-now` classifies the run as `quiet` and skips
invoking the delivery program only when all three conditions hold: the entry has `quiet=true`, the
one-shot run exited 0, and stdout is a single JSON object whose top-level `"silent"` field is `true`
(outside JSON strings, with no nested match or duplicate `"silent"` key). `bravebot-schedule` never
decodes `reply`. An untrusted answer, a missing or malformed `"silent"` field, failures, refusals,
non-quiet entries and replies containing any other text are never suppressed and deliver as usual.

**Why.** Periodic checks often find nothing to report, and suppressing empty notifications keeps
delivery channels useful. Computing `"silent"` inside the driver through
`Policy::read_trusted_content` on trusted answers only prevents untrusted content from silencing an
alert and keeps `bravebot-schedule` from decoding model output.

`verified-by: bravebot_schedule::schedule::quiet_is_an_opt_in_add_word_stored_under_its_own_key`
`verified-by: bravebot_schedule::schedule::only_a_trusted_silent_reply_on_a_quiet_entry_suppresses_delivery`
`verified-by: bravebot_cli::json::silent_is_written_as_a_boolean_field`
`verified-by: bravebot_cli::running::a_manifest_answer_from_an_unvouched_file_is_never_marked_silent`
`verified-by: bravebot_cli::scheduled_runs::a_quiet_entry_suppresses_delivery_only_for_a_trusted_silent_reply`
`verified-by: bravebot_cli::scheduled_runs::a_quiet_entry_reading_an_unvouched_file_still_delivers_and_records_reported`

<a id="SCHEDULE-10"></a>
### SCHEDULE-10: each entry keeps a bounded history of its newest 20 classified outcomes

Every firing of an entry is classified from driver-owned status and state as one of five outcomes:
`reported` (exited 0 and not suppressed), `quiet` (suppressed under [SCHEDULE-9](#SCHEDULE-9)),
`failed` (exited with a non-zero status other than 4, or failed before obtaining an exit status,
recorded with status `-1`), `refused` (exited 4, including stopping at a pending question) or
`skipped` (did not start because the entry was paused or the previous firing held the overlap lock,
recorded with status `-`). Each five-field record stores the timestamp, exit status or `-`, session
name or `-`, outcome kind and duration in milliseconds.

History writes are serialised by an exclusive per-entry lock (`{id}.history.lock`) so concurrent
firings and skips cannot drop records (a concurrent append from an older version that does not take
this lock can be lost if it races with a rewrite). Each entry keeps at most the newest 20
non-skipped outcome records; consecutive `skipped` records coalesce into the latest skip, and
`skipped` records are bounded to at most 20 (dropping the oldest skips first, preserving the latest
skip) so they never evict non-skipped outcomes from the 20-record bound. Lines whose outcome
word this version does not recognise are preserved verbatim across rewrites, capped so total lines
never exceed 40 (dropping the oldest unrecognised lines without evicting known non-skipped
outcomes). If `{id}.history` cannot be read for a reason other than not existing (such as invalid
UTF-8), `record` leaves the existing file intact rather than overwriting it. Three-field lines
(`<when> <status> <session>`) remain readable, inferring `reported` for status 0, `refused` for
status 4, `failed` for any other status, and a duration of 0. `schedule history` prints each record
newest first with its outcome, status, duration, session and tokens.

**Why.** Bounding non-skipped history per entry keeps state files small and makes recent run health
immediate in both the terminal and the desktop window without letting repeated skips erase earlier
failures or deleting records written by other versions.

`verified-by: bravebot_schedule::schedule::outcome_history_is_bounded_to_twenty_runs_and_reads_legacy_lines`
`verified-by: bravebot_schedule::schedule::skips_do_not_evict_failure_streak_and_unknown_history_lines_survive`
`verified-by: bravebot_schedule::schedule::record_leaves_non_utf8_history_file_intact`
`verified-by: bravebot_schedule::schedule::concurrent_history_writes_keep_every_record`
`verified-by: bravebot_schedule::schedule::a_history_line_reads_back_and_a_bad_session_word_is_dropped`
`verified-by: bravebot_schedule::schedule::run_now_beside_a_running_firing_is_skipped_and_succeeds`

<a id="SCHEDULE-11"></a>
### SCHEDULE-11: three consecutive non-skipped failures escalate an entry to `failing` until a success clears it

An entry's health is derived strictly from its driver-owned outcome history, inspecting no prompt or
run content. Counting backward from the newest record, `skipped` runs are ignored, `failed` and
`refused` runs increment the consecutive failure streak, and the first `reported` or `quiet` run
ends the streak. When the streak reaches 3 or more, the entry's health is `failing`; otherwise it is
`healthy`.

Active entries in `failing` standing end their `schedule list` row with
`failing (<n> consecutive failures)` instead of `active`, while paused entries keep ending with
`paused`. A subsequent `reported` or `quiet` run clears the failing standing immediately.

**Why.** Unattended schedules fail silently when nobody checks `history`. Escalating after three
consecutive failures surfaces broken jobs in `list` and in the desktop window without escalating on
a single transient error or overlap skip.

`verified-by: bravebot_schedule::schedule::three_consecutive_non_skipped_failures_escalate_and_a_success_clears_it`
`verified-by: bravebot_cli::scheduled_runs::three_consecutive_failures_mark_a_schedule_failing_until_a_success_clears_it`

<a id="SCHEDULE-12"></a>
### SCHEDULE-12: the desktop Schedules page manages entries through structured bridge methods denied to host clients

The bridge exposes `schedule.list`, `schedule.pause`, `schedule.resume`, `schedule.clear` and
`schedule.run`, backed directly by the shared `bravebot-schedule` crate so the desktop window shares
one source of truth for entries, outcomes, 3-strikes health and actions. Free-text fields returned
by the bridge (`directory`, `destination`, `prompt`, `pending` lines, the state directory path and
`schedule.finished` summary lines) have their control characters pictured and each character that
draws as nothing (a zero-width character, a bidirectional control, a tag character) written out as
`‹U+XXXX›`, the treatment `bravebot_agent::confirm::printable_spelled` gives every other desktop
bridge string ([layering.md](layering.md)), while `id`, `cron`, `scheduler`, `mode` and `session` are
validated against their fixed formats. `schedule.run` uses the
same `run-now` path as the command line on a background thread and emits a global
`schedule.finished` event when it ends. All `schedule.*` methods are denied to clients of the local
host.

The desktop Settings window provides a Schedules page showing each entry's id, cron expression,
standing (`active`, `paused`, or `failing` with failure streak), quiet badge, pending question with
a Clear action, recent outcome pills, and Pause/Resume and Run now actions. Every field from the
bridge renders as plain text.

**Why.** Inspecting recurring runs, clearing pending questions and spotting failing schedules
directly in the desktop window lets a person manage scheduled runs without switching to a terminal,
while keeping all storage, classification and access control inside the shared Rust crate.

`verified-by: bravebot_schedule::schedule::list_entries_returns_structured_entries_with_health_and_recent_outcomes`
`verified-by: bravebot_ui_bridge::schedules::listed_entry_pictures_text_and_carries_health_pending_and_outcomes`
`verified-by: bravebot_ui_bridge::schedules::listed_entry_writes_out_characters_that_draw_as_nothing`
`verified-by: bravebot_ui_bridge::schedules::listed_entry_pictures_control_characters_in_the_fields_that_can_carry_them`
`verified-by: bravebot_ui_bridge::schedules::reply_outcomes_map_to_expected_error_codes`
`verified-by: bravebot_ui_bridge::schedules::run_on_paused_entry_emits_refused_event_and_unknown_id_returns_bad_request`
`verified-by: bravebot_ui_bridge::host_allowlist::every_schedule_method_is_denied_to_a_client_of_the_host`
`verified-by: by-construction (the desktop renderer is not a crate this workspace compiles, so ui/scripts/schedules.test.mjs holds that schedule.list and schedule.finished payloads are strictly validated, that ScheduleRow renders active, paused, failing 3-strikes, quiet, pending with Clear, all five outcome pills in sentence case with accessible details as escaped plain text, and the bridge's ‹U+XXXX› marking verbatim in the prompt, directory, destination and pending cells, that SettingsView mounts Schedules, and that the main process ALLOWED set permits and sanitises all five schedule.* methods; make check-ui runs it)`

<a id="SCHEDULE-13"></a>
### SCHEDULE-13: an entry may be capped at an amount for each calendar period, and a firing with nothing left is skipped

`schedule add` takes `--cap <limit>`, `--per day|week|month|year` and optionally `--zone <name>`.
`<limit>` is a count of tokens (`5000`, `500k`) or of credits (`"40 credits"`, one argument with
the space), as the `limit` setting takes ([TURN-8](turns.md#TURN-8)), and is above zero. `--zone` is
a name in the time zone database
the program carries, and is `UTC` where it is not given. `--cap` and `--per` are given together or
not at all, and `--zone` only with them. A period that is not one of the four, a zone the database
does not have, a repeated flag and a cap that is not a count are refused with the status for an
argument and nothing is written. An entry given none of the three is written as it was and has no
cap. Only `add` sets a cap ([CLI-42](cli.md#CLI-42)), and no run, result or later command changes
one. `list` ends the row of a capped entry with the limit, the period, the zone and what is left of
the period, as `<limit> per <period> in <zone>, <n> left`.

A period begins at midnight in the zone, on the day itself, on the Monday of its week, on the first
of its month or on the first of January. The date is the one the zone's own clock shows, so a day
that is 23 or 25 hours long where the clocks change, and a 29th of February, begin and end where the
zone's rules put them. What the entry has spent is kept in a ledger beside the entry: the date its
period began on, what finished runs spent, and what a run that has begun may spend. A period that
differs from the one the ledger holds starts again from nothing.

`run-now` reserves all that is left of the period, with the entry's lock held
([SCHEDULE-4](#SCHEDULE-4)), starts the run with that as its allowance ([SCHEDULE-14](#SCHEDULE-14))
and settles the reservation when the run ends, with the count the run wrote down. A run that wrote
none, or a file that holds anything but whole digits, settles as the whole reservation. A run that
could not be started spent nothing and settles as zero. A reservation still in the ledger when the
next firing reserves belongs to a run that was killed, and counts as
spent in full. A firing that finds nothing left starts no run, says that the entry has spent its
cap, records a `skipped` outcome ([SCHEDULE-10](#SCHEDULE-10)) and exits successfully. A ledger that
cannot be read, or that this program did not write, is recorded as a failed firing and nothing is
started, so no firing runs without a ceiling. Sums saturate and do not wrap. A paused entry and a
firing skipped as still running are skipped before a reservation is made and cost nothing. A
firing that starts no run leaves the question an earlier firing kept ([SCHEDULE-3](#SCHEDULE-3)).

Every figure is the person's (the cap, the period, the zone), the host's clock, or a count the
backends reported that the run wrote as a number. Nothing a run printed, no reply and no text a
planner wrote reaches the ledger, a period or a limit, and the driver branches on none of it
([LABEL-5](labels.md#LABEL-5)).

**Why.** A recurring run spends with nobody there to stop it, and a person who set one to run every
hour has no ceiling on a month. The ceiling is one the person typed, held by the driver and
settled from counts.

**Known costs.** One run is given everything that is left, so a firing that starts while another
runs is skipped by the lock and not by the cap. A run is stopped before the request that would pass
its allowance ([TURN-14](turns.md#TURN-14)), so the last request may carry it past. A run killed
before it settled is charged as the whole reservation, which uses up the rest of the period. A cap
in credits counts only requests that ask for the premium key ([PREM-12](premium-credentials.md#PREM-12)).
A run is charged to the period it began in. A cap is not changed on an entry that exists: the entry
is removed and added again, which starts a new ledger.

`verified-by: bravebot_schedule::allowance::a_day_begins_at_midnight_in_the_zone_the_person_named`
`verified-by: bravebot_schedule::allowance::a_week_begins_on_monday`
`verified-by: bravebot_schedule::allowance::a_month_and_a_year_begin_on_the_first_across_leap_days`
`verified-by: bravebot_schedule::allowance::a_day_boundary_follows_the_daylight_saving_change_of_the_zone`
`verified-by: bravebot_schedule::allowance::a_zone_name_is_checked_against_the_database`
`verified-by: bravebot_schedule::allowance::a_stored_limit_reads_back_what_the_entry_wrote`
`verified-by: bravebot_schedule::allowance::the_allowance_renews_at_the_boundary_and_not_before`
`verified-by: bravebot_schedule::allowance::a_run_is_given_what_is_left_and_settles_what_it_used`
`verified-by: bravebot_schedule::allowance::a_second_reservation_cannot_have_what_the_first_holds`
`verified-by: bravebot_schedule::allowance::a_run_that_wrote_no_count_is_settled_as_its_whole_reservation`
`verified-by: bravebot_schedule::allowance::a_ledger_this_program_did_not_write_is_not_read_as_empty`
`verified-by: bravebot_schedule::allowance::the_sums_saturate_instead_of_wrapping`
`verified-by: bravebot_cli::scheduled_runs::a_cap_is_stored_listed_and_refused_when_it_is_not_whole`
`verified-by: bravebot_cli::scheduled_runs::firings_share_one_allowance_and_the_one_that_finds_nothing_left_is_skipped`
`verified-by: bravebot_cli::scheduled_runs::the_allowance_renews_when_the_ledger_is_of_an_earlier_window`
`verified-by: bravebot_cli::scheduled_runs::a_reservation_left_by_a_killed_run_is_counted_as_spent`
`verified-by: bravebot_cli::scheduled_runs::an_entry_with_no_cap_runs_without_a_ledger_whatever_the_environment_says`
`verified-by: bravebot_cli::scheduled_runs::a_firing_that_fails_still_settles_what_the_run_wrote`
`verified-by: bravebot_cli::scheduled_runs::a_cap_in_credits_settles_credits_and_skips_a_firing_past_it`
`verified-by: bravebot_cli::scheduled_runs::a_firing_skipped_for_its_cap_delivers_nothing_and_says_the_entry_has_spent_its_cap`
`verified-by: bravebot_cli::scheduled_runs::a_firing_skipped_for_its_cap_keeps_the_question_an_earlier_firing_stopped_at`
`verified-by: bravebot_cli::scheduled_runs::a_firing_whose_ledger_cannot_be_read_fails_to_start_and_runs_nothing`
`verified-by: bravebot_cli::scheduled_runs::a_firing_of_a_capped_entry_is_stopped_at_its_allowance_on_status_eight`
`verified-by: bravebot_schedule::schedule::a_firing_that_cannot_start_its_run_leaves_the_question_an_earlier_firing_kept`

<a id="SCHEDULE-14"></a>
### SCHEDULE-14: a firing of a capped entry runs under the allowance it was given and writes its counts as numbers

For an entry with a cap, `run-now` sets two variables on the child's environment, beside
`BRAVEBOT_SCHEDULE_ENTRY` and not as command-line flags ([SCHEDULE-6](#SCHEDULE-6)):
`BRAVEBOT_SCHEDULE_ALLOWANCE`, the unit word, a space and the figure reserved
([SCHEDULE-13](#SCHEDULE-13)), such as `tokens 4200`, and `BRAVEBOT_SCHEDULE_USAGE`, the path of a
file beside the entry. For an entry with no cap it removes both from the child's environment, so a
value in the environment of whatever started `run-now` holds no firing to an allowance and no file
is written.

A run that is a firing of a stored entry ([SCHEDULE-2](#SCHEDULE-2)) and finds the allowance variable
reads it as a unit and a whole figure above zero. A value that is anything else is no allowance. A
figure in tokens lowers the run's limit in tokens ([TURN-14](turns.md#TURN-14)) to the allowance, or
leaves a lower `--max-tokens` as it is. A figure in credits is the session's limit in credits
([TURN-8](turns.md#TURN-8)), which a run with nobody to ask stops at. The run ends where
[CLI-38](cli.md#CLI-38) says a run that reached a limit ends.

When the run's turn ends, whatever it ended on, the run writes the tokens the backends reported and
the credits it spent to the file the second variable names, as `tokens=<n>` and `credits=<n>` on two
lines and nothing else. A run refused before its turn starts writes none. `run-now` reads the figure
of the cap's unit from that file, only as whole digits, settles the ledger with it and deletes the
file. The reply a run printed, its status and its session
are not read for a figure. A file that is absent, unreadable or not whole digits is no count, and the
whole reservation is charged. A firing whose run could not be started is charged nothing.

**Why.** The run is the only place that knows what it spent, and its standard output is untrusted
text handed to a destination ([SCHEDULE-7](#SCHEDULE-7)). A file of two numbers carries the count
without the driver reading anything a planner wrote.

**Known costs.** A run that is killed writes no counts and is charged the whole reservation. A
`--max-tokens` is not stored on an entry, since a stored run carries no other flag
([SCHEDULE-6](#SCHEDULE-6)), so the allowance is the only limit in tokens of a capped firing. A
backend that reports no usage never reaches an allowance in tokens ([TURN-14](turns.md#TURN-14)),
and such a run is charged what it wrote, which is zero.

`verified-by: bravebot_schedule::allowance::the_allowance_variable_is_a_unit_word_and_a_whole_figure_or_nothing`
`verified-by: bravebot_schedule::allowance::a_count_is_read_only_as_whole_digits_in_the_unit_asked_for`
`verified-by: bravebot_schedule::schedule::a_capped_child_is_given_its_allowance_and_an_uncapped_one_has_none_inherited`
`verified-by: bravebot_schedule::schedule::a_partial_or_malformed_stored_cap_makes_the_entry_unreadable`
`verified-by: bravebot_cli::schedule::the_allowance_a_firing_was_given_lowers_what_the_run_may_spend_and_never_raises_it`
`verified-by: bravebot_cli::scheduled_runs::firings_share_one_allowance_and_the_one_that_finds_nothing_left_is_skipped`
`verified-by: bravebot_cli::scheduled_runs::an_entry_with_no_cap_runs_without_a_ledger_whatever_the_environment_says`
