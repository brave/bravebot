---
id: HOOK
title: Hooks
status: normative
governs:
  - crates/config/src/hooks.rs
  - crates/agent/src/hooks.rs
  - crates/agent/src/plugin_hooks.rs
  - crates/config/src/hooks_approved.rs
  - crates/tui/src/confirm/hook.rs
  - crates/agent/src/turn.rs
  - crates/agent/src/turn/hooked.rs
  - crates/agent/src/turn/result.rs
  - crates/agent/src/turn/delegate_end.rs
  - crates/agent/src/turn/setup.rs
  - crates/agent/src/turn/round_steps.rs
  - crates/agent/src/turn/prompts.rs
  - crates/agent/src/turn/task.rs
  - crates/agent/src/turn/sentences.rs
  - crates/agent/src/delegate.rs
  - crates/cli/src/main.rs
  - crates/cli/src/flags.rs
  - crates/cli/src/invocation.rs
  - crates/cli/src/plain.rs
  - crates/tui/src/app.rs
  - crates/tui/src/app/side_requests.rs
  - crates/agent/src/confirm.rs
  - crates/agent/src/permission_mode.rs
  - crates/ui-bridge/src/hooks.rs
  - crates/ui-bridge/src/bridge.rs
  - crates/ui-bridge/src/workers.rs
  - crates/ui-bridge/src/running.rs
  - crates/ui-bridge/src/looking.rs
  - crates/ui-bridge/src/acp.rs
  - crates/ui-bridge/src/bin/bravebot-rpc.rs
  - crates/ui-bridge/src/bin/bravebot-acp.rs
  - crates/ui-bridge/src/acp_loop.rs
  - crates/ui-files/src/main.rs
  - ui/src/shared/agent-settings.ts
  - ui/src/main/agent-settings.ts
  - ui/src/renderer/components/AgentSettings.tsx
documented-by: docs/website/docs/customize/hooks.md
---

## Scope

A command a person asked to have run when something happens: format after an edit, notify when a
turn is over. This file covers where one is declared, which moments exist, what a hook is handed,
what it may decide, what happens when one goes wrong, and who reads the declarations back.

What a hook is *not* is a way to write policy. Rules decided in advance about what to ask about and
what to refuse are [permissions.md](permissions.md), and they are rules rather than programs for
the reason the clauses below give: a program that decides is a program whose decision came from
whatever it read.

Running an ordinary subprocess because the planner asked for one is [tools/run.md](tools/run.md),
which is a different thing entirely: that one the model chooses, a person approves, and its output
comes back into the conversation.

## Clauses

<a id="HOOK-1"></a>
### HOOK-1: a hook is declared in the user's own state directory and nowhere else

Hooks are read from `hooks.json` in `~/.bravebot`, which is the directory holding what is the
user's own. No other file declares one, with one exception: the hooks file of a plugin the person
installed, which is read from that plugin's own directory under `~/.bravebot/plugins` and fires only
after the question HOOK-11 describes. A checkout carries no hooks, a directory somebody happens
to start a session in carries none, and there is no layer, no merge and no override: one file, in
one place, beside the plugin hooks that were installed and answered for, and where the platform
names no profile directory there are no hooks at all.

**Why.** The settings files are read from three places and two of them sit in a checkout, so a
command named in one would be a command that arrived with a clone. That is why
[backends.md](backends.md) says a settings file may name a destination and never a command, and
nothing here weakens it: these are not settings files.

Reading the user's own settings layer and ignoring the project ones is the alternative, and it is
weaker than it looks. Those three layers combine per name, by a table saying which blocks merge and
which are replaced, so "the user's own layer only" is a rule about that table rather than a property
of the file: an edit to the merge rules hands the name back to a project layer and nothing notices.
A separate file in the state directory cannot be carried by a checkout however the settings reader
changes. It costs a person who knows where a comparable tool keeps its hooks one more location to
learn.

`verified-by: bravebot_config::hooks::the_declarations_are_read_from_the_state_directory`
`verified-by: bravebot_config::hooks::no_state_directory_means_no_hooks`
`verified-by: by-construction (one path is ever built, by joining the file name onto the state directory the caller was given; nothing reads a hooks file from a working directory or an ancestor of one)`

<a id="HOOK-2"></a>
### HOOK-2: nine moments, and each fires the hooks written for it

A declaration names one moment. These are the moments:

| Moment | Fires |
|---|---|
| `turn-started` | before the turn a person asked for sends anything |
| `tool-finished` | after one tool call has finished, whatever came of it |
| `turn-finished` | when the turn a person asked for is over, however it ended |
| `prompt-shown` | just before a prompt or an `ask_user` question is put to a person who can answer it |
| `checkout-made` | once the driver has written a checkout for a delegate, before that delegate's first request |
| `compacted` | after a summary has been adopted in place of the older part of the conversation |
| `session-started` | when an interface a person opened has begun a session, before it sends a turn, or where a window, an editor or the local host holds the session, as its first turn begins |
| `session-ended` | when that interface is left, however it ended, or where a window, an editor or the local host holds the session, when the session is closed |
| `file-changed` | when the file the entry names has a different size or modification time at one look than at the one before, or appears or goes |

A `tool-finished` entry may name a `tool`, and then fires for calls of that name alone; one that
names none fires for every call. A tool named on any of the other moments is about a call
that does not happen there, and that entry fires for nothing. Two entries on one moment are two
commands, run one after the other in the order the file listed them. A word this build does not
fire declares no hook and leaves the rest of the file in force.

The turn moments belong to the turn a person asked for. A delegate is a run inside that turn,
started by a call nobody typed, so a turn that spawns three delegates still fires `turn-started`
once. A call a delegate made is a call, and fires `tool-finished` like any other. The session
moments belong to the interface a person opened, and HOOK-10 says when each fires.

