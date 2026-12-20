---
id: QUARANTINE
title: A person turning quarantine off for their own sessions
status: normative
governs:
  - crates/config/src/settings.rs
  - crates/config/src/managed.rs
  - crates/cli/src/doctor.rs
  - crates/cli/src/flags.rs
  - crates/cli/src/main.rs
  - crates/session/src/sessions.rs
  - crates/session/src/store.rs
  - crates/session/src/import.rs
  - crates/core/src/policy.rs
  - crates/agent/src/turn.rs
  - crates/agent/src/turn/setup.rs
  - crates/agent/src/turn/task.rs
  - crates/agent/src/delegate.rs
  - crates/agent/src/mcp.rs
guards:
  - symbol: Policy::without_quarantine
documented-by:
  - docs/website/docs/customize/configuration.md
  - docs/website/docs/security/security.md
---

## Scope

A key in the person's own settings file, or a flag the person types at launch, turns quarantine off
for the sessions they start. What the key and the flag are and which layers read them, when a
session takes its value, what the planner receives while it is off, what stays in force, what a
delegate does, and how the person is told.

This is the one written exception to the rule in [AGENTS.md](../../agents/AGENTS.md) that untrusted
content never reaches the driver or the planner. Every other clause in these specs describes a
session with quarantine on, and the clauses that state the rule say so where this exception changes it.

What quarantine is and what a label means is [labels.md](labels.md). Where an effect may land is
[routing.md](routing.md). The check that runs before a person vouches for content is
[vetting.md](vetting.md). The tools that read quarantined content are
[tools/vet-content.md](tools/vet-content.md), [tools/read-output.md](tools/read-output.md) and
[tools/spawn-processor.md](tools/spawn-processor.md).

## Clauses

<a id="QUARANTINE-1"></a>
### QUARANTINE-1: only the boolean `false` under `quarantine.enabled` in the home settings file turns quarantine off

`quarantine.enabled` in `~/.bravebot/settings.json` turns quarantine off when its value is the
boolean `false`. `true`, a quoted `"false"`, a number, an object and a missing key leave quarantine
on, and so does a `quarantine` block that names other keys.

The key is read from the home layer and from no other. A project file, a local file and the file
`--settings` names that name it have the key removed, and `bravebot doctor` names the file. A layer
that names only this key does not replace the home layer's other keys. A managed file that sets
`enabled` to `true` keeps quarantine on whatever the home file says. A managed file that sets it to
`false` decides nothing, and `doctor` says so.

**Why.** A checkout, an administrator's file and a settings file named on the line must not be able
to remove the protection a person did not choose to give up, so the key is read from the one file
the person wrote themselves. The person's own flag typed at launch can, since nobody but the person
can type it (QUARANTINE-7). An administrator may require quarantine, as for any protection, and may
not remove it for the person, because a managed `false` would turn the guarantee off for sessions on
content the administrator never saw. Only `false` turns it off so that a typing mistake leaves the
protection on.

`verified-by: bravebot_config::settings::the_home_layer_may_turn_quarantine_off`
`verified-by: bravebot_config::settings::a_project_layer_cannot_turn_quarantine_off`
`verified-by: bravebot_config::settings::the_local_layer_cannot_turn_quarantine_off_either`
`verified-by: bravebot_config::settings::a_named_layer_cannot_turn_quarantine_off`
`verified-by: bravebot_config::settings::a_managed_pin_keeps_quarantine_on_and_a_managed_off_is_ignored`
`verified-by: bravebot_config::settings::a_quarantine_key_that_is_not_a_boolean_says_nothing`
`verified-by: bravebot_config::settings::a_layer_that_named_only_quarantine_is_not_a_layer_that_said_nothing`
`verified-by: bravebot_cli::doctor::doctor_names_a_project_file_that_tried_to_turn_quarantine_off`
`verified-by: bravebot_cli::doctor::doctor_says_a_managed_file_turning_quarantine_off_decides_nothing`

