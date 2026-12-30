---
id: WORKER
title: External agent workers
status: normative
governs:
  - crates/peer/src/lib.rs
  - crates/config/src/acp_workers.rs
documented-by: none (nothing a person can run reaches a worker yet)
---

## Scope

A **worker** is a program other than bravebot that a delegated task is handed to, spoken to with the
Agent Client Protocol over its standard input and output. This spec is bravebot as the client.
Bravebot as the program an editor speaks to is [acp.md](acp.md).

Built so far are the protocol client, `bravebot-peer`, and the declaration (WORKER-7). Nothing
starts or offers a worker yet, so no run of bravebot reaches the client.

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

Of a line a worker writes, the client reads the `method` and `id` that say what kind of message it
is, whether a reply holds an `error`, and in a `session/update` which parts are the agent's message
text. It reads no stop reason and no error message. A failure is one of five the client names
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
more than 8, unasked, and every request after the sixteenth of one prompt.

`verified-by: bravebot_peer::client::a_permission_request_is_answered_with_the_option_the_person_picked`
`verified-by: bravebot_peer::client::a_permission_request_nobody_picks_from_is_cancelled`
`verified-by: bravebot_peer::client::a_permission_request_with_too_many_options_or_none_is_cancelled_unasked`

<a id="WORKER-5"></a>
### WORKER-5: every request to a worker has a deadline and can be stopped

Each request ends at the deadline the caller gives, at the caller's stop flag, or when the worker
closes its output, whether the worker is writing or silent. Time a person spends on a permission
request does not count. A prompt ended by the deadline or the flag sends `session/cancel` first.
The client stops no process: the caller does.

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
named. Nothing starts a worker yet, so such a delegate ends without running: no model is asked its
task and no program is started.

`verified-by: bravebot_agent::turn::a_delegate_naming_a_worker_is_not_run_here`

**Why.** The line sends the task to another program, so only the person may write it. A definition
loaded without it would run the task here, which its author did not ask for.

`verified-by: bravebot_agent::agents::an_acp_line_is_obeyed_from_the_persons_own_definition_alone`