`prompt-shown` is about a question that reaches a person, so it fires once for each one that does and
for none that is answered without them: not where nobody can be asked ([PROMPT-9](prompting.md#PROMPT-9)),
and not where a permission mode answered in advance ([permission-modes.md](permission-modes.md)). A
delegate's question reaches the same person through the same confirmer and fires it once. It fires
before the question is drawn, so a notifier attached to it calls somebody back while the turn is
waiting on them, and the question is the same whatever the hook does (HOOK-6).

`checkout-made` is about a checkout and not about a delegate starting, so it fires once for each
checkout the driver writes for a delegate ([CHECKOUT-5](checkouts.md#CHECKOUT-5)), as that delegate
begins its run, before its first request. A delegate that works in the working directory fires
nothing, and so does one started inside a checkout, which works in the checkout its parent was given
([CHECKOUT-3](checkouts.md#CHECKOUT-3)). It fires from the delegate's own run, so a hook holds that
delegate and neither the planner nor the other delegates of the call, and a call that gives several
delegates a checkout runs their hooks at the same time. A person's setup command for a new checkout
is what it is for ([CHECKOUT-22](checkouts.md#CHECKOUT-22)).

`compacted` is about a conversation that was shortened, so it fires once for each summary adopted
([COMPACT-1](compaction.md#COMPACT-1), [COMPACT-10](compaction.md#COMPACT-10)) and for none that was
not: not one the gate refused, not one whose request failed or was stopped, and not a compaction
asked for where there was nothing to cut. It fires for a summary the budget forced, which includes
the one that answers a request the service refused as written
([COMPACT-14](compaction.md#COMPACT-14)), and for `/compact`, after the same point in each and
before the next request is sent. It does not fire for a delegate summarising the conversation of
its own, which the person never held. It is told the moment and nothing of the summary, the
messages it replaced or how many (HOOK-5), the compaction is the same whatever the hook does
(HOOK-6), and a hook that fails leaves the conversation shortened and is said to the person
(HOOK-7).

A `file-changed` entry names the one file it watches in `path`, written by the person in their own
file, so the path is trusted as the program and its arguments are (HOOK-1, HOOK-3). A path is one
file: no glob and no directory, as [FSWATCH-2](file-watches.md#FSWATCH-2). An entry with no `path`
declares no hook, and a `path` on any other moment fires for nothing, as a `tool` does. A relative
path is the file in the directory the session opened in, and for a session a window, an editor or
the local host holds it is read against that session's own directory. The full-screen interface takes
a first look when the session begins, a session in lines once its startup questions are answered, and a
session a window, an editor or the local host holds as its first turn begins. Each looks again at most
every 5 seconds, and runs the entry when a look differs from the one before it, once however many
changes the window held. An entry does not run again
until 5 seconds after its last run ended, and a change seen in that time runs it when they are up. A
session keeps the first 8 `file-changed` entries and no more. It begins no turn and sends the planner
nothing, so [FSWATCH-4](file-watches.md#FSWATCH-4) and [FSWATCH-6](file-watches.md#FSWATCH-6) are
untouched, and the looks stop with the interface ([FSWATCH-11](file-watches.md#FSWATCH-11)). The
entries are read when the interface begins, and again after a `/plugin` command that added, updated,
removed, enabled or disabled a plugin, which replaces the looks with new ones. A file that changed
between the two sets of looks is not reported, since each takes its own first look. A plugin's entry
that was read before the plugin was updated, or removed and added again, by any means, is read again
from the plugin's current files at the next change of its watched file, which is then asked about as
the first time (HOOK-11). A session in lines
and a session the bridge holds look at the person's own entries alone: a plugin's `file-changed` entry
fires in the full-screen interface
only (HOOK-11). A session a background process holds, and a one-shot run, look at no file. The looks
and the command run on a thread of their own, so a slow command does not stop the interface drawing
or the session waiting for input or running a turn. What it says when it goes wrong is said where
HOOK-7 says.

**Why.** A short vocabulary in a person's own terms, rather than the events the audit trail
records: those say which gate decided what, and somebody wanting their formatter to run should not
have to learn what a slot or a capability is. Each of these is something a person can point at in a
session that has happened.

`turn-finished` fires however the turn ended, including one that was cancelled or that failed on
its first request, because the commonest thing to attach to it is telling somebody who walked away,
and a turn that died is exactly when they want telling. For the same reason the cancel that ended the
turn does not stop that hook: it runs to its bound (HOOK-7).

`verified-by: bravebot_config::hooks::each_moment_is_named_by_the_word_a_file_spells_it_with`
`verified-by: bravebot_config::hooks::a_moment_this_build_does_not_fire_is_not_a_hook`
`verified-by: bravebot_config::hooks::a_moment_fires_only_the_hooks_written_for_it`
`verified-by: bravebot_config::hooks::a_tool_named_on_a_turn_moment_fires_for_nothing`
`verified-by: bravebot_config::hooks::a_hook_naming_a_tool_fires_for_that_tool_alone`
`verified-by: bravebot_config::hooks::a_hook_naming_no_tool_fires_for_every_call`
`verified-by: bravebot_config::hooks::two_entries_for_one_moment_both_fire_in_order`
`verified-by: bravebot_agent::turn::a_hook_fires_when_the_turn_begins_and_when_it_is_over`
`verified-by: bravebot_agent::turn::a_hook_fires_when_the_tool_it_names_finishes`
`verified-by: bravebot_agent::turn::a_hook_fires_for_a_call_that_was_refused`
`verified-by: bravebot_agent::turn::a_delegate_fires_neither_turn_moment`
`verified-by: bravebot_agent::turn::a_hook_fires_when_the_turn_is_over_though_it_was_cancelled`
`verified-by: bravebot_agent::turn::a_cancel_during_the_turn_finished_hook_does_not_stop_it`
`verified-by: bravebot_agent::turn::a_delegate_does_not_fire_the_turn_s_own_moments`
`verified-by: bravebot_agent::turn::a_hook_fires_when_a_question_is_put_to_a_person`
`verified-by: bravebot_agent::turn::an_unattended_run_fires_no_prompt_hook`
`verified-by: bravebot_agent::permission_mode::the_alert_comes_before_a_question_the_mode_did_not_answer`
`verified-by: bravebot_agent::permission_mode::no_alert_comes_before_a_question_the_inner_confirmer_refuses_unasked`
`verified-by: bravebot_cli::main::a_one_shot_run_alerts_for_a_plan_it_puts_and_not_for_a_write_it_refuses`
`verified-by: bravebot_agent::turn::a_delegate_s_question_fires_prompt_shown_once`
`verified-by: bravebot_config::hooks::a_checkout_hook_fires_at_that_moment_alone`
`verified-by: bravebot_config::hooks::a_tool_named_on_the_checkout_moment_fires_for_nothing`
`verified-by: bravebot_agent::turn::a_hook_runs_in_the_checkout_made_for_a_delegate_before_its_first_round`
`verified-by: bravebot_agent::turn::a_delegate_given_no_checkout_fires_no_checkout_hook`
`verified-by: bravebot_agent::turn::a_fan_out_into_checkouts_fires_the_hook_once_for_each_checkout_and_in_that_one`
`verified-by: bravebot_agent::turn::a_delegate_started_inside_a_checkout_does_not_fire_the_hook_again`
`verified-by: bravebot_agent::turn::a_hook_fires_when_the_budget_forces_a_compaction`
`verified-by: bravebot_agent::turn::a_hook_fires_when_a_person_compacts_the_conversation`
`verified-by: bravebot_agent::turn::a_hook_fires_when_a_refused_request_is_answered_by_a_compaction`
`verified-by: bravebot_agent::turn::a_compaction_runs_no_hook_that_was_written_for_another_moment`
`verified-by: bravebot_agent::turn::a_summary_the_budget_forced_and_the_gate_refused_fires_no_hook`
`verified-by: bravebot_agent::turn::a_summary_a_person_asked_for_and_the_gate_refused_fires_no_hook`
`verified-by: bravebot_agent::turn::a_conversation_with_nothing_to_cut_fires_no_hook`
`verified-by: bravebot_agent::turn::a_summary_that_could_not_be_made_fires_no_hook`
`verified-by: bravebot_agent::turn::a_delegate_s_compaction_fires_no_compacted_hook`
`verified-by: bravebot_tui::app::tests::loops_and_goals::the_thread_that_summarises_fires_the_hooks_in_the_sessions_directory`
`verified-by: bravebot_config::hooks::the_list_of_moments_names_each_once_in_a_spelling_a_file_accepts`
`verified-by: bravebot_config::hooks::a_session_moment_fires_only_the_hooks_written_for_it`
`verified-by: bravebot_config::hooks::a_tool_named_on_a_session_moment_fires_for_nothing`
`verified-by: bravebot_config::hooks::a_file_changed_entry_names_the_file_it_watches`
`verified-by: bravebot_config::hooks::a_path_on_another_moment_fires_for_nothing`
`verified-by: bravebot_agent::hooks::a_changed_file_runs_the_hook_once_for_the_changes_one_window_held`
`verified-by: bravebot_agent::hooks::a_file_is_looked_at_no_oftener_than_the_interval`
`verified-by: bravebot_agent::hooks::a_file_that_appears_or_goes_is_a_change`
`verified-by: bravebot_agent::hooks::a_hook_that_ran_lately_waits_out_the_floor_before_it_runs_again`
`verified-by: bravebot_agent::hooks::a_session_keeps_no_more_than_eight_file_entries`
`verified-by: bravebot_agent::hooks::an_entry_for_another_moment_watches_no_file`
`verified-by: bravebot_agent::hooks::a_thread_looking_for_an_interface_hands_back_what_a_hook_said`
`verified-by: bravebot_agent::hooks::no_thread_looks_where_no_entry_is_kept`
`verified-by: bravebot_agent::hooks::no_collector_begins_where_no_entry_is_kept`
`verified-by: bravebot_agent::hooks::the_collector_hands_what_a_hook_said_to_the_sink_and_never_an_empty_list`
`verified-by: bravebot_agent::hooks::the_collector_has_ended_when_it_is_dropped`
`verified-by: bravebot_cli::plain::a_file_changed_hook_runs_with_no_turn_to_carry_it`
`verified-by: bravebot_cli::plain::no_file_changed_hook_runs_once_the_looks_have_stopped`
`verified-by: bravebot_cli::plain::no_thread_looks_where_the_hooks_file_has_no_file_changed_entry`
`verified-by: bravebot_ui_bridge::session_hooks::a_window_session_runs_a_file_changed_hook_between_turns`
`verified-by: bravebot_ui_bridge::session_hooks::two_sessions_look_each_at_their_own_directory`
`verified-by: bravebot_ui_bridge::session_hooks::an_editor_session_runs_a_file_changed_hook_between_turns`
`verified-by: bravebot_ui_bridge::host_process::the_local_host_runs_a_file_changed_hook_between_turns`

<a id="HOOK-3"></a>
### HOOK-3: a hook is a program and its arguments, never a line a shell parses

A declaration names the program and each argument as a separate string. Nothing joins them into a
command line and nothing re-parses one, so an argument holding a space, a semicolon or a quote is
one argument and arrives as one. An entry whose command is a single string, whose arguments are not
all strings, or which names no program at all declares no hook.

**Why.** A line a shell parses is a place where quoting decides what runs, and what is quoted is a
path somebody wrote once and stopped reading. The rest of this repository refuses that already: the
command line the planner asks for is compiled rather than interpreted, and a subprocess is spawned
from a vector. A hook is the easiest place for a shell to reappear, so the rule is stated rather
than left to whoever writes the next one.

It is a deliberate difference from how a comparable tool spells a hook, whose command is a line.
Copying the spelling means copying the parse.

`verified-by: bravebot_config::hooks::a_hook_is_the_argument_vector_the_file_listed`
`verified-by: bravebot_config::hooks::a_command_written_as_one_string_is_not_a_hook`
`verified-by: bravebot_config::hooks::an_argument_that_is_not_a_string_drops_the_entry`
`verified-by: bravebot_config::hooks::an_entry_with_no_program_is_not_a_hook`
`verified-by: bravebot_agent::hooks::an_argument_holding_shell_syntax_arrives_as_one_argument`

<a id="HOOK-4"></a>
### HOOK-4: a hook runs where the work is, with the access the person's own shell would give it

A hook runs in the directory the turn is working in, so a relative path in one means what the
person who wrote it meant. For `checkout-made` that is the checkout's root. It is not confined, and
its environment is the one it was started from less this agent's own credentials, which are the
same names taken off a program the planner asked for, a gateway's token variables included
([RUN-12](tools/run.md#RUN-12)), and with its `PATH` reduced as described below.

A hook a plugin carries is started with a list of names and, apart from the two directories a
`checkout-made` hook is given ([HOOK-5](#HOOK-5)), no others: `HOME`, `USER`, `LOGNAME`,
`SHELL`, `TERM`, `TZ`, `TMPDIR`, `LANG`, `LC_ALL`, `LC_CTYPE`, `LC_MESSAGES`, and on
Windows `USERPROFILE`, `SystemRoot`, `ComSpec`, `PATHEXT`, `TEMP`, `TMP` and `APPDATA`, each where
this process has it set, with its `PATH` reduced as below. It is not handed an agent socket
(`SSH_AUTH_SOCK`), a daemon's address (`DOCKER_HOST`), the runtime directory (`XDG_RUNTIME_DIR`),
which holds the sockets of a rootless container daemon, the GPG agent and the SSH agent, a token the
person exported or any other name not listed, except `BRAVEBOT_CHECKOUT` and
`BRAVEBOT_WORKING_DIRECTORY`, which a `checkout-made` hook is given whatever its source
([HOOK-5](#HOOK-5)). Whether a hook came from a plugin is set where the
plugin's hooks file is read and
nowhere a file can say it, so the person's own hook in `hooks.json` is started as above, at every
moment, including `file-changed`.

A bare program name is the one exception to "the person's own shell would give it": it is looked up
as every program bravebot starts unconfined is ([SANDBOX-30](sandboxing.md#SANDBOX-30)), so a
`.venv/bin/ruff` a confined stage wrote is not the `ruff` that runs. The directories that lookup
leaves out include the checkout holding the directory the hook runs in, the nearest of it and its
ancestors with a `.git`, so a hook run from a subdirectory of a checkout does not find a bare name
in the checkout's `bin`. A hook whose bare name is found
only there is reported as not started. A name with a separator in it is the person's path and is
never looked up.

The names a hook starts itself are looked up the same way. A hook is started with bravebot's `PATH`
reduced to the entries that lookup searches, whether it was named bare or by a path, so a
`#!/usr/bin/env node` shebang finds `node` only among them and a `.venv/bin/node` a confined stage
wrote is not the `node` that runs. A hook that starts a program by name found only in a directory
left out does not find it.

**Why.** The person named this command in a file in their own directory, so it is their program on
their machine, and [sandboxing.md](sandboxing.md) confines processes running code we did not write.
Whatever is decided there about bounding a program a person asked for reaches a hook too, and by
the same argument: what a formatter or a notifier needs cannot be enumerated in advance.

The credentials come off for the reason they come off a run: a person reads the program and the
arguments they wrote down, so a secret travelling beside those is something they were never shown.
A hook has no more use for one than a formatter has.

A plugin's hook is a program somebody else wrote, and the person was shown its argv and not what it
does with the environment it is started in. A name that reaches an agent or a daemon, or holds a
token another program was given, is not something the question in HOOK-11 told them the hook would
hold. The person's own hook is their program, so it keeps the environment they started from. The
list is what a script needs to find its home and its language, and a plugin hook that needs another
name does not receive it.

`verified-by: bravebot_agent::hooks::a_plugin_hook_is_not_handed_an_agent_socket_a_daemon_address_or_a_token`
`verified-by: bravebot_agent::hooks::a_hook_the_person_wrote_still_holds_the_agent_socket_and_a_daemon_address`
`verified-by: bravebot_agent::hooks::a_plugin_checkout_hook_is_still_handed_the_checkout_and_the_working_directory`
`verified-by: bravebot_agent::plugin_hooks::an_approved_plugin_hook_at_turn_started_is_not_handed_an_agent_socket_or_a_daemon_address`
`verified-by: bravebot_agent::plugin_hooks::an_approved_plugin_hook_on_file_changed_is_not_handed_an_agent_socket_or_a_daemon_address`
`verified-by: bravebot_agent::hooks::a_hook_runs_the_program_the_file_named`
`verified-by: bravebot_agent::hooks::a_hook_runs_in_the_directory_the_turn_is_working_in`
`verified-by: bravebot_agent::turn::a_hook_runs_in_the_checkout_made_for_a_delegate_before_its_first_round`
`verified-by: bravebot_agent::hooks::a_hook_is_not_handed_this_agent_s_own_credentials`
`verified-by: bravebot_agent::hooks::a_hook_is_not_handed_a_gateways_environment_token`
`verified-by: bravebot_agent::hooks::two_hooks_on_one_moment_run_in_the_order_the_file_listed_them`
`verified-by: bravebot_agent::hooks::a_hook_named_bare_never_starts_a_file_found_only_where_a_stage_may_write`
`verified-by: bravebot_agent::hooks::a_hook_named_by_a_path_is_not_looked_up`
`verified-by: bravebot_agent::hooks::a_hook_that_starts_another_program_by_name_never_runs_one_a_stage_may_have_written`

<a id="HOOK-5"></a>
### HOOK-5: a hook is told which moment fired, and a checkout's hook which two directories

A hook is given one line on its standard input: a JSON object whose `event` is the moment's own
word. No argument a model wrote, no bytes out of a file, and no path, with one exception: the hook
for `checkout-made` is given two directories in its environment. `BRAVEBOT_CHECKOUT` is the
checkout it was fired for and `BRAVEBOT_WORKING_DIRECTORY` is the working directory the checkout was
made from. They are the whole of what a hook is handed besides the moment, they are not on standard
input, and bravebot adds neither to the environment of the hook for any other moment. The tool a
`tool-finished` entry names selects which entries fire and reaches no process.

**Why.** There is then nothing to work out about what a hook is handed: the same line for a moment,
whatever the turn was doing. A path would be a string the model chose, and while a path a tool acts
on is trusted for deciding where that effect lands, handing one to a program on somebody's machine
is a wider claim than that. A hook that needs to know which tool ran declares one entry per tool.

A setup command for a new checkout has one question the moment cannot answer: where the files a
checkout lacks are, which is the directory it was made from. Neither directory is a string a model
wrote or one read out of a file. The checkout's is built from the state directory, the workspace's
key and the checkout's number, which are the driver's, and the working directory is the one the
person's session works in. Two are handed and no more, since a copy needs a source and a
destination. The destination is also the hook's own directory (HOOK-4), and the variable names it
for a command that has changed directory. They are variables rather than a field of the line
because a variable holds the bytes the file system holds, and a directory whose name is not text
would reach a hook as another directory through a line of JSON.

`verified-by: bravebot_agent::hooks::a_hook_is_told_the_moment_and_nothing_else`
`verified-by: bravebot_agent::hooks::the_line_a_hook_is_told_is_built_from_the_moment_alone`
`verified-by: bravebot_agent::hooks::a_file_changed_hook_is_told_the_moment_and_not_the_path`
`verified-by: bravebot_agent::hooks::a_session_start_hook_fires_once_however_often_it_is_asked`
`verified-by: bravebot_agent::hooks::a_hook_is_given_no_environment_of_its_own`
`verified-by: bravebot_agent::hooks::a_checkout_hook_is_handed_the_checkout_and_the_working_directory_it_was_made_from`
`verified-by: bravebot_agent::hooks::a_checkout_hook_is_handed_a_directory_whose_name_is_not_text_as_it_is`
`verified-by: bravebot_agent::hooks::a_checkout_hook_runs_in_a_checkout_whose_name_is_not_text_and_is_told_it_as_it_is`
`verified-by: bravebot_agent::hooks::a_hook_for_any_other_moment_is_given_neither_directory`
`verified-by: bravebot_agent::turn::a_hook_runs_in_the_checkout_made_for_a_delegate_before_its_first_round`

<a id="HOOK-6"></a>
### HOOK-6: a hook decides nothing

Nothing a hook returns or prints changes what happens next. Its exit status is used for one thing,
which is telling the person their hook is failing, and its output is not read at all. No hook
refuses a tool call, holds one up for an answer, alters an argument, or ends a turn.

**Why.** A hook runs beside a turn that is reading files, so anything it says is a function of
bytes nobody vouched for: a hook that grepped a file and exited non-zero would be that file
deciding whether the next tool call happens. Refusing is not the safe direction of that. A file
able to stop exactly the writes it did not want is choosing what the agent does, which is the thing
this repository exists to prevent, and it would do it through a channel no gate can see, because
what came back is one number from a program.

That is the cost, stated plainly: a secret scanner that blocks a write is not a hook, and cannot be
one. A rule about what to refuse is written as a rule ([permissions.md](permissions.md)), where the
decision is taken from something a person wrote rather than from something a program read.

`verified-by: bravebot_agent::turn::a_turn_whose_hook_failed_still_answers`
`verified-by: bravebot_agent::turn::a_failing_prompt_hook_leaves_the_question_alone`
`verified-by: bravebot_agent::turn::a_checkout_hook_that_fails_is_said_and_its_delegate_still_runs`
`verified-by: bravebot_agent::turn::a_setup_that_cannot_start_or_outstays_its_bound_leaves_the_delegate_running_in_a_kept_checkout`
`verified-by: bravebot_agent::turn::a_failing_hook_does_not_undo_the_compaction_the_budget_forced`
`verified-by: bravebot_agent::turn::a_failing_hook_does_not_undo_a_compaction_a_person_asked_for`
`verified-by: by-construction (a hook's standard output and standard error are discarded at the spawn and read by nothing; its status reaches one sentence said to the person and no branch)`

<a id="HOOK-7"></a>
### HOOK-7: a hook that goes wrong is said out loud, bounded, and ends nothing

A hook that could not be started, that ended badly, or that was still running when its bound ran out
and was stopped, is said to the person, naming the moment, the program and, for a hook that was stopped, the
bound in seconds. A hook is stopped with every program it started, as the programs of a `run` stage
are ([RUN-11](tools/run.md#RUN-11)), and not only the one it named. The bound is 30 seconds unless the
entry states a `timeout`, which is a whole number
of seconds from 1 to 600, and 5 seconds for a `session-ended` entry that states none (HOOK-10). An entry
whose `timeout` is anything else declares no hook, as HOOK-3 treats a malformed argument. It reaches a
live display as it happens and the turn's own account of itself as well, so a run with nowhere to draw
says it too. A `compacted` hook that `/compact` fires has no turn and so no account, and reaches the
live display alone.
A turn that fails has no account, and a caller that draws nothing as the turn runs keeps what it was
told and says it beside the failure.
A moment inside a delegate is a moment of the turn that spawned it and reaches that turn's account,
a delegate keeping none anybody reads, and it reaches it whether or not the delegate went on to
answer. The turn carries on in every case. A hooks file that is missing, unparseable, larger than
64 KB, or that holds an entry this build cannot use, is that much of it not applying and never a
session that will not start.

What a `file-changed` hook says when it goes wrong has no turn to ride on, so the interface that
looks says it. A session in lines writes it to standard error within about 50 ms of its being said,
whether the session is waiting for input or a turn is running, and writes what is left when the input
ends. A session a window, an editor or the local host holds says it in the notices of the next turn
that ends, by `turn.done` or `turn.error`, and holds it until then. At most 64 sentences are held,
and later ones are dropped. What is held when that session is closed is not said (Known costs).

A cancel of the turn stops a hook that is running for `turn-started`, `tool-finished`,
`prompt-shown`, `checkout-made` and `compacted`, the one `/compact` fires included. It ends the hook
with every program it started, as the bound does, and starts no later hook of that moment. A cancel
that is already set when one of these hooks would start leaves it unstarted, and the display is told
nothing of it. Nothing is said to the person about a hook a cancel stopped: the person pressed the
key, so the stop is not a hook that failed, and the sentence above is for a hook that outstayed its
bound. Stopping one delegate alone ([DELEGATE-25](delegation.md#DELEGATE-25)) ends that delegate's
running `checkout-made` hook the same way and does not cancel the turn. A summary adopted before the
cancel is kept. A cancel does not reach `turn-finished`, which fires after a cancel by design
(HOOK-2), nor `session-started`, `session-ended` or `file-changed`, which belong to the interface
and not to a turn: each runs to its bound. What stops a hook is the person's key. Nothing a hook
printed or how it ended is read for it (HOOK-6).

**Why.** A hook holds the turn open while it runs, and a person watching cannot tell a slow hook
from a slow model, so one that does not finish is stopped rather than waited on. A person who
cancels is not kept waiting on work the cancel makes pointless, such as a setup for a checkout nobody
will use. Nothing a hook prints is read, so the report is the only way anybody learns their
formatter has not run since they mistyped its path, and silence there is a hook that quietly stopped
working.

The ceiling on `timeout` is there for the same reason as the default: every hook is time added to
the turn, and a typo of an extra zero must not hold one open for hours. A `timeout` outside the range
drops the entry rather than being clamped, because the default or the ceiling would be a bound the
person did not write.

A mistake in this file must not be a program that will not open. It is the user's own file, written
by hand, and the failure it most often has is a typo.

`verified-by: bravebot_agent::hooks::a_hook_that_ends_badly_is_reported`
`verified-by: bravebot_agent::hooks::a_hook_whose_program_is_not_there_is_reported`
`verified-by: bravebot_agent::hooks::a_hook_that_outstays_the_bound_is_stopped`
`verified-by: bravebot_agent::hooks::a_stopped_hook_ends_the_programs_it_started`
`verified-by: bravebot_agent::hooks_windows::a_stopped_hook_ends_the_programs_it_started`
`verified-by: bravebot_agent::hooks::a_cancel_stops_a_running_hook_and_the_programs_it_started`
`verified-by: bravebot_agent::hooks::a_cancel_that_is_already_set_starts_no_hook`
`verified-by: bravebot_agent::hooks::a_cancel_that_stops_one_hook_starts_none_after_it`
`verified-by: bravebot_agent::turn::a_cancel_stops_a_turn_started_hook_that_is_running`
`verified-by: bravebot_agent::turn::a_cancel_stops_a_tool_finished_hook_that_is_running`
`verified-by: bravebot_agent::turn::a_cancel_stops_a_prompt_shown_hook_that_is_running`
`verified-by: bravebot_agent::turn::a_cancel_stops_a_compacted_hook_that_is_running`
`verified-by: bravebot_agent::turn::a_cancel_stops_the_compacted_hook_a_person_asked_for_and_keeps_the_summary`
`verified-by: bravebot_agent::turn::a_cancel_during_the_turn_finished_hook_does_not_stop_it`
`verified-by: bravebot_agent::turn::a_cancel_stops_a_setup_that_is_running_and_the_checkout_stays_kept`
`verified-by: bravebot_agent::turn::stopping_a_delegate_stops_its_setup_and_does_not_cancel_the_turn`
`verified-by: bravebot_agent::hooks::a_hook_is_stopped_at_the_timeout_it_declared`
`verified-by: bravebot_agent::hooks::a_hook_may_outlive_the_default_bound_by_declaring_more`
`verified-by: bravebot_agent::turn::a_stopped_hook_says_the_timeout_it_declared`
`verified-by: bravebot_agent::turn::a_hook_that_ended_badly_says_the_moment_and_the_program`
`verified-by: bravebot_config::hooks::an_entry_may_state_its_own_timeout`
`verified-by: bravebot_config::hooks::an_unusable_timeout_drops_the_entry`
`verified-by: bravebot_agent::turn::a_turn_that_failed_still_says_what_its_hooks_said`
`verified-by: bravebot_cli::running::a_run_whose_turn_failed_still_says_what_its_hooks_said`
`verified-by: bravebot_ui_bridge::reporting::what_the_turn_said_is_kept_for_the_event_that_ends_it`
`verified-by: bravebot_agent::turn::a_hook_that_went_wrong_on_a_delegate_s_call_reaches_the_turn_s_notices`
`verified-by: bravebot_agent::turn::a_delegate_that_did_not_finish_still_tells_the_turn_what_its_hooks_said`
`verified-by: bravebot_agent::turn::a_checkout_hook_that_fails_is_said_and_its_delegate_still_runs`
`verified-by: bravebot_agent::hooks::a_file_that_declared_nothing_fires_nothing`
`verified-by: bravebot_config::hooks::an_unusable_entry_leaves_the_others_firing`
`verified-by: bravebot_config::hooks::an_unparseable_file_declares_no_hooks`
`verified-by: bravebot_config::hooks::an_oversized_file_declares_no_hooks`
`verified-by: bravebot_config::hooks::a_hooks_file_is_read_up_to_64_kb_and_not_a_byte_past_it`
`verified-by: bravebot_agent::hooks::the_default_bound_is_thirty_seconds`
`verified-by: bravebot_agent::hooks::the_default_bound_of_a_session_end_is_five_seconds`
`verified-by: bravebot_agent::hooks::only_a_session_end_has_a_shorter_default_bound_than_thirty_seconds`
`verified-by: bravebot_agent::hooks::a_session_begins_holding_its_end_to_the_bound_that_moment_has`
`verified-by: bravebot_agent::hooks::a_session_end_hook_is_stopped_at_the_bound_the_end_has`
`verified-by: bravebot_agent::hooks::a_session_end_hook_that_states_a_timeout_keeps_it`
`verified-by: bravebot_agent::hooks::a_session_hook_that_goes_wrong_is_said_naming_the_moment_and_program`
`verified-by: bravebot_agent::hooks::a_file_changed_hook_that_could_not_start_is_said`
`verified-by: bravebot_cli::plain::a_file_changed_hook_that_could_not_start_is_said_while_the_session_waits`
`verified-by: bravebot_ui_bridge::session_hooks::a_file_changed_hook_that_cannot_run_is_said_with_the_next_turn`
`verified-by: bravebot_ui_bridge::session_hooks::a_file_changed_hook_that_cannot_run_is_said_when_the_next_turn_fails`
`verified-by: bravebot_ui_bridge::looking::a_flood_of_sentences_is_held_up_to_a_bound_and_in_order`
`verified-by: bravebot_cli::running::a_session_hook_that_could_not_start_is_said_whether_the_run_answered_or_failed`
`verified-by: bravebot_ui_bridge::session_hooks::a_turn_hook_that_cannot_run_is_said_whether_the_turn_answered_or_failed`

<a id="HOOK-8"></a>
### HOOK-8: one reader decides what a hook is, and what it read is what is shown

The declarations are read in one place. A surface offering somebody their own hooks is told what that
reader made of the file rather than reading the text itself: the entries, which of them names a call
that does not happen at its moment, the bound each moment holds an entry to when it states no
`timeout`, and whether anything in the file was passed over. A surface composing the file back from
the entries it was given does that only where it was told the whole file was read, and otherwise says
so and leaves the file to be edited by hand. It may decline to send a field somebody left empty, and
decides nothing else about what a hook is: a form that wrote an entry this reader takes nothing from
would have written a file it then refuses to edit.

**Why.** The rules above are lenient deliberately, and [HOOK-7](#HOOK-7) is why: an unknown moment,
a key this build does not read and an unusable entry are each that much of the file not applying,
because a mistake in it must not be a program that will not open. A second reader written for an
editor cannot hold that. Written strictly it refuses files a turn runs, so somebody is shown an error
about a hook that is firing; written leniently it drops whatever it did not recognise the next time
this file grows a key, which is somebody's own file rewritten without being asked. The desktop
interface had the first: its own parser, refusing any file carrying a key this reader passes over, and
its own pair of file operations to read one through.

Writing the file is a different question and stays where it is. Replacing a fixed name under a pinned
directory without following a link out of it is machinery, not a second opinion about what a hook is,
and what it writes is read back by the reader above, so what somebody is shown after saving is what a
turn would fire.

`verified-by: bravebot_config::hooks::a_file_read_for_showing_reports_the_text_it_was_read_from`
`verified-by: bravebot_config::hooks::whatever_went_unread_leaves_the_file_not_wholly_read`
`verified-by: bravebot_config::hooks::an_entry_with_a_path_leaves_the_file_not_wholly_read`
`verified-by: bravebot_config::hooks::a_file_that_is_not_there_is_wholly_read_and_one_too_large_is_not`
`verified-by: bravebot_config::hooks::an_entry_says_whether_it_fires_for_nothing`
`verified-by: bravebot_ui_bridge::hooks::a_front_end_is_told_the_entries_the_agent_read`
`verified-by: bravebot_ui_bridge::hooks::a_front_end_is_told_the_bound_each_moment_holds_an_entry_to_when_it_states_none`
`verified-by: bravebot_ui_bridge::hooks::a_file_the_agent_did_not_wholly_read_says_so`
`verified-by: bravebot_ui_bridge::dispatch::the_hooks_file_is_read_through_the_bridge`
`verified-by: by-construction (the desktop interface parses no hooks file: ui/src/shared/agent-settings.ts composes one out of the entries the agent reported and reads none, its main process offers a save channel and no read channel, and the helper binary that writes the file answers no read operation for it, which its own test asserts; ui/scripts/drive-agent-settings.mjs drives the panel against a file the agent reports it did not wholly read and asserts the form refuses it and that the timeout field shows the bound the agent reported for the entry's moment, and ui/scripts/drive-manual-walkthrough.mjs edits, fires and removes a real hook through that panel under CI)`

<a id="HOOK-9"></a>
### HOOK-9: a hook holding the turn is said to be running, by moment and program, while it runs

From just before a hook is started until it has ended, a display is told that a hook is running, for
which moment and which program. The moment is the word the hooks file spells it with and the program
is the first word of the command the person wrote there, so every byte is the driver's own or the
person's own and none is read from anything untrusted. The end is told however the hook ended: one
that finished, one that failed, one that could not be started, one stopped at its bound and one a
cancel stopped, which is told over once the hook and the programs it started have ended. A hook a
cancel left unstarted is told nothing, since none began. Two hooks
on one moment are two pairs, one after the other. It is a transient status and not a notice: it
leaves no line behind, and a hook that went well is still said nothing about (HOOK-7). Nothing the
hook printed is part of it (HOOK-6), and nothing branches on it.

**Why.** A hook holds the turn open, and without this a person is told only once it has ended, so a
formatter running for twenty seconds after a write looks like a slow model. Naming the program lets
a person see whose command it is.

It is its own pair of reporter calls rather than a phase, because a phase has no end: the next phase
announcement is what replaces one, and a hook that runs after the last round has none to follow it.
A check is announced the same way, for the same reason.

`verified-by: bravebot_agent::hooks::a_hook_is_announced_before_it_starts_and_over_after_it_exits`
`verified-by: bravebot_agent::hooks::a_stopped_hook_is_over_only_after_it_was_stopped`
`verified-by: bravebot_agent::hooks::a_hook_that_never_started_is_still_closed`
`verified-by: bravebot_agent::hooks::a_hook_a_cancel_stopped_is_over_only_after_it_was_ended_and_reaped`
`verified-by: bravebot_agent::hooks::two_hooks_are_two_pairs_in_order`
`verified-by: bravebot_agent::hooks::a_moment_with_no_hook_announces_nothing`
`verified-by: bravebot_agent::turn::a_reporter_is_told_which_hook_holds_the_turn`
`verified-by: bravebot_ui_bridge::reporting::a_running_hook_crosses_as_a_pair_naming_the_moment_and_the_program`
`verified-by: bravebot_tui::state::tests::a_running_hook_names_the_indicator_and_gives_it_back`
`verified-by: bravebot_tui::app::tests::loops_and_goals::a_hook_running_after_a_summary_is_named_and_its_trouble_said`
`verified-by: bravebot_agent::hooks::a_session_start_hook_is_announced_once_however_often_it_is_asked`
`verified-by: bravebot_ui_bridge::session_hooks::a_start_hook_holding_the_first_turn_is_announced_while_it_runs`
`verified-by: bravebot_agent::plugin_hooks::a_watched_session_start_asks_before_it_announces_any_hook`
`verified-by: bravebot_agent::plugin_hooks::a_no_at_a_watched_session_start_runs_and_announces_nothing_of_the_plugin`
`verified-by: bravebot_agent::plugin_hooks::a_watched_session_start_with_no_answers_kept_announces_only_the_persons_own_hook`

`prompt-shown` is the exception to the first sentence: it fires from the confirmer, which has no
display to hand, and a running status drawn over the prompt it precedes would be gone before the
prompt is. What it says when it goes wrong is still said (HOOK-7), as soon as the turn next has
somewhere to say it, which is the end of the call the question came up in.

`session-started` and `session-ended` are the other exception: the interface that owns the session
fires them with no turn to hold open, so nothing is drawn while either runs. What they say when they
go wrong is still said (HOOK-7). A session a window, an editor or the local host holds is the one
place a turn is running while `session-started` does, so there it is announced as a turn's hook is,
and `session-ended` draws nothing.

<a id="HOOK-10"></a>
### HOOK-10: a session moment belongs to the interface a person opened, and fires once for it

`session-started` fires once, when an interface a person opened has begun a session and before it
sends a turn: the full-screen interface once every question it opens with is answered, a session in
lines (`--plain`) before it reads its first prompt, and a one-shot run before its turn.
`session-ended` fires once when that interface is left, however it ended, and only where
`session-started` fired: the full-screen interface after it has handed the terminal back, a session
in lines when its input ends, and a one-shot run when its turn is over, before it reports. A run
refused before it could send anything, and an interface left at one of the questions it opens with,
began no session and fire neither. A session started with `--safe` reads no hooks, so it fires
neither.

A turn fires neither moment, and neither does a delegate. `/resume` and `/clear` begin another
conversation in an interface that is already open and fire neither. A session a background process
holds fires neither. The interface that handed a session to a background process with `/bg` does not
fire `session-ended`, since the session goes on.

A session the bridge holds, which is how the desktop interface, an editor over ACP and the local host
hold theirs, begins with its first turn and ends when it is closed. Each session is its own: a window
that holds two fires each moment twice, and a session opened from a record begins when it takes a
turn, as any other does. `session-started` fires on the thread that runs that first turn, before
anything else the turn does, so the request that sent the turn is answered at once and the turn sends
nothing until the hook has ended. A turn sent to a session that has begun, a session opened or forked
and closed without one, and a manifest run, which fires no hook, begin nothing. `session-ended` fires
once, only for a session that began, after the turn that was running when it was closed has ended. A
close is `session.close`, the host's `quit` or the end of its input, and the end of the input of the
desktop and editor processes, which wait up to ten seconds for the hooks that end their sessions, a
session closed a moment before included, as the host does
([HOST-1](local-host.md#HOST-1)), and say nothing to the client that has gone while they close. It is one of the threads the close returns
([HOST-6](local-host.md#HOST-6)), so a hook that holds the session open holds back the report that it
is closed and nothing else. What `session-started` says when it goes wrong is carried by the notices
that end that first turn, and `session-ended` has no turn and no window to say it to, so it says it to
nobody (Known costs).

The hooks of the two session moments are read once, when the session begins, and the same ones fire
at its end. Both moments run in the directory the session opened in. A `session-ended` hook that
states no `timeout` is held to 5
seconds, and one that states a `timeout` keeps it (HOOK-7). A hook is told the moment and nothing else
(HOOK-5) and decides nothing (HOOK-6). What it says when it goes wrong is said where the interface has
somewhere to say it: in the transcript when the full-screen interface opens, on the terminal once that
interface is left, on standard error for a session in lines, and in the notices of a one-shot run's
result.

The looks for `file-changed` entries (HOOK-2) have a lifetime of their own. In a session in lines they
begin once the startup questions are answered, and end when the input ends, before `session-ended`
fires. The looks are asked to stop before `session-ended` runs; a pass already under way may finish,
and a hook already running ends at its bound (HOOK-7). They run while the session waits for input and
during turns, in the workspace root. A bridge-held session begins them with its first turn and ends
them when it is closed, before `session-ended` fires, in the directory the session opened in. Each
session looks for itself: a window that holds two sessions runs a hook twice for one change, and so
do two sessions in one directory. A `/plugin` command in the full-screen interface that added, updated,
removed, enabled or disabled a plugin ends the looks and begins new ones that read the entries again
(HOOK-2). A plugin updated, or removed and added again, by another means has its entries read again
by the looks that are running, at the next change of the file an entry watches (HOOK-11).

**Why.** A session is many turns, so a command meant to run once when it opens would run at every
turn if a turn fired it. The interface that opens a session is the one place that knows when it begins
and when it ends, so it fires the moments and a turn never does.

`session-ended` is held to a shorter bound than the other moments because the person is leaving and
nothing on the screen explains the wait. A hook that needs longer writes a `timeout`, which HOOK-7
keeps as written.

The session moments' hooks are read once for the reason a turn reads them once: a file edited
halfway through would give a session an end it did not begin with. Both moments run where the
session opened, so a relative
path in the hook that ends a session is the path its twin started from, whatever `/cd` has done since.

A `file-changed` look belongs to one session for the same reason a session moment does: the session
knows when it begins and ends, and what is looked at is relative to where it opened. The cost is that
one change runs the hook once for each open session that looks at the file, and a process-wide look
would have to decide which session a change belongs to.

`verified-by: bravebot_agent::hooks::a_session_start_hook_fires_once_however_often_it_is_asked`
`verified-by: bravebot_agent::hooks::a_session_end_hook_fires_once_and_only_for_a_session_that_began`
`verified-by: bravebot_agent::hooks::each_end_of_a_session_fires_the_hooks_written_for_it`
`verified-by: bravebot_agent::hooks::a_session_hook_runs_in_the_directory_the_session_opened_in`
`verified-by: bravebot_agent::hooks::the_hooks_a_session_began_with_are_the_ones_that_fire_at_its_end`
`verified-by: bravebot_agent::turn::a_turn_and_its_delegate_fire_neither_end_of_a_session`
`verified-by: bravebot_cli::running::a_one_shot_run_is_a_session_of_one_turn_between_the_two_session_moments`
`verified-by: bravebot_cli::running::a_one_shot_run_whose_turn_failed_still_ends_its_session`
`verified-by: bravebot_cli::running::a_run_refused_before_its_turn_opens_no_session`
`verified-by: bravebot_cli::running::a_session_in_lines_starts_once_however_many_prompts_follow_and_ends_with_its_input`
`verified-by: bravebot_cli::running::a_session_in_lines_left_at_its_startup_question_opens_no_session`
`verified-by: bravebot_cli::running::a_safe_run_fires_no_session_moment`
`verified-by: bravebot_cli::running::a_background_session_fires_turn_moments_and_neither_session_moment`
`verified-by: bravebot_agent::hooks::an_interface_is_told_whether_a_start_hook_will_run`
`verified-by: bravebot_tui::session_moments_tests::the_opening_screen_is_drawn_before_a_start_hook_holds_the_first_prompt_back`
`verified-by: bravebot_tui::session_moments_tests::no_early_frame_is_drawn_where_no_start_hook_will_run`
`verified-by: bravebot_tui::session_moments_tests::a_start_hook_that_could_not_run_is_noted_once_however_many_conversations_open`
`verified-by: bravebot_cli::main::leaving_the_interface_ends_the_session_except_for_a_hand_over_to_the_background`
`verified-by: bravebot_ui_bridge::session_hooks::a_window_session_starts_with_its_first_turn_and_ends_when_it_is_closed`
`verified-by: bravebot_ui_bridge::session_hooks::a_window_session_closed_before_any_turn_fires_neither_moment`
`verified-by: bravebot_ui_bridge::session_hooks::each_session_begins_and_ends_once_in_its_own_directory`
`verified-by: bravebot_ui_bridge::session_hooks::a_start_hook_that_cannot_run_is_said_with_the_first_turn_alone`
`verified-by: bravebot_ui_bridge::session_hooks::a_start_hook_that_cannot_run_is_said_when_the_first_turn_fails`
`verified-by: bravebot_ui_bridge::session_hooks::a_start_hook_holding_the_first_turn_is_announced_while_it_runs`
`verified-by: bravebot_ui_bridge::session_hooks::an_editor_session_ends_when_the_adapter_finishes`
`verified-by: bravebot_ui_bridge::session_hooks::the_desktop_process_ends_its_open_sessions_before_it_exits`
`verified-by: bravebot_ui_bridge::session_hooks::the_desktop_process_waits_for_the_end_of_a_session_closed_just_before_it_exits`
`verified-by: bravebot_ui_bridge::closing_tests::a_bridge_shutting_down_waits_for_a_session_closed_just_before`
`verified-by: bravebot_ui_bridge::closing_tests::a_bridge_shutting_down_says_nothing_about_the_views_it_closes`
`verified-by: bravebot_ui_bridge::session_hooks::the_editor_process_ends_its_open_sessions_before_it_exits`
`verified-by: bravebot_ui_bridge::host_process::a_hosted_session_is_reported_closed_only_after_its_end_hook_has_run`
`verified-by: bravebot_ui_bridge::host_process::a_host_that_quits_ends_the_sessions_it_holds_before_it_exits`
`verified-by: bravebot_ui_bridge::ending::worker::the_end_of_a_session_follows_the_turn_that_was_running_and_is_returned_with_it`
`verified-by: bravebot_ui_bridge::ending::worker::a_session_whose_turn_panicked_still_ends`
`verified-by: bravebot_ui_bridge::closing_tests::a_session_that_never_began_has_no_end_among_the_workers_a_close_returns`
`verified-by: bravebot_ui_bridge::workers::a_worker_that_follows_the_rest_runs_after_them_and_is_counted_while_it_waits`
`verified-by: bravebot_ui_bridge::session_hooks::closing_a_session_stops_its_looks`
`verified-by: bravebot_ui_bridge::session_hooks::closing_a_session_stops_its_looks_before_session_ended`
`verified-by: bravebot_cli::plain::no_file_changed_hook_runs_once_the_looks_have_stopped`

<a id="HOOK-11"></a>
### HOOK-11: a hook from a plugin fires only after a person answered a question about it, and only while the plugin's directory is the one that was installed

A plugin names at most one hooks file ([plugins.md](plugins.md)). It is read from the plugin's own
directory under `~/.bravebot/plugins`, by the reader HOOK-3 and HOOK-7 describe, and only while the
plugin is enabled. A `${PLUGIN_ROOT}` in an argument is replaced with the absolute path of that
directory before the argument is shown or digested, and in no other place. A checkout carries no
plugin and a plugin directory found in a workspace offers nothing, so HOOK-1 holds for it.

Installing a plugin approves none of its hooks. Before a hook of a plugin first fires, a question
names the plugin, the moment and every word of the argv as it will run, drawn behind the margin
untrusted text is drawn behind. Each character that draws as nothing (a bidirectional control, a
zero-width character, a tag character) in the plugin's name or in a word is written out as
`‹U+XXXX›`, in the terminal, in a session in lines and in the desktop window alike, and a sentence above the rows says how
many were written out and that the hook starts with them as they are
([PROMPT-13](prompting.md#PROMPT-13)). An argv with none has no such sentence. The digest and the
program that runs are over the words as the plugin wrote them. It is asked at the first moment the
hook would fire, in a session a person is watching, and at most once in a session. A `y` in the
terminal or in lines, and on the desktop window's card **Allow and save**, or **Allow for this
conversation** where a yes is not written down, is the only yes. It fires the hook and is recorded as one line in `~/.bravebot/hooks-approved`: a digest of the plugin's name, the moment, the
expanded argv and the digest of the plugin's directory recorded at install, followed by the plugin's
name. A later session that finds the line, in the terminal or on the desktop, asks nothing. A no,
any other key, and a question ended by stopping the turn or closing the session record nothing,
the hook does not fire and the question is asked again in a later session. Where nobody can be
asked, the hook does not fire. The person's own hooks in `hooks.json` are never asked about.

No permission mode answers the question, bypassing included, and no rule or setting does: only a
person's yes approves a hook. An incognito session asks it and does not write the line, says so in
the question, and keeps the yes until the session ends.

The digest is the one the line above states: the plugin's name, the moment, the expanded argv and the
tree digest. It holds no `tool`, `path` or `timeout`, so two hooks of one plugin with the same moment
and argv share one yes, and the tree digest pins the set of hooks and every field of each.

| Moment | A plugin's hook |
|---|---|
| `turn-started`, `turn-finished`, `checkout-made`, `tool-finished`, `compacted` | asked at its first firing, then fires after a yes. A desktop session asks too |
| `prompt-shown` | fires only where an earlier answer was yes. It fires while another question is on screen and puts none |
| `session-started` | asked after the opening screen is drawn in the full-screen interface, and before the first prompt in a session in lines, then fires after a yes. A desktop session asks as its first turn begins, before the turn sends anything |
| `session-ended` | fires only where an earlier answer was yes, in this session or recorded. It is never asked, since the interface is being left or the desktop session is being closed |
| `file-changed` | in the full-screen interface alone, asked at the first change that would run the entry. An entry whose `path` is empty, absolute, holds `..` or has a drive prefix is not watched and says nothing; the person's own entries are not held to this. The question waits while the input box holds a draft or the Sessions screen is open, so a key typed for something else is not taken as the answer |

A one-shot run, an editor over ACP and the local host fire no hook of a plugin at any moment, even
with a yes recorded, since none of them can put the question. A desktop session puts it as a card in
the conversation, during a turn. The bridge puts it only where its front end is the desktop and one
client answers every question. The first condition leaves out an editor, and the second leaves out
the local host. A phone is shown a placeholder for the card and cannot answer it. A session in lines
and a desktop session ask about a plugin's hooks, but the `file-changed` entries they look at are the
person's own alone, so a plugin's `file-changed` entry fires in the full-screen interface only
(HOOK-2). A session started with `--safe` reads none.

Before a hook of a plugin fires, the plugin's directory is hashed again and compared with the digest
recorded at install, and that comes before the question and before any earlier yes is honoured. A
directory that differs, cannot be read or has no record stops every hook of the plugin: nothing is
asked, nothing fires, and a notice names the plugin once in the session. The recorded yes stays in the
file. A plugin turned off after a yes fires nothing from the next moment on, with its yes unchanged,
and turned on again it asks nothing for a directory that still matches. Removing a plugin takes its
lines out of `hooks-approved`, so installing the same files again is asked about again. The file is
rewritten through a temporary file beside it, created exclusively under a name that cannot be guessed,
so a link planted at a name a process could guess is not written through
([STATE-1](state-directory.md#STATE-1)). A hook of a
plugin is told the moment and nothing else, its output is not read and it decides nothing, as HOOK-5
and HOOK-6 say of every hook.

A hook is stopped as well when the record holds another digest than the one it was read at, which is
so for a plugin that is enabled and was updated, or removed and added again, since the hooks were
read. Such a hook is not run and no notice is given, since no file changed on disk, and a yes the
session gave for the earlier files is not honoured. What happens next depends on the moment:

- `file-changed`, in the full-screen interface. At the next change of the file an entry watches, the
  looks find the entry stale, read that plugin's hooks again from its current files, keep the change
  that was found and ask about the entry as the first time, at that change. A no runs nothing and is
  asked again only at a later session. An entry the update removed is dropped, so nothing is asked,
  run or watched for it, and an entry the update added is watched. This needs no `/plugin` command in
  the session, so it covers a plugin updated in another terminal or on the desktop Plugins page. A
  plugin that is disabled stays silent and is not read again.
- `turn-started`, `turn-finished`, `tool-finished`, `checkout-made`, `compacted` and `prompt-shown`.
  `PluginHooks::read` runs at the start of each turn (`crates/agent/src/turn.rs`), so an update made
  outside the session is seen at the next turn and the hook is asked about as the first time. For
  `prompt-shown`, which never asks, the hook fires only where the updated files have an answer of
  yes, which is none until another moment asks.
- `session-started` fires once, at the start, so an update made later does not concern it.
- `session-ended` uses the hooks `SessionMoments::keep_answers` read when the session began
  (`crates/agent/src/hooks.rs`) and is never asked. A plugin updated after the session began has its
  `session-ended` hook stopped with no notice, until the next session (Known costs).

In the full-screen interface a `/plugin` command that added, updated, removed, enabled or disabled a
plugin rebuilds the watcher at once, from the plugin's files as they are, and drops what the session
answered about that plugin, so the hooks are asked about as the first time. An enable or a disable
drops no recorded yes, and an update that found nothing to replace drops nothing.

**Why.** A hook is a program that runs on the person's machine with their access, and a plugin is
files somebody else wrote. The yes to the install listing was about reading a list, and running a
program the first time is a decision about that program, so it is asked where the program would
run, in a session the person is watching. The digest holds the plugin's directory as well as the
argv because a hook is usually an argv that starts a script in the plugin, and an approval bound to
the argv alone would still hold after the script changed. The directory is hashed before the question
too, so a changed plugin is not put to a person as though it were the one they listed.

No mode answers it, for the reason a recorded line outlives the mode: a yes is kept against a
program somebody else wrote, and a record saying the person approved it must be one they gave.
`session-ended` and `prompt-shown` never ask because the moment either fires is one where a question
cannot be put, and a hook that is left unasked there fires after the person has answered it at
another moment.

`verified-by: bravebot_agent::plugin_hooks::a_plugin_hook_runs_nothing_until_the_question_is_answered_yes`
`verified-by: bravebot_agent::plugin_hooks::a_hook_answered_yes_is_not_asked_again_in_the_session`
`verified-by: bravebot_agent::plugin_hooks::a_no_leaves_the_hook_silent_and_is_asked_again_in_a_later_session`
`verified-by: bravebot_approval::lib::the_hook_question_in_lines_writes_out_characters_that_draw_as_nothing_and_counts_them`
`verified-by: bravebot_cli::plain::a_plugin_hook_in_lines_writes_out_characters_that_draw_as_nothing_and_counts_them`
`verified-by: bravebot_tui::confirm::hook::the_question_writes_out_characters_that_draw_as_nothing_and_counts_them`
`verified-by: bravebot_tui::confirm::hook::both_front_ends_give_the_same_words_and_the_same_count`
`verified-by: bravebot_agent::plugin_hooks::the_approval_and_the_program_keep_the_words_the_plugin_wrote`
`verified-by: bravebot_agent::plugin_hooks::a_recorded_yes_is_not_asked_again_in_a_later_session`
`verified-by: bravebot_agent::plugin_hooks::where_nobody_can_be_asked_no_plugin_hook_fires`
`verified-by: bravebot_agent::plugin_hooks::a_disabled_plugin_carries_no_hook`
`verified-by: bravebot_agent::plugin_hooks::the_persons_own_hooks_are_never_asked_about`
`verified-by: bravebot_agent::plugin_hooks::a_state_directory_that_is_not_named_gives_no_plugin_hook`
`verified-by: bravebot_agent::plugin_hooks::a_script_edited_after_a_yes_stops_the_hook_and_names_the_plugin_once`
`verified-by: bravebot_agent::plugin_hooks::a_tree_that_differs_is_not_asked_about`
`verified-by: bravebot_agent::plugin_hooks::the_join_that_never_asks_hashes_the_directory_again`
`verified-by: bravebot_agent::plugin_hooks::a_plugin_disabled_after_a_yes_fires_nothing_and_keeps_its_answer`
`verified-by: bravebot_agent::incognito::a_yes_to_a_plugin_hook_in_a_private_session_is_not_written_down`
`verified-by: bravebot_agent::plugin_hooks::enabling_an_unchanged_plugin_asks_nothing_and_a_changed_one_does_not_fire`
`verified-by: bravebot_agent::plugin_hooks::a_removed_plugin_is_asked_about_again_when_it_is_installed_again`
`verified-by: bravebot_agent::plugin_hooks::a_plugin_hook_is_told_the_moment_only_and_its_output_is_not_read`
`verified-by: bravebot_agent::plugin_hooks::a_turn_fires_a_plugin_hook_only_after_a_yes`
`verified-by: bravebot_agent::plugin_hooks::a_no_leaves_a_plugin_hook_silent_and_the_next_session_asks_again`
`verified-by: bravebot_agent::plugin_hooks::a_turn_nobody_can_ask_about_fires_no_plugin_hook`
`verified-by: bravebot_agent::plugin_hooks::a_script_edited_after_a_yes_stops_the_hook_and_the_turn_names_the_plugin_once`
`verified-by: bravebot_agent::plugin_hooks::a_hook_on_tool_finished_asks_through_the_lent_confirmer_and_fires_after_a_yes`
`verified-by: bravebot_config::hooks_approved::a_withdrawal_writes_through_no_link_planted_at_the_old_temporary_name`
`verified-by: bravebot_config::hooks_approved::a_withdrawal_leaves_no_temporary_and_uses_no_fixed_name`
`verified-by: bravebot_agent::plugin_hooks::a_plugin_hook_on_session_started_fires_only_after_a_yes_in_a_watched_session`
`verified-by: bravebot_agent::plugin_hooks::a_no_at_session_started_is_asked_again_in_a_later_session`
`verified-by: bravebot_agent::plugin_hooks::a_plugin_hook_on_session_ended_fires_only_one_already_answered_and_never_asks`
`verified-by: bravebot_agent::plugin_hooks::a_plugin_hook_on_file_changed_asks_then_fires`
`verified-by: bravebot_agent::plugin_hooks::a_no_at_file_changed_is_asked_once_and_again_in_a_later_session`
`verified-by: bravebot_agent::plugin_hooks::a_changed_tree_stops_the_session_moments_and_file_changed`
`verified-by: bravebot_agent::plugin_hooks::a_plugin_entry_naming_a_file_outside_the_directory_is_not_watched`
`verified-by: bravebot_agent::plugin_hooks::a_watcher_kept_across_an_update_asks_again_at_the_next_change`
`verified-by: bravebot_agent::plugin_hooks::a_watcher_kept_across_a_remove_and_an_add_asks_again_at_the_next_change`
`verified-by: bravebot_agent::plugin_hooks::a_no_after_an_update_runs_nothing_and_is_asked_once`
`verified-by: bravebot_agent::plugin_hooks::a_yes_given_before_an_update_does_not_carry_over_to_the_updated_plugin`
`verified-by: bravebot_agent::plugin_hooks::an_update_that_removes_the_file_changed_entry_leaves_nothing_to_ask_run_or_watch`
`verified-by: bravebot_agent::plugin_hooks::a_plugin_disabled_after_the_watcher_began_stays_silent_and_is_not_read_again`
`verified-by: bravebot_agent::plugin_hooks::a_hook_read_before_an_update_is_stopped_with_no_notice`
`verified-by: bravebot_agent::plugin_hooks::an_approved_plugin_hook_at_turn_started_is_not_handed_an_agent_socket_or_a_daemon_address`
`verified-by: bravebot_agent::plugin_hooks::an_approved_plugin_hook_on_file_changed_is_not_handed_an_agent_socket_or_a_daemon_address`
`verified-by: bravebot_tui::plugin_watch_tests::add_builds_the_watcher_for_the_new_plugin`
`verified-by: bravebot_tui::plugin_watch_tests::update_builds_the_watcher_from_the_new_version`
`verified-by: bravebot_tui::plugin_watch_tests::remove_builds_the_watcher_without_the_plugin`
`verified-by: bravebot_tui::plugin_watch_tests::disable_and_enable_build_the_watcher_again`
`verified-by: bravebot_agent::permission_mode::no_mode_answers_the_question_about_a_plugins_hook`
`verified-by: bravebot_config::hooks_approved::the_digest_follows_the_plugin_the_moment_the_argv_and_the_tree`
`verified-by: bravebot_config::hooks_approved::the_digest_is_a_sha256_over_the_documented_length_prefixed_fields`
`verified-by: bravebot_config::hooks_approved::a_line_that_is_not_a_digest_and_a_name_approves_nothing`
`verified-by: bravebot_config::hooks_approved::a_yes_is_one_line_and_is_written_once`
`verified-by: bravebot_config::hooks_approved::withdrawing_a_plugin_removes_its_lines_and_leaves_the_others_as_they_are`
`verified-by: bravebot_tui::confirm::hook::the_question_names_the_plugin_the_moment_and_every_word_of_the_argv`
`verified-by: bravebot_tui::confirm::hook::a_yes_that_will_not_be_written_says_so`
`verified-by: bravebot_tui::confirm::hook::only_a_y_approves_and_a_lost_terminal_is_a_no`
`verified-by: bravebot_tui::confirm::hook::no_yes_is_taken_before_every_word_of_a_long_argv_has_been_drawn`
`verified-by: bravebot_approval::lib::the_hook_question_in_lines_marks_the_plugins_words_and_pictures_control_characters`
`verified-by: bravebot_cli::plain::a_plugin_hook_is_asked_in_lines_and_only_a_yes_approves`
`verified-by: bravebot_cli::plain::a_plugin_hook_at_the_start_of_a_lines_session_is_asked_and_runs_only_after_a_yes`
`verified-by: bravebot_cli::running::a_one_shot_run_fires_no_plugin_hook_even_one_the_person_said_yes_to`
`verified-by: bravebot_tui::session_moments_tests::a_plugin_hook_at_the_start_is_asked_after_the_screen_is_up_and_runs_after_the_yes`
`verified-by: bravebot_tui::session_moments_tests::a_plugin_question_is_put_only_with_an_empty_box_and_no_sessions_screen`
`verified-by: bravebot_ui_bridge::plugin_hooks::a_yes_in_the_window_runs_the_hook_and_saves_one_line_a_later_session_finds`
`verified-by: bravebot_ui_bridge::plugin_hooks::a_no_in_the_window_runs_nothing_and_is_asked_again_in_a_new_session`
`verified-by: bravebot_ui_bridge::plugin_hooks::a_changed_plugin_file_gives_the_window_one_notice_and_no_question`
`verified-by: bravebot_ui_bridge::plugin_hooks::a_tool_finished_and_a_turn_finished_hook_each_ask_the_window_and_run_after_a_yes`
`verified-by: bravebot_ui_bridge::plugin_hooks::a_prompt_shown_hook_runs_in_the_window_only_with_an_earlier_yes_and_never_asks`
`verified-by: bravebot_ui_bridge::plugin_hooks::a_session_started_hook_asks_before_the_turn_sends_anything_and_is_announced_after_the_yes`
`verified-by: bravebot_ui_bridge::plugin_hooks::a_no_or_a_stop_at_session_started_runs_nothing_and_is_asked_again_in_a_new_session`
`verified-by: bravebot_ui_bridge::plugin_hooks::a_session_ended_hook_runs_in_a_desktop_session_only_with_an_earlier_yes_and_never_asks`
`verified-by: bravebot_ui_bridge::plugin_hooks::an_editor_over_acp_runs_no_plugin_hook_even_with_a_saved_yes`
`verified-by: bravebot_ui_bridge::plugin_hooks::the_local_host_runs_no_plugin_hook_even_with_a_saved_yes`
`verified-by: bravebot_ui_bridge::answering_tests::a_plugin_hook_is_asked_about_only_by_a_session_that_asks_and_one_client_that_answers_all`
`verified-by: bravebot_ui_bridge::refusal::a_plugin_hook_is_put_to_the_window_and_only_its_own_yes_approves_it`
`verified-by: bravebot_ui_bridge::refusal::a_waiting_plugin_hook_is_refused_by_a_close_and_by_a_cancel`
`verified-by: by-construction (a session started with --safe reads no plugin hook because the reader of plugin hooks in crates/agent/src/plugin_hooks.rs returns none while the safe flag is engaged)`

## The file

```json
{
  "hooks": [
    { "on": "tool-finished", "tool": "write_file", "run": ["cargo", "fmt"], "timeout": 120 },
    { "on": "turn-finished", "run": ["/usr/bin/osascript", "-e", "display notification \"done\""] }
  ]
}
```

## Known costs

- **A hook is told the moment and not the path.** The formatter above runs over the project rather
  than over the file that changed, because HOOK-5 hands a hook nothing a model wrote. For a
  formatter that is a slower run of the same work; for something that wanted to act on one file it
  is the feature not being there. Widening what a hook is told is a decision to take when a use
  case needs it, and taking it late is cheap while taking it back is not.
- **Nothing a hook prints is kept.** Its output goes nowhere, so debugging one means having it
  write a file. Showing it would mean a program's bytes on the screen of a session whose whole
  arrangement is about which bytes reach which reader, and collecting it would mean holding output
  that nothing is allowed to read.
- **A hook runs while the turn waits.** Every hook is time added to the turn, up to the bound in
  HOOK-7 per hook, which is 30 seconds or the entry's own `timeout` up to 600. A `tool-finished`
  hook on every call pays that on every call. A cancel ends one that is running for the moments
  HOOK-7 names, and a hook for `turn-finished`, `session-started`, `session-ended` or `file-changed`
  runs to its bound however the person cancels. Running one
  without waiting is not offered, because then a formatter and the next tool call would be reading
  and writing the same file at once.
- **A hook named by a relative path runs what a stage may have written.** A name with a separator
  is the person's path and runs from the directory the turn works in (HOOK-4), which a stage of
  `run` may write, so `./scripts/format.sh` runs, unconfined and with the person's access, whatever a
  confined stage left at that name. Looking such a name up as a bare name is would refuse the
  person's own script in their own project. A hook that must not run a file a stage could write
  names its program by an absolute path outside the session's directories. A `checkout-made` hook
  runs in a checkout of HEAD, so there `./scripts/setup.sh` runs the repository's own file at that
  name, which is a command that arrived with a clone, and a hook that must not do that names its
  program by an absolute path outside the repository.

  The same cost applies to an approved plugin hook ([HOOK-11](#HOOK-11)). A saved approval covers
  the plugin's name, the moment, the expanded command and the plugin's tree. It covers neither the
  workspace nor the contents of an executable outside that tree. If the hook names `./scripts/format.sh`,
  it can run a different project's copy without asking again, including one a confined stage wrote.
  An absolute path into a directory a stage can write also runs whatever the stage left there.
- **A tool a hook starts by name is found only among the entries bravebot searches.** A hook that is
  a script with an `env` shebang, or a launcher that starts another program by name, has that name
  looked up in the `PATH` entries a confined stage may not write (HOOK-4), as they stand when the
  hook fires: a directory a stage is given writes in later in the session leaves them from then on.
  A formatter that starts a tool from a project's `node_modules/.bin`, or from an activated
  virtualenv's `bin`, does not find it there. A hook that needs a tool from one of them names it by a
  path in its `run`, which runs whatever is at that path, as the entry above says.
- **`prompt-shown` holds the prompt back while it runs.** The hook runs before the question is
  drawn, up to the bound in HOOK-7, so a slow notifier delays the prompt it was meant to announce.
  Starting one in the background is not offered, for the reason a hook that does not wait is not.
  A hook that must return at once starts its own long work and exits.
- **`prompt-shown` covers questions the turn raises, and no others.** The trust question asked when
  an interface opens, and a question put to a person outside a turn, fire nothing: no turn is
  running to read the hooks. A confirmer that refuses without asking, such as a
  one-shot run's for everything but a plan, fires it for nothing it refuses. A channel that
  closed during the turn is found closed only when a question fails to send, so the question that
  finds it closed fires it once.
- **`checkout-made` holds its delegate back while it runs.** The delegate makes no request until its
  hook has ended, up to the bound in HOOK-7, so a setup that installs dependencies delays the work
  by as long as it takes, and one that needs longer than 30 seconds states a `timeout`. Cancelling
  the turn, or stopping the delegate alone, ends a setup that is running with every program it
  started (HOOK-7), and the checkout stays kept ([CHECKOUT-22](checkouts.md#CHECKOUT-22)). A
  call that gives several delegates a checkout runs the hooks at the same time, so they share the
  machine and a package manager's cache, and the status that names a running hook (HOOK-9) names
  the one that began last and clears when the first of them ends.
- **`compacted` does not say who asked.** A compaction a person asked for and one the budget forced
  fire the same hooks with the same line, because HOOK-5 hands a hook the moment and nothing else. A
  hook that must tell them apart has no way to, and widening what a hook is told is a decision to
  take when a use case needs it. Two moment names would answer it without touching HOOK-5, at the
  cost of a person declaring a hook twice for the same reaction.
- **There is no moment before a compaction.** A hook runs after the summary has been adopted, so one
  that has to save something while the full history is still in the request has nowhere to attach.
  Firing before would be advisory only (HOOK-6) and would fire for a summary the gate then refuses
  ([COMPACT-1](compaction.md#COMPACT-1)) or that fails, which leaves the conversation as it was.
- **A delegate's compaction fires nothing.** The delegate's conversation is its own, so a person
  whose delegates compact does not hear of it.
- **A bridge-held session begins with its first turn.** A session a window, an editor or the local
  host opened and used for no turn fires neither moment, and a command meant to run when the window
  opens runs when the person first sends something. A session opened from a record fires
  `session-started` for the turn that resumes it, so a command meant to run once for a conversation
  runs once for each time the conversation is opened.
- **A bridge-held session closed while its `session-started` hook runs is closed when that hook
  ends.** The hook belongs to the first turn, which a stop does not reach, so `session.closed` waits
  for the hook's bound (HOOK-7) and then for `session-ended`, and a process whose input ended in that
  time may leave its ten second wait before `session-ended` has run.
- **A `session-ended` hook that goes wrong on a bridge-held session is said to nobody.** The session
  is closed when the hook runs, and no turn is left to carry a sentence. A hook that must be known to
  have run writes a file.
- **A bridge-held session ended by a process that is killed fires no `session-ended`.** The desktop
  and editor processes wait ten seconds for the hooks that end their sessions when their input ends,
  and a hook that outstays the wait is cut off with the process.
- **`session-started` holds the first prompt back while it runs.** The hook runs before the first
  turn is sent, up to the bound in HOOK-7, so a slow one delays the session it announces. Starting one
  in the background is not offered, for the reason a hook that does not wait is not. A hook that
  starts a long-running service starts it on its own and exits.
- **`session-ended` is advisory.** A process that is killed outright, or stopped by a signal
  such as Ctrl-C in a one-shot run or a session in lines, runs none, and a hook that outstays its 5
  seconds is stopped while the person is waiting to be handed their prompt back.
- **A session handed to the background fires no `session-ended`.** `/bg` leaves the terminal and the
  session goes on in another process, which fires neither moment, so a hook cannot end what
  `session-started` began for it.
- **A conversation begun inside an open interface fires nothing.** `/resume` and `/clear` begin
  another conversation in the interface that is already open, so a command meant to run once for each
  conversation runs once for the interface.
- **A one-shot run looks at no file.** A run is one turn, so an entry for `file-changed` fires
  nowhere in it. A session a background process holds looks at none either. A plugin's `file-changed`
  entry fires in the full-screen interface alone (HOOK-11).
- **A `/plugin` command in the full-screen interface starts the looks again.** The new looks take
  their own first look, so a change to a watched file made in the moment between the two is not
  reported, and an entry that ran a moment before may run again at its next change without waiting
  out the 5 seconds.
- **A plugin's `session-ended` hook stops after the plugin is updated during the session.** The hook
  is read when the session begins and is never asked (HOOK-11), so a plugin updated, or removed and
  added again, after that has its `session-ended` hook stopped with no notice until the next session,
  which asks about the updated files.
- **One change runs a hook once for each open session.** Each session looks for itself (HOOK-10), so a
  window holding two sessions, or two sessions in one directory, run the same hook twice for one
  change, and each session pays the cost of its own looks.
- **Trouble from a `file-changed` hook in a bridge-held session is said at the end of the next turn or
  not at all.** With no turn running it is held (HOOK-7), up to 64 sentences, and later ones are
  dropped. What is held when the session is closed, or
  after its last turn ended, is said to nobody. A hook that must be known to have run writes a file.
- **`file-changed` does not say which file.** A hook is told the moment and nothing else (HOOK-5), so
  a person who wants one command for two files declares two entries. The desktop form has no field
  for `path`, so a file holding one is reported as not wholly read and is edited by hand.
- **A command that writes the file it watches runs every 5 seconds or so.** Nothing stops that but
  the floor between runs and the person's own command.
- **A change is noticed by looking.** A file written and put back to the same size and modification
  time between two looks is not seen, as a watch a turn armed is not ([FSWATCH-3](file-watches.md#FSWATCH-3)).
- **A hook added to the file while a session runs is not part of it.** The hooks a session fires at
  its end are the ones it read at its start (HOOK-10).
- **A plugin hook only on `session-ended` fires only after an earlier yes.** The question is never
  put as the interface is left (HOOK-11), so the hook runs once the person has answered yes to a hook
  of that plugin at another moment, or an earlier session recorded the yes.
- **A `file-changed` question of a plugin waits while the person has a draft.** The question is put
  only with an empty input box and no Sessions screen open, so a key typed into a draft is never the
  answer. The run of that entry is delayed until the box is empty or the interface is left, and a
  question the interface leaves unanswered is a no that records nothing.
- **An editor over ACP and the local host cannot approve a plugin hook, so none runs there.** Neither
  puts the question, and a yes recorded elsewhere does not make one run (HOOK-11).
- **A desktop session fires no `file-changed` hook of a plugin.** A file can change while no turn is
  running, and the bridge can ask only while one is (HOOK-11).
- **A plugin's `session-started` question in a desktop session holds the first turn until it is
  answered.** Stopping the turn is a no, and the session does not ask about the hook again.
- **The plugin hooks file's dropped entries are counted in the install listing and not shown.** The
  reader leaves out an entry it cannot use (HOOK-7), and the install prompt says how many it passed
  over and not what they said, since a dropped entry's text is not carried anywhere.
- **A notice that a plugin no longer matches its record is a plain sentence.** The plugin's name is
  validated to letters, digits and hyphens at install, so it holds no control character, and no
  front end draws a notice's parts behind the margin. The hook question, which shows words the
  plugin wrote, is drawn behind it.
- **A plugin hook only on `prompt-shown` waits for another moment to ask.** A question is on screen
  when that moment fires and cannot put another, so the hook fires only once the person has answered
  yes to it in this session or an earlier one.