<a id="QUARANTINE-2"></a>
### QUARANTINE-2: a session takes the value when it starts and keeps it for its life

A new session reads the key once, before its first turn, and stores the value in its record. A
session that was resumed, forked, branched or continued uses the value stored in the record it came
from, whatever the settings file says on the day. A record saved before the key existed counts as
having quarantine on, and so does a record imported from another program. Nothing a session reads or
runs, and no prompt, tool or command, changes the value after the session started. A session that
opened with quarantine on cannot turn it off.

A new incognito session reads the key the same way. It stores nothing, since it writes no record.

**Why.** The person who turns quarantine off does so for a session they start knowing the cost. A
session that could change the value after it started would let content that arrived in the session
decide whether later content is held. A resume that took today's setting would turn the protection
off for a conversation that began with it on, or on for one that began without it, and the person
would see neither.

`verified-by: bravebot_session::sessions::a_record_saved_before_the_key_existed_reads_as_quarantine_on`
`verified-by: bravebot_session::sessions::a_session_started_with_quarantine_off_stores_it_and_a_resume_reads_it_back`
`verified-by: bravebot_session::sessions::a_resume_ignores_the_setting_of_the_day`
`verified-by: bravebot_session::sessions::a_fork_keeps_the_value`
`verified-by: bravebot_session::sessions::a_continuation_keeps_the_value`
`verified-by: bravebot_session::store::a_new_session_reads_the_home_setting_and_stores_it`
`verified-by: bravebot_session::store::a_resumed_session_ignores_the_setting_of_the_day`
`verified-by: bravebot_ui_bridge::quarantine_off::a_new_bridge_session_reads_the_home_setting_and_stores_it`
`verified-by: bravebot_ui_bridge::quarantine_off::a_resumed_bridge_session_keeps_its_stored_value_whatever_the_setting_says`
`verified-by: bravebot_ui_bridge::quarantine_off::a_forked_bridge_session_takes_its_parents_value`
`verified-by: bravebot_cli::quarantine_off::a_one_shot_run_with_the_home_setting_off_says_so_stores_it_and_one_without_does_not`
`verified-by: bravebot_cli::quarantine_off::a_continued_one_shot_run_keeps_the_value_its_record_holds`
`verified-by: bravebot_cli::quarantine_off::a_session_in_lines_with_the_home_setting_off_says_so_and_stores_it_and_one_without_does_not`
`verified-by: bravebot_cli::quarantine_off::a_session_in_lines_started_again_keeps_the_value_its_record_holds`
`verified-by: bravebot_cli::quarantine_off::an_incognito_run_with_the_home_setting_off_says_so_and_writes_no_record`
`verified-by: bravebot_tui::app::tests::quarantine_off::a_new_tui_session_with_the_home_setting_off_has_quarantine_off_in_its_task_and_handle`
`verified-by: bravebot_tui::app::tests::quarantine_off::a_resumed_tui_session_keeps_its_stored_value_whatever_the_setting_says`

<a id="QUARANTINE-3"></a>
### QUARANTINE-3: with quarantine off the planner receives what a read, a run, a fetch, a search and a server return

With quarantine off, a file read, the output of a command, a fetched page, a search result and a
tool result from an MCP server reach the planner as text, in the request and in the session's
history. No reference is made for them. No offer to vouch for a file is made, no vetting check is
run, no prompt asks whether content may be shown, and no path is treated as unvouched. The planner
is not offered `vet_content`, `read_output` or `spawn_processor`, and the instructions it is given
do not mention them. A server's tool list is offered without the check that precedes the question
about it and without that question. The context of the session stays trusted, so a planner argument
is not refused because a page was shown.

A picture stays quarantined. The planner is given the reference and the description of it as with
quarantine on, since the planner's request does not carry an image on this path.

**Why.** The person asked for the planner to read what the session reads. Keeping the reference for
a page and giving the planner no tool that opens it would leave the session unable to use what it
fetched, and keeping the context untrusted would refuse every argument the planner then writes. A
picture is not shown because nothing in the request could carry it.

