---
id: WORKER
title: External agent workers
status: normative
governs:
  - crates/peer/src/lib.rs
  - crates/config/src/acp_workers.rs
  - crates/agent/src/external.rs
documented-by: none (the website does not describe workers yet)
---

## Scope

A **worker** is a program other than bravebot that a delegated task is handed to, spoken to with the
Agent Client Protocol over its standard input and output. This spec is bravebot as the client.
Bravebot as the program an editor speaks to is [acp.md](acp.md).

A declared worker (WORKER-7) named by a definition (WORKER-8) runs as one delegate, which sends
it one task and returns its answer. There is no follow-up message to a running worker, no wait for
one, and no managed setting that turns workers off.

## Clauses

<a id="WORKER-1"></a>
### WORKER-1: a worker is offered no capability of bravebot's

The handshake advertises no file system capability and no terminal capability, and the one session
is opened with no MCP server. A request from a worker for any method but
`session/request_permission` is answered with the JSON-RPC error for a method that was not found, so
a worker reads and writes only what its own confinement lets it.

`verified-by: bravebot_peer::client::a_worker_is_offered_no_file_terminal_or_server`
`verified-by: bravebot_peer::client::a_request_for_a_file_or_a_terminal_is_answered_method_not_found`

<a id="WORKER-2"></a>
### WORKER-2: a worker's answer is the text of its message, labelled as a server's result is

The answer to a prompt is the text of the worker's `agent_message_chunk` updates, in order. Its
thoughts, plan, tool calls and their results are not part of it. The answer is labelled untrusted
and private under the capability a server of the same name would hold, and the client gives it out as
a labelled value and no other way. Past 1 MiB the answer is cut, and the caller is told it was.

**Why.** A worker is a program the person declared, holding whatever it read, and nothing it writes
says whether any of that was the person's.

`verified-by: bravebot_peer::client::the_answer_is_the_message_text_alone_and_is_untrusted`
`verified-by: bravebot_peer::client::an_answer_past_the_cap_is_cut_and_said_to_be`

<a id="WORKER-3"></a>
### WORKER-3: the client reads the envelope and nothing else of what a worker says

Of a line a worker writes, the client reads:

- the `method` and `id` that say what kind of message it is;
- whether a reply holds an `error` or a `result`;
- the session id in the reply to `session/new`, which it sends back as it came;
- in a `session/update`, which parts are the agent's message text;
- in a permission request, how many options there are and how long its title, arguments and option
  words are ([WORKER-4](#WORKER-4)), and each option's id, which it sends back as it came.

It reads no stop reason, no error message and no option `kind`. A failure is one of five the client names
(an error reply, the worker gone, the deadline passed, stopped by the caller, a line it cannot use)
and none has a field, so no word of the worker's is in one.

Which parts of an update are taken as the answer is a decision read from the worker's bytes. It is
the sixteenth entry of the [Known costs](labels.md#known-costs).

`verified-by: bravebot_peer::client::an_error_reply_is_a_failure_with_none_of_the_workers_words`

<a id="WORKER-4"></a>
### WORKER-4: a worker's permission request is put to a person, who picks an option by its place

The request's title, its arguments and the words of each option reach the caller as labelled values,
with control and invisible characters made spaces, for a screen. The person picks an option by its
place in the list and the client sends that option's id back as it came. The option's `kind` is not
read, so what a worker calls an option decides nothing. With nobody to ask, with no pick, or with a
pick that names no option, the worker is answered `cancelled`. So is a request with no option or
more than 8, unasked; so is one with no arguments and no title that holds a character other than
whitespace, control and invisible ones, since the person would be shown no action; so is one whose
title, arguments or option words are longer than 1024 characters, since what a person allows would
run past what they saw. So is every request after the sixteenth of one prompt.

`verified-by: bravebot_peer::client::a_permission_request_is_answered_with_the_option_the_person_picked`
`verified-by: bravebot_peer::client::a_permission_request_nobody_picks_from_is_cancelled`
`verified-by: bravebot_peer::client::a_permission_request_with_too_many_options_or_none_is_cancelled_unasked`
`verified-by: bravebot_peer::client::a_permission_request_too_long_to_draw_whole_is_cancelled_unasked`
`verified-by: bravebot_peer::client::a_permission_request_naming_no_action_is_cancelled_unasked`
`verified-by: bravebot_peer::client::a_permission_request_past_the_most_of_one_prompt_is_cancelled_unasked`
`verified-by: bravebot_agent::external_worker::a_form_the_person_picks_nothing_in_is_answered_cancelled`

<a id="WORKER-5"></a>
### WORKER-5: every request to a worker has a deadline and can be stopped

The requests of one run share one time limit, which the caller gives. A request ends when the
worker has used up that limit over this and every earlier request, at the caller's stop flag, or
when the worker closes its output, whether the worker is writing or silent. Time a person spends on
a permission request does not count. A prompt ended by the deadline or the flag sends
`session/cancel` first. The client stops no process: the caller does.

`verified-by: bravebot_peer::client::the_handshake_and_the_prompt_share_one_time_limit`
`verified-by: bravebot_peer::client::a_persons_time_on_a_permission_request_is_not_the_workers`
`verified-by: bravebot_peer::client::a_worker_that_keeps_writing_is_still_timed_out_and_told_to_cancel`
`verified-by: bravebot_peer::client::a_silent_worker_is_stopped_by_the_flag_and_told_to_cancel`
`verified-by: bravebot_peer::client::a_worker_that_goes_away_is_reported_at_once_with_what_it_had_said`

<a id="WORKER-6"></a>
### WORKER-6: a follow-up is sent in the worker's one session

A second prompt is sent under the session id the worker gave, so the worker has what it read for
the first.

`verified-by: bravebot_peer::client::a_second_prompt_is_sent_in_the_same_session`

<a id="WORKER-7"></a>
### WORKER-7: a worker is declared by the person, and only a whole entry declares one

`acpWorkers.<alias>` in settings declares a worker: `command` (an absolute program path and its
arguments), and optionally `env` (names of variables to pass on), `reads` (absolute file paths),
`allowedHosts` and `timeoutSeconds` (1 to 3600, 600 where unnamed). It is obeyed from the person's
own settings file and the one named on the command line, and from no checkout or managed file. An
entry with an unknown key or a value that does not fit declares nothing.

**Why.** A declaration names a program to start and what it may reach. A misspelled limit read as
no limit would start it with more than the person wrote.

`verified-by: bravebot_config::settings::only_the_persons_files_declare_a_worker_and_only_a_whole_one`

<a id="WORKER-8"></a>
### WORKER-8: a definition of the person's own names the worker a task goes to

`acp: <alias>` in a definition under `~/.bravebot/agents` makes its delegate the declared worker of
that name. Such a definition is `kind: reader`, has none of `tools`, `model`, `skills`, `effort`,
`writes`, `mcpServers`, `spawns`, `rounds`, `budget`, `goal`, `answer`, `memory` or `isolation`, and
is not `mode: primary`. One that breaks any of this is not loaded. A definition with an `acp:` line
in a project or a plugin is not loaded either. The planner selects a worker by the definition's name,
and only the planner starts one. A later definition of the same name keeps the worker the earlier one
named. What starting one takes is WORKER-9.

**Why.** The line sends the task to another program, so only the person may write it. A definition
loaded without it would run the task here, which its author did not ask for.

`verified-by: bravebot_agent::agents::an_acp_line_is_obeyed_from_the_persons_own_definition_alone`
`verified-by: bravebot_core::delegate::a_later_definition_cannot_drop_or_swap_the_worker_of_the_one_it_replaces`

<a id="WORKER-9"></a>
### WORKER-9: a worker is started only on the person's answer

Only the planner's own delegate starts a worker; a delegate of a delegate is refused. Before the
program starts, the person is asked with the whole text it will be sent (the definition's
instructions, a blank line, the task), every time and in every permission mode, bypass included.
Where they refuse or there is nobody to ask, nothing starts. A client that draws no card for a call
asked every time asks nobody, so no worker starts there and the person is told that the client
cannot ask them. A deny rule `Mcp(<alias>:prompt)`
refuses it without asking. A worker nobody declared is not started, and no model runs its task here.

A worker runs no model or round here, so a call for one that names `model`, `effort`,
`temperature`, `budget`, `total_budget`, `goal` or `mcp_servers` is refused in words and starts
nothing. So is such a call where any entry of `each` starts a worker, whichever entry names the
choice.

A worker is sent that text and nothing else, so a call that hands `references` to one, or whose
entry for one waits `after` another, is refused in words and starts nothing.

`spawn_agent` lists a definition that names a worker with the external agent's alias and no round
limit. It is not a task of a team board: `team_board` does not offer the name, and a task that uses
it is refused, since a worker is sent no report of the tasks it would depend on.

`verified-by: bravebot_agent::external_worker::a_worker_nobody_approved_is_not_started`
`verified-by: bravebot_agent::external_worker::a_deny_rule_keeps_a_worker_from_being_asked_about`
`verified-by: bravebot_agent::turn::a_worker_nobody_declared_is_not_run_by_a_model_here`
`verified-by: bravebot_agent::external_worker::a_delegate_of_a_delegate_starts_no_worker`
`verified-by: bravebot_agent::external_worker::a_team_board_is_not_offered_a_worker_and_starts_none`
`verified-by: bravebot_agent::external_worker::a_client_that_cannot_ask_is_said_to_be_why_no_worker_starts`
`verified-by: bravebot_core::policy::a_call_choosing_what_a_worker_cannot_take_is_refused`
`verified-by: bravebot_agent::tools::tests::delegate_offers::a_call_that_would_hand_a_worker_more_than_its_task_starts_none`
`verified-by: bravebot_agent::external_worker::a_worker_cannot_be_handed_references`

<a id="WORKER-10"></a>
### WORKER-10: a worker is confined, and writes only a directory of its own

A worker may read the workspace, its own program and the files its `reads` names, write one new
directory that is removed afterwards, and reach the hosts its `allowedHosts` names, with no network
where it names none. No registry host of a toolchain is added to them, whatever its program is. Its standard error is discarded. It is not started where this machine cannot
confine it, or where the workspace is, is inside or holds a place credentials are kept. Its process
group is killed when its delegate ends.

A `reads` file in the state directory is not granted, as none is to a server
([SERVERS-10](mcp-servers.md#SERVERS-10)), since bravebot keeps its own keys there. The other
places such a path is refused for are not refused here: the person declared the file for this
program, and the program's own sign-in may be kept in one.

**Why.** A file a worker writes into a trusted directory would be read as trusted.

`verified-by: bravebot_agent::external_worker::a_worker_writes_only_its_own_directory_reaches_no_network_and_leaves_no_process`
`verified-by: bravebot_agent::external_worker::a_worker_reaches_no_host_its_declaration_does_not_name`
`verified-by: bravebot_agent::external::a_workspace_that_holds_credentials_or_lies_among_them_starts_no_worker`
`verified-by: bravebot_agent::external::a_declared_read_in_the_state_directory_is_not_granted`

<a id="WORKER-11"></a>
### WORKER-11: a worker's delegate answers by reference

The delegate's report is the worker's answer, labelled as WORKER-2 says. A permission request is
drawn as a form of one question, the request and its options, every word of them the worker's and
drawn as such. Picking an option answers the worker with it; skipping or closing the form refuses
the request. The terminal client starts such a form with no option under the cursor, and only an
arrow key puts it on one, so text typed as the form appears picks none. It takes no pick until every
row of the request has been drawn, and the option picked has room to be drawn whole. A worker that fails
is a delegate that did not finish: the person is told which failure it was, and the planner is given
none of the worker's words.

`job_output` with `send` naming a running worker's delegate is refused and nothing is held, since
a worker is sent nothing after its task. With `kill` the program is ended, and none of its answer
is returned. Cancelling the turn ends a running worker too. A running worker is ended at its
`timeoutSeconds`, which is one limit for the whole run, counted while the client waits on the worker
and not while the person decides, and a run's own time limit does not end it
([CLI-38](cli.md#CLI-38)).

`verified-by: bravebot_peer::client::the_handshake_and_the_prompt_share_one_time_limit`
`verified-by: bravebot_tui::ask::a_workers_form_picks_nothing_until_the_person_moves_to_an_option`
`verified-by: bravebot_tui::ask::a_workers_form_takes_no_pick_until_every_row_has_been_drawn`
`verified-by: bravebot_agent::external_worker::a_running_worker_takes_no_message_and_a_stop_returns_no_answer`
`verified-by: bravebot_agent::external_worker::cancelling_the_turn_ends_a_running_worker`
`verified-by: bravebot_agent::external_worker::an_approved_worker_answers_by_reference`
`verified-by: bravebot_agent::external_worker::a_bypassing_turn_asks_to_start_a_worker_and_puts_its_permission_form`
`verified-by: bravebot_agent::external_worker::a_worker_that_fails_is_a_delegate_that_did_not_finish`
`verified-by: bravebot_agent::external_worker::a_runs_time_limit_does_not_end_a_running_worker`
