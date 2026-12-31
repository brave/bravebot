---
id: PROCMEM
title: Procedure memory
status: normative
governs:
  - crates/agent/src/procedures.rs
  - crates/agent/src/procedures/signal.rs
  - crates/agent/src/tools/procedures.rs
  - crates/tui/src/procedures_command.rs
documented-by: docs/website/docs/reference/commands.md
---

## Scope

A procedure record is what a person writes about how a failing check is repaired in one project. When the person has approved it, the planner is given it after that check fails. Records are never executed, and are separate from facts ([recall.md](recall.md)), condition records ([ctr-memory.md](ctr-memory.md)), a definition's memory ([definition-memory.md](definition-memory.md)) and skills ([skills.md](skills.md)), none of which this changes.

Not built: drafting a record from a failed run, and comparing a run with a record against a run without it.

## Clauses

<a id="PROCMEM-1"></a>
### PROCMEM-1: the feature is off unless the person turns it on

`procedureMemory: true` in the person's own settings file, or in the file `--settings` names, turns the feature on. No other settings layer can. While it is off, no check is noted, no record is given and the requests sent to the model are the ones sent without the feature. While it is on, only the session's own planner is given a record: a delegate and a run of a definition the person addressed are given none.

`verified-by: bravebot_config::settings::only_the_persons_boolean_true_turns_procedure_memory_on`
`verified-by: bravebot_config::lib::procedure_memory_reaches_the_configuration_off_unless_the_persons_file_says_on`
`verified-by: bravebot_agent::procedure_memory::with_the_setting_off_an_approved_record_changes_no_request`
`verified-by: bravebot_agent::procedure_memory::a_delegate_and_a_definitions_run_are_given_no_record`

<a id="PROCMEM-2"></a>
### PROCMEM-2: a record is a file only the person writes

A record is `<state>/procedures/<name>.md`, a regular file of at most 4000 bytes. The name holds letters, digits, `-` and `_`. Front matter names the check as `check: <command line>`, and the text after it is the procedure. The record is private unless its front matter says `label: public`. Nothing in bravebot writes a record. The file tools, a redirection and a rewind are refused the directory, and a confined program is refused it.

`verified-by: bravebot_agent::procedures::a_record_states_a_check_and_a_body_and_is_private_unless_it_says`
`verified-by: bravebot_agent::procedures::a_name_cannot_leave_the_directory`
`verified-by: bravebot_agent::procedures::a_file_that_is_not_a_record_is_refused_as_one`
`verified-by: bravebot_agent::rewind::a_kept_backup_is_not_put_back_into_the_procedure_records`
`verified-by: bravebot_session::sessions::a_session_record_cannot_put_back_a_procedure_record`
`verified-by: bravebot_agent::workspace::a_walk_over_a_workspace_holding_home_finds_nothing_in_the_stores`
`verified-by: bravebot_agent::workspace::a_rewind_cannot_reach_the_fact_store`
`verified-by: bravebot_agent::tools::tests::arguments::a_redirection_reading_from_the_stores_is_refused_before_it_runs`
`verified-by: bravebot_sandbox::base::programs_are_refused_the_fact_store`

<a id="PROCMEM-3"></a>
### PROCMEM-3: a repaired check is noted from exit statuses and changes alone

A check is a foreground `run` line in the directory it ran in. It is repaired when it exited non-zero, a file then changed, and the same line in the same directory exited zero, all in one session. A line stopped at its deadline or by a stopped stage, or moved to the background, neither failed nor passed, though what a stopped one changed still counts as a change. The driver reads the exit status and its own record of changes, never what the program printed. The person is told once for each check and where a record would go. The planner is told nothing and no record is written.

`verified-by: bravebot_agent::procedures::signal::a_repair_is_a_failure_a_change_and_a_pass`
`verified-by: bravebot_agent::procedures::signal::nothing_else_is_a_repair`
`verified-by: bravebot_agent::procedures::signal::another_runs_change_counts_and_a_repair_is_reported_once`
`verified-by: bravebot_agent::procedure_memory::a_repaired_check_is_reported_and_writes_no_record`
`verified-by: bravebot_agent::procedure_memory::a_check_that_passes_without_a_change_is_not_reported`
`verified-by: bravebot_agent::procedure_memory::a_line_stopped_at_its_deadline_is_not_a_failed_check`
`verified-by: bravebot_agent::procedure_memory::a_change_made_by_a_stopped_line_counts_toward_a_repair`
`verified-by: bravebot_agent::procedure_memory::a_change_made_by_a_job_that_job_output_reports_counts_toward_a_repair`
`verified-by: bravebot_agent::procedure_memory::a_change_made_by_a_job_that_ends_between_rounds_counts_toward_a_repair`
`verified-by: bravebot_agent::procedure_memory::a_change_made_by_a_job_stopped_with_the_turn_counts_toward_a_repair`
`verified-by: bravebot_agent::procedure_memory::a_change_a_delegate_made_in_its_checkout_does_not_count_toward_a_repair`
`verified-by: bravebot_agent::procedure_memory::a_failure_is_forgotten_when_the_session_ends`
`verified-by: bravebot_agent::procedures::signal::a_directory_that_is_not_utf8_is_not_its_lossy_lookalike`

<a id="PROCMEM-4"></a>
### PROCMEM-4: only the approved bytes are given, only for their own check

When a check newly fails, the record approved in this project for exactly that command line follows the result of the run. A check that is still failing is not given it again. The record is found by project and command line alone, with no ranking and no choice by a model, and is given only while the file's SHA-256 digest is the approved one. Where the file changed or is gone, the planner is given nothing and the person is told. The text is trusted, with the confidentiality the record states, and a private one makes the context private. It selects no tool, route or later step.

`verified-by: bravebot_agent::procedure_memory::an_approved_record_follows_the_result_of_its_failed_check`
`verified-by: bravebot_agent::procedure_memory::a_record_is_not_given_when_off_unapproved_or_changed`
`verified-by: bravebot_agent::procedures::only_an_approved_record_is_found_and_only_where_it_was_approved`
`verified-by: bravebot_agent::procedures::a_record_changed_since_its_approval_is_not_offered`
`verified-by: bravebot_agent::tools::tests::procedures::a_given_record_labels_the_context_with_its_confidentiality`

<a id="PROCMEM-5"></a>
### PROCMEM-5: only the person approves, rejects and revokes

The terminal client's `/procedures` lists the records, and `show`, `approve`, `reject` and `revoke` take a name. No tool does any of these, and no line of the output reaches the planner. An approval applies to the project it was made in and one record may be approved for a check there. Rejecting or revoking a record stops it being given. An incognito session lists and shows, and decides nothing. With the feature off the command says so and does nothing else. A decision leaves every other line of the decisions file as it was, and a decisions file that cannot be read is not written over.

`verified-by: bravebot_agent::procedures::a_revoked_or_rejected_record_is_not_offered_and_one_check_has_one_record`
`verified-by: bravebot_agent::procedures::a_session_that_writes_nothing_decides_nothing`
`verified-by: bravebot_agent::procedures::a_decision_keeps_the_lines_it_cannot_read`
`verified-by: bravebot_tui::procedures_command::the_command_decides_only_with_the_setting_on`
`verified-by: bravebot_tui::app::tests::instructions::the_procedures_command_is_dispatched_with_its_words`

## Known costs

- The driver branches on a program's exit status to decide when to give a record. A program that controls its exit status can therefore choose when an approved record enters the context, or make a repair be reported when nothing was repaired. It cannot choose what the record says.
- The command line must match exactly, so the same check written another way is given nothing.
- A program the person lets run without confinement can write records and approvals.
