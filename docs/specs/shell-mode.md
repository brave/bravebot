---
id: SHELL
title: Shell mode
status: normative
governs:
  - crates/agent/src/shell.rs
  - crates/tui/src/app.rs
  - crates/tui/src/app/actions.rs
  - crates/tui/src/app/keys.rs
  - crates/tui/src/render/transcript.rs
  - crates/tui/src/state.rs
  - crates/tui/src/state/attachments.rs
  - crates/tui/src/state/queue.rs
guards:
  - symbol: Policy::label_user_command_output
documented-by: docs/website/docs/using/shell-mode.md
---

## Scope

The `!` prompt: a line the user typed, run through a real shell. It is not a tool and the planner
cannot reach it. The planner's own path for running a program is
[tools/run.md](tools/run.md), and is a different thing entirely.

## Why this is not a hole in the shell exclusion

Read the exclusion precisely. It is not "shell strings are dangerous bytes". It is that a person
cannot endorse a routing field a shell string does not have, and the reason one must be endorsed
is that the string came from the **planner**, which an attacker may have steered. Provenance is
what the rule is about, so a line the user typed is outside it.

## Clauses

<a id="SHELL-1"></a>
### SHELL-1: `!` on an empty prompt runs the line through `$SHELL -c`

Globs, `$VAR`, redirection, `&&` and `$(...)` all work as they do in the user's terminal. The
marker is a mode rather than a character: the prompt changes colour, backspace or escape leaves,
and the mode lasts one command. `$SHELL` falls back to `/bin/sh`, started as that absolute path,
when it is unset or blank. An empty line is not run.

