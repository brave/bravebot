---
id: TRACE
title: The trace
status: normative
governs:
  - crates/core/src/event.rs
  - crates/session/src/audit.rs
  - crates/ui-bridge/src/turn.rs
  - crates/agent/src/request_view.rs
documented-by: docs/website/docs/security/audit-trail.md
---

## Scope

What is recorded about every decision the system makes, what that record may contain, and how it
is read back.

A **gate** is a check that has to pass before anything consequential happens: content reaching the
model, a file being written, a program being run, a request leaving the process. Each one decides a
single question and refuses rather than warning, so there is no path to a consequence that does not
go through one. The trail is the record of those decisions.

## Clauses

<a id="TRACE-1"></a>
### TRACE-1: every gate decision is recorded, allowed or refused

A refusal is as much a record as a permission. A read and a write leave different trails, a
promotion is recorded as one, and the fields fixed before a turn observed anything are recorded
first. A promotion records the label it decided and nothing about where the path lands. Where a
tool tells the planner that a path resolves outside the workspace, the trail records that refusal
as well, with the remedy offered and the path named as the planner was told it: `ref:N` for a
reference, the path otherwise. A `run` line's redirection refused for leaving the workspace is
recorded the same way, with the remedy the planner was told, which is none where nobody can be asked
in the run ([CMDLINE-5](tools/command-line.md#CMDLINE-5)). The same holds for every file tool's
refusal for leaving the workspace ([TRUST-10](trust-map.md#TRUST-10)). A path inside the workspace that is refused for not being named
relative to its root, or for a `..` that lands inside it, is recorded with the remedy of naming it
relative to the workspace root, without the `..` for a climb ([TRUST-10](trust-map.md#TRUST-10)). A
write call the permission mode refuses before the tool runs
([MODE-3](permission-modes.md#MODE-3)), and a planned run it refuses from its plan, are recorded as
refusals under `permission_mode`, naming the tool, or the step and its tool, and the mode. The
sandbox mode `read-only` ([SANDBOX-22](sandboxing.md#SANDBOX-22)) is recorded the same way, under
`sandbox`, for a write call it refuses before the tool runs, a planned run it refuses for a step
that writes, and a `run` line it refuses for redirecting output into a file. A write call by a run
that holds no `file_write` capability ([DELEGATE-31](delegation.md#DELEGATE-31)) is recorded once
as a refusal under `capability`, naming the tool and saying that the run holds no `file_write`
capability, so nothing was written and nobody was asked.

The first reach of the file tools into a directory outside the workspace that the permission mode
gave ([PATHREQ-7](tools/request-path.md#PATHREQ-7)) is recorded as a `path_reach` permission naming
the mode, the directory, the tool and the argument that named the path. It records no trust and no
opened directory, since nothing was either, and a later call into the same directory adds none.

A `run` call that asks for no sandbox (`unconfined`, [SANDBOX-29](sandboxing.md#SANDBOX-29)) or for
credential scopes (`scopes`, [SANDBOX-26](sandboxing.md#SANDBOX-26)) and is refused is recorded as a
refusal under `sandbox`. The entry names the argument and each cause that held: the sandbox mode by
its name, a turn that confines none of its runs, a workspace not trusted, a managed closed network,
a delegate, and for `scopes` a platform with no sandbox, a session with no profile directory, or a
line every stage of which has an assignment in front of its program, and such a stage is given no
requested name. The sentence the planner reads names none of the session's causes; for the last it
says that every stage of the line has such an assignment, in fixed words that quote nothing of the
line.

A `run` line put to the person and not approved, by an answer of no, Ctrl-C or nobody being there
to ask, is recorded as a refusal under `approval` saying the line was not approved and did not run.
A question the auto mode's classifier did not allow is not a refusal: it is put to the person, and
the `auto_mode` entry before it ([TRACE-7](#TRACE-7)) is what tells its no from the person's.
Its `sandbox` entry, which names the mode the programs ran in, is written only once the line is
approved, so a line that did not start is not recorded as having run.

A `run` line that asked for `unconfined` or `scopes` and was accepted is given `(U,priv)` for its
output whatever vouched for the same line without the request, and its `provenance` entry states
`(U,priv)`.

A delegate the gate approved and its checkout then refused is recorded as a refusal under
`delegate`, not as a permission. The entry gives the delegate's number, one fixed cause (the
isolation argument was neither `checkout` nor `checkout_with_changes`, a reader asked for one, the run already works in one, the
sandbox mode is `read-only`, no state directory, the checkouts would sit inside the working
directory, an opened directory holds the working directory, an opened directory holds the checkouts, the directory for checkouts is
unusable, or the repository was refused), the directory a person opened where that was the cause,
and how many of the call's delegates were not started, the withdrawn one included. The delegate
still takes no number and no place under the ceiling ([DELEGATE-7](delegation.md#DELEGATE-7)).

A write, an edit, a fetch, a search or a save (`write_file`, `edit_file`, `fetch_url`, `web_search`
and `download_url`) that is put to a person who does not approve it is recorded as a refusal under `approval`, and so is
each file `apply_checkout` brings back and a write a manifest run plans. The entry names the tool, or
the step and its tool, and says the write or the fetch was not approved and nothing was written or
fetched. For a search it says the search was not approved and nothing was sent, and it carries
nothing of the query ([WEBSEARCH-2](tools/web-search.md#WEBSEARCH-2)). A no, a Ctrl-C and a question nobody could be asked are one answer to the policy, so the
entry does not tell them apart. A write the credential scan raised doubts about is recorded the same
way when it is not approved. A `download_url` asks about its host and then about its file, and
records the question that was answered no: a host that is refused as a fetch, and a file that is
refused as a write, with the second question not put once the first is refused.

A write, an edit or a save refused because the file may have been written, or a `run` line started,
after it was prepared, is recorded as a refusal under `stale_write` and names the tool, or the step
and its tool. The sentence says whether a person was being asked: a write a person was asked about
says the file may have changed while a person was being asked, and a write nobody was asked about
says it may have changed since the write was prepared and nobody was asked. Neither says the write was
not approved, since no person said no. The entry is fixed words and carries nothing of the call
([TRACE-2](#TRACE-2)). A write the mode answered and a stale refusal then stopped keeps its
`approval` entry naming the mode ([TRACE-7](#TRACE-7)).

A stale refusal counts as a refusal like any other. The turn does not end as clean, the run ends on
the status for an effect a gate refused ([CLI-6](cli.md#CLI-6)), and a later call to the same tool
that no gate refuses stops the note under the reply from naming it and changes neither
([TURN-11](turns.md#TURN-11)). That holds for a write nobody was asked about as well, although the
planner is told it can repeat the call and the repeat may write the file. The refusal is a decision
of the write gate: the write did not happen, and a status that omitted it would say a turn wrote
what it did not on its first try, as a repeat after any other refusal of a write does not make the
turn clean ([TURN-11](turns.md#TURN-11)).

A call to a server's tool ([SERVERS-7](mcp-servers.md#SERVERS-7)) that is put to a person who does
not approve it is recorded the same way, as a refusal under `approval`. The entry names the call as
`alias:tool`, the alias the person gave the server and the word on the list they vouched for, and
says the call was not approved and the server was not called. A call a `deny` rule refuses was never
put to a person and is recorded under `mcp_call` alone. A delegate's call to a server declared to ask every call
([SERVERS-21](mcp-servers.md#SERVERS-21)) is refused without being put to anyone and is recorded
under `approval` as well, naming the call the same way and saying the delegate is not asked and the
server was not called.

A call to a server's tool that an earlier question of the same round already answered, because that
question listed it ([SERVERS-7](mcp-servers.md#SERVERS-7)), is not recorded as asking. A yes is one
entry under `approval` naming the call as `alias:tool` and saying an earlier answer covered it and
nobody was asked, and a no is the refusal above. A planned call that approving its plan answered is
recorded the same way, one entry under `approval` naming the call and saying the plan's approval
covered it and nobody was asked at the step, and so is each call of an `apply` step whose tools are
all marked plan-covered.

Five questions that are not a tool call's own approval are recorded the same way, as a refusal under
`approval`, when the person does not approve them. Each entry is fixed words and names the question
only by what the driver called it, never by what it held:

- A read held back for what looks like a credential, in `read_file`, in the lines around an edit
  and in `read_git`, names the tool and says none of it was shown. It names neither the path nor
  what was found.
- Held-back output (`read_output`) and a vetted read (`vet_content`) name the tool and the
  reference, `ref:N`, and say the bytes were kept back.
- The tools an MCP server offers name the alias the person gave the server and say none of its
  tools was offered.
- Following an MCP server to the address its reply named names the alias and says the server was
  not reached at the new address. The address is the server's own bytes and is not written.
- Starting a language server names the language and says no server was started. It names neither
  the program, its arguments nor the workspace.

A question whose answer is already recorded, such as a path's reach or a host's grant, is not
among them.

A slot a run printed that holds no bytes is neither checked, released nor put to anybody
([RUN-24](tools/run.md#RUN-24), [OUTPUT-1](tools/read-output.md#OUTPUT-1)), and the trail says so
as a pass under `read_output`. The same holds for a page `fetch_url` returned or a reply a server's
tool returned when the call asked to read it ([VET-6](tools/vet-content.md#VET-6)). The entry is
fixed words naming the call, `run`, `read_output` or `vet_content`, and the reference, `ref:N`, and
says the slot holds 0 bytes, so no check was made and nothing was released. The size is the one the
slot states for its reference.

A request for input an MCP server makes while a call waits ([SERVERS-28](mcp-servers.md#SERVERS-28))
is recorded as a pass under `elicitation`, naming the alias the person gave the server. Where the
form was put to the person, the entry says so and gives the number of fields. Where nobody was
asked and the server was answered `cancel`, the entry says so, gives the number of fields when the
request was a form, and gives one of seven fixed reasons: every check is bypassed, the run has
nobody to put it to, a delegate is not asked, a plan run has no moment to put it at, the run holds
no grant to call the server, the request is not a form, or the call has spent the time it may wait
for forms. It is a pass and not a refusal, since no
person said no. The entry holds no message, title, description, default, choice or answer, and the
server's own words are never written ([TRACE-2](#TRACE-2)).

`verified-by: bravebot_core::policy::a_servers_request_for_input_is_recorded_as_its_field_count_and_a_fixed_reason`
`verified-by: bravebot_agent::mcp::a_delegate_a_bypassing_turn_and_a_plan_run_are_answered_cancel_without_a_form`
`verified-by: bravebot_agent::mcp::a_turn_that_can_ask_puts_the_form_and_sends_what_the_person_chose`

An event an MCP server left ([MCP-17](mcp.md#MCP-17), [SERVERS-29](mcp-servers.md#SERVERS-29)) is
recorded as a pass under `server_event`, naming the alias the person gave the server. An event that
was held says its label and its length in bytes, and nothing else of it. A look that dropped events
gives the number dropped and no sender, no cause and no word of any event. An event taken to be read
says which of two fixed phrases applies: a person asked, or a rule the person wrote names the server
([PERM-1](permissions.md#PERM-1)). The entry is the same words for two events of one label and
length, and holds no sender and no text ([TRACE-2](#TRACE-2)). A rule or a person's request that
decides a read is recorded under `event`, and the question's name is the only thing of it written.

`verified-by: bravebot_core::policy::a_servers_event_is_recorded_as_its_alias_its_label_its_length_and_the_counts`
`verified-by: bravebot_core::policy::the_trail_says_who_asked_for_an_event_and_nothing_the_event_holds`
`verified-by: bravebot_agent::mcp::no_byte_of_an_event_reaches_a_sentence_the_trail_the_log_or_a_file`

**Why.** A trail that logged only what happened would not answer "why did it not do the thing I
asked", which is most of what anyone asks it.

`verified-by: bravebot_agent::manifest_server_calls::a_plan_calls_a_vouched_tool_with_the_arguments_it_fixed`
`verified-by: bravebot_core::policy::a_read_and_a_write_leave_different_trails`
`verified-by: bravebot_core::policy::a_search_the_person_did_not_approve_is_a_refusal_under_approval`
`verified-by: bravebot_core::policy::the_mode_reaching_a_directory_is_recorded_with_the_tool_and_the_field_and_trusts_nothing`
`verified-by: bravebot_core::policy::promotion_appears_in_the_audit_trail`
`verified-by: bravebot_core::policy::the_audit_trail_records_the_precommit_first`
`verified-by: bravebot_core::policy::a_turn_cannot_begin_without_routing`
`verified-by: bravebot_core::policy::a_withdrawn_delegate_is_a_refusal_with_its_cause`
`verified-by: bravebot_core::policy::a_withdrawn_delegate_takes_neither_a_place_nor_a_number`
`verified-by: bravebot_agent::turn::a_spawn_asking_for_a_checkout_it_may_not_have_starts_nothing`
`verified-by: bravebot_agent::workspace::a_checkout_refusal_carries_which_opened_directory_held_what`
`verified-by: bravebot_agent::turn::a_read_refused_for_leaving_the_workspace_is_recorded_as_a_refusal`
`verified-by: bravebot_agent::turn::a_read_through_a_reference_refused_for_leaving_the_workspace_is_recorded_as_the_reference`
`verified-by: bravebot_agent::turn::a_picture_refused_for_leaving_the_workspace_is_recorded_as_a_refusal`
`verified-by: bravebot_agent::turn::every_file_tool_records_a_path_refused_for_leaving_the_workspace`
`verified-by: bravebot_agent::turn::an_edit_whose_file_leaves_the_workspace_while_asked_is_recorded_as_a_refusal`
`verified-by: bravebot_agent::tools::tests::editing::a_deferred_read_refused_for_leaving_the_workspace_is_recorded_as_the_reference`
`verified-by: bravebot_agent::tools::tests::confinement::a_directory_outside_the_workspace_is_recorded_as_a_refusal`
`verified-by: bravebot_agent::tools::tests::confinement::a_directory_inside_the_workspace_is_refused_as_inside_it`
`verified-by: bravebot_agent::turn::a_read_naming_the_working_directory_in_full_is_told_to_name_it_relative`
`verified-by: bravebot_agent::tools::tests::confinement::a_redirection_outside_the_workspace_is_recorded_as_a_refusal`
`verified-by: bravebot_agent::tools::tests::confinement::a_redirection_outside_with_nobody_to_ask_names_no_route_and_asks_for_the_path`
`verified-by: bravebot_agent::tools::tests::watching::a_watch_refused_for_leaving_the_workspace_is_recorded_as_the_path_typed`
`verified-by: bravebot_agent::turn::a_write_refused_by_plan_mode_is_recorded_as_a_refusal`
`verified-by: bravebot_agent::manifest::a_plan_refused_by_plan_mode_is_recorded_as_a_refusal`
`verified-by: bravebot_agent::turn::under_read_only_the_file_tools_write_nothing_in_any_permission_mode`
`verified-by: bravebot_agent::manifest::under_read_only_a_plan_that_writes_is_refused_and_one_that_writes_nothing_runs`
`verified-by: bravebot_agent::turn::under_read_only_a_line_redirecting_into_a_file_is_refused_and_one_into_dev_null_runs`
`verified-by: bravebot_core::policy::a_refused_run_request_names_its_argument_and_every_cause_that_held`
`verified-by: bravebot_agent::tools::tests::confinement::a_refused_unconfined_request_is_recorded_with_each_cause_that_held`
`verified-by: bravebot_agent::tools::tests::confinement::a_refused_scope_request_is_recorded_with_each_cause_that_held`
`verified-by: bravebot_agent::tools::tests::confinement::a_request_no_stage_would_be_given_is_refused_before_the_person_is_asked`
`verified-by: bravebot_agent::tools::tests::confinement::an_accepted_request_for_reach_leaves_no_sandbox_refusal`
`verified-by: bravebot_agent::tools::tests::confinement::pointing_a_refused_write_at_the_unconfined_line_records_no_refusal_of_it`
`verified-by: bravebot_agent::tools::tests::run_arguments::an_unconfined_request_is_accepted_only_where_every_condition_holds`
`verified-by: bravebot_agent::tools::tests::run_arguments::a_scope_request_is_accepted_only_where_the_session_confines_and_trusts`
`verified-by: bravebot_agent::turn::a_refused_request_for_no_sandbox_or_for_scopes_is_recorded_with_its_cause`
`verified-by: bravebot_core::policy::a_line_that_asked_for_a_request_is_untrusted_by_every_road_and_the_trail_says_so`
`verified-by: bravebot_agent::turn::scopes_are_asked_about_on_a_vouched_line`
`verified-by: bravebot_agent::turn::an_unconfined_line_is_asked_about_on_a_vouched_line_and_remembers_nothing`
`verified-by: bravebot_agent::turn::a_request_on_an_audited_line_quarantines_what_it_prints_and_the_trail_says_so`
`verified-by: bravebot_agent::turn::a_run_line_the_person_does_not_approve_is_recorded_as_not_run`
`verified-by: bravebot_agent::turn::an_unconfined_line_the_person_does_not_approve_is_not_recorded_as_unconfined`
`verified-by: bravebot_core::policy::a_write_or_a_fetch_the_person_did_not_approve_is_a_refusal_under_approval`
`verified-by: bravebot_core::policy::a_write_refused_as_stale_is_a_refusal_that_says_whether_a_person_was_asked`
`verified-by: bravebot_agent::turn::a_write_refused_as_stale_after_a_person_was_asked_is_recorded_as_a_refusal`
`verified-by: bravebot_agent::turn::an_unasked_write_the_revision_voided_is_not_recorded_as_a_persons_no`
`verified-by: bravebot_agent::turn::a_write_or_an_edit_the_person_does_not_approve_is_recorded_as_a_refusal`
`verified-by: bravebot_agent::turn::a_fetch_or_a_save_the_person_does_not_approve_is_recorded_as_a_refusal`
`verified-by: bravebot_agent::turn::a_file_of_an_apply_the_person_does_not_approve_is_recorded_under_the_apply`
`verified-by: bravebot_agent::manifest::a_planned_write_the_person_does_not_approve_is_recorded_as_a_refusal`
`verified-by: bravebot_core::policy::an_mcp_call_the_person_did_not_approve_is_a_refusal_under_approval`
`verified-by: bravebot_core::policy::a_delegates_call_to_a_server_asked_every_call_is_a_refusal_under_approval`
`verified-by: bravebot_agent::mcp::a_call_the_person_does_not_approve_is_recorded_as_a_refusal`
`verified-by: bravebot_agent::mcp::a_call_covered_by_an_earlier_answer_is_not_recorded_as_asking`
`verified-by: bravebot_core::policy::an_mcp_call_covered_by_an_earlier_answer_is_recorded_as_covered_not_as_asking`
`verified-by: bravebot_agent::mcp::a_call_a_rule_refuses_is_not_recorded_as_one_the_person_did_not_approve`
`verified-by: bravebot_core::policy::a_question_the_person_did_not_approve_is_a_refusal_under_approval`
`verified-by: bravebot_agent::turn::a_read_the_person_does_not_agree_to_is_recorded_as_a_refusal`
`verified-by: bravebot_agent::turn::a_credential_in_history_is_held_back_until_the_person_agrees`
`verified-by: bravebot_agent::mcp::a_tool_list_and_a_move_the_person_does_not_approve_are_recorded_as_refusals`
`verified-by: bravebot_agent::lsp::a_language_server_the_person_does_not_approve_is_recorded_as_a_refusal`
`verified-by: bravebot_agent::turn::a_run_that_asks_to_read_what_printed_nothing_makes_no_check_and_says_it_printed_nothing`
`verified-by: bravebot_agent::turn::read_output_over_a_slot_that_holds_no_bytes_checks_nothing_and_asks_nobody`
`verified-by: bravebot_agent::turn::a_fetch_that_asks_to_read_a_page_of_no_bytes_makes_no_check`
`verified-by: bravebot_agent::manifest_server_calls::a_step_whose_tools_are_all_marked_runs_on_the_plans_approval`

<a id="TRACE-2"></a>
### TRACE-2: the trail holds no content

Every field is a gate name, a capability, a label, a path, a destination host, a slot id or a model
name. A model name is one a setting, the command line or an agent definition chose.
Network decisions omit URL userinfo, paths, queries and fragments. A host a confined program asked
a proxy for is recorded only where it is a host name or an address ([SANDBOX-24](sandboxing.md#SANDBOX-24)),
and so is a host the person answered a question about, under `host_grant`.
That is why it can be shown
on a screen and written to a file without any release, and it is what makes the record safe to keep
for a workspace nobody vouched for.

`verified-by: bravebot_agent::turn::nothing_recorded_about_a_request_carries_the_credential_in_its_url`
`verified-by: bravebot_agent::turn::the_trail_records_the_slot_and_the_path_rather_than_the_content`
`verified-by: bravebot_agent::turn::a_fetch_records_the_host_and_none_of_the_rest_of_the_url_in_the_trail`
`verified-by: bravebot_agent::confine::tests::the_trail_carries_no_byte_of_a_name_that_is_not_a_host`

<a id="TRACE-3"></a>
### TRACE-3: an assertion a person made is recorded as one

Vouching for the output of a command the user typed, labelling their configuration, and admitting a
pasted picture are each written down, because each is a claim a human made rather than something
the system worked out.

**Why.** These are the points where trust enters from outside. A trail that recorded only what the
system deduced would omit exactly the decisions somebody might later want to account for.

`verified-by: bravebot_core::policy::trusting_a_typed_commands_output_is_recorded_in_the_audit_trail`
`verified-by: bravebot_core::policy::labelling_configuration_is_recorded_in_the_audit_trail`
`verified-by: bravebot_core::policy::a_pasted_image_is_recorded_in_the_audit_trail`

<a id="TRACE-4"></a>
### TRACE-4: on disk it is one JSON object per line, with the axes written out in words

A session's trail is appended a turn at a time, so a line-oriented file can be read with whatever
is to hand. The labels are spelled out rather than abbreviated, because a file read months later
has no legend beside it. Each event keeps the time it happened, and an event a delegate's gate
took keeps the number of that run ([DELEGATE-13](delegation.md#DELEGATE-13)). The turn's own
records carry no such field.

That number is the one a server declared to be sent the number of the run is told for that run
([SERVERS-31](mcp-servers.md#SERVERS-31)), and a call's record gains no field for it.

**Why.** The compact form suits a terminal, where the reader has the legend in front of them. A
file has a different reader.

`verified-by: bravebot_tui::sessions::the_audit_keeps_the_time_each_event_happened`
`verified-by: bravebot_session::audit::the_written_record_names_the_delegate_that_took_the_decision`
`verified-by: bravebot_ui_bridge::audit::the_trail_the_front_end_keeps_names_the_delegate_that_took_the_decision`
`verified-by: bravebot_session::audit::the_number_a_server_is_sent_for_a_run_is_the_name_the_trail_records_it_under`

A **gate** is a check that has to pass before anything consequential happens: content reaching the
model, a file being written, a program being run, a request leaving the process. Each one decides a
single question and refuses rather than warning, so there is no path to a consequence that does not
go through one. Every decision a gate makes is recorded, and the blocks below are those records.

Three pieces of notation appear in them. `(T,pub)` and `(U,priv)` are the label on a value: trusted
or untrusted on the first axis, public or private on the second. `ref:N` is a slot holding content
the planner is not allowed to read, so it is handed the reference instead of the bytes. And
`routing` marks the part of a call that decides where it lands, as opposed to the part that is
merely carried.

Reading a file in a trusted directory, where the content reaches the model:

```
ok      precommit: routing fields ["task"] fixed before any observation
ok      promote: read_file.path proposed by the model, public and non-destructive
ok      file_read.path [routing] (T,pub)
observe file_read produced (T,priv)
ok      trust: notes.md read as trusted, from a trusted path
ok      render: read_file: content reshaped without being read, still (T,priv)
ok      present: tool_result: notes.md is (T,priv), so the planner may read it
```

The same read where nothing is vouched for, so the content is quarantined instead:

```
observe file_read produced (U,priv)
ok      trust: notes.md read as untrusted
slot    ref:0 at (U,priv)
ok      present: tool_result: notes.md is (U,priv), quarantined as ref:0; the planner
        sees a reference only
```

Changing that same file, which nothing along the way is able to read:

```
ok      reference: spawn_processor.reads names ref:1
ok      processor: processor over ref:1 reads ref:1 and writes (U,priv), with no tools,
        no memory and nothing to write but that one slot
ok      processor: input assembled from 1 slot(s) inside the kernel
ok      processor: output labelled (U,priv) by taint over its inputs
ok      render: processor: content reshaped without being read, still (U,priv)
slot    ref:3 at (U,priv)
ok      present: tool_result: quarantined as ref:3; the planner sees a reference only
ok      resolve: write_file: ref:3 resolved to its quarantined content, (U,priv)
release ref:3 (U,priv) -> (U,pub)
ok      declassify: ref:3 released into src/config.py, which is inside the workspace
ok      approval: src/config.py: a path nobody has vouched for either way, asking
```

A read of a file outside the workspace, refused when the path resolves:

```
ok      promote: read_file.path proposed by the model, public and non-destructive
BLOCK   confine: read_file.path: '/etc/hosts' resolves outside the workspace; remedy offered:
        open its directory, or drop the file
```

<a id="TRACE-5"></a>
### TRACE-5: the trail is readable live and after the fact

`--trace` on a one-shot run prints the same thing, and Ctrl-T toggles it in a session. Each line is
one gate that ran: what it checked, the label it saw, and what it allowed. It is the fastest way to
find out why something was refused.

On a one-shot run each line is written to stderr as the gate takes the decision, not after the
run ends, so a run that is slow or stuck shows what it had decided so far. The trail is not
written a second time at the end. The sink writes the gate names, labels, paths and slot ids the
event carries and branches on none of them, and a failed write to stderr is dropped.

`verified-by: bravebot_tui::app::tests::remainder::ctrl_t_toggles_the_trail`
`verified-by: bravebot_tui::render::tests::the_trail_is_hidden_by_default`
`verified-by: bravebot_tui::render::tests::a_blocked_gate_is_shown_in_the_trail`
`verified-by: bravebot_cli::main::the_trail_renders_a_line_for_every_event`
`verified-by: bravebot_cli::running::a_one_shot_run_that_failed_prints_its_trail_under_trace`
`verified-by: bravebot_cli::running::a_traced_run_writes_its_decisions_to_stderr_while_it_is_still_going`
`verified-by: bravebot_cli::json::a_decision_is_traced_when_the_gate_takes_it`

<a id="TRACE-6"></a>
### TRACE-6: each planning call is recorded, like any other gate

A manifest run makes two of them, and both appear in the trail: one for the goal in plain words,
and one for fitting that to the tool set. A refusal is as much a record as a permission.

`verified-by: bravebot_agent::manifest::the_audit_trail_records_each_planning_call`

<a id="TRACE-7"></a>
### TRACE-7: the trail names the mode a turn or a manifest run began in and what answered each prompt

Each turn and each manifest run ([manifest.md](manifest.md)) records the permission mode it began
with ([permission-modes.md](permission-modes.md)) by its name, before any tool is called. When the
policy decides a command or a write is to be put to the person, a second entry under `approval`
says what answered: the mode that answered in their place and so drew nothing, or no mode, which
leaves it to whatever confirms (a person, or nothing that can ask). The entries before it that end
in "asking" say what the policy decided, and they read as a person having been asked. A write that
is then not approved is recorded as a refusal ([TRACE-1](#TRACE-1)). A run that redirects into a
protected path ([PERM-9](permissions.md#PERM-9)) is never answered by a mode short of bypassing, so its
entry names no mode and the trail has no "answered by auto mode, nobody was asked" for it, and no
`auto_mode` entry, since the classifier is not asked.

`verified-by: bravebot_agent::turn::a_run_into_a_protected_file_is_not_put_to_the_classifier_by_any_name_it_has`

A language server's start that the mode answers ([LSP-5](tools/lsp.md#LSP-5)) is one entry under
`approval` that names the mode and says nobody was asked, written before the server starts. No entry before it says the start was
being asked about, since the policy decides nothing about one. A flagged read the bypassing mode lets through
([CRED-15](credential-protection.md#CRED-15)) is one entry under `approval` that names the mode and the path
and says nobody was asked; a person's yes to the same question is recorded as the user having agreed. The
offer to vouch for a quarantined file ([TRUST-8](trust-map.md#TRUST-8)) that the bypassing mode answers is
one entry under `approval` that names the mode and the path and says nobody was asked, and one entry under
`trust` that names the mode and says the user did not name the file. No entry says the user was offered the
chance, and no `display` entry says the head of the file was shown, since nobody was shown it. A person's yes
is recorded as the user having been offered the chance, the head of the file shown to them, and the user
having named the file. A yes that arrives after the file changed writes no trust entry crediting the mode
or the user, in either case. Other prompts a mode answers, such as a fetch, are not named here.

Each question put to the auto mode's classifier ([AUTO-8](auto-mode.md#AUTO-8)) is one entry under
`auto_mode`, written before the question is answered. It names the model, the kind of question
(`run` or `fetch`), the word the classifier gave and what the call cost, and holds no word of what it
was shown or wrote. The `approval` entry after it says "answered by auto mode, nobody was asked" where
the word was allow, and "no mode answered" otherwise. The first question about a URL is recorded this
way in auto and in no other mode.

Answers that were never a prompt already say so in their own entry: a rule in the settings file, a
command the user vouched for, and the audited table.

**Why.** A session started with the flag that skips permissions and one that never skipped them look
the same once the key has moved off bypass, and the screen keeps nothing. The trail outlives it, and
it is the only place somebody accounting for what ran can read which of the two they are looking at.
The names are the modes' own text, so the entry holds no content (TRACE-2).

`verified-by: bravebot_agent::turn::a_turn_records_the_mode_it_began_with`
`verified-by: bravebot_agent::turn::an_approval_names_what_answered_it`
`verified-by: bravebot_agent::manifest::a_manifest_run_records_the_mode_it_began_with`
`verified-by: bravebot_agent::manifest::a_planned_write_names_what_answered_it`
`verified-by: bravebot_agent::lsp::bypass_with_the_sandbox_off_starts_a_language_server_and_the_trail_names_the_mode`
`verified-by: bravebot_agent::lsp::a_language_server_start_is_still_asked_about_outside_bypass_with_the_sandbox_off`
`verified-by: bravebot_agent::turn::auto_answers_a_confined_run_on_the_classifiers_allow_word_and_asks_the_person_otherwise`
`verified-by: bravebot_agent::turn::auto_answers_a_fetch_on_the_classifiers_allow_word_and_asks_the_person_otherwise`
`verified-by: bravebot_agent::turn::a_flagged_read_bypass_mode_let_through_is_recorded_as_the_modes_answer`
`verified-by: bravebot_agent::turn::a_flagged_read_a_person_agrees_to_is_recorded_as_the_user_agreeing`
`verified-by: bravebot_core::policy::the_trail_says_who_answered_for_a_flagged_read`
`verified-by: bravebot_agent::turn::a_vouch_bypass_mode_answered_is_recorded_as_the_modes_answer`
`verified-by: bravebot_agent::turn::a_vouch_a_person_agrees_to_is_recorded_as_the_user_naming_the_file`
`verified-by: bravebot_agent::turn::a_vouch_a_person_declines_leaves_the_offer_and_no_trust_line`
`verified-by: bravebot_agent::turn::a_vouch_in_a_delegate_under_bypass_is_recorded_as_the_modes_answer`
`verified-by: bravebot_agent::turn::an_unasked_write_that_a_sibling_run_line_did_not_void_is_recorded_as_the_modes_answer`
`verified-by: bravebot_core::policy::the_trail_says_who_answered_the_offer_to_vouch`
`verified-by: bravebot_core::policy::deciding_to_offer_a_vouch_writes_nothing_and_asks_once`
`verified-by: bravebot_core::policy::a_vouch_a_mode_answered_is_not_spent_on_a_version_nobody_was_shown`

A turn that a host client acts on ([HOST-7](local-host.md#HOST-7)) also has one entry under `actor` for each send that began it, answer that landed on one of its questions and cancel that stopped it. A cancel counts only while the turn is still running, the first cancel is the one recorded, and an answer that arrives after a cancel is refused and not recorded. The entry names the client by the name the person gave it on the host's command line, as in `client phone answered question 4`, and holds nothing of what the client sent or the question said. It is written before the next entry the turn records, or at the end of the turn if none follows, and it is the turn's own entry even where a delegate is recording. A question refused because nobody who could answer it was left has no `actor` entry, and a trust answer, which is given before any turn, has none either; the view names its client ([RPCVIEW-14](session-view.md#RPCVIEW-14)). A manifest run is not offered to a host client, and a session not run by the host has no `actor` entries.

`verified-by: bravebot_ui_bridge::host_process::the_trail_names_the_client_that_sent_and_the_client_that_answered`
`verified-by: bravebot_ui_bridge::host_process::the_trail_names_the_client_that_cancelled`
`verified-by: bravebot_ui_bridge::control_tests::an_answer_after_a_cancel_is_refused_and_credits_nobody`
`verified-by: bravebot_ui_bridge::answering_tests::an_actor_note_is_recorded_for_the_turn_and_not_for_the_delegate_recording`

<a id="TRACE-8"></a>
### TRACE-8: the trail says how each delegate ended and why

When the turn collects a delegate, it records the end under `delegate` as its own entry, with the
delegate's number first, like the entry that started it ([DELEGATE-13](delegation.md#DELEGATE-13)).
The entry gives how long the delegate ran, how many of its rounds it made out of the most its spec
allows, and one cause from a fixed set: it answered; it reached its round limit and answered with
what it had; it was stopped before it answered; it did not finish, with the fixed name of the
failure (`unavailable`, `refused`, `transport` and the rest); or it ended without handing anything
back, so its time and rounds are not known.

```
ok      delegate: d2: ended after 1559.0s and 37 of 120 rounds on claude-sonnet-4-5 at effort medium: it did not finish (unavailable)
```

A delegate that sent a request has its entry name, after its rounds, the model and effort level the
driver resolved for its requests: `on claude-opus-4-1 at effort high`, with `the configured model`
where it ran on the model the backend is configured with and `no effort level` where none was
asked for. The driver writes these from the spec and the spawning turn's values, not from what the
service answered. A delegate refused before its first request has neither named, and neither has
one that ended without handing anything back.

```
ok      delegate: d1: ended after 2.0s and 4 of 60 rounds on claude-opus at effort xhigh: it answered
```

The cause comes from which way the result came back, the run's round count and the failure's
category. None of it is text a service or a tool produced, so the entry holds no content (TRACE-2).
A delegate that has a goal ([DELEGATE-70](delegation.md#DELEGATE-70)) also has it recorded, as
an entry of its own that names the delegate by its number: one at the end of the goal, giving its
outcome (met, can never be met, gave up or budget spent) and the number of rounds it took. No
entry is made for each judgement. The reason the judge gave is model text and the condition is
the planner's, so neither is recorded, nor any word of the transcript: the entry holds numbers and
words from a fixed set (TRACE-2).
The entry keeps the category alone. Which part of a request a transport failure ended (the
connection, the wait for the reply to begin, or the gap between two pieces of it) is said to the
planner and in the person's note ([DELEGATE-26](delegation.md#DELEGATE-26)) and is not recorded.
The note the person sees when the delegate finishes names the same cause. The words that say how
the delegate ended, which part of the request ended, the round limit it reached, the token budget,
what it ran and wrote, what became of its checkout, and the punctuation that joins these parts are
read from the catalog the person chose ([LOCALE-1](localization.md#LOCALE-1)). The planner's message beside them
is written in the source and is the same in every language. The planner is told how long the delegate ran, and how long the turn has run, only in whole
minutes ([DELEGATE-9](delegation.md#DELEGATE-9)), and none of the rounds it made. For a delegate
that did not answer, the planner is told that it did not finish, and of the cause only these:

- a rate-limited, unavailable, transport or incomplete ending, by name and with the sentence that
  starting the same delegate again meets, or may meet, the same limit, silence or stop
  ([BACKEND-37](backends.md#BACKEND-37));
- a refused answer (cause `answer-refused`), by the one fixed sentence of
  [DELEGATE-65](delegation.md#DELEGATE-65) with no byte of the answer;
- for a stopped delegate, whether the person, the planner or the turn's stop ended it. A delegate
  that the person or the planner stopped and that then failed is told as stopped too;
- for a lost thread, that the driver lost it.

It is also told the round limit or token budget the delegate reached
([DELEGATE-26](delegation.md#DELEGATE-26), [DELEGATE-29](delegation.md#DELEGATE-29)).

**Why.** Without it, a delegate that ran for 26 minutes and then did not finish leaves the reader of
the trail unable to tell whether it ran out of rounds, lost its backend or was stopped. Each calls
for a different response: raise the bound, retry, or nothing.

`verified-by: bravebot_core::policy::a_delegates_end_is_recorded_with_its_time_its_rounds_and_why`
`verified-by: bravebot_core::policy::a_delegates_end_names_the_model_and_effort_it_ran_on`
`verified-by: bravebot_agent::turn::a_delegate_that_failed_leaves_its_fixed_cause_in_the_trail_and_none_of_the_reply`
`verified-by: bravebot_agent::turn::a_delegate_that_reached_its_round_limit_says_so_in_the_trail_and_the_note`
`verified-by: bravebot_agent::turn::a_stopped_delegate_and_a_lost_one_are_each_recorded_as_what_they_were`
`verified-by: bravebot_agent::turn::delegate_end::the_note_for_a_delegate_that_did_not_answer_names_why_it_ended`
`verified-by: bravebot_agent::turn::delegate_end::the_note_for_a_delegate_that_did_not_finish_is_said_in_the_chosen_catalog`
`verified-by: bravebot_agent::turn::delegate_end::the_rest_of_a_delegate_s_note_is_said_in_the_chosen_catalog`
`verified-by: bravebot_agent::turn::a_delegate_that_ended_on_a_limit_an_outage_a_silence_or_a_stopped_reply_is_told_to_the_planner`
`verified-by: bravebot_agent::turn::delegate_end::the_kind_the_trail_records_holds_none_of_the_judges_words`
`verified-by: bravebot_core::policy::a_delegates_goal_record_names_the_outcome_and_the_count_and_no_model_text`

<a id="TRACE-9"></a>
### TRACE-9: `/request` shows the request already built, each span with where its words came from

`/request`, typed by a person ([CMD-1](commands.md#CMD-1)), opens a read-only view of the last
request a turn built for the planner: the system prompt in the pieces it was put together from
(the instruction files, the skill list, the settings and the driver's own paragraphs), each message,
and each tool result as the planner saw it. Each span names its origin in one label: `typed`,
`trusted file <path>`, `tool result (trusted)`, `ref:N` for content the planner was not shown,
`driver` for a sentence this program wrote, `planner` for the model's own words sent back,
`setting` for a setting, `summary` for a compaction summary, `vetted ref:N` and `released: <where>` for
content let through from a reference, `typed, with dropped files` for a line sent with files, and
`unrecorded` where nothing recorded it. Other results are named by what they are, as in
`shell output (trusted)`.

The view also names, above the spans, every instruction file the system prompt was built from, each
with the bytes it contributed, and says none loaded where there were none. The list is read back out
of the system prompt's own `trusted file <path>` spans, so it cannot name a file whose words are not
in the request, and it holds only those: a trusted file sent with a prompt is a message rather than
an instruction, and the skill list and the driver's paragraphs are not files. The path is the one
the composing code recorded when it put the file into the prompt
([INSTR-5](instructions.md#INSTR-5)) and the length is of what was sent, counted and never read, so
no branch is taken on the bytes of a file.

The view is read from the request value handed to the backend, in memory, and never rebuilt from
the transcript or the saved record. The pieces of the system prompt are the text sent, joined, and
a prompt that cannot be shown in pieces that join to what was sent is shown whole as `unrecorded`.
A label is what the composing code recorded when it wrote the message, and is not worked out from
the words, so no branch is taken on the bytes of a span. A quarantined result or file is a `ref:N`
span holding the sentence the planner was given in its place; its bytes are not in the request and
so cannot be in the view. A delegate's requests are not shown. The view writes nothing to disk, the
key that exports the transcript is inert in it, and an incognito session is unchanged
([INCOG-1](incognito.md#INCOG-1)). It reuses the scroller of [watching.md](watching.md) and
closing it puts the transcript back where it was. Before any turn has sent a request the command
says so.

The desktop window's Chat › Last Request… ([CMD-15](commands.md#CMD-15)) shows the same view in a
read-only dialog: the instruction files with their bytes, then each span under its role and label.
The bridge's `session.report.request` draws every string with
`bravebot_agent::confirm::printable_spelled`, a span's text line by line so its line breaks are
kept, and the dialog shows those words as plain text, never as Markdown or HTML. A control character
in a span is shown as its picture with the one definition above, and the window holds no list of
the characters to picture.

**Why.** What the planner was sent is the question behind every "why did it do that", and a view
reconstructed from the transcript would answer it with what the transcript says was sent. The
label is a claim about authority, so it comes from where the text was composed.

`verified-by: bravebot_agent::turn::the_view_of_the_request_labels_a_reference_by_its_token_and_holds_no_quarantined_body`
`verified-by: bravebot_agent::turn::the_view_of_the_request_labels_a_hidden_listing_by_its_references`
`verified-by: bravebot_agent::turn::the_view_of_the_request_names_a_trusted_result_and_a_trusted_file`
`verified-by: bravebot_agent::turn::the_view_of_the_request_labels_instruction_files_and_the_goal_and_is_the_system_prompt_sent`
`verified-by: bravebot_agent::turn::the_view_of_the_request_holds_no_instruction_file_the_kernel_withheld`
`verified-by: bravebot_agent::turn::the_view_of_the_request_does_not_call_a_prompt_the_driver_wrote_typed`
`verified-by: bravebot_agent::turn::no_view_of_the_request_is_built_for_a_reporter_that_does_not_ask`
`verified-by: bravebot_agent::turn::the_view_of_the_request_does_not_call_a_dropped_file_typed`
`verified-by: bravebot_agent::turn::the_view_of_the_request_does_not_call_released_output_trusted`
`verified-by: bravebot_agent::turn::the_view_of_the_request_is_the_parents_when_a_delegate_ran_and_labels_its_report`
`verified-by: bravebot_tui::state::tests::clearing_the_conversation_forgets_the_request_it_sent`
`verified-by: bravebot_agent::conversation::a_message_is_labelled_by_what_was_recorded_and_never_guessed_at`
`verified-by: bravebot_agent::request_view::pieces_that_are_not_the_prompt_sent_are_not_trusted_to_describe_it`
`verified-by: bravebot_agent::request_view::the_instruction_files_are_the_trusted_files_the_system_prompt_was_built_from`
`verified-by: bravebot_agent::request_view::a_prompt_with_no_instruction_file_names_none`
`verified-by: bravebot_tui::render::tests::the_request_view_draws_each_span_under_its_provenance`
`verified-by: bravebot_tui::render::tests::the_request_view_names_the_instruction_files_loaded_with_their_lengths`
`verified-by: bravebot_tui::render::tests::the_request_view_says_so_when_no_instruction_file_loaded`
`verified-by: bravebot_tui::state::tests::the_request_view_opens_on_the_last_request_and_closing_restores_the_transcript`
`verified-by: bravebot_tui::app::tests::remainder::the_key_that_writes_the_transcript_out_does_nothing_in_the_request_view`
`verified-by: bravebot_ui_bridge::reports_tests::the_request_report_names_the_instruction_files_and_labels_each_span`
`verified-by: bravebot_ui_bridge::reports_tests::the_request_report_pictures_the_control_characters_in_a_span`
`verified-by: bravebot_ui_bridge::reports_tests::a_reporter_keeps_the_turns_request_and_not_a_delegates`
`verified-by: by-construction (the desktop window is not a crate this workspace compiles, so ui/scripts/reports.test.mjs renders the Last Request… dialog and asserts the instruction files with their bytes come before the spans, each span under its role and label, and a span holding the pictures of an escape and a bell shows them and its markup as text; make check-ui runs it)`

<a id="TRACE-10"></a>
### TRACE-10: the trail names the model each processor call asked for

Each processor call, in a turn and in a manifest run, records the model its request names before the
request is sent. The entry is under the gate `processor_model` and reads `<id>: the request names
<model>`, with the id the call has in the trail ([PROC-1](processors.md#PROC-1)). The model is the
one the driver resolved for the call: the model [PROC-13](processors.md#PROC-13) names, a tier word
as the model it names and a gateway model with its provider's prefix, or the model of the turn or
run where none is named. An entry can therefore differ from the name a gateway is sent. A call
refused for a model that cannot be used sends no request and has no entry.

**Why.** The model a processor runs on can differ from the planner's, and the screen shows only the
model of the turn. A person accounting for what a run spent, or for where a file's contents were
sent, reads the trail. A model name is chosen by configuration, so the entry holds no content
([TRACE-2](#TRACE-2)).

`verified-by: bravebot_agent::turn::the_audit_trail_names_the_model_a_turns_processor_call_asked_for`
`verified-by: bravebot_agent::turn::a_processor_call_that_failed_in_transit_is_in_the_trail_with_its_model`
`verified-by: bravebot_agent::manifest::the_audit_trail_names_the_model_each_manifest_processor_call_asked_for`

<a id="TRACE-11"></a>
### TRACE-11: text of the trail or a notice written to a terminal or drawn in a window has its control characters replaced

Every line of the trail that `--trace` writes to stderr is drawn with each control character replaced
by its picture, a line break included ([LAYER-3](layering.md#LAYER-3)). A path, a listing entry's
name, or the detail or reason of a gate can be text a checkout chose, and the line is written
unchanged otherwise. The replacement is made on the whole line, so a field added to an event is
covered without being named. A tab is left as it is.

The same holds for the other words a run writes to stderr that can name a file or a definition a
checkout holds: each notice, the plan or the steps of a manifest run that stopped or was traced, the
model line, and the progress line of each call with its reason and note. The names listed for an
agent setting that does not resolve, the sign-in lines and a sign-in failure, and the complaint that
a reply is off its schema are drawn the same way. The model and the refusing file that `doctor`, a
one-shot run and the start of a session name when the managed layer refuses a model, and the model
names `doctor` reports on its model line, are drawn the same way. The model an output-schema refusal
names is drawn on stderr and keeps its text in the `--json` object. The sentence that refuses a
definition's model, a turn's failure said beside a reply, the configuration complaint of the
sign-in commands, and the directory `sessions import` was told to read are drawn on stderr the same
way. The model a stored pick names and the reason it was
refused, the model the opening line of a session in lines names, the model a service reported
serving instead of the one asked for, the report of a stored manifest run that `--resume` or
`--fork` names, and the directories a kept answer or a resume hint names are drawn the same way.
So are the settings, managed, key and certificate files and the state directory that `doctor`,
the sign-in commands and the `mcp` commands name, the AWS profiles and the failure the AWS CLI
gave, the names and paths the `mcp` commands print, the settings file a question about starting
connectors names, the ids a stored key is held for, the start of a session id and the name and
directory in a `sessions` row, and what `sessions import` prints about a session another program
wrote. The file a ChatGPT sign-in was stored in, the settings files a refused sandbox mode names,
the paths and the platform's detail in the sandbox check of `doctor` are drawn the same way. So is
the directory named in the note that a local connector was not started because a directory of its
own could not be made, which is under the state directory or the system temporary directory the
environment chose. A path
the person's environment chose is drawn like one a checkout chose, so no site decides by where a
path came from.

A manifest run's answer is the text of a slot released as it came. When stdout is a terminal it is
drawn like the words beside it, each line break kept, so an escape sequence in a file the plan read
cannot set the window title or conceal the lines written after the answer. Written to a pipe or a
file it is the exact bytes, and the `--json` result object escapes its own text. Whether to draw is
decided from the stream and the mode, never from the text. Drawing writes out an emoji's joiner
(U+200D) and variation selectors as `‹U+XXXX›`, as [LAYER-3](layering.md#LAYER-3) says, so a joined
emoji in a terminal answer reads as its parts.

The managed file's path is fixed for the platform when bravebot is built, so neither a checkout nor
the environment chooses it. The `bravebot` command line draws it anyway where it names it
(`auth.rs` `managed_path`, `doctor.rs` `managed_layer`, `import.rs` `pinned_lines`, and the
sandbox refusal). Other places name it as it is: the managed-layer refusal of a connector,
built by `bravebot_agent::mcp::managed_refusal`, which the `mcp` commands of the command line print
unchanged; the terminal client's `/sandbox` refusal and its network status line; and the text the
desktop bridge sends to the window.

Five texts are not drawn because nothing a checkout, a file or the environment can choose reaches
them:

- the alias in the notes about a connector that was not started, declined or asked about by
  nobody. `settle` reaches those notes only for an alias that `is_alias` accepted (letters,
  digits, `-` and `_`); any other alias is a declaration problem drawn by `shown`;
- the instant an account list line says its access token expires, which is formatted from a stored
  integer;
- the text of the operating system's error when a key cannot be read from the terminal, which
  `auth` and `brave` print;
- the operating system's error that the `mcp` commands print beside a path they could not write,
  which is the system's wording for the failed call and names no path;
- the operating system's error that the sandbox check of `doctor` prints when it cannot make or use
  its test directory, which names no path either.

The line breaks those sentences run over are kept and every other control character is pictured.
A control character is drawn as `bravebot_agent::confirm::printable` draws it: U+0000 to U+001F as
the Control Pictures U+2400 to U+241F, DEL as `␡` (U+2421), and each C1 control (U+0080 to U+009F),
which has no picture, as `‹U+XXXX›`. Two different controls do not draw alike, and none draws as
one of the enclosed alphanumerics U+2480 to U+249F; a text that holds the characters `‹U+0085›` or
`␡` itself draws the same as the control it spells.
The `bravebot` command line draws with `progress::printable`, which also spells a bidirectional
control and a zero-width character as `‹U+XXXX›`, so every existing caller of it draws them that
way as well as the control characters. The terminal client draws with its `render::printable`,
which spells the same characters the same way. The trail Ctrl-T shows in the terminal and the audit
inspector in the desktop window draw the same text the same way, so a control character is shown as
a picture and is not dropped by the screen or the page, and a bidirectional control or a zero-width
character is written out in both. The desktop bridge sends, beside each audit event, the words
`bravebot_agent::confirm::printable_spelled` makes of each string field of the event, and the
inspector draws the sentence from those words, so the window holds no list of the characters to
picture. The inspector leaves the recorded evidence beside it as the audit file holds it.

**Why.** [TRACE-2](#TRACE-2) says the trail holds no content, so it can be shown without a release.
That does not make its text safe for a terminal: a file name in a clone can hold an escape sequence
that sets the terminal's title or colour. The replacement is a change of characters and the sink
still branches on none of them ([TRACE-5](#TRACE-5)).

`verified-by: bravebot_agent::confirm::a_control_character_is_drawn_as_a_mark_for_it_and_other_text_is_unchanged`
`verified-by: bravebot_agent::confirm::del_and_each_c1_control_draw_as_a_mark_no_printable_character_draws_as`
`verified-by: bravebot_core::invisible::a_single_character_is_written_out_as_its_code_point`
`verified-by: bravebot_cli::progress::a_c1_control_is_drawn_once_as_its_code_point_by_the_command_line`
`verified-by: bravebot_cli::main::a_trail_line_draws_the_control_characters_of_a_checkouts_names_as_pictures`
`verified-by: bravebot_tui::render::transcript::the_trail_a_person_opens_writes_out_a_checkouts_bidirectional_and_hidden_characters`
`verified-by: bravebot_cli::running::a_traced_run_draws_the_control_characters_of_a_checkouts_file_names_as_pictures`
`verified-by: bravebot_cli::main::the_words_written_beside_the_reply_draw_a_checkouts_names_as_pictures`
`verified-by: bravebot_cli::main::a_manifest_answer_written_to_a_terminal_has_its_control_characters_drawn`
`verified-by: bravebot_cli::main::a_manifest_answer_written_to_a_terminal_keeps_its_line_breaks`
`verified-by: bravebot_cli::main::only_a_manifest_answer_going_to_a_terminal_is_drawn`
`verified-by: bravebot_cli::progress::the_lines_of_a_call_draw_a_checkouts_names_as_pictures`
`verified-by: bravebot_cli::main::a_pick_set_aside_or_refused_draws_its_name_and_reason_as_pictures`
`verified-by: bravebot_cli::main::a_stored_manifest_report_draws_its_text_as_pictures`
`verified-by: bravebot_cli::main::the_resume_hint_draws_the_directory_it_names_as_pictures`
`verified-by: bravebot_cli::main::the_complaint_about_a_model_not_served_draws_the_served_name_as_pictures`
`verified-by: bravebot_cli::plain::the_opening_lines_draw_a_model_name_and_a_refusal_as_pictures`
`verified-by: bravebot_cli::plain::the_kept_answer_line_draws_the_paths_it_names_as_pictures`
`verified-by: bravebot_cli::running::the_refusal_of_a_definitions_model_draws_the_definitions_name_as_pictures`
`verified-by: bravebot_cli::running::doctor_draws_the_model_the_settings_name_as_pictures`
`verified-by: bravebot_cli::model::the_managed_refusal_draws_the_model_and_the_file_as_pictures`
`verified-by: bravebot_cli::running::the_output_schema_refusal_draws_the_model_it_names_as_pictures`
`verified-by: bravebot_cli::running::the_off_schema_complaint_draws_the_property_it_names_as_pictures`
`verified-by: bravebot_cli::running::a_sign_in_that_cannot_be_forgotten_draws_its_path_as_pictures`
`verified-by: bravebot_cli::auth::the_aws_failure_a_sign_in_prints_is_drawn`
`verified-by: bravebot_cli::auth::a_key_file_path_with_control_characters_is_drawn_where_it_is_named`
`verified-by: bravebot_cli::auth::the_path_named_when_a_kept_key_cannot_be_read_again_is_drawn`
`verified-by: bravebot_cli::auth::the_ids_a_stored_key_is_held_for_are_drawn_on_the_list_of_ways`
`verified-by: bravebot_cli::auth::a_row_is_worded_with_what_a_checkout_chose_drawn`
`verified-by: bravebot_cli::doctor::the_aws_profiles_the_cli_lists_are_drawn_as_pictures`
`verified-by: bravebot_cli::doctor::doctor_draws_the_managed_files_path_as_pictures`
`verified-by: bravebot_cli::doctor::doctor_draws_the_state_directory_as_pictures`
`verified-by: bravebot_cli::running::doctor_draws_the_control_characters_of_a_checkouts_settings_as_pictures`
`verified-by: bravebot_cli::running::doctor_draws_the_path_of_a_checkouts_settings_file_as_pictures`
`verified-by: bravebot_cli::running::doctor_draws_the_path_of_the_home_settings_file_as_pictures`
`verified-by: bravebot_cli::running::doctor_draws_the_state_directory_and_key_files_the_environment_names_as_pictures`
`verified-by: bravebot_cli::running::doctor_draws_the_client_certificate_paths_the_environment_names_as_pictures`
`verified-by: bravebot_cli::background::the_start_of_an_id_a_line_shows_is_drawn`
`verified-by: bravebot_cli::background::a_control_character_in_what_was_typed_cannot_reach_any_field_of_a_row`
`verified-by: bravebot_agent::servers::the_settings_file_a_question_names_is_drawn_when_a_link_leads_to_an_odd_name`
`verified-by: bravebot_agent::servers::the_path_in_a_note_about_a_server_directory_that_could_not_be_made_is_drawn`
`verified-by: bravebot_cli::running::what_sessions_import_prints_about_a_foreign_session_is_drawn_as_pictures`
`verified-by: bravebot_cli::session_import::the_title_and_id_of_a_session_another_program_wrote_are_drawn_as_pictures`
`verified-by: bravebot_cli::mcp::a_control_character_in_a_name_an_mcp_command_prints_is_drawn_as_its_picture`
`verified-by: bravebot_cli::background::a_bidirectional_control_in_a_session_name_or_directory_is_written_out`
`verified-by: bravebot_cli::running::the_sign_in_commands_draw_the_endpoint_the_configuration_quotes_as_pictures`
`verified-by: bravebot_cli::running::the_refusal_of_a_directory_that_is_a_file_draws_its_name_as_pictures`
`verified-by: bravebot_cli::plain::a_turn_that_could_not_run_is_said_beside_the_reply_drawn_as_pictures`
`verified-by: bravebot_cli::running::a_one_shot_run_draws_the_control_characters_of_a_definitions_names_as_pictures`
`verified-by: bravebot_cli::running::a_session_in_lines_draws_the_control_characters_of_a_definitions_names_as_pictures`
`verified-by: bravebot_tui::render::transcript::the_trail_a_person_opens_draws_a_checkouts_names_as_pictures`
`verified-by: bravebot_ui_bridge::audit::the_live_audit_event_carries_each_string_field_drawn_by_printable`
`verified-by: bravebot_ui_bridge::audit::the_live_audit_event_writes_out_a_bidirectional_control_in_a_field`
`verified-by: by-construction (the desktop renderer is not a crate this workspace compiles, so ui/scripts/turn-details.test.mjs calls the inspector's own auditDescription with the words the bridge sent for a name holding an escape and a bell and asserts the sentence is those words, and that a field with no words is drawn as nothing; make check-ui runs it)`

<a id="TRACE-12"></a>
### TRACE-12: the trail names the mode a session opened in and each change of mode after it

The first turn or manifest run a session takes after it opens or resumes writes one entry under
`permission_mode_opened`, ahead of its `permission_mode` entry ([TRACE-7](#TRACE-7)). It reads `the
session opened in <mode> mode <cause>`. A later turn does not repeat it. Each change of mode is one
entry under `permission_mode_changed` that reads `the permission mode changed from <mode> to <mode>
<cause>`. A change is written once, in the order the changes were made, by the turn that follows it,
or by the next request of the turn that was running when it was made, so it comes before any
refusal or prompt the new mode causes. Setting the mode a session is already in is not a change. A
delegate writes none of these: the entries of its parent's session are the parent's.

The cause is a fixed phrase the driver chose where it set the mode: `by default`, `by a
command-line flag`, `by the startInAuto setting`, `by the mode key`, `by a click on the mode`, `by
the /plan command`, `by approving a plan`, `because settings made bypass unreachable`, `because the sandbox mode left off` where a move of the
sandbox mode took the session out of accepting runs ([MODE-15](permission-modes.md#MODE-15)), `by a request
from the client`, or `without a cause being given` where a caller did not say. The modes are named as
in [TRACE-7](#TRACE-7).

A session that is kept out of the trail ([INCOG-4](incognito.md#INCOG-4)) writes none of these,
since it writes no trail. A session that takes no turn writes nothing, so a mode opened in and
changed before the first turn is written by that turn as the opening mode followed by each change.
The mode is not saved in the session record ([MODE-10](permission-modes.md#MODE-10)); the trail is
where a person reads it back.

A session that has quarantine off writes one more entry in the same place, before its first
decision and once, in a fixed phrase that holds no content. A delegate writes none, and a session
with quarantine on writes none ([QUARANTINE-6](quarantine-off.md#QUARANTINE-6)).

**Why.** The mode decides what a prompt asks and who answers it, and nothing else in the trail says
which mode a session was in at a given decision: the entries of [TRACE-7](#TRACE-7) name it only
for the turn and only where a prompt was drawn. A person asking why a session asked about a program
while it was in auto has to be able to read what mode it opened in and when it left it. Every part
of an entry is the driver's own static text, so it holds no content ([TRACE-2](#TRACE-2)).

`verified-by: bravebot_agent::turn::a_session_records_the_mode_it_opened_in`
`verified-by: bravebot_agent::turn::a_change_of_mode_between_turns_is_recorded`
`verified-by: bravebot_agent::turn::a_change_of_mode_during_a_turn_is_recorded_once_and_in_order`
`verified-by: bravebot_core::policy::a_permission_mode_opening_and_change_leave_a_trail`
`verified-by: bravebot_cli::running::a_traced_run_names_the_mode_it_opened_in_and_what_chose_it`
`verified-by: bravebot_tui::mode_trail_tests::the_key_a_click_and_the_plan_command_each_name_themselves_in_the_trail`
`verified-by: bravebot_tui::mode_trail_tests::a_session_the_terminal_opens_names_what_chose_its_mode_in_the_trail`
`verified-by: bravebot_tui::mode_trail_tests::bypass_made_unreachable_after_the_flag_is_an_opening_and_then_a_change`
`verified-by: bravebot_ui_bridge::permission_mode::the_trail_of_a_window_session_names_what_opened_it_in_its_mode_and_each_request_to_change_it`
`verified-by: bravebot_agent::turn::approving_a_plan_is_recorded_as_the_cause_of_leaving_plan_mode`

<a id="TRACE-13"></a>
### TRACE-13: the trail names the service and model each planner request was sent to, with its usage

Each planner request that completed has one entry under the gate `request_served`, written when
its reply arrives. It reads `round <n>: <service> served <model>, <t> tokens (<i> sent, <o>
written)`. The service is the id of the `provider` block that selected the backend, or the closed
word for another backend, and the model is the name the request was sent on as the person
configured it ([SESSION-42](sessions.md#SESSION-42)). Either name is written with each control character
and each character that draws as nothing spelled out as an escape, so a name with a line break in it
stays on the entry's one line. The figures are the counts the request's own
usage stated. A request that moved to the fallback model has its entry under the fallback's names,
and the `model-fallback` entry of [BACKEND-53](backends.md#BACKEND-53) is written as before.
A processor's call, a summary, a check and a delegate's requests write no such entry. A swarm run
records each delegate's requests, with their usage, in its own file instead
([DELEGATE-64](delegation.md#DELEGATE-64)).

**Why.** The trail says where a turn moved and which model a processor asked for, and nothing in
it says which service and model the tokens of the planner's rounds were charged to. Both names are
chosen by configuration and the figures are numbers, so the entry holds no content
([TRACE-2](#TRACE-2)).

`verified-by: bravebot_agent::turn::each_request_is_attributed_to_the_service_and_model_it_was_sent_for`
`verified-by: bravebot_agent::turn::a_request_sent_to_the_fallback_is_attributed_to_it`
`verified-by: bravebot_core::policy::a_served_request_stays_one_line_whatever_the_provider_id_holds`

<a id="TRACE-14"></a>
### TRACE-14: the trail names the files found changed across a program's run

The listing that [GROUND-1](grounding.md#GROUND-1) takes before and after a `run` line also gives
the paths that differed. Where there are any, or where the listing was not complete, the trail has
one `changed_paths` record with these fields:

- `operation`: `line` for a foreground line, `job` for a background command, or `checkout` for a
  delegate's kept checkout.
- `paths`: the added, removed or changed paths, relative to the workspace or checkout, at most 1,000.
- `omitted`: how many differing paths were left out, past the limit or because the name is not text.
- `complete`: false where a directory or entry could not be read, the tree is over the listing's
  limit, or paths were omitted. An incomplete record claims no complete set. A line's or job's tree
  over the limit is recorded with no path.

The record is filed under the delegate that ran the program, and under no delegate for the turn's
own. It says the files differed across the run, not that the program wrote each of them: two
delegates sharing a directory can both name a file one of them wrote. Complete means complete over
what that listing covers, so `target`, `node_modules`, `.git` and the session stores are not in it.

A background command has its record when the turn learns that it ended, or when the turn stops it.
A job the session keeps past its turn ([RUN-15](tools/run.md#RUN-15)) and never reports to a turn
has none.

A line inside a delegate's checkout has no record of its own. When the delegate ends and the
checkout is kept, its status is read once, on the terms of [CHECKOUT-12](checkouts.md#CHECKOUT-12),
and the record names what differs from the commit the checkout was made at, which includes anything
carried into it and anything a program committed there. The checkout is also listed, as
[GROUND-1](grounding.md#GROUND-1) lists a tree, when it is made, before anything is carried into it,
and again when the delegate ends, and the record adds the paths that differed. That names a file git
ignores, which the status leaves out, except one in a directory that listing skips, and can name one
that was rewritten and holds what the commit
does. Like a line's listing it applies no deny rule to the names, and where it is over the limit the
record keeps what the status listed and is not complete. Nor is it complete where the status could
not list every file, as with a repository made inside the checkout. Where the checkout's root is no longer a
directory, such as one a program replaced with a link, neither its status nor its files are read,
since both would follow the link, and the record names no path and is not complete. A kept checkout
has its record even where neither lists a path, so whether there is one does not depend on what the
files hold. Where the status is declined the record names no path and is not complete. Reading it
adds the observation and its `trust` entry to the trail, refuses nothing, and changes neither the
trust map nor any context.

The names are chosen by programs. They go to the audit file, the live trace, the trail the terminal
shows again when it resumes the session, and the window's audit panel, drawn under
[TRACE-11](#TRACE-11), and nowhere else: no request to a model, no result, no
delegate's report, no note to the person, and neither `--json` nor `--json-stream`. No count,
gate or decision reads them. The record holds no file's contents and no program's output.

`verified-by: bravebot_agent::turn::the_files_a_delegates_program_changed_are_named_in_the_trail_and_to_no_model`
`verified-by: bravebot_agent::turn::the_files_changed_across_a_background_command_are_recorded_when_it_ends`
`verified-by: bravebot_agent::turn::a_record_over_a_directory_that_cannot_be_listed_is_not_complete`
`verified-by: bravebot_agent::turn::a_kept_checkouts_changed_files_are_named_in_the_trail_and_to_nobody_else`
`verified-by: bravebot_agent::turn::a_kept_checkouts_record_names_a_file_a_program_committed_there`
`verified-by: bravebot_agent::turn::a_kept_checkout_with_nothing_differing_still_has_its_record`
`verified-by: bravebot_agent::turn::a_kept_checkout_whose_status_is_declined_is_recorded_as_incomplete`
`verified-by: bravebot_agent::turn::a_kept_checkout_whose_status_lists_no_file_of_a_directory_is_recorded_as_incomplete`
`verified-by: bravebot_agent::turn::a_kept_checkouts_record_names_a_file_git_ignores`
`verified-by: bravebot_agent::turn::a_kept_checkouts_record_names_an_ignored_file_carried_into_it`
`verified-by: bravebot_agent::workspace::tree_mark::a_name_that_is_not_text_is_counted_and_not_listed_as_its_lookalike`
`verified-by: bravebot_agent::workspace::tree_mark::a_tree_past_the_bound_keeps_the_listed_paths_and_is_not_complete`
`verified-by: bravebot_agent::turn::a_kept_checkout_replaced_by_a_link_is_not_listed_through_it`

## Known costs

- **A message restored from a saved session is `unrecorded`.** The origin is kept in memory beside
  the message and is not part of the saved record, so after `--resume` the earlier messages carry no
  label until the session sends new ones. Guessing one from the words would let a file's own bytes
  choose their label.
- **A prompt sent with dropped pictures or PDFs is one `typed, with dropped files` span.** The
  line and the files go in one message, so the label says the bytes in it are not all typed.
- **The view is of the planner's request, not of a delegate's, a summariser's or an advisor's.**
  The trail has no entry for a delegate's request. A swarm run writes them to its own record
  ([DELEGATE-64](delegation.md#DELEGATE-64)).
- **A processor call refused for its model is not in the trail.** The refusal comes before the call
  becomes a request ([PROC-13](processors.md#PROC-13)) and reaches the person as a refusal of the
  call, not as a gate decision, so an account of where a file's contents were sent has to read the
  sentence the person was shown for the calls that sent nothing.