`verified-by: bravebot_core::policy::a_default_policy_still_quarantines_what_a_run_prints`
`verified-by: bravebot_core::policy::a_policy_with_quarantine_off_shows_file_run_fetch_and_search_results_directly`
`verified-by: bravebot_core::policy::with_quarantine_off_the_context_stays_trusted_after_a_fetch`
`verified-by: bravebot_core::policy::with_quarantine_off_a_read_is_not_deferred_and_no_vouch_offer_arises`
`verified-by: bravebot_core::policy::with_quarantine_off_a_picture_is_still_quarantined`
`verified-by: bravebot_agent::turn::with_quarantine_on_a_fetched_page_is_held_in_a_slot_and_the_three_tools_are_offered`
`verified-by: bravebot_agent::turn::with_quarantine_off_a_fetched_page_reaches_the_planner_and_the_three_tools_are_not_offered`
`verified-by: bravebot_agent::turn::with_quarantine_off_reading_an_untrusted_file_draws_no_vouch_offer`
`verified-by: bravebot_agent::mcp::with_quarantine_off_a_servers_list_is_offered_with_no_check_and_no_prompt`
`verified-by: bravebot_agent::mcp::with_quarantine_on_a_servers_list_is_still_checked_and_asked_about`
`verified-by: bravebot_agent::mcp::without_processor_tools_removes_exactly_the_three_tools_and_nothing_else`
`verified-by: bravebot_agent::mcp::a_session_with_quarantine_on_offers_the_tools_it_always_did`
`verified-by: bravebot_agent::mcp::with_quarantine_off_a_picture_is_still_quarantined`
`verified-by: bravebot_cli::quarantine_off::a_one_shot_run_with_the_home_setting_off_says_so_stores_it_and_one_without_does_not`
`verified-by: bravebot_cli::quarantine_off::a_session_in_lines_with_the_home_setting_off_says_so_and_stores_it_and_one_without_does_not`

<a id="QUARANTINE-4"></a>
### QUARANTINE-4: with quarantine off the labels, the egress rules, the permission rules and the sandbox stay in force

Quarantine off changes what the planner is shown and nothing else. A label is still assigned to
every piece of content, and confidential content that the planner is shown is still held at its
confidentiality, so a fetch, a search and a server call that would release it are asked about as
before. The permission rules, the deny and ask rules, the permission mode, the protected paths, the
confinement of a command, the credential checks and the endorsements that routing requires stay as
they are. A write into a protected path, a path a rule asks about and a destination named by a
reference is asked about as before.

**Why.** The key answers one question, whether the planner reads what the session met. The person
who turned it off did not say the session may send private content anywhere, run an unconfined
command or write into a hook. Each of those has its own gate, and each gate decides from the
action and the labels that still exist.

`verified-by: bravebot_core::policy::with_quarantine_off_confidentiality_is_still_held_and_egress_still_gated`
`verified-by: bravebot_core::policy::with_quarantine_off_a_read_is_not_deferred_and_no_vouch_offer_arises`
`verified-by: bravebot_core::policy::a_policy_with_quarantine_off_shows_file_run_fetch_and_search_results_directly`
`verified-by: bravebot_core::policy::a_branch_keeps_the_flag`

<a id="QUARANTINE-5"></a>
### QUARANTINE-5: a delegate has quarantine off exactly when the session that started it has

A delegate takes its parent's value when it is started. It does not read the settings file, and a
delegate started by a session with quarantine on has it on whatever the file says. A delegate whose
parent has quarantine off is not offered `spawn_processor`, `vet_content` or `read_output` either.

**Why.** A delegate is a narrower planner of the same session, so it reads what its parent reads. A
delegate that read the file itself could disagree with the parent that started it, and one started
by a session with quarantine on would otherwise read content its parent was never shown.

