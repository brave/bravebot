---
id: BG
title: Background sessions
status: proposed
governs:
  - crates/cli/src/main.rs
  - crates/cli/src/invocation.rs
  - crates/cli/src/flags.rs
  - crates/session/src/sessions.rs
  - crates/tui/src/app.rs
  - crates/tui/src/app/actions.rs
  - crates/tui/src/app/keys.rs
  - crates/tui/src/app/session_commands.rs
  - crates/agent/src/home.rs
  - crates/tui/src/command_table.rs
  - crates/cli/src/supervisor.rs
  - crates/cli/src/background.rs
  - crates/cli/src/host.rs
  - crates/tui/src/sessions_view.rs
documented-by:
  - none (gap: a page on starting a session in the background, listing, attaching to and replying to one, owed until the design is built)
---

## Scope

A session that keeps running after the terminal that started it closes: how a person starts one,
what owns its process, what is recorded about it, how it is listed, how a terminal reattaches, how
a person sends it its next prompt, and what it does when it needs an answer.

The roster, `bravebot sessions`, `bravebot sessions stop`, `bravebot sessions rm`, `bravebot --bg`,
`bravebot attach`, `bravebot reply` and `bravebot logs` are built, and the session a background
process runs is the session in lines. A clause that is built whole names its tests. A clause with a
part still to build reads
`verified-by: none` until all of it lands, and the part not built is the checkout ([BG-14](#BG-14)).
The supervisor and the restart of a process that ends between turns ([BG-11](#BG-11),
[BG-12](#BG-12)) are built. `/bg` is built. The idle stop ([BG-13](#BG-13)) is built, and the session in lines has
no loop and no watch yet, so those two conditions of it hold of every session; `/detach` is built.
`bravebot sessions` on a terminal is a list grouped by state that attaches ([BG-16](#BG-16)). The
desktop app's list of the same sessions ([BG-17](#BG-17)) is built. A question from an
MCP server that has to be started is held like any other, and is drawn as a foreground session
draws it. A `stopped` or `interrupted` session is started again from `attach` or `reply` by a terminal,
resuming the record the process wrote after each turn (for `interrupted`, the terminal says first
that the turn is not repeated, and the planner is told that turn ended), and `--resume` and `--continue` refuse a record a running
session holds. The clauses
that other specs would contradict are named under
[What this changes in other specs](#what-this-changes-in-other-specs).

A **background session** is an ordinary session, as [sessions.md](sessions.md) describes one, whose
process a terminal does not own. The **supervisor** is a small process that watches those processes
and starts one again when it ends between turns ([BG-12](#BG-12)). The **roster** is the record of
them. A **foreground session** is any session that is not one.

What a session record holds is [sessions.md](sessions.md). What the prompts ask and what an answer
grants is [prompting.md](prompting.md), and what a mode answers in advance is
[permission-modes.md](permission-modes.md). A checkout is [checkouts.md](checkouts.md). The rule
that untrusted content never reaches the driver or the planner is [labels.md](labels.md) and
[AGENTS.md](../../agents/AGENTS.md).

## What exists today

A session ends with the terminal it runs in. Nothing holds one once that terminal closes, and the
only way back is `--resume`, which starts a new process from the record. A delegate ends with the
turn that started it ([delegation.md](delegation.md)). A background job is a shell command inside a
turn and ends with it. [info-panel.md](info-panel.md) tells the sessions open in different terminals
apart, and no command lists sessions that are running or reattaches to one. No process holds a
record, so two processes can resume one.

## Clauses

<a id="BG-1"></a>
### BG-1: a background session is an ordinary session in a process the terminal does not own

A background session runs the same turn loop as a foreground one, reads and writes the same record
in the same place, asks the same prompts, and keeps its trust map and its standing permissions in
that record. The record is the state a restart resumes from. The supervisor's process table and the
roster add no state to the session.

A background session is refused where one cannot be kept: with `--incognito`, which adds nothing to
`~/.bravebot` while the roster and the record both need to be there, and on a platform where the
attach channel in [BG-9](#BG-9) cannot be restricted to the person's account. The refusal names the
reason and starts nothing.

**Why.** A second kind of session, with its own record or its own prompts, would be a second set of
rules to keep in step with the first, and the second set is the one nobody reads.

`verified-by: none`

<a id="BG-2"></a>
### BG-2: only a line a person typed starts one

`bravebot --bg [--model <name>] [--effort <level>] "prompt"` starts a background session whose first
turn is the prompt as typed. `--model` and `--effort` are read only as the words that lead the line,
each followed by its value, in either order, and a repeat replaces the earlier value. They are checked as `-i` checks
them ([CLI-31](cli.md#CLI-31)): a missing, blank or flag-like value, and a level that is not one of
the levels, end the start with the status for an argument and start nothing. The first word that is
neither is the start of the prompt, so the value of an option is never taken as the prompt, and a
prompt whose own sentence uses either word is the prompt it is.

A one-shot option given as a word of its own after the prompt is refused by name, the first that
appears, rather than joined into it: `--model`, `--effort`, `--advisor`, `--file`, `--session-ref`,
`--add-dir`, `--trust-workspace`, `--trace`, `--recipe`, `--json`, `--json-stream`, `--output-schema`,
`--output-repair`, `--mode`,
`--max-rounds`, `--max-tokens`, `--max-seconds` and `--goal`. Before the prompt, only `--model` and
`--effort` are read, and every other one of them is refused as it is after it. None of the others
reaches the session; the match is the word standing alone, so a prompt whose own sentence uses one
of those words keeps running as the prompt it is.

The model and level are local to the session they start. The terminal that ran `--bg` writes them to
the `launch-choice` file of the session's directory (`~/.bravebot/jobs/<id>/launch-choice`, mode
0600, a JSON object with at most the keys `model` and `effort`) before it starts the process, and
writes nothing when neither was typed. The value is what the person typed and nothing the session
produced, so the supervisor, which reads no file of the directory ([BG-3](#BG-3)), and the closed set
of fields of `state.json` ([BG-4](#BG-4)) are as they were. The session's process reads the file again
every time it starts, whether the terminal started it, a reply or an attach started it from
`stopped` or `interrupted`, or the supervisor started it again, so each turn the session takes runs on
the model and level the line named. The file is read as a line typed afresh: a file over 4096 bytes,
one that is not a JSON object, one with a key other than those two or a value that is not a string,
a model that is blank, holds a control character or is over 512 bytes, and a level that is not one
of the levels end the process before it takes a prompt or opens a socket, and the session is not
run on the default instead. When a start ends because the file cannot be written, nothing is left
behind.

The chosen model outranks the model the record holds and the stored pick, and the chosen level
outranks the stored level of the project, for that session only: neither is written, so the next
session opens on the pick it would have had without the line ([BACKEND-11](backends.md#BACKEND-11),
[BACKEND-43](backends.md#BACKEND-43)). A level the chosen model does not read is not sent, and the
attached terminal says so as a foreground session does. A model the machine-level layer denies
([BACKEND-48](backends.md#BACKEND-48)) ends `--bg` in the terminal that typed it, with the status for
a configuration, before an id is made or anything is written, and the process refuses it again at its
own start.

`/bg` and the desktop window's Continue in Background… do not carry the foreground session's model
or level: they write no `launch-choice`, so the background process takes the model and level it would
take with no option on the line, as a session opened afresh does. A person who wants a model for a
background session starts it with `--bg --model`.

`/bg` between two turns of a foreground session hands that conversation to a background session and
ends the foreground process once the record is written. The new process resumes that record and
opens idle. `/bg` typed while a turn is running waits for the turn to end ([CMD-8](commands.md#CMD-8)),
since the record is written then. Both start the session in the working directory they ran in, and
`/bg` keeps the permission mode the foreground session was in ([BG-8](#BG-8)).

`/bg` is refused, and the foreground session carries on, in bypass, auto or accepting runs ([BG-8](#BG-8)), in an incognito
session or one with no record yet, after an option that `--bg` refuses (such as `--no-shell` or
`--settings`) was given at the command line, after `/sandbox` moved the session to a sandbox mode
other than the one start-up chose, and while a loop, a goal or a watch is running, because the
background session has none of those ([Not decided](#not-decided)). The background process chooses
its sandbox mode from the settings and the managed file as start-up did
([SANDBOX-22](sandboxing.md#SANDBOX-22)), so a session moved to `strict` would go on in `workspace-write`
with nothing said; the refusal names both modes and the `/sandbox` line that moves the session back.
The background process reads the settings of the directory the session is in when `/bg` is typed,
and the check compares with the mode start-up chose, so after `/cd` into or out of a checkout whose
settings choose another mode the session is handed over and goes on in the mode that checkout's
settings choose, with nothing said.

The desktop window's Chat › Continue in Background… ([CMD-34](commands.md#CMD-34)) hands an open chat
with no turn running to a background session as `/bg` does, through the bridge's
`session.background`. The bridge closes the chat first, because it holds the record's lock until the
chat's work has ended ([SESSION-38](sessions.md#SESSION-38)), then starts the process with the
`bravebot` program installed beside it, in the chat's project and permission mode, and waits for the
session to be listed as `/bg` does. A start that fails or does not come up in time is said in a
sentence, the chat stays closed, and its record is left to be opened again from the list. It is
refused, and the chat stays open, in bypass or auto, for an incognito chat or
one with no record yet, after Sandbox moved the chat to a mode other than the one its settings
choose, while a turn, a compaction or a question beside the work runs, while a goal or a watch is
set, on a system where background sessions do not run, and where the `bravebot` program is not
installed beside the bridge. Each refusal is a sentence saying why, and nothing is started. A chat
handed over is listed as running in the background, and opening it again is refused as BG-9 says.

Nothing else starts one. The planner has no tool for it, a delegate cannot, and neither can a hook,
a loop tick, a watch or a file the session read. A prompt that arrived on a pipe is untrusted input
and does not start one either.

**Why.** A background session does work with nobody watching. A thing that may start one is a thing
that may start unwatched work, so the only thing that may is a person, and the line they typed is
the whole of what they asked for.

`verified-by: bravebot_tui::app::tests::loops_and_goals::the_background_command_is_never_a_prompt_and_waits_for_the_turn`
`verified-by: bravebot_tui::app::tests::loops_and_goals::the_background_command_carries_the_record_and_the_mode`
`verified-by: bravebot_tui::app::tests::loops_and_goals::the_background_command_is_refused_in_bypass`
`verified-by: bravebot_tui::app::tests::loops_and_goals::the_background_command_is_refused_without_a_record_or_with_work_it_would_drop`
`verified-by: bravebot_tui::app::tests::loops_and_goals::the_background_command_is_refused_after_an_option_it_cannot_pass_on`
`verified-by: bravebot_tui::app::tests::loops_and_goals::the_background_command_is_refused_after_sandbox_moved_the_mode`
`verified-by: bravebot_cli::background::the_host_is_started_with_the_mode_it_runs_in`
`verified-by: bravebot_cli::running::a_handed_over_session_runs_in_the_mode_it_was_given`
`verified-by: bravebot_cli::running::bg_is_refused_with_what_it_cannot_carry_and_without_a_terminal`
`verified-by: bravebot_session::jobs::a_host_program_that_does_not_exist_starts_nothing_and_takes_back_its_line`
`verified-by: bravebot_ui_bridge::background::each_refusal_of_bg_is_made_from_what_the_bridge_holds`
`verified-by: bravebot_ui_bridge::backgrounding::a_chat_with_no_record_is_not_handed_to_the_background`
`verified-by: bravebot_ui_bridge::backgrounding::a_chat_in_bypass_or_auto_is_not_handed_to_the_background`
`verified-by: bravebot_ui_bridge::backgrounding::a_chat_with_a_turn_running_is_not_handed_to_the_background`
`verified-by: bravebot_ui_bridge::backgrounding::a_chat_handed_to_the_background_runs_there_and_is_refused_when_opened`
`verified-by: bravebot_ui_bridge::backgrounding::a_chat_whose_background_session_does_not_start_is_left_to_be_opened_again`
`verified-by: bravebot_session::jobs::each_refusal_of_a_hand_over_is_its_own_and_comes_in_one_order`
`verified-by: bravebot_cli::main::a_background_start_reads_a_model_and_a_level_only_before_its_prompt`
`verified-by: bravebot_cli::background::a_typed_model_the_managed_layer_refuses_starts_nothing_and_leaves_the_roster_empty`
`verified-by: bravebot_cli::background::a_background_start_leaves_the_typed_choice_before_it_starts_the_process`
`verified-by: bravebot_session::jobs::a_launch_choice_is_read_each_time_and_checked_each_time`
`verified-by: bravebot_session::jobs::a_launch_choice_that_cannot_be_written_leaves_nothing_behind`
`verified-by: bravebot_session::jobs::a_launch_choice_that_cannot_replace_an_earlier_one_leaves_it_as_it_was`
`verified-by: bravebot_cli::plain::a_model_typed_for_a_background_session_is_in_force_as_the_model_it_names`
`verified-by: bravebot_cli::running::a_launch_choice_applies_to_the_first_turn_and_to_a_process_started_again`
`verified-by: bravebot_cli::running::a_tier_word_left_as_the_model_reaches_the_gateway_as_the_model_it_names`
`verified-by: bravebot_cli::running::a_launch_choice_that_is_not_one_ends_the_start`
`verified-by: bravebot_cli::running::two_sessions_started_with_different_choices_each_use_their_own_and_write_no_pick`
`verified-by: bravebot_cli::running::a_reply_that_starts_a_stopped_session_runs_on_the_choice_it_was_started_with`
`verified-by: bravebot_cli::running::an_attach_that_starts_a_stopped_session_runs_on_the_choice_it_was_started_with`
`verified-by: bravebot_cli::running::a_launch_level_for_a_model_that_reads_none_is_withheld_and_said_so`
`verified-by: bravebot_cli::running::a_goal_is_refused_where_a_background_session_starts`

<a id="BG-3"></a>
### BG-3: the supervisor moves process state and decides nothing from content

The supervisor starts a session's process again ([BG-12](#BG-12)) and writes no entry itself: the
process it starts writes its own. It leaves the empty line a process begins with ([BG-2](#BG-2)) and
removes the socket of the one that ended. A terminal starts a session's process the first time and
stops it ([BG-11](#BG-11)), because the process reads its configuration from the environment of
the terminal that ran `--bg`, and a supervisor that started it would hand it the environment of
whichever terminal started the supervisor. A process started again has no terminal to take an
environment from and has the supervisor's. A process that has been idle ([BG-13](#BG-13)) ends
itself, because it is the one that knows whether a terminal is attached, and the supervisor sees
only that it ended.

It takes from the roster the state the process last wrote and the directory the session works in,
and nothing else. It reads no conversation, no record, no prompt, no reply and no tool result. It
makes no model request and reads no credential: a session's process reads its own, as a foreground
one does. It branches only on process facts (whether the process is alive, whether a person was
stopping it, when it was started again) and on those two roster fields.

The attach channel ([BG-9](#BG-9)) is between a terminal and the session's process. The supervisor
is not on it.

**Why.** The supervisor is part of the driver, and the driver does not branch on untrusted bytes.
Keeping it ignorant of every byte of content is how that holds without an argument about each field:
a supervisor that can read a conversation can be made to act on one.

`verified-by: bravebot_session::jobs::the_facts_a_supervisor_reads_are_the_state_the_directory_and_whether_it_is_alive`
`verified-by: bravebot_cli::supervisor::a_process_that_ends_in_a_turn_or_a_question_is_not_started_again`
`verified-by: bravebot_cli::supervisor::a_process_is_started_again_in_its_directory_asking`
`verified-by: bravebot_cli::running::a_launch_choice_applies_to_the_first_turn_and_to_a_process_started_again`

<a id="BG-4"></a>
### BG-4: the roster is a closed set of fields in the person's own state directory

The roster is one directory per session, `~/.bravebot/jobs/<id>/`, where `<id>` is the session's id
and the one `--resume` takes. Its `state.json` holds exactly these fields: the id, the working
directory and the checkout the session works in ([BG-14](#BG-14)), the session's name, the last
prompt the person typed, the state ([BG-6](#BG-6)), the kind of the held prompt if there is one
([BG-7](#BG-7)), the process id and the time it started, the time of the last turn, and the mode the
session runs in. A field added later states where its value comes from, and it is added only if that
is something the person typed or a fact about the process. The model and level a person typed after
`--bg` are not fields of `state.json`: they are in the `launch-choice` file of the directory
([BG-2](#BG-2)), whose only source is the line the person typed.

The directory is created with mode 0700 and the files in it with mode 0600, the same as everything
else in the state directory. The roster lists sessions from every project, which the per-directory
session records cannot do.

No conversation, tool result, reply, quarantined slot or reference is written to the roster. A
session's quarantined content stays in the process that holds it and is not in the record either, so
a restarted session resumes without it, as a resumed foreground session does.

**Why.** The roster is read by `bravebot sessions` for every session on the machine, and drawn in a
terminal. A closed set whose sources are named is what lets a reader of a diff check that nothing
untrusted is among them. A field that could hold "whatever is useful" would be filled with whatever
was nearest.

`verified-by: bravebot_session::jobs::an_entry_holds_exactly_the_fields_the_spec_names`
`verified-by: bravebot_session::jobs::the_directory_and_its_files_are_private`
`verified-by: bravebot_session::jobs::an_id_that_is_a_path_names_nothing`
`verified-by: bravebot_session::jobs::a_prompt_is_bounded_when_it_is_stored`
`verified-by: bravebot_cli::running::a_launch_choice_applies_to_the_first_turn_and_to_a_process_started_again`

<a id="BG-5"></a>
### BG-5: the list shows labels and states, never content

`bravebot sessions` prints one line per background session, across every project unless `--cwd <path>`
limits it, wherever it does
not open the list of [BG-16](#BG-16): the first eight characters of its id, its name, its state, its working directory, how long since it was last written, and the last prompt the person typed,
cut as a title is cut. The sessions, their order and their names are those the Sessions screen lists
for the same sessions ([SCREEN-16](sessions-screen.md#SCREEN-16)), and the state is named in the words of
[BG-6](#BG-6), which a script reads. `--json` prints the roster fields for each session, as the roster
holds them ([BG-4](#BG-4)) with the state names of BG-6, and is not a view of that listing. Where a prompt is held,
the line says that the session needs input and names the kind of prompt it is, by one word from a fixed set with
a word for each kind a foreground session puts and one for a message the session's planner wants to send
([MSG-3](session-messages.md#MSG-3)), and shows nothing of what the prompt is about.

`--cwd <path>` limits the lines, and the sessions `--json` prints, to those whose roster entry
says they started in that directory or beneath it: the entry's working directory (BG-4) has the
typed path as a prefix by path component, so `/work/app/sub` is under `/work/app` and
`/work/app-two` is not. A relative path is taken from the current directory, `.` and `..` and a
trailing slash are settled, and nothing is read from disk to do it: a link is not followed, so the
comparison is between two paths as written, and a path no session started in lists nothing
(`No background sessions.`, or `[]` with `--json`). A session in a worktree has the directory it
was launched from as its working directory ([BG-14](#BG-14) does not yet record a separate
checkout), so it is listed under that directory and the checkout is not compared. `--json` and
`--cwd <path>` are each given at most once and in either order. A `--cwd` with no path or with
another flag as its path, a repeat, and any other word with them, including `stop`, are refused
with the argument status and the usage sentence. The limit changes which sessions are shown and
nothing else: `stop`, `attach` and `reply` still find a session of any project by its id. The
working directory is a field of the roster that the person's own process wrote, so comparing it is
not a decision made on content ([BG-3](#BG-3), [BG-4](#BG-4)).

Every part of a line is something the person typed, a fact about the process, or one of a fixed set
of words. No part of it comes from a reply, a tool result, a file's contents, a command's output or
the text of a question. Control characters in a name or a prompt are replaced by visible ones, as
they are wherever text is drawn.

The list is how a person finds a session, and a prompt is answered only by attaching
([BG-7](#BG-7)), so the list needs nothing from the prompt that the person could act on from it.

**Why.** Many sessions are listed at once, so a line drawn here is in front of the person for as long
as the list is. Text from the model's reply or from a tool would be read as the program's own
sentence, which is the reason the info panel draws nothing from either.

`verified-by: bravebot_cli::background::a_control_character_in_what_was_typed_cannot_write_a_row`
`verified-by: bravebot_cli::background::a_held_prompt_shows_its_kind_and_nothing_else`
`verified-by: bravebot_cli::background::a_session_holding_a_message_to_send_is_listed_with_that_kind`
`verified-by: bravebot_cli::background::a_session_with_no_process_is_not_listed_as_working`
`verified-by: bravebot_cli::running::sessions_lists_an_entry_with_no_process_as_interrupted`
`verified-by: bravebot_session::jobs::a_directory_is_under_another_by_component_and_not_by_the_start_of_its_name`
`verified-by: bravebot_cli::background::the_flags_of_sessions_are_read_in_either_order_once_each`
`verified-by: bravebot_cli::background::a_typed_directory_is_made_absolute_without_reading_the_disk`
`verified-by: bravebot_cli::background::the_directory_limit_keeps_the_directory_and_beneath_it_and_not_a_sibling_by_name`
`verified-by: bravebot_cli::running::sessions_cwd_limits_the_lines_and_the_json_to_a_directory_and_what_is_beneath_it`
`verified-by: bravebot_cli::running::sessions_cwd_is_refused_without_a_path_twice_or_with_another_word`

<a id="BG-6"></a>
### BG-6: a session is in one of five states, and the state is a fact about the process

| State | Meaning |
|---|---|
| `working` | a turn is running |
| `needs input` | a prompt is held ([BG-7](#BG-7)) |
| `idle` | the process is alive and no turn is running; the Sessions screen and the list of [BG-16](#BG-16) call it `ready` ([SCREEN-16](sessions-screen.md#SCREEN-16)) |
| `stopped` | the process was stopped by a person or by [BG-13](#BG-13), and the record is intact |
| `interrupted` | the process ended while a turn was running ([BG-12](#BG-12)) |

The session's process reports `working`, `needs input` and `idle`; whoever stops it sets `stopped`.
A process is live while it holds the lock on the `live` file in its directory, which the kernel
releases when the process ends however it ends. A roster entry with no such lock held reads as
`interrupted` if its last state was `working` or `needs input`, and as `stopped` otherwise, so
neither a process that was killed nor a pid that now belongs to another program is believed.

The five names are the protocol: they are what the roster holds, what `--json` prints and what a line
printed for a script says. The terminal list names the same five states in the words of the Sessions
screen.

**Why.** A state the list can show truthfully has to be one the process can state without anybody
reading content. Whether a turn's work is ready for review is a judgement about content, so it is
not a state.

`verified-by: bravebot_session::jobs::an_entry_whose_process_is_gone_is_not_believed`
`verified-by: bravebot_session::jobs::a_held_prompt_without_a_process_is_interrupted_not_needing_input`
`verified-by: bravebot_session::jobs::a_second_process_cannot_claim_a_live_entry`

<a id="BG-7"></a>
### BG-7: a question the session would ask is held until a person answers it

Every prompt a foreground session would put to a person, a question the planner asks included,
is held in the process. The session pauses on it, its state is `needs input`, and it stays
that way for as long as it takes. No timeout answers it and no default does. The process holding it
is not stopped for idleness, and a restart does not answer it.

Only a person attached to the session answers it ([BG-9](#BG-9)). The attached terminal draws the
prompt as a foreground session would, with what is at stake shown in full, and the answer is that
person's. A terminal that attaches while the prompt is held is given all of it, however long, and
not the part that fits in what is kept for a late terminal. A prompt that ends because its process
ended is gone, and the session is `interrupted`.

**Why.** A one-shot run declines every prompt because nobody can be asked, other than a write, a run
and a fetch in a run that reads input lines and was started with `--approve-input-lines`
([cli.md](cli.md#CLI-36)). A background session can
be asked later, and declining on the person's behalf while they are away would cancel work they
expect to find waiting. Answering would make the absent person's answer a guess made in their name.
Holding the prompt is the only choice that does neither. A prompt begins with what it is about and
what the check found, and a replay that kept only the end of a long one would put the rows a yes
releases in front of the person without either.

`verified-by: bravebot_cli::host::a_late_terminal_is_given_all_of_a_held_question_however_long`
`verified-by: bravebot_cli::host::an_answered_question_is_kept_only_as_far_as_any_other_output`
`verified-by: bravebot_cli::host::a_held_question_does_not_run_out_the_idle_time`
`verified-by: bravebot_cli::plain::each_question_tells_the_watcher_its_kind`
`verified-by: bravebot_cli::plain::a_line_is_reported_drawn_only_after_it_is_written`
`verified-by: bravebot_cli::host::a_question_is_not_published_held_until_its_last_line_is_in_the_backlog`
`verified-by: bravebot_cli::running::a_background_session_runs_its_prompt_and_takes_a_reply_only_while_idle`

<a id="BG-8"></a>
### BG-8: the mode is fixed for the process, bypass is refused, and a rule that allows does not answer

A background session runs in one mode for as long as its process runs. `--bg` starts asking about
everything, and never reads `permissions.startInAuto` ([AUTO-1](auto-mode.md#AUTO-1)). `/bg` starts
in the mode the foreground session was in, asking, accepting edits or planning. Attaching offers no key to change it, and the mode is
shown to the person attached.

`--dangerously-skip-permissions` with `--bg` is refused, and so is `/bg` from a session in bypass.
The refusal says that a session nobody is watching does not run in a mode that answers every
question, and names a one-shot run as the way to ask for that. `/bg` from a session in auto is
refused too, since a session nobody is watching has no one to put a question to when the classifier
does not allow it. A person whose `permissions.startInAuto` is `true` meets that refusal in every new
session until the mode key leaves auto ([AUTO-1](auto-mode.md#AUTO-1)). `/bg` from a session that
accepts runs is refused, since nobody would see the commands a session nobody is watching started
unasked ([MODE-15](permission-modes.md#MODE-15)).
`--dangerously-bypass-approvals-and-sandbox` with `--bg` is refused too, naming the flag as one the
background session does not receive.

An allow rule from the settings and a command line remembered from an earlier session do not
answer a prompt in a background session. A prompt either would have answered is held, as every
other is. A rule that refuses, or that forces a prompt, holds here as it does anywhere. Only the
mode the person chose answers in their absence.

A process the supervisor starts again, after it was stopped or after it exited, opens asking,
whatever it was running in before.

That `--bg` never reads the setting is checked by source: the last test above lists the files that
call the getter, and fails when another appears. No test starts a background session under the
setting and reads its mode.

**Why.** A mode is an answer somebody gave while watching one piece of work, so it belongs to the
sitting it was chosen in. A restart is a new sitting with nobody present. An allow rule is a
decision about a session someone is sitting in front of; read here, one line in a file in the home
directory would let a session write unwatched, and that is what the bypass flag is named and
warned about for.

`verified-by: bravebot_cli::running::bg_is_refused_with_what_it_cannot_carry_and_without_a_terminal`
`verified-by: bravebot_cli::running::a_background_session_says_its_mode_to_whoever_attaches`
`verified-by: bravebot_cli::background::the_mode_line_names_each_mode_a_background_session_runs_in`
`verified-by: bravebot_cli::plain::a_standing_vetting_answer_does_not_reach_a_hosted_session`
`verified-by: bravebot_cli::running::an_allow_rule_does_not_answer_a_write_a_background_session_holds`
`verified-by: bravebot_tui::app::tests::loops_and_goals::the_background_command_is_refused_in_auto`
`verified-by: bravebot_tui::app::tests::loops_and_goals::the_background_command_is_refused_in_bypass`
`verified-by: bravebot_cli::auto_start::only_the_terminal_client_and_the_windows_bridge_read_the_setting`

<a id="BG-9"></a>
### BG-9: attaching draws the session as a foreground one, and detaching leaves it running

`bravebot attach <id>` connects the terminal to the running process of that session. It draws the
transcript, the held prompt if there is one, and the input box as a foreground session does, and
every prompt it puts is answered by the person there. A line the terminal sends as soon as it has
drawn a prompt or a question is taken, because the session is waiting for the line before what asks
for it is written. A session that is `stopped` or `interrupted` is started again asking and
attached to.

One terminal is attached at a time. A second `attach` is refused and names the session. Closing the
terminal, losing its connection or typing `/detach` ends the attachment and nothing
else: a turn that is running keeps running, and a held prompt stays held. The line `/detach` is not
sent to the session. Where the attachment was made from the list of [BG-16](#BG-16), a typed
`/detach` also opens that list again; the end of the terminal's input, a lost connection and a
session that ended do not, and `bravebot attach <id>` never does. The terminal looks at whether its input has ended every quarter of a second
while it waits for the session to send, so it leaves when its input ends or `/detach` is typed
though the session sends nothing and nothing wakes its read.

`bravebot attach` waits for the process to accept the attachment and answer `ok`, `attached` or
`stopping`, and the wait ends at one fixed deadline of ten seconds, counted from just before the
terminal sends its first line. The write of that line is not bounded. The deadline covers the
whole read of the answer's first line, so a
process that sends bytes and never ends the line is cut off at the same time as one that sends
nothing, and each byte received leaves the deadline where it was. The exception is the length of
the line: a first line that reaches 64 KiB with no newline is refused at that point, before the
deadline, and is reported as not running, as a line that is not text is, unless the deadline has
passed when the 64 KiB are read, and then it is a timeout. When the deadline passes the
terminal closes the connection and `attach` fails with a sentence that names the session and says it
did not answer in time. It does not say the session is not running, it tries nothing again, it
starts no process, and it changes no record. A process that closes the connection without answering,
or after part of the first line with no newline, is still reported as not running. A line that
completes after the deadline has passed is a timeout. The answer is read without waiting on the
socket, pausing for at most ten milliseconds, or what is left of the deadline if that is less,
between reads, and the deadline is looked at again after each pause, so a terminal that was
suspended and resumed after the deadline makes no read that waits. A socket that cannot be made to
read without waiting, or put back to waiting, fails `attach` with the sentence for a session that
could not be reached, and does not say the session is not running. After `ok`
only the quarter-second look at the terminal's input applies, so an attached session that sends
nothing for longer than the deadline does not end the attachment. A wait that cannot be set after
`ok` fails `attach` in the same way.

The channel between the terminal and the process is local to the machine. It is restricted to the
person's account, and to a program that holds the session's secret ([BG-15](#BG-15)), and carries content with the label it was released under, so the terminal marks
quarantined bytes as it would in a foreground session. The attached terminal is handed what a
foreground terminal would be handed, and nothing the session holds beyond that.

A record a running background session holds is not resumed or continued by another process.
`--resume` and `--continue` name the session and say to attach. `--fork` copies the record as it
was last written, and the copy is a new session. A record a terminal holds is refused the same way,
and a stopped session whose record a terminal holds is not started again by `attach` or `reply`
([SESSION-38](sessions.md#SESSION-38)).

**Why.** If detaching ended the turn, closing a laptop would cancel work the person started with
`--bg` in order to keep. If a second process could resume the record, two processes would write one
conversation.

`verified-by: bravebot_cli::host::a_line_sent_as_the_prompt_is_drawn_is_taken`
`verified-by: bravebot_cli::plain::a_line_is_waited_for_before_what_asks_for_it_is_written`
`verified-by: bravebot_cli::background::an_attached_terminal_whose_input_ended_stops_though_the_session_sends_nothing`
`verified-by: bravebot_cli::background::bravebot_attach_leaves_after_a_detach_and_keeps_the_refusal_code`
`verified-by: bravebot_cli::running::detaching_from_a_session_that_holds_a_question_leaves_it_held`
`verified-by: bravebot_cli::background::a_session_that_never_answers_fails_the_attach_at_the_deadline`
`verified-by: bravebot_cli::background::a_session_that_trickles_bytes_without_a_newline_fails_at_the_same_deadline`
`verified-by: bravebot_cli::background::a_session_that_closes_without_answering_is_not_running`
`verified-by: bravebot_cli::host::both_readers_frame_a_line_the_same_way`
`verified-by: bravebot_cli::background::a_stream_that_cannot_be_read_without_waiting_fails_the_attach_and_makes_no_read`
`verified-by: bravebot_cli::background::a_wait_that_cannot_be_moved_after_ok_fails_the_attach`
`verified-by: bravebot_cli::background::a_stream_whose_mode_cannot_be_changed_for_the_read_fails_the_attach_as_unreachable`
`verified-by: bravebot_cli::background::a_session_that_answers_ok_and_closes_fails_where_no_wait_can_be_set`
`verified-by: bravebot_cli::background::after_ok_the_only_wait_left_is_the_poll_and_idle_time_is_not_bounded_by_the_deadline`
`verified-by: bravebot_cli::background::the_words_a_session_answers_with_are_told_as_they_were_before_the_deadline`
`verified-by: bravebot_cli::host::a_peer_that_closed_without_answering_is_heard_as_closed`
`verified-by: bravebot_cli::host::a_line_written_before_the_peer_closed_is_heard_whole`
`verified-by: bravebot_cli::host::a_line_cut_short_by_the_peer_closing_is_heard_as_closed`
`verified-by: bravebot_cli::host::a_line_that_completes_after_the_deadline_is_timed_out`
`verified-by: bravebot_cli::host::a_trickled_line_is_read_until_the_deadline_and_no_longer`
`verified-by: bravebot_cli::host::a_pause_that_outlasts_the_deadline_is_followed_by_no_read`
`verified-by: bravebot_cli::running::an_attach_to_a_session_that_never_answers_fails_at_the_deadline_and_says_so`

<a id="BG-10"></a>
### BG-10: a reply is the next prompt and answers nothing that was asked

`bravebot reply <id> "text"` sends the text as the session's next prompt. The text is the person's
own typed line and it starts a turn as a typed prompt does. A session that is `stopped` or
`interrupted` is started again first ([BG-8](#BG-8)).

A reply is refused while the session is `working` or `needs input`, and says to wait, or to attach.
For `interrupted` the terminal says, before it starts, that the interrupted turn is not repeated
([BG-12](#BG-12)). It does not read standard input: a prompt that arrived on a pipe is untrusted
input and is not a line a person typed.

A reply never answers a held prompt, including a question the planner asked.

`bravebot reply` waits for the process to answer `ok`, `working`, `needs-input` or `stopping`
([BG-13](#BG-13)), and the wait ends at one fixed deadline of ten seconds,
counted from just before the request is written. The write of the request is not bounded, as the
write of the first line of an attachment is not ([BG-9](#BG-9)). The deadline covers the whole read
of the answer's first line, so a process that sends bytes and never ends the line is cut off at the
same time as one that sends nothing, and each byte received leaves the deadline where it was. The
read is the one `bravebot attach` makes. It reads the socket without waiting, pausing for at most
ten milliseconds between reads, so a terminal that was suspended and resumed after the deadline makes
no read that waits. There are three outcomes:

- The deadline passes. `reply` closes the connection and fails with a sentence that names the
  session and says it did not answer the prompt in time. It does not say the prompt was not taken,
  tries nothing again, starts no process and changes no record.
- The socket cannot be made to read without waiting. `reply` fails with a sentence that names the
  session and gives the reason it could not be reached, and makes no read.
- The process closes the connection with no whole line, including after part of a line, or sends a
  line that is too long or is not text. `reply` says the session did not take the prompt, at once
  and not at the deadline.

`reply` drops the stream after the line is read and does not put the socket back to waiting, so a
refusal of that change by a peer that has answered `ok` and closed cannot turn a reply that was
taken into a failure.

The process reads the reply under a deadline too: the secret, the word and the text have to be whole
within five seconds of the connection, however their bytes arrive ([BG-15](#BG-15)).

**Why.** An answer is to something put in front of the person who gives it. A reply is typed without
the prompt on screen, so it could be taken for an answer to a write or a run it never showed. A
process that never ends its answer would otherwise hold the terminal for as long as it sent a byte
in each wait, and a wait counted for each read would say the session had not taken a prompt that it
had not yet answered.

`verified-by: bravebot_cli::background::a_session_that_takes_the_reply_and_stays_silent_fails_at_the_deadline_and_says_so`
`verified-by: bravebot_cli::background::a_session_that_trickles_bytes_without_a_newline_fails_the_reply_at_the_same_deadline`
`verified-by: bravebot_cli::background::a_stream_that_cannot_be_read_without_waiting_fails_the_reply_and_makes_no_read`
`verified-by: bravebot_cli::background::a_session_that_closes_without_a_whole_answer_is_told_as_not_sent_and_not_as_silent`
`verified-by: bravebot_cli::background::a_session_that_answers_ok_and_closes_has_taken_the_reply`
`verified-by: bravebot_cli::running::a_reply_to_a_session_that_never_answers_fails_at_the_deadline_and_says_so`

<a id="BG-11"></a>
### BG-11: a person can stop a session, and there is one supervisor per account

`bravebot sessions stop <id>` stops a turn that is running, then ends the process and sets the state
to `stopped`. The record is kept and is resumable. No session is without a way to be stopped.

The desktop app's chat list shows a chat whose record a background process holds as running in the
background. It does this while that process's state ([BG-6](#BG-6)) is `working`, `needs input` or
`idle`. The bridge's `session.list` gives each chat that state word, or nothing for a chat with no
roster entry, and gives no other fact about the process. The chat's right-click menu offers Stop
Background Session and does not offer Open. Stop Background Session asks the bridge's
`session.background.stop` with the chat's whole id. The bridge stops the session as `bravebot
sessions stop` does, through the same roster call with the same five-second wait, and keeps the
record. It answers `stopped`, or `not-running` for an entry whose process had already ended, or no
such session for an id with no entry. A stopped chat opens again from the list, as a stopped session
is resumed.

There is one supervisor per account. A terminal that starts a session ([BG-2](#BG-2)), for the first
time or again, starts the supervisor once that session's process is alive, unless one is running.
It watches every process it finds alive and ends when none is. A supervisor already running is found
through the lock on `supervisor.lock` in `~/.bravebot/jobs/`, which the kernel releases however the
supervisor ends, and a second one ends at once. A supervisor about to end lets go of the lock and
looks at the roster once more, so a process that became alive in that moment is watched by it or by
the supervisor its terminal started. `bravebot sessions` reads the roster and needs no supervisor.

**Why.** Work nobody is watching has to be stoppable by the person who started it. A supervisor that
stays after its last session is a standing process the person did not ask for.

`verified-by: bravebot_session::stopping_a_job::stopping_ends_a_running_process_and_records_it`
`verified-by: bravebot_cli::running::sessions_stop_marks_a_dead_entry_stopped_and_refuses_an_unknown_id`
`verified-by: bravebot_cli::running::a_session_a_person_stops_stays_stopped_with_a_supervisor_running`
`verified-by: bravebot_cli::running::a_second_supervisor_ends_at_once_and_leaves_the_first_running`
`verified-by: bravebot_cli::running::a_session_started_from_a_terminal_is_watched_by_a_supervisor_that_ends_with_it`
`verified-by: bravebot_cli::supervisor::a_second_supervisor_finds_the_first`
`verified-by: bravebot_cli::supervisor::a_claim_made_while_the_lock_is_looked_at_is_tried_again`
`verified-by: bravebot_cli::supervisor::a_claim_made_while_another_supervisor_runs_is_refused`
`verified-by: bravebot_cli::supervisor::the_supervisor_is_done_when_nothing_is_alive`
`verified-by: bravebot_cli::supervisor::a_process_that_comes_alive_is_watched_within_a_few_ticks`
`verified-by: bravebot_cli::background::the_supervisor_is_started_as_the_hidden_command_from_the_root`
`verified-by: bravebot_session::jobs::the_supervisors_lock_is_not_an_entry_of_the_roster`
`verified-by: bravebot_ui_bridge::backgrounding::session_list_says_which_chats_a_background_process_holds`
`verified-by: bravebot_ui_bridge::backgrounding::a_chat_handed_to_the_background_is_stopped_from_the_window_and_keeps_its_record`
`verified-by: bravebot_ui_bridge::backgrounding::stopping_a_background_session_that_is_not_running_says_so_and_an_unknown_id_is_no_such_session`
`verified-by: bravebot_ui_bridge::background::a_stop_answers_stopped_or_not_running`
`verified-by: bravebot_ui_bridge::background::a_stop_of_an_id_with_no_entry_is_no_such_session`
`verified-by: bravebot_ui_bridge::background::a_stop_that_fails_is_internal_with_a_sentence`
`verified-by: bravebot_ui_bridge::background::a_stop_of_a_dead_entry_marks_it_stopped`
`verified-by: by-construction (the desktop renderer is not a crate this workspace compiles, so ui/scripts/ux-state.test.mjs asserts that listSessions marks a chat with no open window whose state is working, needs-input or idle as running in the background and leaves a stopped, interrupted or absent state unmarked, and ui/scripts/commands.test.mjs asserts that such a row's menu holds Stop Background Session and not Open, that the router sends the chat's id to stopBackground, and the Stopped, Not running and problem notices each answer of session.background.stop gives; ui/scripts/drive-background.mjs stops a handed-over chat in a real window, finds it stopped in bravebot sessions, and opens it again; make check-ui runs the tests)`

<a id="BG-12"></a>
### BG-12: a process that ends between turns is restarted, and one that ends in a turn is not repeated

A process that ends while the state it last wrote is `idle` is started again by the supervisor, at
most three times in an hour, asking. After that it is left, and its state
reads `stopped` ([BG-6](#BG-6)). A process that ends while that state is `working` or `needs input`
is not started again: its state reads `interrupted`, the turn it was running is not run again, and
the prompt it held is gone. A process that a person stopped, or that ended itself and wrote
`stopped` ([BG-13](#BG-13)), is not started again either.

The supervisor starts only a process it found alive, so a session that ended while no supervisor was
running, or before it started, stays as it is. A stop marks the entry before it signals the process
and removes the mark after the entry reads as stopped, so a supervisor that sees a process end finds
either the mark or the entry saying `stopped`. A process that was started again has a short time to
become alive before it counts as having ended again.

A start again is not a start in the sense of [BG-2](#BG-2): it carries no prompt, so no turn
begins, and the record it resumes is one a person started. It opens idle, from that record. The
process has the environment the supervisor was started with.

The first turn after an `interrupted` session is a reply or an attach. The planner is told, by the
driver, that the earlier turn ended without finishing, and not what it had done.

**Why.** Running the turn again would repeat its writes and commands, and some of them are not safe
to repeat. The person who comes back sees the state and decides.

`verified-by: bravebot_cli::supervisor::a_process_that_ends_idle_is_started_again_and_one_never_seen_alive_is_not`
`verified-by: bravebot_cli::supervisor::a_process_that_ends_in_a_turn_or_a_question_is_not_started_again`
`verified-by: bravebot_cli::supervisor::a_process_is_started_again_three_times_in_an_hour`
`verified-by: bravebot_cli::supervisor::a_process_that_keeps_ending_is_given_up_on_after_three_starts`
`verified-by: bravebot_cli::supervisor::a_process_started_again_is_given_time_to_come_up`
`verified-by: bravebot_cli::supervisor::a_process_a_person_stopped_is_not_started_again`
`verified-by: bravebot_session::stopping_a_job::a_stop_marks_the_entry_from_before_the_process_ends_until_it_reads_as_stopped`
`verified-by: bravebot_session::stopping_a_job::a_stop_that_cannot_end_the_process_leaves_no_mark`
`verified-by: bravebot_session::stopping_a_job::a_stop_whose_entry_cannot_be_written_keeps_its_mark`
`verified-by: bravebot_cli::supervisor::a_restart_does_not_replace_the_line_a_terminal_is_starting_the_process_with`
`verified-by: bravebot_cli::running::a_session_killed_while_idle_is_started_again_idle_with_its_conversation`
`verified-by: bravebot_cli::running::a_session_killed_while_it_holds_a_question_is_not_started_again`
`verified-by: bravebot_cli::running::a_session_killed_while_idle_four_times_is_started_again_three_times_and_then_left`
`verified-by: bravebot_cli::running::a_process_that_starts_clears_the_mark_of_a_stop_that_never_finished`
`verified-by: bravebot_cli::running::a_reply_from_a_terminal_starts_an_interrupted_session_and_the_planner_is_told`
`verified-by: bravebot_cli::running::a_session_started_after_an_interruption_tells_the_planner_and_one_after_a_stop_does_not`

<a id="BG-13"></a>
### BG-13: an idle session is stopped after an hour and wakes on the next reply

A process with no turn running, no held prompt, no attached terminal, no loop and no watch for an
hour ends, and its state is `stopped`. The hour starts when the process last began waiting for a
prompt or when the last terminal left, whichever is later. A reply or an attach starts it again from
the record.

A reply or an attach that reaches the process once it has ended its wait is refused, so a prompt is
never taken by a process that will not read it. Asked again once the session is `stopped`, it starts
the session again.

A loop or a watch does not survive its process, so a session holding one is not idle.

The hour is a constant of the host process. A build with the `test-hosts` feature, which a release
build refuses to compile (`crates/config/src/lib.rs`), reads `BRAVEBOT_TEST_BG_IDLE_MILLIS` for a
shorter wait in milliseconds, so a test can run the real `__bg-host` process to its idle end. The
value is a number a test chose and nothing that decides from a file, a reply or a page reads it.

**Why.** A background session with nothing to do should not hold a model client, a language server
and memory for as long as the machine is on. Stopping a session with a loop would silently end the
loop.

`verified-by: bravebot_cli::host::an_idle_session_ends_and_refuses_what_it_would_not_read`
`verified-by: bravebot_cli::host::the_end_of_an_idle_session_is_the_end_of_its_input`
`verified-by: bravebot_cli::host::a_held_question_does_not_run_out_the_idle_time`
`verified-by: bravebot_cli::host::the_idle_time_starts_when_the_terminal_leaves`
`verified-by: bravebot_cli::host::a_terminal_that_went_away_does_not_hold_the_session_open`
`verified-by: bravebot_cli::host::a_reply_that_was_taken_is_read_even_after_the_time_is_up`
`verified-by: bravebot_cli::host::the_idle_time_is_counted_from_the_prompt_being_asked_for`
`verified-by: bravebot_cli::plain::a_hosted_session_idle_for_its_time_ends_and_is_recorded_stopped`
`verified-by: bravebot_cli::running::a_reply_from_a_terminal_starts_a_stopped_session_with_it`
`verified-by: bravebot_cli::running::an_attach_from_a_terminal_starts_a_stopped_session`
`verified-by: bravebot_cli::host::a_hosted_session_waits_an_hour_before_it_ends`
`verified-by: bravebot_cli::host::a_session_that_has_ended_its_wait_tells_a_reply_and_an_attach_it_is_stopping`
`verified-by: bravebot_cli::background::a_reply_answered_stopping_is_a_failure_and_only_ok_is_not`
`verified-by: bravebot_cli::background::an_attach_answered_stopping_is_a_failure_and_only_ok_joins`
`verified-by: bravebot_cli::running::a_reply_refused_as_stopping_starts_the_session_when_it_is_asked_again_once_stopped`
`verified-by: bravebot_cli::running::an_attach_refused_as_stopping_says_to_attach_again_and_joins_nothing`
`verified-by: bravebot_cli::running::a_host_process_idle_for_its_time_with_nobody_attached_ends_and_is_recorded_stopped`

<a id="BG-14"></a>
### BG-14: a background session in a git repository works in a checkout of its own

`--bg` and `/bg`, run in a git repository, make a checkout for the session before its first turn, in
the way a delegate's checkout is made ([checkouts.md](checkouts.md)), and the session works in it:
its file tools reach it, and its programs start in it. The session keeps the checkout, the record
lists it, and a person removes it as they remove any other. A running session holds the checkout's
lock, so the opening sweep ([CHECKOUT-16](checkouts.md#CHECKOUT-16), built for Unix)
does not take it.

Outside a git repository the session works in the directory it was started in. The list shows the
directory, and two background sessions started there write to the same files.

**Why.** Two sessions editing and building in one tree wait on each other's build directory and
report failures the other caused. A session that nobody is watching is the one whose edits the
person has not seen arrive in their tree.

`verified-by: none`

<a id="BG-15"></a>
### BG-15: the socket answers only a client that holds the session's secret

The process makes a secret of 256 random bits before it binds its socket, and keeps it in a file
beside the socket that only the person's account can read. The first line a client sends is that
secret. A connection whose first line is anything else, whole or part of it, longer than it or empty,
is closed without an answer, before another line is read as a request and before an attach is
registered for it. The secret is new for every process. It is removed when the process ends of its
own accord, and one that is killed leaves it until the next process for the session replaces it.
`bravebot attach` and `bravebot reply` read it and send it. The comparison looks at every byte of
the secret whatever the first difference is.

The process reads a client's request under one deadline of five seconds, counted from when the
connection is taken up. The request is the secret, the word that says what the client wants, and the
lines that word takes: the text of a `reply`, or the sender, the label and the text of a `message`.
The deadline covers all of them, so a client that sends a byte at a time and never ends a line, or a
line at a time and never finishes the request, is closed at the same time as one that sends nothing,
and a client that does not hold the secret gets no longer than one that does. A client that is closed
is not answered and nothing it sent is acted on. The socket is read without waiting, as the client
side reads its answer ([BG-9](#BG-9)), so a socket that cannot be made to return at once is not read,
and a socket whose write wait of five seconds cannot be set is closed before anything is read from it,
because a write to a terminal that has stopped reading would wait with no bound. After `attach` is
accepted, what the terminal sends is read with no deadline, as it is typed.

The mode of the socket is not what keeps a program out. Where the kernel cannot stop a confined
program from connecting to a socket by its path (Landlock below ABI 9, [SANDBOX-3](sandboxing.md#SANDBOX-3)),
a program confined to its working directory could otherwise send `reply` and have a line
taken as the person's next prompt, or `attach` and answer a held prompt. The state directory is
denied to every stage on every platform ([SANDBOX-12](sandboxing.md#SANDBOX-12)), so a confined
program cannot read the secret.

**Why.** A file mode applies to the file, and a program of the same user that is allowed to connect
passes it. Only a thing the confined program cannot read can tell the person's terminal from it.

`verified-by: bravebot_cli::running::a_connection_without_the_sessions_secret_gets_nothing_from_it`
`verified-by: bravebot_cli::host::a_client_without_the_secret_is_closed_unanswered_and_unread`
`verified-by: bravebot_cli::host::a_client_with_the_secret_is_served`
`verified-by: bravebot_cli::host::a_client_that_sends_a_byte_at_a_time_or_none_is_let_go_at_the_same_deadline`
`verified-by: bravebot_cli::host::a_request_has_one_time_for_all_its_lines_and_not_one_for_each`
`verified-by: bravebot_cli::host::a_socket_whose_write_wait_cannot_be_set_is_not_served`
`verified-by: bravebot_cli::host::a_session_that_has_ended_leaves_no_secret_behind`
`verified-by: bravebot_session::jobs::the_secret_of_a_process_is_random_private_and_replaced_each_time`
`verified-by: bravebot_session::jobs::only_the_whole_secret_is_the_secret`

<a id="BG-16"></a>
### BG-16: on a terminal, `bravebot sessions` is a list grouped by state, and a row attaches

Where standard input, standard output and standard error are all terminals, `bravebot sessions`
with no other word than `--cwd <path>` opens a full-screen list of the roster. It groups sessions under a heading for their state
([BG-6](#BG-6)), in the words and the order the Sessions screen gives the same statuses
([SCREEN-16](sessions-screen.md#SCREEN-16)): `needs input`, `interrupted`, `working`, `ready` (which
BG-6 calls `idle`), `stopped`. A heading
carries the number of sessions under it, and a state no session is in has none. Within a state the
most recently written session is first. When the roster is empty nothing opens, and the line
[BG-5](#BG-5) prints is printed. Anywhere else, and with `--json`, `bravebot sessions` prints as
[BG-5](#BG-5) says. Standard error is among the three because `attach` says on it why a session
cannot be started.

A row shows the start of the session's id, its name, how long since it was last written, and its state
with the word for the kind of prompt held where one is. The rows are made from the tasks of the
Sessions screen's listing, so the name, the state and the time are those the screen shows for the
session. A name of more than 28 columns is cut with an
ellipsis. On a screen too narrow for the rest of the row the name is cut further, to no fewer than 8 columns, so
the time and the state after it stay on the screen. Below the list, the working directory and the
last prompt the person typed are shown for the session under the cursor. These are fields of a
[BG-5](#BG-5) line and the list draws no others: no reply, tool result, file content, command output
or question text. Control characters are pictured as they are in a line.

The list reads the roster again once a second, whatever keys arrive in between. A session whose state changed moves under the
heading for its new state, and the cursor stays on that session. If the cursor's session has left
the roster, the cursor goes to the row now in its place, or to the last row.

Up and Down, and `k` and `j`, move the cursor and stop at the ends. Enter leaves the list and
attaches to the session under the cursor as `bravebot attach` does ([BG-9](#BG-9)), starting a
`stopped` or `interrupted` session again as `attach` does. When the person types `/detach` in that
attachment, the list opens again: the roster is read again, the cursor is on the same whole id if
that session is still in the roster and on the first row if not, and what was typed during the
attachment and not yet read is dropped, so none of it is taken as a key of the list. The list keeps
the `--cwd` limit it was opened with. Nothing else opens it again: the end of the terminal's input,
a connection that closed, a session that ended and an attachment that could not be made leave for
the shell as `bravebot attach` does, and so does `bravebot attach <id>` run directly. Only the line
the person typed decides this, and nothing the session sent. When the roster is empty on reopening,
the line of [BG-5](#BG-5) is printed. Escape, `q` and Ctrl-C leave and do
nothing else. No other key does anything, and a key with a modifier is not the key without it, so no
key in the list answers a held prompt, sends a reply or stops a process ([BG-7](#BG-7),
[BG-10](#BG-10), [BG-11](#BG-11)). A terminal that cannot be taken, or fails while the list is open,
gets a line on standard error saying why, and then the lines of [BG-5](#BG-5).

`bravebot sessions --cwd <path>` without `--json` opens the same list limited as [BG-5](#BG-5) says.
The limit is applied to the roster on every read, before the sessions are grouped, so the headings
and their counts are those of the limited sessions, and a session that starts under the directory
while the list is open appears on the next read. When no session is under the directory nothing
opens, and the line of BG-5 is printed.

**Why.** Many sessions are listed at once, and the ones waiting on the person are the ones to find
first. The state of the process ([BG-6](#BG-6)) is a fact, so grouping by it reads no content. The
cursor follows the session because the list changes under it, and Enter has to attach to the session
the person was looking at. The list starts no process and answers nothing: `attach` is the one way
in, so the mode ([BG-8](#BG-8)) and a held prompt ([BG-7](#BG-7)) are as they are for any attach.

`verified-by: bravebot_tui::sessions_view::sessions_are_drawn_under_a_heading_for_their_state_in_a_fixed_order`
`verified-by: bravebot_tui::sessions_view::the_headings_are_in_the_order_and_the_words_of_the_sessions_screens_statuses`
`verified-by: bravebot_tui::sessions_view::a_state_no_session_is_in_has_no_heading`
`verified-by: bravebot_tui::sessions_view::the_cursor_and_enter_follow_the_drawn_order_and_not_the_roster_order`
`verified-by: bravebot_tui::sessions_view::the_directory_and_prompt_shown_are_those_of_the_row_under_the_cursor`
`verified-by: bravebot_tui::sessions_view::a_refresh_keeps_the_cursor_on_its_session_when_the_session_changes_group`
`verified-by: bravebot_tui::sessions_view::a_session_gone_from_the_roster_leaves_the_cursor_on_a_row`
`verified-by: bravebot_tui::sessions_view::only_enter_attaches_and_only_escape_q_and_ctrl_c_leave`
`verified-by: bravebot_tui::sessions_view::the_arrows_and_j_and_k_each_move_the_cursor_and_stop_at_the_ends`
`verified-by: bravebot_tui::sessions_view::a_list_longer_than_the_screen_scrolls_to_keep_the_cursor_row_drawn`
`verified-by: bravebot_tui::sessions_view::moving_up_a_long_list_moves_the_cursor_before_it_scrolls`
`verified-by: bravebot_tui::sessions_view_theme::a_theme_that_paints_the_frame_paints_the_whole_list`
`verified-by: bravebot_cli::background::the_rows_of_an_open_list_are_limited_again_on_each_read`
`verified-by: bravebot_cli::background::a_detach_from_a_session_chosen_in_the_list_opens_the_list_on_that_session_again`
`verified-by: bravebot_cli::background::an_attachment_that_did_not_end_in_a_typed_detach_ends_the_command`
`verified-by: bravebot_cli::background::a_list_left_after_a_detach_ends_the_command`
`verified-by: bravebot_cli::background::a_typed_detach_ends_the_attachment_as_detached_and_is_not_sent`
`verified-by: bravebot_cli::background::the_end_of_input_without_a_detach_ends_the_attachment_as_left`
`verified-by: bravebot_cli::background::a_session_that_closes_its_socket_ends_the_attachment_as_left`
`verified-by: bravebot_cli::background::a_line_that_is_not_only_a_detach_is_sent_on_and_does_not_detach`
`verified-by: bravebot_tui::sessions_view::a_list_opened_after_a_detach_selects_the_session_left_or_the_first_row`
`verified-by: bravebot_cli::background::the_list_opens_only_for_no_other_word_on_three_terminals`
`verified-by: bravebot_tui::sessions_view::an_empty_roster_says_there_are_no_sessions`
`verified-by: bravebot_tui::sessions_view::a_list_that_fits_again_is_drawn_from_its_top`
`verified-by: bravebot_tui::sessions_view::moving_up_to_the_first_row_of_a_group_shows_its_heading`
`verified-by: bravebot_tui::sessions_view::a_name_of_more_than_28_columns_is_cut_so_the_columns_after_it_stay_on_the_screen`
`verified-by: bravebot_tui::sessions_view::a_screen_too_narrow_for_the_row_cuts_the_name_further_and_then_stops_at_8_columns`
`verified-by: bravebot_cli::background::the_list_opens_only_for_no_other_word_on_three_terminals`
`verified-by: bravebot_cli::background::a_session_is_grouped_by_the_state_of_its_process_and_not_the_one_it_last_wrote`
`verified-by: bravebot_cli::background::a_row_holds_the_whole_id_and_the_start_of_it_and_names_the_kind_of_a_held_prompt`
`verified-by: bravebot_cli::background::a_control_character_in_what_was_typed_cannot_reach_any_field_of_a_row`
`verified-by: bravebot_cli::running::sessions_lists_an_entry_with_no_process_as_interrupted`

<a id="BG-17"></a>
### BG-17: the desktop app lists the roster grouped by state, and a row only copies the attach command

The desktop app shows the roster, across every project, in a section of its sidebar headed
"Background sessions". The section is not shown while the roster is empty. Its rows, their order
and their headings are those of [BG-16](#BG-16): rows made from the tasks of the Sessions screen's
listing, under a heading for each state in the words and the order of BG-16, with the number of
sessions under each heading, no heading for a state no session is in, and the most recently written
session first within a state. A row shows the start of the session's id, its name, how long since
it was last written, and its state with the word for the kind of prompt held where one is. A name
of more than 28 columns is cut with an ellipsis. Below the list, the working directory and the last
prompt the person typed are shown for the selected session.

These are fields of a [BG-5](#BG-5) line, and the section draws no others: no reply, tool result,
file content, command output or question text. Control characters are pictured as they are in a
line. The app takes the rows from the bridge, which builds them from the roster as the terminal
list does, and draws no field the bridge did not send.

The section reads the roster again once a second while it is shown. A session whose state changed
moves under the heading for its new state, and stays selected if it was selected.

A row does not attach, reply, stop or start a process, and answers no held prompt ([BG-7](#BG-7),
[BG-9](#BG-9), [BG-10](#BG-10), [BG-11](#BG-11)). Its one action copies the line
`bravebot attach <id>`, with the start of the id that the row shows, so the person can attach from
a terminal.

**Why.** Attaching is done in a terminal ([BG-9](#BG-9)), and a `stopped` or `interrupted` session
is started again only by a terminal's `attach` or `reply` ([BG-2](#BG-2)). The desktop app finds a
session and gives the person the command that opens it. With the rows and the words of BG-16, a
session is named and placed the same way in both front ends.

`verified-by: bravebot_ui_bridge::background::background_sessions_are_listed_in_state_order_and_most_recent_first_within_a_state`
`verified-by: bravebot_ui_bridge::background::background_groups_carry_the_terminal_heading_and_a_count`
`verified-by: bravebot_ui_bridge::background::background_state_words_are_the_terminal_row_words`
`verified-by: bravebot_ui_bridge::background::background_state_is_the_word_the_roster_json_uses`
`verified-by: bravebot_ui_bridge::background::a_background_row_carries_only_the_listed_fields`
`verified-by: bravebot_ui_bridge::background::an_empty_or_absent_background_roster_lists_no_sessions`
`verified-by: bravebot_session::listing::a_control_character_in_a_roster_row_is_pictured`
`verified-by: by-construction (the bridge sends the groups with their headings, order, counts and state words, which the tests above hold, and the desktop renderer is not a crate this workspace compiles, so ui/scripts/background-list.test.mjs holds that it reads the sessions in the order sent and the copied line; ui/scripts/drive-background-sessions.mjs drives the section in a real window against a mocked background.list: the headings and counts, a row's id, name, time and state, the 28-column cut, the selected row's directory and prompt, the selected row moving under its new heading, the copy button as its only action writing bravebot attach and the short id, every row and the copy button sending the bridge nothing but background.list so no row control starts, replies to or stops a session, no reads while the list is hidden, and no section while the roster is empty)`

<a id="BG-18"></a>
### BG-18: `sessions rm` drops a stopped or interrupted session's roster entry, and refuses a running one

`bravebot sessions rm <id>` removes the entry `<id>` names from the roster: the whole of its
directory under `~/.bravebot/jobs/` (BG-4), nothing else. It is refused, naming the session and the
command to use instead, while a process holds the entry's lock, which is the session reading
`working`, `needs input` or `idle` (BG-6), and nothing is removed. A `stopped` or `interrupted`
entry, where nothing holds the lock, is removed either way: what decides is whether a process is
running and not which of the two dead words the state happens to read as. An id that names no
entry, and one `rm` just removed, are both told there is no such session.

The record a session resumes from is kept apart from the roster (BG-4, [sessions.md](sessions.md)),
so removal never reaches it: `--resume` and `bravebot sessions import` go on finding and reading
what they did before `rm`, from a process this id no longer starts in the background. A checkout a
session made for itself ([BG-14](#BG-14), not built) is not removed by this either, since nothing
here is a file tool and nothing reads what a checkout holds.

**Why.** A roster with no way to remove an entry only grows. Refusing a running session keeps that
decision with `stop`, which already asks it of the process, and limits `rm` to telling the roster
to forget a directory nothing is using, so it cannot be made to kill running work to make room in
a list.

`verified-by: bravebot_session::jobs::a_live_entry_refuses_removal_and_a_dead_one_is_removed_whole`
`verified-by: bravebot_session::jobs::an_interrupted_entry_is_removed_the_same_as_a_stopped_one`
`verified-by: bravebot_cli::running::sessions_rm_refuses_a_running_session_and_removes_a_stopped_one`

<a id="BG-19"></a>
### BG-19: `logs` prints what is kept, without attaching, and starts nothing

`bravebot logs <id>` connects to the socket of a running session with its secret ([BG-15](#BG-15))
and asks for what is kept for a late terminal to replay ([Known costs](#known-costs)), then prints
it and exits. It never takes the terminal, never sends a line to the session and reads nothing
from standard input, so it is a read of what the process already holds and neither a second way to
reply ([BG-10](#BG-10)) nor a way to answer a held prompt ([BG-7](#BG-7)), both of which stay
`attach`'s alone. Standard output is the kept bytes and nothing else: pictured, with the line
breaks kept, where standard output is a terminal, so a control character among them cannot move
the cursor or recolour the screen it is read on, the way a line of [BG-16](#BG-16) is drawn; written
to a pipe or a file, the exact bytes, so a script capturing `logs` gets back what the session wrote
and not a copy of it ([CLI-5](cli.md#CLI-5)).

A session that is `stopped` or `interrupted` ([BG-6](#BG-6)) is told so in a sentence and nothing
of it is printed: `logs` never starts it, unlike `attach` and `reply` ([BG-9](#BG-9),
[BG-10](#BG-10)), because what such a session kept ended with its process and there is nothing
left to connect to and ask. Both the sentence and the choice to print it come from `live`, a fact
the roster reports about the process, and from the id the person typed; neither ever comes from a
byte the session wrote.

`logs` waits under one deadline for the whole exchange, the same ten seconds `attach` allows for
its first answer ([BG-9](#BG-9)), counted from just before the secret is sent and covering the
acknowledgement and every byte of the backlog that follows it, up to the connection closing. Each
byte received leaves the deadline where it was, so a session that trickles the backlog without ever
closing the connection is cut off at the same point as one that sends nothing. When the deadline
passes before the exchange is whole, `logs` says the session did not answer, starts nothing and
changes no record. A session that closes the connection before the acknowledgement is reported as
not running, whatever it sent before closing.

**Why.** Checking on a session, or capturing what it wrote in a script, needs a way to read it that
does not take over the terminal and does not start a session the person meant to leave stopped.
Printing the kept tail is already what a late terminal is given on `attach` ([Known
costs](#known-costs)); `logs` is that same read, asked for on its own and answered by this process
rather than by starting another.

`verified-by: bravebot_cli::background::a_session_that_never_answers_the_logs_request_fails_at_the_deadline_and_says_so`
`verified-by: bravebot_cli::background::a_session_that_closes_without_acknowledging_is_not_running`
`verified-by: bravebot_cli::background::a_session_that_acknowledges_and_kept_nothing_answers_with_nothing`
`verified-by: bravebot_cli::background::a_session_that_kept_something_gives_the_whole_of_it`
`verified-by: bravebot_cli::background::a_session_that_trickles_the_backlog_without_closing_fails_at_the_deadline`
`verified-by: bravebot_cli::background::control_characters_are_pictured_on_a_terminal`
`verified-by: bravebot_cli::background::a_pipe_or_a_file_gets_the_exact_bytes`
`verified-by: bravebot_cli::background::logs_is_refused_without_exactly_one_id`
`verified-by: bravebot_cli::running::logs_on_a_stopped_session_starts_nothing_and_says_so`
`verified-by: bravebot_cli::running::bravebot_logs_prints_what_a_running_session_kept_without_attaching`

<a id="BG-20"></a>
### BG-20: `--plain` joins the session running in its directory

`bravebot --plain`, where exactly one session is running whose entry names the working directory,
says which session it is joining and that `--plain --fresh` starts a new one, and attaches to it as
`bravebot attach <id>` does ([BG-9](#BG-9)). Where several are running there it attaches to none,
names their ids and fails on the status a bad argument gets ([CLI-6](cli.md#CLI-6)). Where none is, it starts a session in
lines as before ([CLI-14](cli.md#CLI-14)), and one that is `stopped` or `interrupted`
([BG-6](#BG-6)) is neither joined nor started again. A session is running while a process holds its
entry's lock, whatever it is doing.

Two paths name the same directory where both resolve to the same one when the line is typed, so a
link to the directory matches it. A directory above or beneath it does not. An entry whose path is
relative or no longer resolves matches nothing. Neither does one whose path holds the replacement
character (U+FFFD): an entry holds its directory as text, so a path that was not text is stored with
that character in it and can spell a different directory.

`--fresh`, written after `--plain`, starts a new session and reads no roster. An incognito session
([incognito.md](incognito.md)) reads none either and starts, and so does a system that runs no
background session (BG-1). A line whose standard input is not a terminal is refused, as for any
session in lines, and attaches to nothing.

A running session works under what it was started with. So a line that would join one and carries
a flag that joining would not apply (`--agent`, `--dangerously-skip-permissions`, a flag that
replaces or adds to the system prompt, or one of those `--bg` refuses) attaches to nothing. It says
which session is running and which flag joining would not apply, and starts a new session with the
flag.

Which session is joined is settled from the roster's ids, directories and locks alone. No name, no
prompt and no other byte of an entry chooses it or is printed by the sentences above, and no part of
it reaches a planner.

**Why.** A person who goes back to the directory a session is working in wants that session, and
otherwise has to list the sessions and copy an id to reach it. Two sessions there leave the choice
to the person: joining the newer one would send a prompt to a session they did not pick. Joining
one while dropping `--agent` or a flag that narrows what a session may do would run the person's
words under rules they did not ask for. A new session applies the flag, so refusing the line would
only make the person type it again with `--fresh`.

`verified-by: bravebot_session::jobs::a_running_session_is_found_by_its_directory_and_nothing_else_is`
`verified-by: bravebot_session::jobs::a_session_in_a_directory_that_is_not_text_is_not_found_from_its_lookalike`
`verified-by: bravebot_cli::running::a_plain_session_joins_the_one_running_in_its_directory_unless_fresh_or_incognito`
`verified-by: bravebot_cli::running::a_plain_session_starts_its_own_where_nothing_runs_in_its_directory`
`verified-by: bravebot_cli::running::a_plain_session_joins_neither_of_two_and_none_with_a_flag_it_would_drop`
`verified-by: bravebot_cli::running::a_piped_plain_session_is_refused_and_joins_nothing`

## What this changes in other specs

None of the following is true of a build that has no background sessions, and each is marked where
it is stated.

- **A delegate ends with the turn that started it.** That holds inside a background session
  unchanged: its turn does not answer while a delegate is working. What outlives the terminal is the
  session's process, and a turn that has not ended is not a delegate outliving one.
  [delegation.md](delegation.md) says so beside that clause.
- **A checkout is a delegate's.** A background session's checkout is made the same way and is the
  session's own. [checkouts.md](checkouts.md) says so in its scope.
- **A session ends with its terminal, and no process holds a record.** Both are statements about a
  session that is not a background one. [sessions.md](sessions.md) says so where it describes the
  record, and the state directory lists `jobs/` as proposed.
- **A message between sessions is specified apart.** [session-messages.md](session-messages.md) has a
  session's planner tell another's something, and starts no process and no turn, so BG-2 still holds.
  The question of whether to send one is held like every other ([BG-7](#BG-7)).
- **The info panel tells open sessions apart.** The list in [BG-5](#BG-5) tells the background ones
  apart and draws nothing the panel would not.
- **Where nobody can be asked, the answer is no** ([PROMPT-9](prompting.md#PROMPT-9)). Somebody can
  be asked of a background session, later, so it holds its prompts ([BG-7](#BG-7)) and declines none.

## Not decided

- **Whether attaching may change the mode.** [BG-8](#BG-8) fixes it for the process, so a session
  started asking stays asking, and a person who wants a session to write unasked has to start it
  from a foreground session already in that mode with `/bg`. Letting a mode change last until
  detach raises the question of what the session runs in after the person leaves.
- **Whether a loop, a goal or a watch goes with `/bg`.** The session in lines has none of the
  three, so `/bg` refuses while one is running and the person ends it or waits. Carrying one over
  means the background process arms it again from the record, and nothing records it yet.
- **Whether bypass is ever allowed.** Other tools refuse it until an interactive step accepts a
  disclaimer. Bravebot has no such step: the flag is the acceptance. [BG-8](#BG-8) refuses it.
- **Whether the checkout is made at the first edit rather than at the start.** A checkout at the
  start is made for sessions that never edit. One at the first edit moves the working directory
  during a session.
- **Whether a row can reply, stop or show more.** [BG-16](#BG-16) attaches and does nothing else.
  A row of the desktop app's list ([BG-17](#BG-17)) only copies the attach command, because the
  desktop app has no terminal to attach in. The desktop app's chat list stops a session from a
  chat's menu ([BG-11](#BG-11)).
  Replying from a row is not specified. Stopping from a row, and a list of more than the background
  sessions, are in [sessions-screen.md](sessions-screen.md), which opens from a terminal with Left over an
  empty box. Showing what a session last wrote would put bytes a session produced in the list, which
  [BG-5](#BG-5) keeps out.

## Known costs

- **A late terminal is given the end of the transcript.** The process keeps the last 256 KiB of what
  the session wrote, from the start of a line, for a terminal that attaches later. A prompt that is
  held is kept whole besides, with anything the session writes while it is held, until it is
  answered. The process holds as many bytes as the prompt has. A terminal that attaches then is sent
  all of them while the process's other requests wait, for as long as the terminal keeps reading and
  up to five seconds if it stops.
- **A standing process.** The supervisor and each session's process run for as long as a person
  leaves them. The supervisor is the only one that has no work to do, and it ends with its last
  session.
- **Asking is the only mode on the command line.** `--bg` cannot start a session that accepts edits,
  and a session stopped for idleness returns to asking. A person walking away from accept-edits work
  finds it waiting on the first write after a restart.
- **A process started again has the supervisor's environment.** Nobody is at a terminal when the
  supervisor starts a process again, so the process takes the environment the supervisor was
  started with, which is the environment of the terminal that ran the first `--bg` while it ran.
  A variable exported in a later terminal, or since removed from the first, does not reach it.
  Settings files and stored keys are read as they are at the time. The supervisor holds that
  environment without reading it.
- **A stop typed just after a crash can be undone.** A process that ended idle is started again
  within about half a second, and a stop typed after the process ended and before the new one is
  alive finds nothing to signal, writes `stopped`, and is followed by the process being alive and
  idle. `bravebot sessions` shows it idle and a second stop ends it.
- **A session that closes right after answering `ok` can fail the attach on macOS.** After `ok` the
  terminal sets its quarter-second wait, and macOS refuses that on a connection the process has
  already closed. `attach` then says it could not reach the session and joins nothing.
- **A session outside a repository shares its directory.** [BG-14](#BG-14) separates sessions only
  where git can.
- **A desktop chat with a live loop is handed over and its loops end with it.** The desktop's
  Continue in Background… ([CMD-34](commands.md#CMD-34)) counts a chat's watches and its goal and
  does not count its loops, which `/bg` counts, so the chat is closed with its loops live and the
  background session starts with none. A person who wants the loops to go on starts them again in
  the background session.
- **Unix first.** The attach channel is a socket in a directory only its owner can enter. Where that
  cannot be restricted, [BG-1](#BG-1) refuses a background session.
- **Lines need a pipe on a terminal.** `bravebot sessions` draws the list there, so a person who
  wants lines passes the output through a pipe, and a script reads `--json`.
- **The list attaches and does nothing else.** A person who wants to reply or stop leaves it and
  runs `bravebot reply` or `bravebot sessions stop`.
- **The list says a prompt is held and not what it is.** A person must attach to see whether it is
  one they would approve. The alternative is drawing the prompt's subject in the list, which is the
  text [BG-5](#BG-5) keeps out.