The shell is started as every program bravebot starts unconfined is ([SANDBOX-30](sandboxing.md#SANDBOX-30)).
A `$SHELL` with a path separator in it, absolute or relative to the directory the line runs in, is the
person's own path and is started as given, with no lookup. A bare `$SHELL`, such as `bash`, is looked
up first, in the absolute entries of `PATH` that lie outside every directory a confined stage may
write, so a `bash` a stage wrote into a writable `PATH` directory is not the shell that runs. Where
the lookup finds nothing, the line is not run and the person is told `'bash' could not be started:
entity not found`. It is not run by `/bin/sh` instead, because the person named that shell and
another one reads the line under other syntax. The line itself is unchanged: it runs as `$SHELL -c
<line>` with the whole environment and `PATH`, and the shell looks up the names inside it on the
person's `PATH`.

`verified-by: bravebot_agent::shell::a_glob_is_expanded_by_the_shell`
`verified-by: bravebot_agent::shell::a_variable_is_expanded_by_the_shell`
`verified-by: bravebot_agent::shell::a_redirection_writes_the_file`
`verified-by: bravebot_agent::shell::stages_are_piped_together`
`verified-by: bravebot_agent::shell::commands_joined_with_and_both_run`
`verified-by: bravebot_agent::shell::the_shell_falls_back_to_a_posix_one_when_the_variable_is_unset`
`verified-by: bravebot_agent::shell::an_empty_line_is_not_run`
`verified-by: bravebot_agent::shell_path::a_bare_shell_is_never_the_file_found_only_where_a_stage_may_write`
`verified-by: bravebot_agent::shell_path::a_bare_shell_found_only_where_a_stage_may_write_is_not_started`
`verified-by: bravebot_agent::shell_path::a_shell_given_as_an_absolute_path_starts_as_given`
`verified-by: bravebot_agent::shell_path::a_shell_given_as_a_relative_path_starts_as_given`
`verified-by: bravebot_agent::shell_path::a_blank_shell_runs_the_system_shell_and_not_a_planted_sh`
`verified-by: bravebot_tui::shell_mode::the_prompt_marker_changes_in_shell_mode`
`verified-by: bravebot_tui::shell_mode::the_hint_names_the_shell_while_in_shell_mode`

<a id="SHELL-2"></a>
### SHELL-2: nothing asks

The approval prompt exists so a person endorses argv the **planner** proposed. Here the person is
the one it would have asked, so confirming their own keystroke would be theatre. `! rm -rf build`
simply runs.

`verified-by: bravebot_agent::shell::the_command_is_recorded_as_something_the_user_did`
`verified-by: bravebot_agent::shell::a_command_line_is_run_and_recorded_without_any_way_to_ask`

<a id="SHELL-3"></a>
### SHELL-3: the output is `(T,priv)` and reaches the planner in full, unless the line was typed `!!`

Not as a reference. This is the difference from a program the planner ran itself: after
`! cargo test` the user can say "fix the first failure" and the planner has already read the
errors. Output from a failing command reaches it too, since that is where the explanation is. A
cancelled command records nothing. What the screen shows when a command ends with a result is that
released text, and what it shows while the command runs, and of one that was stopped, is
[SHELL-7](#SHELL-7).

The command ends when the shell that ran it exits, not when every process it printed into does. A
line that backgrounds a process with `&`, such as `sleep 10 &`, returns control to the shell at
once, and the shell itself exits as soon as the line after it does; the backgrounded process is
left running, unstopped and unwaited for. Each of its pipes is then read for
[`DRAIN_GRACE`](../../crates/agent/src/shell.rs), a short, fixed span, and what had arrived by
then is what reaches the planner, with no mark that anything is missing: the grace period running
out is the expected way such a pipe ends, not a failure.

A read on a pipe can instead fail outright, which is different: the system call itself returns an
error rather than reaching the end of the pipe (`Ok(0)`). What had been read before that failure
still reaches the planner, but marked incomplete (`Ran::stdout_incomplete`,
`Ran::stderr_incomplete`), and the sentence put in the conversation and shown on the screen says so
for whichever stream it happened on. The exit code is read from the shell's own status and is
unaffected by a pipe's read failing.

This is a first label from provenance, exactly like the label on a program's output or on the
user's own configuration. It is admissible for the reason a vouched-for command is: a person took
responsibility, and nothing inspected anything.

`verified-by: bravebot_agent::shell::what_a_command_printed_reaches_the_planners_context`
`verified-by: bravebot_agent::shell::a_failing_commands_output_still_reaches_the_planner`
`verified-by: bravebot_agent::shell::trusting_the_output_is_recorded_in_the_trail`
`verified-by: bravebot_agent::shell::a_cancelled_command_records_nothing`
`verified-by: bravebot_agent::shell::what_is_shown_is_what_the_gate_released`
`verified-by: bravebot_agent::shell::a_line_that_backgrounds_a_process_returns_once_the_shell_exits`
`verified-by: bravebot_agent::shell::a_read_failure_is_recorded_as_incomplete_with_what_was_read_and_the_real_exit_code`
`verified-by: bravebot_agent::shell::a_read_failure_on_a_private_commands_output_is_shown_as_incomplete`
`verified-by: bravebot_agent::shell::a_pipes_read_failure_marks_its_stream_incomplete_and_keeps_the_exit_code`
`verified-by: bravebot_agent::shell::a_read_failure_with_no_output_is_still_recorded_as_incomplete_and_names_stderr`
`verified-by: bravebot_agent::shell::a_read_failure_on_both_streams_names_both`
`verified-by: bravebot_tui::shell_mode::output_is_not_drawn_as_quarantined`
`verified-by: bravebot_tui::shell_mode::output_cannot_draw_its_own_escapes`

<a id="SHELL-6"></a>
### SHELL-6: a line typed `!!` runs, and its output is drawn and never recorded

A second `!` typed before anything else on an armed line makes that one command private. Like the
first it is a mode and not a character, so the line that runs is what follows both. The command runs
exactly as in [SHELL-1](#SHELL-1) and nothing asks ([SHELL-2](#SHELL-2)). What it printed passes the
same gate and is drawn, with a line saying it was not sent, and nothing is pushed into the
conversation, so the next request carries neither the line nor its output. The prompt shows `!!` and
the hint says the output stays on the screen. Backspace on the empty line removes the second marker
first. A line queued behind a turn keeps its form. Only a keystroke makes a line private, so a paste
cannot (SHELL-4). This opts out of what SHELL-3 delivers and does not change the default: a plain `!`
still records.

`verified-by: bravebot_tui::app::tests::shell_mode::a_second_bang_makes_the_command_private`
`verified-by: bravebot_tui::app::tests::shell_mode::a_plain_command_after_a_private_one_is_recorded_again`
`verified-by: bravebot_tui::app::tests::shell_mode::a_pasted_bang_does_not_make_the_command_private`
`verified-by: bravebot_tui::app::tests::shell_mode::backspace_leaves_the_private_form_before_shell_mode`
`verified-by: bravebot_tui::app::tests::shell_mode::a_private_command_leaves_the_conversation_unchanged`
`verified-by: bravebot_tui::state::tests::a_queued_private_line_is_taken_as_private_only`
`verified-by: bravebot_tui::shell_mode::the_private_form_is_drawn_with_a_doubled_marker_and_says_where_the_output_goes`
`verified-by: bravebot_tui::shell_mode::private_output_is_drawn_and_says_it_went_no_further`
`verified-by: bravebot_agent::shell::a_private_command_is_released_for_the_screen_and_the_trail`

<a id="SHELL-7"></a>
### SHELL-7: the screen shows what a command has printed while it runs

While the command runs, what it has printed so far is drawn under the command, from standard output
and standard error in the order the two were read. It is drawn by the step that draws the output of
a command that has ended, so [VIEW-3](terminal-transcript.md#VIEW-3) and
[VIEW-30](terminal-transcript.md#VIEW-30) hold for it: a complete colour code is counted and not
drawn, and every other escape and control character is replaced with a visible glyph. A colour code
or a character that a read stops inside is drawn whole once the rest of it has arrived, and until
then no escape reaches the terminal. Only the last 200 lines and at most 32 KiB of what it has
printed are drawn, a last line with no newline yet being one of the lines, and a row says how many
lines came before them. A command that has printed nothing, or only blank lines, draws nothing under
the spinner.

The rows are for the screen alone. They are not labelled, nothing is released for them, and none of
them reaches the conversation. When the command ends they are replaced by the text
[SHELL-3](#SHELL-3) releases, so the entry is the released text and nothing is drawn twice. A pipe
that fails to read part way leaves the result holding what was read, which is what was drawn, with
a note under it saying that stream did not finish reading (SHELL-3); the exit code shown is the
command's own and is not changed by the failure. The removal of colour codes that
[RUN-21](tools/run.md#RUN-21) makes in what a `run` or a `job_output` result gives the planner is
made on another path and does not change what is drawn here.

A command that is stopped, or that runs past [`shell::LIMIT`](../../crates/agent/src/shell.rs),
releases nothing. What it had printed stays on the screen as an entry above the note saying why it
ended, beginning with the row that says how many lines came before where the rows held only the end
of it. A second note says that what it printed was not sent to the model, and none of it reaches the
conversation. A command that is stopped before it has printed anything has only the first note. A
command whose output the gate refuses, or that cannot be read, leaves none of the rows.

**Why.** A build or a server start prints for minutes. Drawn only when it ends, its output leaves a
person unable to tell a slow command from a hung one or to decide to stop it from what it has
printed, and a person who stops it from an error needs the error to stay on the screen. The rows are
the output of a line the person typed, drawn on their own screen, so they may be drawn before the
gate has run. The gate still decides what the planner reads and what the transcript keeps of a
command that ended. The rows are not a prefix of the released text: that text puts standard error
after standard output, and the rows put each where it was read.

`verified-by: bravebot_agent::shell::what_a_command_prints_is_sent_before_the_command_ends`
`verified-by: bravebot_agent::shell::standard_error_is_sent_as_it_is_printed`
`verified-by: bravebot_agent::shell::a_character_a_read_stops_inside_is_sent_whole`
`verified-by: bravebot_agent::shell::the_pieces_put_together_are_what_the_command_printed`
`verified-by: bravebot_agent::shell::a_command_runs_on_when_nothing_is_reading_what_it_prints`
`verified-by: bravebot_agent::shell::a_stopped_command_has_sent_what_it_printed_and_is_still_cancelled`
`verified-by: bravebot_agent::shell::what_was_read_before_a_pipe_failed_is_kept`
`verified-by: bravebot_agent::shell::a_failed_read_is_recorded_as_failed_once_the_drain_ends`
`verified-by: bravebot_agent::shell::a_pipe_that_ends_normally_is_not_recorded_as_failed`
`verified-by: bravebot_tui::app::tests::shell_mode::a_command_whose_output_could_not_be_fully_read_says_so`
`verified-by: bravebot_tui::app::tests::shell_mode::a_command_whose_stderr_could_not_be_fully_read_names_it_on_screen`
`verified-by: bravebot_tui::app::tests::shell_mode::a_command_whose_both_streams_could_not_be_fully_read_names_both_on_screen`
`verified-by: bravebot_tui::app::tests::shell_mode::a_frame_drawn_while_a_command_runs_shows_what_it_has_printed`
`verified-by: bravebot_tui::app::tests::shell_mode::a_stopped_command_keeps_what_it_printed_on_the_screen_and_out_of_the_conversation`
`verified-by: bravebot_tui::app::tests::shell_mode::a_command_that_ended_is_drawn_as_the_text_the_gate_released`
`verified-by: bravebot_tui::shell_mode::output_that_has_been_printed_is_drawn_while_the_command_runs`
`verified-by: bravebot_tui::shell_mode::a_command_that_ended_draws_its_output_once`
`verified-by: bravebot_tui::shell_mode::running_output_cannot_draw_its_own_escapes`
`verified-by: bravebot_tui::shell_mode::a_colour_code_split_between_two_pieces_is_counted_once_it_is_whole`
`verified-by: bravebot_tui::shell_mode::only_the_end_of_a_long_output_is_held_while_it_runs`
`verified-by: bravebot_tui::shell_mode::one_endless_line_is_held_to_a_bounded_size`
`verified-by: bravebot_tui::shell_mode::a_bound_inside_a_character_moves_to_the_end_of_it`
`verified-by: bravebot_tui::shell_mode::a_command_that_has_printed_only_blank_lines_draws_no_output`
`verified-by: bravebot_tui::shell_mode::the_blank_lines_ending_running_output_are_not_drawn`
`verified-by: bravebot_tui::shell_mode::a_line_still_being_written_counts_as_one_of_the_lines_held`
`verified-by: bravebot_tui::shell_mode::a_piece_larger_than_the_bound_is_cut_from_its_end_and_counted`
`verified-by: bravebot_tui::shell_mode::a_stopped_command_keeps_the_count_of_the_lines_before_the_rows`
`verified-by: bravebot_tui::app::tests::shell_mode::a_command_stopped_before_it_printed_says_only_that_it_stopped`
`verified-by: bravebot_tui::app::tests::shell_mode::what_a_command_printed_after_the_last_frame_is_taken_when_it_ends`
`verified-by: bravebot_tui::app::tests::shell_mode::a_command_whose_output_was_refused_leaves_none_of_it_on_the_screen`
`verified-by: bravebot_tui::app::tests::shell_mode::a_private_command_that_ended_is_drawn_as_released_and_says_it_was_not_sent`
`verified-by: bravebot_tui::app::tests::watching::the_view_left_open_under_a_running_command_does_not_draw_what_it_prints`

<a id="SHELL-4"></a>
### SHELL-4: only a line a human typed

Never argv the planner proposed, never text read from a file, never anything a processor produced,
never a line reconstructed from a transcript.

**Why.** The justification cannot be checked from the bytes, so it lives at the call site. Today
that is the TUI's shell mode and nothing else.

`verified-by: bravebot_tui::app::tests::shell_mode::a_pasted_line_does_not_arm_shell_mode`
`verified-by: bravebot_tui::state::tests::a_command_comes_back_as_words_and_not_as_a_command`

<a id="SHELL-5"></a>
### SHELL-5: the planner gets no shell tool, ever

Not behind a capability, not behind an approval prompt, not via MCP. If it could ask for one,
everything above is void.

`verified-by: bravebot_agent::tools::tests::the_tool_table::the_tool_set_is_reads_plus_gated_writes`
`verified-by: bravebot_agent::tools::tests::the_tool_table::no_shell_is_offered`
`verified-by: bravebot_agent::turn::a_shell_the_planner_names_is_not_dispatched`

<a id="SHELL-8"></a>
### SHELL-8: Enter mid-turn on a line that begins with `!` holds the line in the box

The mode is armed at an idle prompt only, so a `!` typed or pasted while a turn runs is a character
in the line. Enter on a line whose first character after any leading white space is `!`, in one or
two of them, queues nothing and sends nothing: the line stays in the box as it was typed, and a note
says shell mode is available at an idle prompt only. Ctrl-Enter is held the same way and stops
nothing. Nothing is put in the planner's interjection buffer, so the next round of the turn does
not carry the line and nothing is recorded as something the person said. A line armed before the
turn began is [SHELL-6](#SHELL-6)'s and is not held. A line the planner wrote, the `/handoff` brief
and the enhanced line, is answered by the arms that own it and is never read for a `!`. A `!` after
the first character is an ordinary character and the line is queued as any prompt is.

**Why.** Queueing puts the line into the buffer the planner reads at once, so a line written as a
command, and for `!!` meant to stay private, would reach the model as a sentence, once for each
press, and the model could run it itself. The line cannot be queued as a command, since a typed
bang and a pasted one are the same characters in the box and only a keystroke may arm the mode
([SHELL-4](#SHELL-4)). Holding the line loses nothing: Enter at rest sends it as words, as it does
for a pasted line.

`verified-by: bravebot_tui::app::tests::shell_mode::a_bang_line_pressed_mid_turn_is_held_and_never_interjected`
`verified-by: bravebot_tui::app::tests::shell_mode::ctrl_enter_on_a_bang_line_mid_turn_neither_queues_it_nor_stops_the_turn`
`verified-by: bravebot_tui::app::tests::shell_mode::a_line_with_a_bang_after_its_first_character_is_still_queued`
`verified-by: bravebot_tui::app::tests::shell_mode::shell_mode_cannot_be_entered_while_a_turn_runs`

## Known costs

- **The rows drawn while a command runs are drawn before the gate has run.** A change that made
  [SHELL-3](#SHELL-3)'s gate refuse a command's output would still leave the running rows on the
  screen until the command ended, and the entry kept for a stopped command would hold them. They are
  the output of a line the person typed, drawn on their own screen and reachable from nothing else,
  so drawing them says nothing about what the planner reads.
- **A partial line from one stream is joined to the next piece from the other.** The rows put each
  piece where it was read, as a terminal does, so text without a newline on standard output and a
  warning on standard error can share a row until the command ends and the released text separates
  them.
- **Output that rewrites its line with a carriage return draws every rewrite.** The `\r` of a
  progress meter is a control character, so [VIEW-3](terminal-transcript.md#VIEW-3) draws it as a
  glyph, and a line that is never ended grows to the byte bound. The command ending draws it the
  same way.
- **A command stopped while it prints can lose its last lines.** The entry kept for it holds what
  had been read when the command was found to have ended, and a line still being read when it was
  killed is not in it.
- **Output a backgrounded process goes on printing after the shell exits is cut off.** The command
  is held to have ended at the shell's own exit (SHELL-3), so a process it backgrounded with `&` is
  given only `DRAIN_GRACE` to finish writing to its pipe before what had arrived is taken as the
  whole of it; the process itself is left running, unstopped. A line like `sleep 10 & echo done`
  releases `done` and nothing `sleep` ever prints, whether or not the person is still watching.
- **A line longer than the byte bound is kept from where the bound falls.** That can be inside a
  colour code, which then draws as the text of its end, since no escape is left to take out.
- **A paste into an armed command line is bytes the person did not type reaching the shell.** The
  text lands in the line verbatim, and a line put away comes back into an armed mode as the command
  being written, which is what [terminal-input.md](terminal-input.md) settles for the key that puts
  a line away and brings it back. What Enter asserts is the line in the box, which the person armed
  the mode for and is looking at, and that is the same assertion they make for a command typed one
  character at a time. What the mode may never do is arm itself, since then nobody chose to run
  anything at all.
- **`! cat notes-from-a-stranger.md` puts somebody else's words into the planner's context as
  though they were the user's.** Nothing inspects the bytes to catch that, exactly as nothing
  inspects a directory that was vouched for. It is the same assertion a person makes by vouching for a
  command at a run prompt, made once for one command. If the user would not press `a` for it, they should ask the agent to `run` it
  instead and have the output quarantined.