`verified-by: bravebot_agent::turn::a_delegate_from_a_quarantine_off_turn_has_it_off_and_one_from_an_on_turn_has_it_on`
`verified-by: bravebot_core::policy::a_branch_keeps_the_flag`

<a id="QUARANTINE-6"></a>
### QUARANTINE-6: a session with quarantine off is recorded in the audit trail, is shown in `/status`, and is announced at the start by the terminal client, the plain client, a one-shot run and ACP

Every front end records a session that has quarantine off in the audit trail. The trail has one
entry for the session, written before its first decision, in a fixed phrase that holds no content,
and not repeated. A delegate writes no entry of its own. The output of `/status` has a line saying
quarantine is off.

The terminal client, the plain client, a one-shot run and ACP say so at the start of the session.
The desktop window receives the field `quarantineOff` on the replies of `session.new`,
`session.fork` and `session.open` and shows no notice yet. An incognito session shows the notice
where its front end shows one and writes no trail. A session with quarantine on shows no notice and
writes no entry, and the field is `false` in the replies the window receives.

**Why.** The person chose this on a day when they knew what it meant. A resumed session, a
background session and a window open for days can start long after that choice, and each is a place
where the person may not remember it. The audit trail entry is the record that every front end
keeps. The entry is static text, as the one for a permission mode
the session opened in, so it records the fact without holding anything the session read.

`verified-by: bravebot_tui::app::tests::quarantine_off::a_session_with_quarantine_off_says_so_at_the_top_of_the_transcript`
`verified-by: bravebot_tui::app::tests::quarantine_off::status_reports_quarantine_off`
`verified-by: bravebot_tui::app::tests::quarantine_off::an_ordinary_session_says_nothing_about_quarantine`
`verified-by: bravebot_ui_bridge::quarantine_off::the_session_open_event_says_when_quarantine_is_off_and_is_silent_when_on`
`verified-by: bravebot_ui_bridge::acp::an_acp_session_with_quarantine_off_says_so_in_its_opening_notes_and_an_ordinary_one_does_not`
`verified-by: bravebot_agent::turn::the_trail_says_when_quarantine_is_off_once`
`verified-by: bravebot_agent::incognito::no_trail_entry_for_incognito`
`verified-by: bravebot_cli::quarantine_off::a_plain_session_with_the_home_setting_off_says_so_in_its_transcript_and_one_without_does_not`
`verified-by: bravebot_cli::quarantine_off::a_one_shot_run_with_the_home_setting_off_says_so_stores_it_and_one_without_does_not`
`verified-by: bravebot_cli::quarantine_off::an_incognito_run_with_the_home_setting_off_says_so_and_writes_no_record`

<a id="QUARANTINE-7"></a>
### QUARANTINE-7: `--dangerously-disable-quarantine` starts one new session with quarantine off, and nothing else

The flag `--dangerously-disable-quarantine` turns quarantine off for the one new session the line
starts, as a `false` under `quarantine.enabled` in the home settings file does. It is taken out of
the arguments wherever it is typed, so it composes with `-p`, `--plain`, lines input, `--incognito`
and `--settings`. It outranks a home `quarantine.enabled: true`. It is read from the command line
and from no other place: there is no environment variable for it, and a project, a local or a named
settings file cannot give it.

The flag is refused, with a message naming the flag, and nothing starts, where it cannot mean one
new session:

- beside `--resume`, `-r`, `--continue`, `-c`, `--fork`, `-f` or `--from-pr`, which carry on a
  session that exists and keep the value it started with (QUARANTINE-2), including where a task flag
  leads and one of them follows;
- beside a command that starts no session, as `--settings` is;
- where the managed file sets `quarantine.enabled` to `true`, the message also naming that file.
  The flag is never ignored silently.

The flag is not carried by a session started in the background, which refuses it as it refuses
`--vet`. The line printed when a session is left does not repeat it, and a resume ignores it. A
session started with the flag is recorded, announced and trailed as one started by the key
(QUARANTINE-6) and its delegates take its value (QUARANTINE-5).

**Why.** A person who wants one session without the check should not have to edit a file and
remember to put it back. Only the person can type the flag, so reading it does not give a checkout
or an administrator a way to turn the protection off. It is one-way and read once for a new session,
so a session that opened with quarantine on cannot be turned off, and a resume that took it would
contradict QUARANTINE-2. It is refused rather than ignored where it would not apply, because a
person who typed it believes quarantine is off.

`verified-by: bravebot_cli::main::the_disable_quarantine_flag_is_taken_out_wherever_it_appears_and_composes`
`verified-by: bravebot_cli::flags::the_disable_quarantine_flag_is_refused_beside_a_resume_and_a_command_that_starts_no_session`
`verified-by: bravebot_cli::flags::the_disable_quarantine_flag_is_refused_under_a_managed_pin_naming_the_file`
`verified-by: bravebot_config::settings::the_flag_turns_quarantine_off_unless_the_managed_file_pinned_it_on`
`verified-by: bravebot_session::store::the_flag_reaches_a_new_session_only_and_a_resume_keeps_its_stored_value`
`verified-by: bravebot_cli::quarantine_off::the_disable_flag_turns_quarantine_off_for_a_one_shot_run_with_no_settings_key`
`verified-by: bravebot_cli::quarantine_off::the_disable_flag_beside_a_resume_is_refused_naming_the_flag`

## Known costs

- **A session with quarantine off gives the planner and the driver untrusted content.** The key is
  the person's own, so the labels still exist and nothing is held behind a reference. No check or
  vetting prompt runs. A file, a web page, a command's output or a server's reply can carry
  instructions that the planner reads as instructions, and the planner can then ask for anything the
  session's rules and mode allow. The structural guarantee in [AGENTS.md](../../agents/AGENTS.md) does
  not hold in that session. It holds in every session that opened with quarantine on. An attacker
  who owns content the session reads can instruct the planner, and the planner can do what the
  permission rules, the egress rules and the sandbox allow.
- **The person chose this.** The key is read from the home layer alone, so a checkout, a managed
  file and a `--settings` file cannot turn it off, and a session cannot turn it off after it started.
  The flag is typed by the person on the line that starts the session, and a managed file that pins
  quarantine on refuses it. Removing the key or setting it to `true` turns quarantine on for the next
  new session. A resumed session keeps the value it stored.
- **Pictures stay quarantined with quarantine off.** The planner's request on this path carries no
  image, so the session has no way to show one. A picture the planner needs to read goes through a
  processor, which is not offered with quarantine off, so the picture cannot be read in such a
  session.
- **The check of a server's tool list does not run.** The list is offered as the server wrote it,
  and a tool description the server wrote can carry instructions. The question about the list is not
  asked either.
- **The desktop window shows no notice yet.** It receives `quarantineOff` on the replies of
  `session.new`, `session.fork` and `session.open`, and the window does not display it. A person
  using the desktop window sees quarantine off only in the audit trail and in what the planner does.
- **Some of QUARANTINE-4 is not pinned by a test with quarantine off.** The permission mode, the
  confinement of a command and the credential checks have no test that runs them in a session with
  quarantine off. Protected paths, deny and ask rules, a destination named by a reference, the fetch
  endorsement and the confidentiality hold are pinned by the tests the clause names.
- **A resume restores the stored value for whatever checkout stands at the recorded path.** The
  record keeps the value as `quarantine_off` and no identity of the checkout, so a directory
  replaced at the same path is resumed with quarantine off if the session was started so
  ([QUARANTINE-3](#QUARANTINE-3), and the Known costs of [sessions.md](sessions.md#known-costs)).
  No settings file, flag or checkout can turn quarantine off for a session that was not started so,
  since the value comes from the person's home settings or the launch flag when a session starts.
  This is accepted: a person who started a session with quarantine off asked for it to stay off
  when resumed.
