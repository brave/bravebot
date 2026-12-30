---
id: CLI
title: The command line
status: normative
governs:
  - crates/cli/src/main.rs
  - crates/cli/src/invocation.rs
  - crates/cli/src/flags.rs
  - crates/cli/src/finish.rs
  - crates/cli/src/model.rs
  - crates/cli/src/one_shot.rs
  - crates/cli/src/usage.rs
  - crates/cli/src/workspace.rs
  - crates/cli/src/doctor.rs
  - crates/cli/src/auth.rs
  - crates/cli/src/completion.rs
  - crates/cli/src/acp.rs
  - crates/cli/src/continued.rs
  - crates/cli/src/exit.rs
  - crates/cli/src/goal_run.rs
  - crates/cli/src/json.rs
  - crates/cli/src/lines.rs
  - crates/agent/src/interjections.rs
  - crates/agent/src/output_schema.rs
  - crates/cli/src/permissions_check.rs
  - crates/cli/src/plain.rs
  - crates/cli/src/sessions_list.rs
  - crates/cli/src/session_delete.rs
  - crates/cli/src/stats.rs
  - crates/cli/src/compare.rs
  - crates/session/src/compare.rs
  - crates/cli/src/schedule.rs
  - crates/schedule/src/schedule.rs
  - crates/schedule/src/calendar.rs
  - crates/cli/src/skill_eval.rs
  - crates/cli/src/trigger.rs
  - crates/session/src/stats.rs
  - crates/cli/src/update.rs
  - crates/config/src/keys.rs
  - crates/tui/src/hidden.rs
documented-by:
  - docs/website/docs/reference/cli.md
  - docs/website/docs/customize/signing-in.md
  - docs/website/docs/using/headless.md
  - docs/website/docs/using/manifest-mode.md
---

## Scope

Running bravebot without the interface that draws: a one-shot task, piped input, `doctor`, `auth`,
`skill eval`, a session in lines, and what goes where on the way out. Also the command line that opens the
interface that draws on a task (CLI-31). The interface itself is
[terminal-input.md](terminal-input.md) and [terminal-transcript.md](terminal-transcript.md).

A one-shot run has nobody to ask, and most of what makes it different follows from that. A session
in lines (CLI-14) has somebody, and everything that makes *it* different follows from the terminal
it does not take.

## Clauses

<a id="CLI-1"></a>
### CLI-1: where nobody can be asked, what no rule allows is refused

Effects are refused rather than applied unseen unless a rule or a flag allows them, and the
planner's own questions are declined rather than answered on the user's behalf. The rules a settings
file wrote hold here as they hold in a session, read from the same layers
([PERM-14](permissions.md#PERM-14)): a `deny` rule refuses, an `ask` rule puts a question nobody is
there to answer, so the effect is refused, and an `allow` rule lets the effect go ahead unasked. An
`allow` rule a checkout's file proposed is in force only where the workspace's record already holds
the person's grant of it ([PERM-15](permissions.md#PERM-15)), since nobody is there to grant one. A
rule answers only what a rule answers in a session, so a question
[PERM-9](permissions.md#PERM-9) puts whatever the rules say is refused here. A write the trust map
alone would let through is still put, and so refused: the map a run holds was written by its own
command line, and it vouches for the tree's files and never for a write the planner composed. An
`allow` rule lets a write go ahead only where a rule allows it under every name the write is judged
under ([PERM-7](permissions.md#PERM-7)): the name given, the name it lands on once links are
followed, and each other name of a file with a hard link. A write through a link to a name no rule
allows, or to a file with another name no rule allows, is put, and so refused.

`--dangerously-skip-permissions`, `--accept-edits` and `--auto` approve more than the rules do, and
each is the person's own instruction rather than a default: what they select, and what they cost, is
[permission-modes.md](permission-modes.md) and [auto-mode.md](auto-mode.md). The first answers every
question; the second answers the write prompt and no other, so a run and a fetch no rule allows, and
a write the credential scan found a value in, are still refused, because nobody can be asked. The
third answers the write prompt the same way, and a run the sandbox confines and the first question
about a URL when a classifier says to allow it, and refuses anything the classifier does not allow.
The three are refused in pairs. `--accept-edits` is refused where the line starts no one-shot run,
since a session has the mode key for the same thing. `--auto` is also taken by a line that starts a
session in the terminal, where it opens the session in auto and the mode key leaves it
([AUTO-1](auto-mode.md#AUTO-1)), and is refused where the line starts neither, as on `--plain`,
`--bg`, `--handle-uri` and a command that opens no session. `permissions.startInAuto` has no effect
on a one-shot run, which stays in the mode its flags give. The planner's questions are
declined in both modes, because they are not permissions. A run given `--input-format lines` puts
them to the program sending its lines instead, which picks among the choices the planner offered,
and on a channel the person vouched for may answer in words (CLI-36). With `--approve-input-lines`
as well, that program is also put each write, run and fetch no rule answered, and approves or
declines that one call (CLI-36).

**Why.** The alternative to a person is not a default, it is a guess made in their name. The
planner is told a reply came from a person, so inventing one would be worse than not asking. A flag
somebody typed is not a guess, and neither is a rule somebody wrote, which is what makes those the
things that may lift the first half of this and nothing that may lift the second.

A rule says what the person wants done with one kind of effect, and it is written before the effect
comes up, so whether anybody is watching when it does changes nothing about what it means. A run
that read only the rules that refuse could do nothing the person had written down as wanted without
a mode flag, and each mode flag approves far more than one rule does. Reading all three lists keeps
the narrowest statement of what the person allowed in force. A checkout's file stays out of it,
because a rule it wrote is the checkout's words until the person grants it, and a run nobody is
watching cannot ask. A record of command lines somebody asked to be remembered past a session is not
read here, for the reason [RUN-19](tools/run.md#RUN-19) gives.

A trust answer is not an allow rule, though both are kept in the home directory. It approves no
effect: it says which files are the person's own, so the planner may read them, and it covers one
directory the person answered about. A run therefore opens trusting its working directory when the
person typed `--trust-workspace` or kept an answer that settles a session there
([TRUST-23](trust-map.md#TRUST-23), [TRUST-26](trust-map.md#TRUST-26)), and says so for the kept
answer. Writing stays refused unless a rule or one of the flags above allows it.

`verified-by: bravebot_agent::turn::an_unattended_run_declines_every_question_in_the_series`
`verified-by: bravebot_agent::turn::a_refused_write_does_not_happen`
`verified-by: bravebot_agent::turn::a_turn_with_nobody_to_ask_reads_no_record`
`verified-by: bravebot_cli::main::permissions_are_enforced_unless_the_flag_is_given`
`verified-by: bravebot_cli::running::an_accept_edits_run_writes_and_a_plain_run_does_not`
`verified-by: bravebot_cli::running::accept_edits_is_refused_with_the_bypass_flag_and_outside_a_one_shot_run`
`verified-by: bravebot_cli::main::the_accept_edits_flag_is_taken_out_and_belongs_to_a_one_shot_run`
`verified-by: bravebot_cli::running::auto_is_refused_with_the_other_mode_flags_and_where_nothing_opens_in_it`
`verified-by: bravebot_cli::running::the_setting_that_opens_sessions_in_auto_leaves_a_one_shot_run_asking`
`verified-by: bravebot_cli::auto_start::the_flag_opens_a_session_in_auto_and_a_start_without_it_asks`
`verified-by: bravebot_cli::running::an_auto_run_runs_a_command_the_classifier_allows_and_refuses_one_it_does_not`
`verified-by: bravebot_cli::main::an_allow_rule_decides_for_a_run_nobody_is_watching_as_it_does_in_a_session`
`verified-by: bravebot_cli::main::a_rule_a_checkout_proposed_decides_in_a_one_shot_run_only_once_it_was_granted`
`verified-by: bravebot_cli::main::a_tool_this_program_does_not_have_leaves_the_rest_of_the_file_in_force`
`verified-by: bravebot_cli::running::a_one_shot_run_writes_where_an_allow_rule_lets_it_and_nowhere_else`
`verified-by: bravebot_cli::running::a_one_shot_run_writes_in_an_added_directory_an_absolute_rule_names`
`verified-by: bravebot_cli::running::a_one_shot_run_applies_an_edit_an_allow_rule_covers_and_refuses_one_it_does_not`
`verified-by: bravebot_cli::running::a_one_shot_run_refuses_a_protected_write_an_allow_rule_covers`
`verified-by: bravebot_cli::running::a_one_shot_run_does_not_write_through_a_link_to_a_name_no_rule_allows`
`verified-by: bravebot_cli::running::a_one_shot_run_does_not_write_a_file_whose_other_name_no_rule_allows`
`verified-by: bravebot_cli::running::a_deny_rule_outranks_an_allow_rule_in_a_one_shot_run`
`verified-by: bravebot_cli::running::a_one_shot_run_runs_a_program_an_allow_rule_names_and_refuses_another`
`verified-by: bravebot_cli::running::a_one_shot_run_that_trusts_its_workspace_still_refuses_a_write_without_the_skip_flag`

<a id="CLI-2"></a>
### CLI-2: unprompted, stdin is read only when it is not a terminal

A terminal's stdin is left alone, so an interactive invocation does not sit waiting for input
nobody is sending. Piped bytes are read when there are any. A run given `--input-format lines` reads
stdin a line at a time until it closes, whatever stdin is (CLI-36).

A question this run asked is the exception, and it is not the case this clause is about: the bytes
are read because somebody was prompted for them a moment earlier, so they are input that is being
sent. The one such question is the plan in CLI-8, and it is asked only where stdin is a terminal, so
a pipe is never read for an answer.

`verified-by: bravebot_cli::main::a_terminal_stdin_is_not_read`
`verified-by: bravebot_cli::main::piped_bytes_are_read_when_stdin_is_not_a_terminal`

<a id="CLI-3"></a>
### CLI-3: piped input is untrusted and private, always

Nothing vouched for what a pipe carries: `gh pr diff` and `cat build-error.txt` both arrive the
same way and neither passed through the trust map. So it is quarantined and the planner is given a
reference, never the bytes. The lines of CLI-36 are labelled the same way, unless a person typed
`--trust-input-lines`.

**Why.** A pipe has no path, so there is nothing for the trust map to have an opinion about. The
pessimistic label is the only one that holds without knowing what fed it.

`verified-by: bravebot_core::policy::piped_input_is_labelled_untrusted_and_private`
`verified-by: bravebot_core::policy::piped_input_is_quarantined_when_presented`
`verified-by: bravebot_agent::turn::piped_input_is_never_shown_to_the_planner`
`verified-by: bravebot_agent::turn::piped_input_with_no_prompt_sends_no_empty_message`
`verified-by: bravebot_agent::turn::piped_input_with_a_real_prompt_still_sends_both_messages`

<a id="CLI-4"></a>
### CLI-4: input over the cap is refused, and says what to do instead

Rather than truncated, since a silently shortened input is one the planner would answer about
having seen part of.

`verified-by: bravebot_cli::main::input_over_the_cap_is_refused`
`verified-by: bravebot_cli::main::a_refused_pipe_says_what_to_do_instead`

<a id="CLI-5"></a>
### CLI-5: stdout carries the reply and nothing else

Progress, errors and the audit trail go to stderr, so a one-shot run is pipeable. `--trace` puts
the trail on stderr beside it: which gate checked what, the label every value carried, and what
was released. Each line is drawn with its control characters replaced, and so are the notices, the
plan and the model line written beside the reply ([TRACE-11](trace.md#TRACE-11)). A manifest run's
answer is the text of a slot released as it came, so it is drawn the same way when stdout is a
terminal, with its line breaks kept; written to a pipe or a file it is the exact bytes, and the
result object of `--json` escapes its own text and is not drawn. The one thing that
may take the reply's place on that stream is the result object in
CLI-12, and it is still the only thing on it. The events of CLI-24 are the second exception: a run
given `--json-stream` writes them ahead of that object, and nothing else is on the stream. A run
given `--input-format lines` writes a result object for each turn it runs, and the three events of
CLI-36 beside the others.

A one-shot run also says on stderr, before its task starts, each settings key nothing reads, each
key a settings file or the managed file wrote twice and a managed `retrieval` value that pins
nothing, once each. The sentences are the ones `doctor` uses: the key path or the value and the file,
with each control character drawn as its picture, and never what the key was set to. A run nobody
watches does not run `doctor`, so a misspelled key in a checkout's file would otherwise read as a
restriction in force.

**Why.** A progress line mixed into stdout would corrupt whatever the user piped the reply into.

`verified-by: bravebot_cli::main::stdout_carries_the_reply_and_nothing_else`
`verified-by: bravebot_cli::main::an_untraced_run_writes_no_trail`
`verified-by: bravebot_cli::main::a_manifest_answer_written_to_a_terminal_has_its_control_characters_drawn`
`verified-by: bravebot_cli::main::a_manifest_answer_written_to_a_terminal_keeps_its_line_breaks`
`verified-by: bravebot_cli::main::a_reply_not_written_to_a_terminal_keeps_its_exact_bytes`
`verified-by: bravebot_cli::running::a_manifest_answer_piped_onward_keeps_the_bytes_the_slot_held`
`verified-by: bravebot_cli::main::the_trail_renders_a_line_for_every_event`
`verified-by: bravebot_cli::finish::a_one_shot_run_says_what_its_managed_layer_dropped`
`verified-by: bravebot_cli::running::a_one_shot_run_names_the_keys_its_settings_dropped_on_stderr`

<a id="CLI-6"></a>
### CLI-6: a failure exits with a status that says which failure, and says an identifier

A configuration error, a refused argument, and a turn that could not run all fail rather than
exiting successfully with an explanation on stdout, and each of them has a status of its own:

| Status | Identifier | The run |
|---|---|---|
| 0 | | did what it was asked |
| 1 | `BB1001` | failed for a reason none of the others name |
| 2 | `BB1002` | refused an argument, so nothing ran |
| 3 | `BB1003` | cannot use the configuration, so nothing ran |
| 4 | `BB1004` | had an effect refused by a gate |
| 5 | `BB1005` | never reached the backend |
| 6 | `BB1006` | finished, and its reply is not what `--output-schema` (CLI-28) asked for |
| 7 | `BB1007` | worked towards the condition `--goal` (CLI-35) gave, and it did not hold |
| 8 | `BB1008` | reached a limit `--max-rounds`, `--max-tokens` or `--max-seconds` (CLI-38) gave it, and stopped before going past it, or answered at `--max-tokens` with its last request (CLI-38) |
| 9 | `BB1009` | was given an `--idempotency-key` (CLI-47) already used for another request, so nothing ran |

A status is never renumbered and never given a second meaning. A failure kind nothing here names
is 1, and one worth telling apart takes the next number.

The identifier is printed in front of the message on stderr, never instead of it, and is the same
whatever language the message is in.

**Why.** A caller cannot act on a run it cannot classify. "The endpoint was not there, try again",
"the configuration is wrong, fail the build" and "a gate refused the write, this needs a person"
are three different things to do about a failed run, and with one status for all of them a script
can do none of them. Which of these a failure is, is something the program knows at the moment it
exits, so the alternative to saying it is throwing it away.

Only the transport's own failures are a backend that was not there. A non-success status is the
service answering, and a caller that read a refused credential as a connection to try again would
retry it until it gave up.

The identifier exists because the message does not survive being passed on. A sentence in the
reader's own language is the right thing to print and the wrong thing to search for: pasted into a
bug report it reaches somebody who cannot grep it, and the status was never part of the text at
all. It is derived from the status rather than allocated separately, because two numbering schemes
over one set of failures is one of them going out of date.

`verified-by: bravebot_cli::running::a_configuration_error_exits_non_zero`
`verified-by: bravebot_cli::running::a_refused_argument_exits_non_zero`
`verified-by: bravebot_cli::running::a_turn_that_could_not_run_exits_non_zero`
`verified-by: bravebot_cli::running::each_kind_of_failure_has_a_status_of_its_own`
`verified-by: bravebot_cli::running::a_failure_says_a_stable_identifier_whatever_language_it_explains_itself_in`
`verified-by: bravebot_cli::running::doctor_ends_on_the_configuration_status_and_says_its_identifier`
`verified-by: bravebot_cli::running::doctor_ends_on_the_configuration_status_where_nothing_will_serve_a_turn`
`verified-by: bravebot_cli::doctor::a_report_that_found_a_configuration_error_ends_on_it`
`verified-by: bravebot_cli::exit::every_ending_has_a_status_of_its_own`
`verified-by: bravebot_cli::exit::a_failure_is_identified_and_a_success_is_not`
`verified-by: bravebot_cli::exit::a_failure_says_its_identifier_in_front_of_the_message`
`verified-by: bravebot_cli::exit::a_manifest_run_is_classified_by_what_stopped_it`
`verified-by: bravebot_cli::running::a_reply_off_the_output_schema_ends_on_its_own_status`
`verified-by: bravebot_cli::running::a_goal_never_met_stops_after_ten_rounds_on_its_own_status`
`verified-by: bravebot_cli::running::a_run_asking_for_a_round_past_max_rounds_ends_on_status_eight`
`verified-by: bravebot_cli::exit::a_run_stopped_at_its_limit_is_told_apart_from_a_failure`
`verified-by: bravebot_agent::backend::a_request_that_never_left_is_told_apart_from_one_that_was_answered`
`verified-by: bravebot_cli::main::a_turn_something_was_refused_in_does_not_succeed`
`verified-by: bravebot_cli::main::what_nobody_could_be_asked_is_kept_and_what_was_answered_is_not`
`verified-by: bravebot_cli::running::a_write_nobody_could_approve_exits_on_the_refused_status_and_says_so`
`verified-by: bravebot_cli::running::a_manifest_plan_nobody_could_approve_exits_on_the_refused_status`
`verified-by: bravebot_cli::main::a_write_and_a_fetch_nobody_could_be_asked_about_count_for_the_status_and_are_listed_once`
`verified-by: bravebot_cli::main::an_mcp_call_nobody_could_be_asked_about_counts_for_the_status_and_is_listed_once`

<a id="CLI-7"></a>
### CLI-7: `doctor` reports configuration and confinement without changing anything

It prints every backend this build can reach and what identifies it, which names the settings set,
which settings files are in force and which of them won a name more than one set, which names a
machine-level file pinned and where that file is, how to configure a service where nothing
configured will serve a turn, the model in force
and whether it was chosen or defaulted, and where that model is written for a service bravebot
recognises that has no `provider` block of its id ([BACKEND-3](backends.md#BACKEND-3)), a line
saying that no provider block named that id is configured, with the report ending on the
configuration failure status, where the state directory is or that there is none, what a
TLS handshake is validated against and what a request is routed through, the
confinement available on this platform, whether the network is closed for confined programs and
which layer closed it ([SANDBOX-20](sandboxing.md#SANDBOX-20)), the sandbox mode in force and the file
or flag that chose it ([SANDBOX-22](sandboxing.md#SANDBOX-22)), each entry of the four filesystem lists
with the file or flag that wrote it and each that is not in force with why
([SANDBOX-25](sandboxing.md#SANDBOX-25)), and the premium host with whether a premium key is stored,
never its value ([PREM-14](premium-credentials.md#PREM-14)). A premium key file that cannot be read is
named on a `premium key` line with its path, and the report ends on the failure status
([PREM-16](premium-credentials.md#PREM-16)). A Bedrock region that was refused for what it holds,
which leaves no AWS account to report, is named with the value as written and where it was written
([BACKEND-33](backends.md#BACKEND-33)). Each AWS account gets its profile and a line saying whether
the AWS CLI gives it a credential a request can be signed with. Where it does not, the line says
why: a session that is signed out names `bravebot auth login bedrock`, and a profile the CLI does
not have, a CLI that is not installed and an answer that is not a credential are each said as such,
naming no sign-in. That line does not change the
exit status. Where the report names a Bravebot command that signs in, or one that forgets a
sign-in, it is `bravebot auth login` or `bravebot auth logout` ([CLI-18](#CLI-18)). The signing key
is named as never transmitted, and a value from a settings file is never printed: where a credential
decides whether a backend works, what is reported is that one was found. A configuration error makes
it fail rather than pass with a warning. Text it names from a settings file, such as a rule, a key
or an environment name, is drawn with its control characters replaced ([LAYER-3](layering.md#LAYER-3)),
because the project and local files belong to whoever made the checkout. So are the paths it prints
for those files, the managed file, the state directory, the key files and the client certificate and
key, wherever the path came from: the report does not decide by origin which path to draw.

The state directory is reported with the variable that named it. A `BRAVEBOT_HOME` that is set to
something that is not an absolute path names no directory and is passed over; the report says so, naming
the variable and not its value, which may carry a credential, and says nothing for one that is empty or
unset. On a platform where the files under it cannot be restricted to one account the report says
which of them carry the permissions of the profile directory instead. Where there is no state directory, the report says which variables were
looked at, points the remedy at those same variables, names what is not kept without one, and says
that a checkout's own settings, skills and instructions are read regardless. It is reported rather than failed on, and sits outside the
configuration section, which a configuration error stops early.
Beside it, the report names the directory the diagnostic log is kept in ([diagnostic-log.md](diagnostic-log.md)).

In a Bravebot source checkout (including its subdirectories), it also reports whether root
`AGENTS.md` resolves to `agents/AGENTS.md` and whether `direnv` is executable on PATH. These
are development advice and do not change the exit status. Ordinary workspaces show neither
check. Discovery stops at the nearest Git checkout boundary. The source checkout is recognised
by its root and CLI Cargo manifests, `agents/setup.py`, `agents/AGENTS.md`, and
`docs/development/agent-configuration.md`. Missing, broken, or wrongly targeted links recommend
`python3 agents/setup.py link` at the checkout root. Real files and directories are conflicts to
resolve first; on Windows a matching copy is healthy and a stale copy recommends setup again. No
path is changed. Missing direnv points to https://direnv.net/ and `brew install direnv`; shell
hooks and `.envrc` approval are outside this check.

`bravebot doctor --sandbox-check` runs the everyday workflows under the sandbox default instead of
reporting configuration ([SANDBOX-21](sandboxing.md#SANDBOX-21)). It takes no other argument, and
`--agent` and `--system-prompt` are refused with it as with `doctor`. It ends on the failed status
when a workflow failed, and on success when each worked or was skipped for a program that is not
installed. It also checks that `gh` can read the login it holds in the real home, when it holds one.

`bravebot doctor --push-identity [<host>/<owner>]` reports which GitHub account each of the person's
ssh keys pushes as ([SANDBOX-16](sandboxing.md#SANDBOX-16)). It takes at most one argument, and one
that is not `<host>/<owner>` is refused with the status an argument error has.

`verified-by: bravebot_cli::running::doctor_passes_over_a_relative_value_and_says_home_named_the_state_directory`
`verified-by: bravebot_cli::doctor::doctor_development_checks_only_apply_to_the_source_tree`
`verified-by: bravebot_cli::doctor::doctor_reports_agent_discovery_conflicts_without_changing_them`
`verified-by: bravebot_cli::doctor::doctor_accepts_current_windows_copies_and_reports_stale_ones`
`verified-by: bravebot_cli::doctor::doctor_checks_resolved_agent_link_targets`
`verified-by: bravebot_cli::doctor::doctor_finds_direnv_only_when_path_contains_an_executable`
`verified-by: bravebot_cli::running::doctor_draws_the_control_characters_of_a_checkouts_settings_as_pictures`
`verified-by: bravebot_cli::running::doctor_names_a_refused_bedrock_region_and_the_env_block_that_wrote_it`
`verified-by: bravebot_cli::running::doctor_names_a_refused_bedrock_region_and_the_provider_entry_that_wrote_it`
`verified-by: bravebot_cli::doctor::a_refused_region_and_its_file_are_reported_with_control_characters_drawn_as_pictures`
`verified-by: bravebot_cli::running::doctor_draws_the_path_of_a_checkouts_settings_file_as_pictures`
`verified-by: bravebot_cli::running::doctor_draws_the_state_directory_and_key_files_the_environment_names_as_pictures`

**Why.** It exists to answer "what will this actually use", so reporting a default when a choice
is in force would explain the wrong thing, and naming one backend where two are reachable would
explain only the half somebody happened to ask about. Naming the files is the same argument: settings
resolve across three of them, so a value somebody did not expect has three places it could have come
from and the path is the whole of what narrows it to one. Values are withheld because a settings file
holds credentials on some machines, and a diagnostic that prints one is a diagnostic people paste
into issues. Whether one was found still has to be said, because a backend nothing can authenticate
is the case this is most often run to explain.

An AWS account is the case where the profile line says nothing about that, since the credential is
the AWS CLI's and a session that has expired looks the same as one that works. The question is put
to the AWS CLI as a turn puts it before signing, so the answer is the one a session would get, and
only the answer is printed because what the CLI exports is a live credential. Asking can make the
AWS CLI renew its own cached session or prompt for an MFA code, as it does before a turn; nothing of
Bravebot's changes. A long-lived access key that AWS has revoked still reads as signed in, because
only a request to AWS would tell. It costs most of a second per account. The reasons a session is
not good are told apart because signing in fixes only an expired one: named beside a missing CLI or
profile, it sends somebody to a sign-in that fails the same way. None of them fails the report. A
signed-out session signs in on its first turn, and the others are the AWS CLI's to fix, which the
line says.

The commands the report names are `auth`'s because it is the one command that lists every way to
sign in. The older commands still work.

A pinned name is named for a stronger version of the same reason. A value a person cannot change
from anywhere they can write has to be explained somewhere, or the report shows a host they did not
choose beside a variable of theirs that is doing nothing, and nothing on the machine says why. The
file is named beside the names because the remedy belongs to whoever can write it rather than to the
reader. A file that is there is named even where nothing in it was pinned, whether because it holds
no pinnable name or because nothing could read it, since either is otherwise indistinguishable from
a file this program never found. It is named on a configuration error too, that being the one case
where nothing the reader can write will fix what the report is complaining about.

The state directory is the same argument one step further out. What outlives a session is kept in it,
and [STATE-2](state-directory.md#STATE-2) makes a profile directory nothing names a state this program
supports rather than an error, so every subsystem treats the absence as absence and none of them says
a word about it. A report that left it unsaid would describe a machine which works once and forgets as
a healthy one: the `settings` line above says at most that no file was found, which reads as a file
nobody has written rather than a directory there is nowhere to put.

Which variable answered is worth a few words for the same reason the settings files are named: more
than one can state a profile directory, and somebody moving the directory has to change the one in
force rather than the one they assume. Where none answered, naming every variable that was looked at
is what makes the remedy actionable, since which variables a platform states a profile directory in is
not something the reader is expected to know.

Whether the files under it are restricted to one account is a fact about the platform rather than
about this machine's configuration, and it is still owed. On Unix every file is created with a mode no
other account can read, and where there is no mode to ask for the same files carry what the profile
directory grants them; the prompt history is every path, branch name and pasted fragment somebody has
typed, and a profile on a shared or synced volume is where the difference lands. Nothing else in the
report distinguishes the two, so somebody about to type a token into a prompt has no other way to
learn which they have.

Both halves are named because the absence is partial, and which half is which cannot be worked out
from the report otherwise. A checkout's own settings, skills and `AGENTS.md` are read with no home at
all; the same files of the user's own, the session records behind `--resume`, the prompt history and
the recorded model and theme are not. A report naming only the loss would have somebody looking for
why the file in front of them is ignored when it is in force.

Failing on it is the wrong answer to the same fact: a container or a daemon with no profile directory
runs as designed and wants none of what it is not getting, so what is owed there is a sentence rather
than an error. The section sits outside the configuration one because a configuration error stops that
section before it prints anything, and where state is kept is a fact about the machine either way.

The network is reported for the reason the state directory is, one step further out again. The
certificate authorities a handshake is put to and the proxy a request crosses are stated outside this
program ([NET-7](network-egress.md#NET-7), [NET-8](network-egress.md#NET-8)) and appear in no other
line, and between them they account for the connection failure that has nothing to say for itself:
an authority the machine trusts and this build does not, or a route out nobody reading the rest of
the report would know was in use. Where nothing names either, the variables that would are named,
because which variables a machine states them in is not something the reader is expected to know.
The proxy is named without the credential it carries, and the hosts it is not used for are named
beside it, since those decide whether it applies to the host that is failing.

Four of the things it can say are configuration errors rather than findings, and make the command
fail: a named path that yielded no certificate, a set of roots that leaves nothing trusted, a
proxy named in a protocol this build cannot connect through, and a configuration naming nothing
that will serve a turn. Each is a statement about the machine that the program is not honouring,
which is the case a report passing with a warning would leave somebody to discover at the next
request.

The last of the four is where the report and the session have to agree. A configuration naming only
no model service is one a session refuses to open on ([BACKEND-39](backends.md#BACKEND-39)), and
the five ways to configure one are what the report says, in the same words. A report calling that machine
healthy would be read before anything else by the one person certain to run this command, which is
whoever was just refused.

The development section asks the same question one step in rather than one step out: not what this
machine will use, but whether this checkout is set up to be worked on. The links `agents/setup.py`
writes are gitignored, so a fresh clone and every new worktree start without them and nothing else
says so, which leaves an agent reading no instructions from the repository and a checkout that read
none looking exactly like one that did. `direnv` is where the build gets its configuration, and
without it a build fails naming a variable rather than the tool that would have set it. Neither is
guessable from the symptom and both are one command from fixed, which is what earns them a line.

Reported rather than failed on, because a checkout missing either still runs: a non-zero status
would call a machine holding everything the program needs a broken one. Shown only in a source
checkout for that argument from the other side, since a released binary needs neither, and a remedy
naming a script the reader does not have is noise in the one report people paste into issues.
Discovery stops at the nearest checkout boundary because a workspace of somebody's own can sit below
this one, and a report walking past its root would answer about a checkout they are not working in.

Nothing is repaired for the reason nothing else here is: somebody runs this to learn what is wrong,
and a report that fixes what it finds leaves them unable to tell what was already true. The link is
read for what it resolves to rather than for whether it exists, because a link to the wrong file is
the case a directory listing calls healthy, and it is the one the reader cannot otherwise catch.

`verified-by: bravebot_cli::doctor::a_gateway_credential_is_reported_as_found_and_never_printed`
`verified-by: bravebot_cli::doctor::a_gateway_with_no_credential_is_reported_as_having_none`
`verified-by: bravebot_cli::running::doctor_says_whether_each_aws_account_is_signed_in_and_never_the_credential`
`verified-by: bravebot_cli::running::doctor_names_no_sign_in_for_a_missing_aws_cli_or_an_unknown_profile`
`verified-by: bravebot_cli::running::doctor_ends_on_the_configuration_status_where_nothing_will_serve_a_turn`
`verified-by: bravebot_cli::running::a_model_for_a_service_with_no_block_is_refused_by_a_run_and_reported_by_doctor`
`verified-by: bravebot_cli::doctor::doctor_names_the_state_directory_it_resolved`
`verified-by: bravebot_cli::doctor::doctor_says_when_the_files_are_left_unrestricted`
`verified-by: bravebot_cli::doctor::a_missing_state_directory_is_reported_with_what_it_costs`
`verified-by: bravebot_cli::doctor::a_missing_state_directory_names_every_variable_it_looked_at`
`verified-by: bravebot_cli::doctor::the_network_section_names_the_roots_in_force_and_the_proxy`
`verified-by: bravebot_cli::doctor::the_network_section_points_at_the_variables_when_nothing_names_a_root_or_a_proxy`
`verified-by: bravebot_cli::doctor::a_trust_root_that_cannot_be_read_is_reported_as_the_reason_connections_will_fail`
`verified-by: bravebot_cli::doctor::doctor_names_what_the_managed_layer_pinned_and_the_file_it_came_from`
`verified-by: bravebot_cli::doctor::doctor_says_nothing_about_a_managed_layer_that_is_not_there`
`verified-by: bravebot_cli::doctor::doctor_names_a_managed_file_that_pinned_nothing`
`verified-by: bravebot_cli::doctor::doctor_names_the_sandbox_mode_and_where_it_came_from`
`verified-by: bravebot_cli::doctor::doctor_names_a_sandbox_flag_as_the_choice_in_force`
`verified-by: bravebot_cli::doctor::doctor_reports_a_sandbox_flag_the_managed_file_refuses`
`verified-by: bravebot_cli::running::doctor_names_a_sandbox_flag_as_the_choice_in_force`
`verified-by: bravebot_cli::doctor::doctor_reports_a_gateway_endpoint_without_the_userinfo_in_its_base_url`
`verified-by: bravebot_cli::doctor::doctor_reports_the_backend_endpoints_without_userinfo`

<a id="CLI-8"></a>
### CLI-8: `--mode` chooses how a one-shot is run; the default is the turn loop

`turn` observes and decides step by step, which is what an unqualified `bravebot "task"` has always
been. `manifest` plans the whole run first, then executes it. An unknown name is refused rather than
guessed. Both modes carry an empty trust map, and every prompt a step raises is refused unless the
flag in CLI-1 says otherwise: those are due partway through a run, over a path or a program nobody
undertook to watch for, and typing a command is no undertaking to still be there. A call or `apply`
step the plan's approval covers puts no prompt at its step ([manifest.md](manifest.md#MANIFEST-15),
[manifest.md](manifest.md#MANIFEST-17)), so it runs on that answer. An `apply` step that would put
its list is refused with the plan, before anything runs, since a one-shot cannot put one
([manifest.md](manifest.md#MANIFEST-16)).

A plan is the one question a one-shot answers, because it is asked at a moment the others are not:
once, before the first step, while nothing has been printed but this run's own progress. It is put
where both stdin and stderr are a terminal, which is where whoever typed the command is still
whoever is reading the output. Either end piped or redirected is nobody: a plan written into a file
is a plan nobody read, so it is refused as everything else is, and a scripted `manifest` run stops
before its first step unless the flag was given ([manifest.md](manifest.md#MANIFEST-10)).

The steps are the plan the run narrates a moment earlier, a line each from the renderer the question
was built from, so they are on screen while the question is answered and it does not print them
again. What the question adds is the task in the person's own words, how many steps they are
answering for, and what a yes does not cover.

This is a different axis from the mode in [permission-modes.md](permission-modes.md), and the two
compose. `--mode` decides when control flow is settled; the other decides who answers a prompt.

A failed plan is printed on stderr even without `--trace`, because otherwise a one-line complaint
is all that remains of a document nobody can see. The plan never shares stdout with the reply.

`verified-by: bravebot_cli::main::the_default_mode_is_the_turn_loop`
`verified-by: bravebot_cli::main::a_leading_mode_flag_is_a_task_not_an_unknown_option`
`verified-by: bravebot_cli::main::an_unknown_mode_is_refused_rather_than_guessed`
`verified-by: bravebot_cli::main::a_failed_plan_is_printed_beside_the_reply`
`verified-by: bravebot_agent::manifest::a_plan_nobody_approved_runs_nothing`
`verified-by: bravebot_cli::main::a_plan_is_answered_by_whoever_typed_the_command`
`verified-by: bravebot_cli::main::the_question_does_not_reprint_the_narrated_plan`
`verified-by: bravebot_cli::main::a_plan_is_refused_where_nobody_can_be_asked`
`verified-by: bravebot_cli::main::a_plan_is_put_only_where_stdin_and_stderr_are_both_a_terminal`
`verified-by: bravebot_cli::main::anything_but_yes_declines_a_plan`
`verified-by: bravebot_cli::main::a_one_shot_answers_the_plan_and_nothing_else`
`verified-by: bravebot_cli::one_shot::a_one_shot_cannot_put_an_apply_steps_list`
`verified-by: bravebot_agent::manifest_server_calls::a_client_that_cannot_put_the_list_refuses_its_step_before_anybody_is_asked`
`verified-by: bravebot_agent::manifest_server_calls::a_step_whose_tools_are_all_marked_runs_on_the_plans_approval`

<a id="CLI-9"></a>
### CLI-9: a one-shot run names its own model, or asks for the one a session would

`--model <name>` names the model for one run and outranks everything else. Where no flag names
one, the model is the one a session opening in the same directory would ask for, in the order
[BACKEND-11](backends.md#BACKEND-11) gives: a `model` key in the file
`--settings` named (a checkout's own settings files cannot name a model, [BACKEND-33](backends.md#BACKEND-33)), then the choice `/model` recorded, then the key in the person's own settings,
then an exported `BRAVEBOT_DEFAULT_MODEL`, then the default the build was made with. A name is
resolved against the configuration wherever it was written: `opus`, `sonnet` and `haiku` name the
tier's own model and the older spelling of the routing entry names the current one, so the flag and
the settings key it outranks accept the same spellings. A `--model` with no name after it, or a
blank one, is refused rather than read as no choice.

**Why.** A script that cannot name a model has only one route to a particular one, which is for
somebody to open the interface and pick it, and in a pipeline that is not a route at all. The flag
is that route, and it ranks above every other because it names a model for one invocation and
nothing else: two scripts in the same checkout can ask for different models, which nothing a file
records can do.

Below the flag, a run resolves a model the way a session does, so the two surfaces reach the same
models by the same names and a script needs no interactive step to use the one somebody already
chose. Where the checkout it runs in names a model, that is the one it gets, as a session opened
there would: a pick is one per person and says nothing about which checkout it was made for, and a
script wanting a model other than the checkout's has the flag.

Resolving against the configuration rather than at parse, because a tier word names a model only
the configuration knows: the AWS account's own model for that tier where it named one, and Brave's
name for it otherwise. A flag that sent such a word as written would refuse a spelling the file it
overrides takes, and be answered by whatever the service substitutes for a name it has never heard
of.

A blank name is refused because a script that computed an empty variable asked for a model.
Reading the blank as no choice would answer it with whatever was recorded or configured and say
nothing about having done so, which is the substitution the flag exists to make impossible.

`verified-by: bravebot_cli::main::a_model_flag_names_the_model_a_run_asks_for`
`verified-by: bravebot_cli::main::a_run_that_named_no_model_names_nothing`
`verified-by: bravebot_cli::running::a_run_asks_for_the_recorded_model_ignoring_a_checkouts`
`verified-by: bravebot_cli::running::a_run_asks_for_the_settings_model_over_an_exported_default`
`verified-by: bravebot_cli::main::the_command_line_outranks_the_record_a_session_would_read`
`verified-by: bravebot_cli::main::a_run_that_named_no_model_reads_the_record_a_session_would`
`verified-by: bravebot_cli::main::a_run_with_nothing_to_go_on_leaves_the_configured_model_in_force`
`verified-by: bravebot_cli::main::a_model_name_is_carried_as_it_was_typed`
`verified-by: bravebot_cli::main::a_tier_word_on_the_command_line_names_the_model_the_settings_key_would`
`verified-by: bravebot_config::lib::a_name_from_anywhere_resolves_as_the_settings_key_does`
`verified-by: bravebot_cli::main::a_model_flag_with_no_name_is_refused`
`verified-by: bravebot_cli::main::a_blank_model_is_refused_rather_than_read_as_no_choice`

<a id="CLI-10"></a>
### CLI-10: a substituted model is reported, and one the command line named fails the run

Where the endpoint answers with a model other than the one in force, both names are said on
stderr. Where the model in force is the one `--model` named, the run also exits non-zero. The reply
still goes to stdout, and stdout carries nothing else. The default is a model like any other, so a
different one answering it is reported. One case is neither reported nor failed: a backend that does
not report the name it was asked for.

**Why.** A model a run cannot be served is substituted rather than refused. A request for one that
needs the premium key, sent without it, is answered by a weaker model with an ordinary reply and
nothing to distinguish it, so the name the server reports is the only trace there is. Reporting it
is about the model in force rather than the flag alone, because every route to a model is somebody naming
one they expect to be answered by: the settings file's key is what a repository commits beside its
scripts, and a remembered choice is what a person picked and is being shown.

Failing the run is narrower, and the flag is what draws the line. A script that named no model
takes whatever was recorded or configured, so failing there would have it exit non-zero over a
choice made in a terminal it has nothing to do with, and a run that named one asked for something
and did not get it. The status is the part of a finished run a script is certain to read, which is
what makes it the thing that has to carry that, and the flag is what a script that cannot tolerate
a substitution has.

The exclusion is the case where a different name is not a substitution: a backend asked by an
opaque handle answers with a name that never matched what went in, so comparing them would fail
every run made against one.

`verified-by: bravebot_cli::main::a_model_asked_for_and_not_served_is_reported`
`verified-by: bravebot_cli::main::a_model_that_answered_as_asked_is_no_complaint`
`verified-by: bravebot_cli::main::a_backend_that_does_not_report_what_it_was_asked_is_not_compared`
`verified-by: bravebot_cli::main::a_substituted_model_is_reported_beside_the_reply_never_in_it`
`verified-by: bravebot_cli::main::a_run_answered_by_a_model_other_than_the_one_it_named_does_not_succeed`
`verified-by: bravebot_cli::main::a_substitution_the_command_line_did_not_ask_for_is_reported_and_not_failed`
`verified-by: bravebot_cli::model::the_default_answered_by_a_different_model_is_reported`
`verified-by: bravebot_cli::running::a_run_with_no_model_choice_answered_by_another_model_says_so_and_succeeds`

<a id="CLI-11"></a>
### CLI-11: `--add-dir` makes a directory reachable, and trusted where the run trusts its working directory

`--add-dir <path>` opens a directory outside the working one for the length of the run, and may be
given more than once. The path may be relative, resolved against the working directory the same
way `/add-dir` resolves one ([TRUST-9](trust-map.md#TRUST-9)): its leading `.` and `..` are taken
out against the working directory's own canonical path and the remaining components are appended
in order, so `--add-dir ../notes` opens the directory beside the working one. A `~` is not; it is
left to the shell, which ordinarily expands it before this ever sees the path, and an unexpanded
one is read as an ordinary directory component rather than as the home directory, since a second
reading of it here is a second place for it to resolve apart from the shell's own. A path that is
not absolute once resolved, does not exist, is not a directory, or is already inside the working
one is refused by name and the run stops before the turn. So is a path that is a network path
(`\\host\share`, `//host/share`, `\\?\UNC\host\share`, a `\\.\` device path), which is refused
from its text before the file system is asked about it, since on Windows that call connects to the
host ([TRUST-18](trust-map.md#TRUST-18)). The same text check comes before the count of the
written roots that runs at startup, ahead of the settings load, so no call on the name is made
before the refusal. This machine's own share, `\\localhost\C$\work`, is resolved as the drive path
it names, and the count takes the same decision (one function, `is_refused_as_a_typed_network_path`),
so it is counted as the name is opened. On Windows it is counted under the drive path it names, the
root it is recorded under; on any other host `//localhost/C$/work` is an absolute native path and
`\\localhost\C$\work` a relative filename, so the name is counted as it is and the count names the
directory that is opened.

Where the map the run starts with trusts its working directory, through `--trust-workspace`
([TRUST-26](trust-map.md#TRUST-26)), a kept answer ([TRUST-23](trust-map.md#TRUST-23)) or the
session it carries on ([CLI-25](#CLI-25)), each directory this opens is trusted too, by the rule
`/add-dir` records in a session ([TRUST-9](trust-map.md#TRUST-9)): a rule under the canonical path
the directory was opened at, which covers the directory and what is beneath it and nothing beside or
above it. A file read there reaches the planner as a file of the project does, and a link inside the
directory that leads out of it is refused as in any added directory
([TRUST-10](trust-map.md#TRUST-10)). Nothing is written under `~/.bravebot/trusted`. The session
record keeps the rule with the rest of the map, as it keeps the working directory's, and a run that
carries the session on reaches the directory only where its own command line opens it again
([TRUST-10](trust-map.md#TRUST-10)). Where the map does not trust the working directory, nothing
vouches for an added directory either, and a file read there is quarantined. A directory a settings
file declares as a reference is opened the same way and is trusted by nothing
([REFER-3](references.md#REFER-3)): only a directory the command line named is trusted with the
working directory.

The trust approves no effect. A write there is refused as any other write in an unattended run is,
and the flag in CLI-1 lifts that exactly as it does elsewhere, `--approve-input-lines` included. A
line that starts in an added directory is not run unasked because of it, since the person's trust
lets a confined line through only where the line starts in the root the yes was given for
([RUN-5](tools/run.md#RUN-5)). Where that clause reads the words of a line, a word naming a file in
a trusted added directory counts as trusted, as it does after `/add-dir` in a session.

**Why.** A headless task pointed at one checkout often needs to read another, and an absolute path
outside the working directory is otherwise refused whatever else is true, so without this the task
cannot be done at all. A file the run reaches and does not trust is read only through a processor
or a file named with `--file`, one file at a time, which a task reading another checkout cannot work
with.

The interactive command of the same name trusts its directory because a person typed it in a session
whose map already holds their answer about the directory they work in. A run whose map trusts its
working directory holds that answer too, typed as a flag or kept, and the directories named on the
same command line are the person's own choice of what the run is to read beside it. A run whose map
trusts nothing holds no such answer, and a rule trusting a directory named on its command line would
leave that directory more trusted than the tree the run works in, so the run trusts neither. A
reference is left out because a settings file names it for every run that reads the file, which is
not a choice made for this run.

Stopping rather than carrying on, because the two audiences differ: a session says the path was not
opened and leaves the person to retype it, and a script that carried on would fail somewhere further
in, over a file it was told it could open.

`verified-by: bravebot_cli::main::a_directory_flag_names_a_directory_the_run_may_reach`
`verified-by: bravebot_cli::main::the_directory_flag_is_repeatable`
`verified-by: bravebot_cli::main::a_directory_flag_with_no_path_is_refused`
`verified-by: bravebot_cli::main::a_directory_the_command_line_named_is_reachable`
`verified-by: bravebot_cli::main::a_relative_directory_the_command_line_named_is_resolved_against_the_working_directory`
`verified-by: bravebot_cli::main::a_directory_that_cannot_be_opened_stops_the_run`
`verified-by: bravebot_cli::main::a_network_path_named_by_add_dir_stops_the_run_before_it_is_resolved`
`verified-by: bravebot_cli::workspace::a_network_path_named_by_add_dir_is_not_resolved_by_the_startup_count`
`verified-by: bravebot_cli::workspace::the_startup_count_looks_at_this_machines_own_share_and_not_another_host`
`verified-by: bravebot_cli::workspace::an_own_share_name_is_counted_as_the_drive_path_it_names`
`verified-by: bravebot_cli::main::a_trusted_run_trusts_the_directories_the_command_line_opened_and_nothing_beside_them`
`verified-by: bravebot_cli::main::an_untrusted_run_trusts_no_directory_the_command_line_opened`
`verified-by: bravebot_cli::main::a_run_trusting_a_kept_answer_trusts_the_directories_the_command_line_opened`
`verified-by: bravebot_cli::running::a_run_given_the_workspace_flag_reads_a_file_in_an_added_directory_as_trusted`
`verified-by: bravebot_cli::running::a_run_without_the_workspace_flag_reads_a_file_in_an_added_directory_quarantined`
`verified-by: bravebot_cli::running::a_continued_run_given_the_workspace_flag_reads_a_file_in_an_added_directory_as_trusted`
`verified-by: bravebot_cli::running::a_reference_a_settings_file_declares_is_read_quarantined_beside_a_trusted_added_directory`
`verified-by: bravebot_cli::running::a_link_out_of_a_trusted_added_directory_does_not_reach_the_planner`
`verified-by: bravebot_core::trust::an_empty_store_trusts_nothing`
`verified-by: bravebot_agent::workspace::an_absolute_directory_name_is_not_joined_onto_a_root`
`verified-by: bravebot_agent::workspace::a_relative_directory_name_is_cleaned_of_its_leading_dots_and_of_nothing_after_a_name`
`verified-by: bravebot_agent::workspace::a_relative_directory_name_is_refused_against_a_root_whose_name_is_not_text`

<a id="CLI-12"></a>
### CLI-12: `--json` puts one result object on stdout, in the reply's place

A run given the flag writes one object, on one line, whether it finished, failed before the turn
began, or was refused something along the way. It holds how the run ended, the status and
identifier of CLI-6, the message where there is one, the reply, the model that answered, the
definition the turn was addressed to where there was one (CLI-17), the session it wrote down where
it wrote one (CLI-25), how many rounds it took, what it
cost in tokens, every tool it called with what it acted on and whether that call was refused, how many delegates the run started at every level, and every refusal with the principle it upholds. A tool is named as the driver
matched it rather than by the word a person is shown. What a call acted on is the name it was given
rather than a resolved path, since the driver carries that argument without reading it. A refusal
is listed once: a write, a run, a fetch or a call to a server's tool nobody could approve is the
entry the policy recorded under `approval` ([TRACE-1](trace.md#TRACE-1)), and the confirmer's own
record of it is kept for the status of CLI-6 and is not listed again.

A failed run retains measured cumulative token usage from completed work. The latest report
replaces earlier reports; a successful outcome is charged once. A goal run (CLI-35) adds the rounds
before the latest, and the judge's checks, to the latest round's figure. Required numeric token fields
remain zero when no measurement exists. Failure reports do not invent a model, reply or round
count, except that a run stopped at a limit (CLI-38) reports the rounds it made, which it counted. A
run that answered at a limit (CLI-38) has `reason` `limit` and a status of 8 with its `reply`, `model`,
`session`, `steps`, tokens and calls filled in as for a finished run.

The object takes the reply's place on stdout and nothing else goes there. Progress, the message and
the trail stay on stderr, exactly as they are without the flag.

Where the run failed because the service would not accept the credentials (a 401 or a 403), the
message, and the line on stderr after the identifier, is the sentence the terminal shows for that
failure ([BACKEND-37](backends.md#BACKEND-37)): that the credentials were not accepted, the status,
and the commands that show the sign-in or key in use and the endpoint, or the commands that replace
the premium key or send requests to the free endpoint where the request carried it. Where the run
failed because AWS would not resolve the sign-in, which happens before a request is sent and has no
status, the message is the terminal's sentence for that failure too: that the credentials were not
accepted, and the commands that sign in to the AWS account again and show the sign-in in use. It
holds no address and none of the service's or the AWS CLI's words.

Where the run failed because a gateway the settings configure answered the request with a 404, the
message and the line on stderr are the sentence the terminal shows for that failure
([BACKEND-37](backends.md#BACKEND-37)): that the gateway has no endpoint available for the model and
account, the status, and that the model id may be wrong or the account's data-policy or privacy
settings may exclude the model. It holds no address and none of the service's words.

Where the run failed because the account behind the key has no credit or has reached a spending
limit (a 402, or a billing refusal the service reported), the message and the line on stderr are the
sentence the terminal shows for that failure ([BACKEND-37](backends.md#BACKEND-37)): that the account
has no credit or has reached a spending limit, the status, and the step of adding credit or raising
the limit on the billing or credit page of the account at the provider, with `bravebot auth status`.
It holds no address and none of the service's words.

It carries a schema number. Within one number a field may be added, and never removed, renamed or
given a different meaning, so a caller reading the fields it knows keeps working. `structured`
(CLI-28) is such a field: the reply as a JSON value when the run was given `--output-schema`, and
`null` otherwise.

`dependency_progress` is another: an array of the dependency records of
[DELEGATE-73](delegation.md#DELEGATE-73), in the order the driver wrote them, each holding
`dependent`, `dependency`, `status`, `attempt` and `source`. A run with no such record gives an
empty array.

`delegates` is another: the number of delegates the run started, its delegates' own delegates
included, as the driver counted them when it started each one. One `spawn_agent` call can start
several with `each`, so the number of `spawn_agent` entries in the calls is not this count. A run
that started none says `0`.

`silent` is another: a driver-computed boolean that is `true` only when a `--quiet` scheduled firing
ended cleanly with a trusted answer whose trimmed text is `[SILENT]`, decided inside the driver
through `Policy::read_trusted_content` while the policy is open ([SCHEDULE-9](schedule.md#SCHEDULE-9)).
It is `false` on non-quiet runs (which never invoke that gate), when no answer was produced, when
the answer is untrusted, when the text differs from `[SILENT]`, or when the run did not end cleanly.

**Why.** The prose reply is written for a person, and a program can recover almost nothing from it:
which files changed, what the turn cost, which tools ran and why an effect was refused are either
absent or recoverable only by reading English that changes with the reader's language. Distinct
statuses say which kind of failure a run had; this says what happened in it, which is the other
half of being able to act on a result.

A separate flag rather than a replacement, because the prose contract in CLI-5 is right for the
person who typed the command, and a surface that served both would serve neither.

Written on every run rather than only on the ones that got as far as a turn, and a run that stopped
part way through still says what it had done by then. A caller that had to tell an empty stdout from
a result would be back to deciding from the shape of the output, which is the thing this removes,
and a run reporting nothing about calls it had already made would be worse than saying nothing at
all.

The schema number is what makes the object an interface rather than a rendering. A consumer in a CI
job is code somebody else wrote against fields this program chose, and without a stated rule about
what may change, every field is either frozen by accident or broken without warning.

`verified-by: bravebot_cli::running::failed_json_retains_planner_and_vetting_usage`
`verified-by: bravebot_cli::running::json_usage_controls_do_not_double_charge_or_guess`
`verified-by: bravebot_cli::running::a_run_asked_for_a_result_object_puts_one_on_stdout`
`verified-by: bravebot_cli::running::a_refused_command_line_asking_for_a_result_object_gets_one_instead_of_the_usage`
`verified-by: bravebot_cli::json::a_finished_run_says_what_it_did_in_fields_a_program_can_read`
`verified-by: bravebot_cli::json::a_failure_before_the_turn_is_still_a_result_object`
`verified-by: bravebot_cli::json::a_refusal_names_the_principle_it_upholds`
`verified-by: bravebot_cli::json::content_cannot_break_out_of_the_object_it_is_written_in`
`verified-by: bravebot_cli::json::a_run_says_how_many_delegates_it_started_apart_from_its_calls`
`verified-by: bravebot_cli::json::silent_is_written_as_a_boolean_field`
`verified-by: bravebot_cli::json::a_settled_dependency_is_streamed_and_listed_in_the_result_object`
`verified-by: bravebot_cli::running::a_manifest_answer_from_an_unvouched_file_is_never_marked_silent`
`verified-by: bravebot_cli::progress::every_delegate_the_driver_starts_is_counted_however_many_calls_started_them`
`verified-by: bravebot_cli::running::a_result_object_counts_every_delegate_one_call_started`
`verified-by: bravebot_cli::running::a_run_under_a_definition_names_it_in_the_result_object`
`verified-by: bravebot_cli::json::a_recorded_run_names_its_session`
`verified-by: bravebot_cli::running::a_write_nobody_could_approve_exits_on_the_refused_status_and_says_so`
`verified-by: bravebot_cli::main::a_write_and_a_fetch_nobody_could_be_asked_about_count_for_the_status_and_are_listed_once`
`verified-by: bravebot_cli::main::an_mcp_call_nobody_could_be_asked_about_counts_for_the_status_and_is_listed_once`
`verified-by: bravebot_cli::running::an_unapproved_run_line_is_listed_once_not_twice`
`verified-by: bravebot_cli::running::a_run_that_has_spent_max_tokens_sends_no_further_request_and_ends_on_status_eight`
`verified-by: bravebot_cli::running::a_refused_credential_is_reported_by_the_one_shot_run_as_the_terminal_says_it`
`verified-by: bravebot_cli::main::a_refused_premium_key_is_worded_with_the_commands_that_replace_it`
`verified-by: bravebot_cli::main::a_refused_aws_sign_in_is_worded_with_the_command_that_signs_in_again`
`verified-by: bravebot_cli::running::a_one_shot_run_with_bedrock_on_and_a_tier_model_is_not_told_that_no_account_is_configured`
`verified-by: bravebot_cli::running::a_gateways_404_is_reported_by_the_one_shot_run_as_no_endpoint_for_the_model_and_account`
`verified-by: bravebot_cli::main::a_gateways_404_is_worded_as_no_endpoint_and_another_backends_is_not`
`verified-by: bravebot_cli::main::a_402_is_worded_as_an_account_with_no_credit`

<a id="CLI-13"></a>
### CLI-13: `--settings` names a file that outranks every layer found

`--settings <path>` reads one more settings file, above the three that
[backends.md](backends.md) resolves, for the length of the run. It resolves as those do, a name at
a time, so a file setting one value leaves the rest of what a person and a checkout configured in
force. The flag and its path are taken out of the arguments before anything dispatches on them, so
it composes with every way of starting and with the other flags that are taken out there. Given
twice, the last file is the one read, and a path naming a file that is already one of the three is
read once. A path naming no file, and a path that is blank, are refused by name and the run stops
before it starts, with the result object of CLI-12 where one was asked for.

**Why.** The three layers that are found are properties of a person, of a checkout and of a machine.
None of them is a property of one invocation, so configuring one run differently from the next means
editing the home directory or the checkout, and a CI job or somebody holding two accounts can do
neither. That is the case for a flag, and there is nothing else it could be: a settings file is read
before a turn exists, so nothing inside a session can name one.

Above all three because naming a file is a stronger statement than a file being found where one was
looked for. A fourth layer rather than a replacement for them, because a job that wants one key
changed would otherwise lose the configuration the checkout carries, which it wants as well, and
would have to restate a whole configuration to move a profile.

Refused rather than ignored, on CLI-11's argument about two audiences: a run told to configure
itself from a file is a run whose configuration is that file, so carrying on under whatever the
directory happened to hold is the wrong configuration used in silence. A mistyped path and a
variable that expanded to nothing look the same from here, and both are ordinary.

The named file grants, so it is protected as `.bravebot` is: a write to it through a tool asks, a
`run` redirection into it asks, and a stage cannot rewrite it on macOS, where the next launch with
the flag would otherwise read the rewrite as the person's own ([PERM-9](permissions.md#PERM-9),
[PERM-14](permissions.md#PERM-14), [SANDBOX-14](sandboxing.md#SANDBOX-14)). On Linux and Windows a
file inside a directory a stage may write is read as a checkout's file is: it grants no rule,
`sandbox.mode` or `run.network`, and sets no other key a checkout's file may not set. The session
says so.

What is checked is that the file is there, which is the mistake a command line makes. What is in it
is read by the rule [backends.md](backends.md) states for every layer, where one that is oversized
or unparseable leaves the others in force, and `doctor` lists the layers it read, so a named file
that did not parse is visible by its absence from that list.

`verified-by: bravebot_cli::main::the_settings_flag_is_taken_out_with_the_file_it_named`
`verified-by: bravebot_cli::main::a_named_settings_file_leaves_every_other_way_of_starting_intact`
`verified-by: bravebot_cli::main::the_last_settings_file_named_is_the_one_read`
`verified-by: bravebot_cli::main::a_settings_flag_with_no_path_is_refused`
`verified-by: bravebot_cli::main::a_named_settings_file_composes_with_the_other_flags_before_dispatch`
`verified-by: bravebot_cli::running::a_settings_file_named_on_the_command_line_is_read_above_the_ones_found`
`verified-by: bravebot_cli::running::a_stage_cannot_rewrite_the_settings_file_named_by_the_flag`
`verified-by: bravebot_cli::running::a_refused_argument_exits_non_zero`
`verified-by: bravebot_cli::running::a_refused_settings_file_still_answers_with_a_result_object`
`verified-by: bravebot_config::settings::a_command_line_file_that_is_already_a_layer_is_read_once`
`verified-by: bravebot_config::settings::a_file_the_command_line_named_beats_every_layer_that_was_found`
`verified-by: bravebot_config::settings::a_name_a_command_line_file_left_alone_keeps_the_answer_below_it`

<a id="CLI-14"></a>
### CLI-14: `--plain` is a session in lines, and takes nothing from the terminal

The flag starts an ordinary session, with the same turns, the same conversation carried between
them, the same trust map and the same questions, and with nothing drawn. None of what the interface
that draws takes ([terminal-input.md](terminal-input.md)) is taken here: no raw mode, no screen of
its own, no mouse reporting, no bracketed paste, no focus reporting and no keyboard enhancement. So
what the terminal held before is where it stays, the session's own lines are added to its
scrollback, nothing is repainted, and nothing moves on its own.

A line typed is a prompt, and Enter sends it. A blank line is not a prompt. The end of the input
ends the session, which is the only way out of it: no chord is read, because none can be. The
keyboard is the terminal's, so its own interrupt ends the process and its own end of file ends the
session.

stdin must be a terminal, and `--plain` is refused where it is not, naming `-p` as the invocation
that reads a pipe. The reply goes to stdout and everything else to stderr, which is CLI-5's
division, so a session in lines is as pipeable as a one-shot run.

Where a background session is running in the working directory, the line attaches to it in place of
starting one ([BG-20](background-sessions.md#BG-20)). Everything below about a session in lines is
about one this flag starts.

Every question is put the same way: what it is about, a line at a time, then the question, then how
to answer it. Only the affirmative approves. Any other line refuses, and so does the end of the
input. One answer per question and no second key, so the answers that record something, stop asking
about these programs and remember this line, are not offered, and nothing answered here outlives
the session, with the one exception below. The startup question about the working directory
([trust-map.md](trust-map.md)) is put the same way, and the end of the input in place of an answer
to that one starts no session at all. A yes to it is kept, as it is in the interface that draws
([TRUST-23](trust-map.md#TRUST-23)): the lines before the question say what a yes keeps and name the
file it is written to, so all of it is read before the answer is given. Where a yes cannot be kept,
those lines say so and a yes trusts this session only. A no, any other line and the end of the input
keep nothing. The question is not put where an answer was kept about this directory: that record is
read here as it is there, and the session says it is trusting the directory for that reason, when,
and how to be asked again.

It composes with `--incognito`, `--dangerously-skip-permissions` and the `--settings` file of
CLI-13, which belong to every way of starting, with the `--agent` of CLI-17, with `--fresh` written
after it, and with nothing else: it starts a session rather than describing one.

**Why.** A viewport repainted in place is not a document a screen reader can follow, and what
leaves the top of it is in this program's own scroller rather than in the terminal's scrollback,
where a person's own tooling knows how to look. [terminal-input.md](terminal-input.md) says what
the interface takes and why each part of it is needed; the answer to somebody who cannot use the
result is not a smaller version of the same thing, it is a session that takes none of it.

A line rather than a panel for every question, because the panel is the takeover: a box drawn over
a transcript needs the screen the transcript is on. What a line loses is the second and third key,
the ones that grant something standing, and that is the right thing to lose here rather than to
spell as more letters after `y`. A standing permission granted by a mistyped character cannot be
taken back, and saying yes again next time costs a keystroke.

Prompts are read only from a terminal because they are the trusted input, and what CLI-3 settles is
that a pipe carries bytes nothing vouched for. A session reading prompts from a pipe would take its
instructions from whatever fed it, and answer its own approval questions out of the same bytes,
which is the whole guarantee inverted for the sake of a convenience `-p` already provides.
`--input-format lines` (CLI-36) reads prompts from a pipe as well, and leaves the guarantee standing
by labelling them as a pipe's until a person types the flag that says they are theirs.

**What it does not have.** Everything that was a drawing: the scroller and its search, the key
list, the slash commands, `@` naming a file, a picture on the clipboard, the audit trail under a
key. No session record is written either, so nothing picks a session in lines up again, and a
`--resume` reached for afterwards will not find it. Each of those is a thing the interface draws or
a thing that needs what it draws, and a session in lines is the turns without them.

**A known cost.** A line typed before a question was asked is read as the answer to it. The
terminal queues what is typed and this reads a line at a time, so somebody who pastes several lines
at once has typed all of them before anything asked them anything, and a question raised while
those lines are still queued takes the next one as its answer. Only the affirmative approves, so
the line has to be exactly that word for an effect to follow, and every other line refuses. The
interface that draws is not exposed to this because bracketed paste tells it where a paste begins
and ends, which is one of the modes this mode does not take: reading the queue ahead of a question
needs the terminal put in a state a session in lines does not put it in.

**A server's form has a time.** A request for input an MCP server makes while a call waits is put as
lines like any other question, and it closes 5 minutes after it is put, or sooner where the call has
less than that left of its one form's time, which every form one call puts shares
([SERVERS-28](mcp-servers.md#SERVERS-28)).
When the time passes the end of the input is read at the question, every question of the form is
answered as timed out, the server is sent `cancel` and the person is told in a notice. A line that is
already in the read buffer is read however late it is.

**A known cost.** A line that is only `exit` or `quit` is sent as a prompt and starts a turn, where
the interface that draws says so in the row under the box while the turn runs
([CMD-2](commands.md#CMD-2)). This mode has no slash commands, except the two words below, and no
row, and the end of the input is its only way out.

**One word that is not a prompt.** A line that is `/event`, or `/event` followed by an MCP server's
alias and one of the three fixed questions ([SERVERS-29](mcp-servers.md#SERVERS-29)), is read here as
it is in the interface that draws and is not sent as a prompt. The bare word lists the servers that
left events waiting as an alias and a count each. With a server and a question it has the oldest event
of that server read in the next turn, once. Any other words after it are refused in the driver's
words and set nothing. The mode has no hint line, so an
event is said only by this word, and where a call to that server or a turn looks at its pipe.

**A line that names an MCP server's prompt runs it, read the same way `-p`'s own line is
(CLI-46).** A line beginning `/mcp__<alias>__<word>` whose arguments parse is sent as the prompt it
is and the turn fetches it, labelled the way [mcp.md](mcp.md) says; one whose arguments do not
parse is refused rather than sent, naming the word that is wrong, since there is no box here to
leave the line in. This mode has no menu to list a server's prompts in, so a line that is `/mcp`
alone lists the prompt each server this session reached offers, by its word, and sends nothing;
words after it make the line a prompt like any other ([CMD-2](commands.md#CMD-2)), since this
`/mcp` takes none. It is narrower than the `/mcp` of the interface that draws, which also starts,
stops and lists a server's tools ([CMD-8](commands.md#CMD-8)): this mode has no command that does
any of those, so its `/mcp` means only this one reading.

`verified-by: bravebot_cli::plain::a_line_naming_an_unparsable_mcp_prompt_is_refused_and_not_sent_as_a_prompt`
`verified-by: bravebot_cli::plain::a_bare_mcp_line_lists_the_prompts_and_sends_nothing`
`verified-by: bravebot_cli::plain::mcp_followed_by_words_is_a_prompt`
`verified-by: bravebot_cli::plain::a_servers_form_closes_when_its_time_passes_and_answers_every_question_timed_out`
`verified-by: bravebot_cli::plain::a_session_in_lines_asks_the_terminal_for_nothing`
`verified-by: bravebot_cli::plain::an_event_line_sets_the_next_turns_read_and_is_not_a_prompt`
`verified-by: bravebot_cli::plain::a_bare_event_line_lists_what_waits_and_sends_nothing`
`verified-by: bravebot_cli::plain_retention_tests::the_read_a_person_asked_for_is_carried_by_the_next_prompts_task_and_by_no_later_one`
`verified-by: bravebot_cli::plain::the_reply_is_the_only_thing_on_the_reply_stream`
`verified-by: bravebot_cli::plain::the_end_of_the_input_ends_the_session`
`verified-by: bravebot_cli::plain::a_blank_line_is_not_a_turn`
`verified-by: bravebot_cli::plain::a_failed_turn_says_so_beside_and_the_session_goes_on`
`verified-by: bravebot_cli::plain::only_the_affirmative_approves_and_silence_refuses`
`verified-by: bravebot_cli::plain::a_substituted_model_is_said_beside_the_reply`
`verified-by: bravebot_cli::plain::a_write_is_asked_about_with_the_change_it_would_make`
`verified-by: bravebot_cli::plain::a_write_a_processor_produced_carries_what_it_said_about_it`
`verified-by: bravebot_cli::plain::a_run_is_asked_about_one_argument_to_a_row`
`verified-by: bravebot_cli::plain::the_startup_question_is_asked_in_lines_and_answered_the_same_way`
`verified-by: bravebot_cli::plain::the_mode_that_asks_about_nothing_is_not_asked_about_the_directory`
`verified-by: bravebot_cli::plain::a_remembered_answer_settles_a_session_in_lines_without_asking`
`verified-by: bravebot_cli::plain::a_yes_in_lines_is_kept_and_settles_the_next_session_without_asking`
`verified-by: bravebot_cli::plain::a_no_or_the_end_of_the_input_in_lines_keeps_nothing`
`verified-by: bravebot_cli::plain::the_question_in_lines_names_the_file_a_yes_is_kept_in`
`verified-by: bravebot_cli::plain::a_server_question_is_held_as_its_own_kind_and_has_one_answer`
`verified-by: bravebot_cli::plain::the_server_asker_in_lines_records_nothing`
`verified-by: bravebot_agent::servers::an_asker_that_records_nothing_keeps_neither_a_yes_to_a_server_nor_to_a_move`
`verified-by: bravebot_cli::plain::a_yes_in_lines_where_nothing_can_be_kept_trusts_the_session_only_and_says_so`
`verified-by: bravebot_cli::plain::a_yes_in_lines_whose_record_cannot_be_written_trusts_the_session_only_and_says_so`
`verified-by: bravebot_cli::running::a_session_in_lines_is_refused_where_its_input_is_not_a_terminal`
`verified-by: bravebot_cli::main::a_named_settings_file_composes_with_the_other_flags_before_dispatch`
`verified-by: bravebot_cli::main::the_agent_flag_is_taken_out_with_the_name_it_gave`

<a id="CLI-15"></a>
### CLI-15: `--vet` lets a check that finds nothing answer, for this run

`--vet` turns auto-vetting on for the length of the run: where a check completes and finds nothing,
the slot the planner asked to be shown, or the output it asked to read back, is promoted without a
prompt.
[vetting.md](vetting.md#CHECK-12) is what that covers and what it does not, and
[vetting.md](vetting.md#CHECK-11) is the other two routes in and how they resolve against this one.

**The other half of what it says, where nobody can be asked.** On a run that also bypasses
permissions ([permission-modes.md](permission-modes.md#MODE-4)) the flag is what makes a verdict able
to refuse: those two prompts are otherwise answered yes unshown, and with the flag a word that is not
`safe` keeps the bytes back instead. Refusing covers a check that did not complete as well as one
that objected. So an unattended run is screened rather than unscreened, which is the only reading
under which asking for a check on a run with no prompts means anything.

What it does not buy on that run: the bytes still reach the backend in the confined conversation,
since making the check is what sends them, and each promotion costs a model call in the run's own
critical path. Both are the price of the screening rather than side effects of it, and a run that
wants neither leaves the flag off.

A person is told what the screening does. Where the run also bypasses permissions and the flag
turns auto-vetting on, the plain client and the other command-line path print one line after the
notice that permissions are skipped, saying that a read a check does not pass is refused and not
asked about ([CHECK-11](vetting.md#CHECK-11)). Without the bypass flag, or with auto-vetting off,
that line is not printed. A refusal that screening makes is also told to the person as it happens
([CHECK-9](vetting.md#CHECK-9)).

The flag is taken out of the arguments before anything dispatches on them, so it composes with
every way of starting and with the other flags taken out there, `--plain` included. Given
twice it is given once, which is asking for something that is already on rather than an error to
report.

It outranks both standing answers, a recorded `off` included, because it is the narrowest in time:
somebody typing it has said what they want of the run in front of them, and that is the footing
`--dangerously-skip-permissions` sits on, which is a strictly larger thing anything able to pass
this flag could pass instead. There is no flag the other way, which would matter only to somebody
who had turned the mode on standing and wanted one run without it; for them the answer is the file
the standing answer is kept in.

**Why a flag at all.** CLI-1 refuses everything nobody can be asked about, which makes a check on
this path a model call whose word ends in a refusal: the one-shot run has no prompt to fall back to.
So a run that wants the agent to use a fetched page has the two moves the whole of
[vetting.md](vetting.md) exists to add a third to, and on this path the third one needs saying in
advance. That is the same footing [permission-modes.md](permission-modes.md) sits on, and it is a
narrower statement than `--dangerously-skip-permissions`: it answers one question, about one slot at
a time, and only where a check completed and found nothing.

`verified-by: bravebot_cli::main::the_vet_flag_is_taken_out_wherever_it_appears`
`verified-by: bravebot_cli::main::asking_to_vet_twice_is_asking_once`
`verified-by: bravebot_cli::running::a_bypassing_one_shot_run_given_the_vet_flag_keeps_back_bytes_a_check_objects_to`
`verified-by: bravebot_cli::running::a_session_in_lines_given_the_vet_flag_says_what_bypass_refuses`
`verified-by: bravebot_cli::running::a_session_in_lines_given_the_vet_flag_keeps_back_the_output_a_check_objects_to`
`verified-by: bravebot_cli::main::an_invocation_that_only_mentions_vetting_does_not_ask_for_it`
`verified-by: bravebot_cli::main::vetting_composes_with_the_other_flags_that_lead`
`verified-by: bravebot_core::vetting::asking_on_the_command_line_is_one_way_and_idempotent`
`verified-by: bravebot_cli::progress::bypass_with_auto_vetting_says_what_bypass_refuses_after_the_flags_line`
`verified-by: bravebot_cli::progress::bypass_without_auto_vetting_or_without_the_flag_says_nothing_extra`
`verified-by: bravebot_cli::running::a_one_shot_run_in_bypass_says_what_bypass_refuses_only_with_auto_vetting_on`
`verified-by: bravebot_cli::running::a_one_shot_run_given_the_vet_flag_lets_a_check_that_finds_nothing_release_the_bytes`
`verified-by: bravebot_cli::plain_retention_tests::a_session_in_lines_that_asks_releases_a_vetted_file_only_with_the_vet_flag_and_a_safe_check`
`verified-by: bravebot_cli::plain_retention_tests::a_session_in_lines_given_the_vet_flag_under_bypass_is_screened_by_the_check`
`verified-by: bravebot_cli::plain_retention_tests::a_session_in_lines_given_the_vet_flag_keeps_back_a_read_output_an_objecting_check_flagged_under_bypass`

<a id="CLI-16"></a>
### CLI-16: a one-shot run names its own effort level, or asks for the one a session would

`--effort <level>` names how hard the model is asked to think for one run, and outranks every
settings file and the level `/effort` recorded. The word is a level `/effort` takes, in any case. Where
no flag names one, the level is the one a session opening in the same directory would ask for, in
the order [BACKEND-43](backends.md#BACKEND-43) gives. A `--effort` with no word after it, a blank
one, or a word that is no level is refused before the run starts, and the refusal names the levels.
Nothing is recorded: the flag says what one run asks for.

**Why.** The level is the other half of what [CLI-9](#CLI-9) lets a script say about the model, and
without a flag a script's only routes to one, short of writing a file for `--settings`, are a file
in the checkout and a pick somebody made in the interface. Neither is the script's to state, and two
scripts in one checkout cannot want different levels through either.

A word that is no level is refused rather than read as no choice, for the reason CLI-9 refuses a
blank model and for a stronger one: a model name the service does not know is substituted and
reported ([CLI-10](#CLI-10)), where a word that is no level would be dropped here with nothing said,
and the run would go out at whatever level ranks next. Whether a level the flag named then goes out
at all is [BACKEND-22](backends.md#BACKEND-22)'s question, as it is for any other.

`verified-by: bravebot_cli::main::an_effort_flag_names_the_level_a_run_asks_for`
`verified-by: bravebot_cli::main::an_effort_flag_naming_no_level_is_refused`
`verified-by: bravebot_cli::running::a_run_sends_the_level_the_command_line_named_over_every_other`

<a id="CLI-17"></a>
### CLI-17: `--agent` addresses every turn of a session or a run to one definition

`--agent <name>` addresses every turn of an interactive session, a session in lines (CLI-14) or a
one-shot run to the definition `name` selects, as a `/agent` line addresses one for a single turn
([addressing-a-definition.md](addressing-a-definition.md)). The flag and its name are taken out of
the arguments before anything dispatches on them, as `--settings` is. If the flag is given twice,
the last name is used. It is refused when no name follows it, when the name is blank or opens with
`-`, and when it is given with `--mode manifest` or a command that starts neither a session nor a
task.

The name is matched against the set a turn starting now would resolve
([ADDRESS-5](addressing-a-definition.md#ADDRESS-5)), before any turn is sent. A session matches it
after the startup question about the directory ([trust-map.md](trust-map.md)) is answered, because
the set depends on that answer. A one-shot run does not ask that question, so its set holds the
built-in kinds and the person's own definitions, and it counts the definitions in a checkout's
`.bravebot/agents` without reading them. A name the set does not hold is refused with the names it
does hold. If the checkout held definitions the run did not read, the refusal says how many. A
definition whose model needs a sign-in this machine has not made is refused as well
([ADDRESS-11](addressing-a-definition.md#ADDRESS-11)). A refusal exits with the status for an
argument (CLI-6), writes the result object of CLI-12 if one was asked for, and sends nothing.

Every turn the session sends is addressed to the definition: typed lines, `/loop` ticks and `/goal`
rounds. The later look and the watch that a turn could otherwise arrange are still withheld
([ADDRESS-8](addressing-a-definition.md#ADDRESS-8)). A `/agent` line naming another definition
addresses that one for one turn, and the next turn goes to the session's definition again
([ADDRESS-10](addressing-a-definition.md#ADDRESS-10)). Replies are drawn under the definition's
name, `/status` names it, and the input box is unchanged.

A model the definition names is the session's model, so the context window, the effort level and
the model `/status` reports are that model's. `/model` is refused in such a session and says why,
and the model a person picked in an earlier session stays recorded.

On a one-shot run, `--model` outranks the definition's model, and the run says so on stderr. Stdout
is still only the reply (CLI-5), and the result object names the definition in `agent`. Without
`--model`, the check that some service is configured is made for the definition's model, since that
is the model the run asks for.

**Why.** A definition is a prompt, a model and a smaller set of tools that a person wrote. With only
`/agent`, the person has to name it on every line, and a line that leaves the name out runs with
every tool the session has. A `-p` run has no input line, so the flag is the only way to address a
definition there.

Only definitions a person vouched for are read, because every turn runs under the one selected. A
definition read from an untrusted checkout would put text from whoever wrote that checkout into the
prompt of a run nobody is watching ([DELEGATE-20](delegation.md#DELEGATE-20)). The refusal gives
the count so that a person who can see the file knows why it is not in the list.

Ticks and rounds are addressed too, because addressing only narrows what a turn can do
([ADDRESS-7](addressing-a-definition.md#ADDRESS-7)). An unaddressed tick would have more tools than
the turns the person typed.

The name is written into the record of the session it started, by the driver from this argument. A
session picked up with `--resume`, `--continue`, `--fork`, `--from-pr`, `/resume` or a one-shot run
carrying one on works under the recorded name, matched as above before any turn is sent
([ADDRESS-3](addressing-a-definition.md#ADDRESS-3)). A `--agent` given with one of them names the
definition for that session in place of the recorded one, and is refused as a fresh session's is
when it matches nothing. A recorded name that matches nothing now does not end the run: it is said,
with the definition named and that the narrowing is gone, and the session or run goes on as the
planner's and stops recording the name. A recorded name whose model needs a sign-in is refused, since
going on would substitute the planner's model. A session resumed on the desktop keeps the recorded
name and works under it in the same way.

`--agent` is refused with `--mode manifest` because a manifest run plans every step before any runs
and none of the steps is addressed, while a definition is addressed one turn at a time.

`--model` outranks the definition for the reason in CLI-9: it names the model for this one
invocation, so a person who gives both flags has said which model this run should use. `/model` in
a session does not, because it comes after the session was started under the definition, and the
definition's model is part of that definition ([ADDRESS-11](addressing-a-definition.md#ADDRESS-11)).
Picking a model no turn asks for would only change what `/status` says.

A name opening with `-` is refused because it is the next flag. Taken as the name, `--json` would
be removed from the arguments and the run would answer in the other format. No definition's name
may open with `-`, so no name is lost.

**The `agent` setting.** Where no `--agent` is given, the `agent` key in the person's own settings
file or in the file `--settings` names stands in for it, and the flag outranks it
([ADDRESS-13](addressing-a-definition.md#ADDRESS-13)). A recorded name outranks it too. A name it
gives that matches nothing is said and the run goes on without one, where the flag's is refused.

**Known costs.** A self-paced `/loop` under a definition stops after one tick, because an addressed
turn cannot schedule the next one. A `/loop` with an interval keeps running. A checkout's settings
cannot choose the definition, so a checkout that always wants one has to be given it by each
person's own file or by `--agent`.

`verified-by: bravebot_cli::main::the_agent_flag_is_taken_out_with_the_name_it_gave`
`verified-by: bravebot_cli::main::the_last_definition_named_is_the_one_worked_under`
`verified-by: bravebot_cli::main::an_agent_flag_with_no_name_is_refused`
`verified-by: bravebot_cli::main::a_definition_is_refused_where_nothing_would_work_under_it`
`verified-by: bravebot_cli::running::a_run_under_a_definition_nobody_wrote_is_refused_with_the_names_that_exist`
`verified-by: bravebot_cli::running::a_run_refuses_a_definition_only_an_untrusted_checkout_holds_and_says_it_counted_one`
`verified-by: bravebot_cli::running::a_run_under_a_definition_is_offered_only_the_definitions_tools`
`verified-by: bravebot_cli::running::a_run_under_a_definition_names_it_in_the_result_object`
`verified-by: bravebot_cli::running::a_run_under_a_definition_is_checked_for_a_service_that_serves_the_definitions_model`
`verified-by: bravebot_agent::turn::a_model_the_command_line_named_outranks_the_definitions_and_the_turn_says_so`
`verified-by: bravebot_agent::turn::an_addressed_turn_arranges_no_later_look_and_arms_no_watch`
`verified-by: bravebot_tui::app::tests::remainder::a_session_started_under_a_definition_addresses_every_turn_a_loop_tick_included`
`verified-by: bravebot_tui::app::tests::remainder::a_definition_named_on_the_line_lasts_one_turn_under_the_one_the_session_works_under`
`verified-by: bravebot_tui::app::tests::remainder::a_name_from_the_command_line_is_worked_under_where_it_was_written_and_refused_where_not`
`verified-by: bravebot_tui::app::tests::remainder::a_session_under_a_definition_naming_a_model_works_on_it_and_refuses_the_picker`
`verified-by: bravebot_tui::status::the_report_names_the_definition_every_turn_is_addressed_to`

<a id="CLI-18"></a>
### CLI-18: `auth login` lists every way to sign in to a model service and runs the one picked

`bravebot auth login` with no way named presents an interactive list of the ways this program signs
in to a model service (or a numbered list when raw mode is unavailable or `TERM=dumb`), each by the
word that names it:

- `brave` stores a key for Brave's premium service, typed at a prompt that shows nothing
  ([PREM-16](premium-credentials.md#PREM-16)).
- `bedrock` signs in to every AWS account the configuration names for Amazon Bedrock.
- `import` reads model services out of other tools, as `import-providers` does.
- `gateway` stores a key for a service this program knows an endpoint for, for Gemini on Google
  Vertex AI, or for a gateway a provider block names.
- `chatgpt` signs in to a ChatGPT Plus or Pro account in a browser ([CHATGPT-1](chatgpt-sign-in.md#CHATGPT-1)).
- `xai` signs in to an xAI SuperGrok subscription with a code entered on any device ([XAI-7](xai-sign-in.md#XAI-7)).
- `google` signs in to Gemini on Vertex AI in a browser with an OAuth client the person types at the prompt,
  or with the Google Cloud CLI where it is installed and no sign-in of bravebot's own is held. The client is
  asked for only where no CLI is installed, or where a sign-in is held and its client is offered. It asks for a
  project where
  no block or variable configures the service and records it, and keeps no key ([BACKEND-74](backends.md#BACKEND-74)).

A way that already holds a sign-in says so on its line. For Brave it is that a key is stored. For
Bedrock it is shown where every account named has a usable session. For a gateway it is the ids keys are stored for, whether or not a block
names them. For ChatGPT it is that a
sign-in is stored, and for xAI what `auth status xai` says of it: when the access token expires, and that each
token is sent to one host alone ([XAI-9](xai-sign-in.md#XAI-9)). For Google it is that a sign-in of bravebot's own is held, or else that the Google Cloud CLI
gives an access token now, and the CLI only where a `google-vertex` block or `GOOGLE_CLOUD_PROJECT` names a project
that a session signs in with the CLI. The CLI is asked for a token and never for a login or a browser, the
list waits for it at most five seconds, and it is not started where no such project is configured. The
credential itself is never printed.

An editor connected through `bravebot acp` is offered these same ways, each by the same word, as its
authentication methods ([ACP-15](acp.md#ACP-15)). `import` is among them although `auth status`
refuses it: the editor's `authenticate` for `import` succeeds where a gateway or a Bedrock account
that an import writes is usable. `bravebot-acp` offers none.

In the interactive list, arrows or `j`/`k` move the selection, a digit `1`-`9` moves the highlight
to the way with that number and is ignored past the end of the list, Enter runs the highlighted
way, and Esc, `q`, Ctrl-C or Ctrl-D exits successfully having run nothing. In the line-based
fallback, the answer is a number or a name, in any case, nothing typed or end of input exits
successfully having run nothing, and an answer that names no listed way is refused with the
argument status (CLI-6).

`bravebot auth login <way>` runs that way without the list. A word that names no way, `leo` among
them, is refused, and so is any word after `brave`, `bedrock`, `import`, `chatgpt`, `xai` or `google`. The list needs a terminal on stdin and on stderr. Without one, the
command is refused with the argument status and the forms a script can type instead. The Google way
needs a terminal as well, since the project may be typed and the sign-in waits on a browser, and without one it is refused with the argument
status.

Each way is run by the function its own command runs, so `auth login import` prompts, refuses and
writes where `import-providers` does. The Bedrock way signs in once per AWS profile: first the
account the tier variables name, then each `amazon-bedrock` provider block. An account naming no
profile is on the one `AWS_PROFILE` names, which the `aws` it starts inherits. Every account is
tried, past one that fails. One is reported signed in only where its credentials can be exported
after the sign-in. One that cannot is named, and the command exits with the failure status.

Picking the Bedrock way is the opt-in `BRAVEBOT_USE_BEDROCK=1` states. Where nothing sets the name,
the accounts are the ones the configuration names with it set, if a tier variable then names a
model, and the ones it names as it is otherwise. Once the tier variables' account signs in, the
command adds `"BRAVEBOT_USE_BEDROCK": "1"` to the `env` block of the person's own `settings.json`,
keeping what the file says, and says it did. Nothing is written where the machine-level layer sets
the name, where an export or a settings file sets it to something other than 1, where the person's
own file names it already, or where only a provider block's account signed in. A checkout's file
naming it is ignored ([BACKEND-33](backends.md#BACKEND-33)), so it neither stops the record nor is
read as a setting. Where an export sets it to 1 over a settings file that sets something else, the
file is left as it is, and the command says a session uses Bedrock only with the export. Where the
person's own file names it with a value other than 1, the command says it left the file as it is.
Where the switch cannot be recorded, the command exits with the failure status: there
is no home directory, the file holds no settings document, or its `env` is not a block. Where the
configuration names no account, it exits with the configuration status and names `AWS_REGION` and
the tier variables. Where the name is set to something other than 1, it says that turns Bedrock off
instead, and names the machine-level file where that file is what sets it.

`bravebot auth login gateway [id]` stores a key for a service this program knows an endpoint for,
which are `openrouter`, `openai`, `anthropic`, `deepseek`, `fireworks-ai`, `moonshotai`,
`huggingface`, `zai`, `nebius` and `baseten`, for Google Vertex AI under the id `google-vertex`,
or for the gateway whose provider block has that id, so a person holding a key for one of those
writes no block first. Bedrock blocks are not gateways here. What is offered is the gateways the
configuration names, then each known service no block names, then `google-vertex` where no block or
variable names it, each with the host its key is sent to: the one its block states, and for a service
no block names the one compiled in, which for `google-vertex` is the host of express mode. The list of
ways and the list of services name `google-vertex` as Gemini on Google Vertex AI, so a person looking
for Gemini finds it. A block with the id of a known service is listed once,
with its own host. Where the machine-level layer names the gateways only those are offered, since it
replaces the blocks a person wrote and an entry recorded in the person's file would not be read. The
heading of the list and the refusal of an id not offered then say that the machine-level file names
the gateways for every user of the machine, and name that file. Where that file says nothing about
gateways they read as they do without it, and where it names none nothing is offered and the refusal
is the configuration status naming the file. A configuration that lacks only the Brave credentials
names no gateway, and the known services are offered under it as under any other, but `auth status`
reads what a session reads, so in that build it reports the configuration failure [CLI-23](#CLI-23)
describes. With no id, one service offered is used, and several are shown in an interactive list (or listed to
be picked by number or id when raw mode is unavailable or `TERM=dumb`). Everything that needs no
answer is checked before the key is asked for, and each refusal writes nothing:

- an incognito session, with the failure status;
- no gateway offered, which is where the machine-level layer names none, with the configuration
  status;
- an id not offered, naming the ids that are and not the word given, with the argument status;
- no terminal on stdin and on stderr, with the argument status;
- a file of keys that cannot be read, which is left as it is, with the failure status;
- for a known service or Vertex AI that no block names, a settings file the entry below cannot be
  added to, with the failure status: the file does not hold a settings document, it would be past the size bravebot
  reads with the entry in it, or it has a `provider` that is not a block of entries or an entry for
  the id that configures no service. This is checked once the id is known, before the question about
  replacing a key.

A word after the id is refused with the argument status and is not repeated, and an option is named
without what follows its `=`, since either is most likely the key
([CRED-24](credential-protection.md#CRED-24)). A key already stored for the service is replaced only
on a yes. Before the key is asked for, the command names a variable in the block's `env` that is
set, since that is sent instead ([BACKEND-16](backends.md#BACKEND-16)). The key is typed with
nothing drawn, and echo is off before the question is written, so a key pasted as the question appears is not drawn
either, and where it cannot be turned off nothing is asked: Enter takes it, and Escape, Ctrl-C, Ctrl-D or Enter on nothing stores nothing and
exits successfully. The file is read again once the key is typed, so a key another command forgot
while this one waited is not written back. It is written to `gateway-keys.json` in the state
directory, created 0600 on Unix and granted to this account alone on Windows, beside the file,
flushed to disk and renamed over it. The command names the host the key is sent to.

**Vertex AI.** Where no block or variable names `google-vertex`, picking it asks for a project and
nothing typed is express mode, which needs the key alone. A location is asked for only where a project
was typed, and nothing typed is `global`. Both are asked after the checks above, so an unwritable
entry is refused before either. A project or location that a Vertex AI host cannot be built from
([BACKEND-49](backends.md#BACKEND-49) states what each may hold) ends the command with the argument
status before the key is asked for. The refusal says which answer was wrong, never repeats it, and
stores and records nothing. The end of the input at either question ends the command successfully
having run nothing, and is not read as express mode. The question for the key names the host the
answers build: `aiplatform.googleapis.com` for express mode and for `global`, and
`<location>-aiplatform.googleapis.com` for another location. Where a block names `google-vertex` and
configures a service, neither question is asked and no entry is recorded, since the block is the
person's. Where `GOOGLE_API_KEY` or `GOOGLE_CLOUD_PROJECT` configures the service and no block names
it ([BACKEND-50](backends.md#BACKEND-50)), it is offered as a configured gateway: neither question
is asked, the key is stored, no entry is recorded because an entry would replace what the
environment configures, and the command says so and names the variable and the host. A settings
entry for the id that configures no service is refused before either question, as for a known
service. Where the machine-level layer names the gateways it is not offered.

**The entry.** A key stored for an id no block names configures nothing, so once the key for a known
service no block names is stored the command adds `"provider": {"<id>": {}}` to the person's own
`settings.json`, rewriting the file as Known costs says, and says it did. For Vertex AI the entry is
`{}` for express mode and `{"options": {"project": "<project>", "location": "<location>"}}` with a
project, where the location is `global` if none was typed, so the file states where requests go. An
entry for a known service holds no field:
the service is reached at the host compiled in, and the entry names no variable, so the variable the
service's own tools read, such as `OPENAI_API_KEY`, is not read for it. Nothing is written where a
block names the id or the file does. The entry is recorded once the key typed is stored, and for a
key already stored when the question about replacing it is answered no, or yes and then nothing is
typed. No session sends such a key until the entry is there, which is also the state of one stored
for an id whose block was taken out. Nothing is recorded for an id no key is stored for, and a
command that ends before it gets that far records none: a key that cannot be read from the terminal,
and a file of keys that cannot be read or written, each end with the failure status and no entry.
Where the entry cannot be recorded once the key is stored, because the file changed while the key
was typed or now names the id as something that configures no service, the key stays stored, the
command names the entry to add and the file, and exits with the failure status. A key is never
repeated, in that message or any other.

**The window's key window.** The desktop window's Accounts settings store a gateway key the same way,
through the store and the entry this command uses, from a key window its main process owns. The
rows are the gateways this command offers, with `openrouter` listed even where no block names it.
The main process asks the bridge, before anything is typed, whether a key can be kept, and the
refusals are this command's in the same order, with sentences of the window's own that name no
file: an incognito session, a configuration that cannot be read, an id not offered, nowhere to keep
a key, a file of keys that cannot be read, which is left as it is, and for a known service no block
names, a settings file the entry cannot be added to. Google Vertex AI where no block names it is
refused with a sentence that says its entry states a project and a location, which the window does not
ask for, and names `bravebot auth login gateway google-vertex` to run in a terminal, so no key is
asked for and nothing is written. A block that names it and configures a service is stored for like any
gateway's, and records nothing. The key window names the host the key is sent
to, a variable in the block's `env` that is set and is sent instead, that a known service gets the
entry, and, where a key is stored, that saving replaces it and the one replaced still works at its
host until it is revoked there. A stored key is replaced only where the key window said so before it
was typed, and whether one is stored is learned from the bridge, never from the page. The key goes
from the key window to the main process and from there to the bridge on its standard input, and is
never sent to the page. Where the entry cannot be recorded once the key is stored, the key stays
stored and the row says no session sends it until the settings name the service.

In an incognito session the import way is refused by the check `import-providers` makes, with its
words. The Brave way is refused before the key is asked for, with the failure status, because a
premium key is kept on disk ([PREM-16](premium-credentials.md#PREM-16)). The Bedrock way is not
refused. It records nothing, and says `BRAVEBOT_USE_BEDROCK=1` still has to be exported. The xAI way
is refused before the code is asked for ([XAI-10](xai-sign-in.md#XAI-10)). The Google way is refused
before the project is asked for and before `gcloud` starts, with the failure status, since it records the
project ([BACKEND-74](backends.md#BACKEND-74)).
`bravebot auth logout brave` forgets the stored premium key, which still works at Brave's premium
service until it is revoked there, and is allowed in an incognito session. `bravebot auth logout
chatgpt` forgets the stored ChatGPT sign-in
([CHATGPT-11](chatgpt-sign-in.md#CHATGPT-11)) and is allowed in one too, as is `bravebot auth logout xai`, which forgets
the stored xAI sign-in ([XAI-9](xai-sign-in.md#XAI-9)). `bravebot auth logout gateway [id]` forgets the key stored for
that id, or the only one stored where none is named, and is allowed in an incognito session too.
With several stored and none named, or an id with none stored, it is refused with the argument
status and names the ids that hold one. A word after the id is refused with the argument status and
is not repeated, as `login` does not repeat it ([CRED-24](credential-protection.md#CRED-24)). The
file is removed with its last key. It says the key still works at the host its block names, or for a
known service no block names the host compiled in for it, or for `google-vertex` with no block the host of express mode, until it is revoked there. The entry the
sign-in recorded stays in settings, since forgetting a key changes no setting. `bravebot auth logout
google` takes out the block `auth login google` recorded and asks whether to end the Google Cloud CLI's own
sign-in, which it leaves in place unless a yes is typed ([BACKEND-75](backends.md#BACKEND-75)); it is allowed
in an incognito session too. `auth logout bedrock`
and
`auth logout import` are refused and say what to run instead, since neither way keeps a credential
of its own.

**Why.** Each service had its own route: two commands, an environment variable, and a session that
signs in to AWS on its first turn. Nobody who had not read the documentation could find them, and
`bravebot auth login` was refused as an unexpected argument. The list names the routes that exist
and shows which are already in use.

Each way calls the function its old command calls rather than a copy of it, so the refusals and
prompts cannot drift between the two, and nothing that scripts the old commands breaks. The command
runs before any session exists, so no planner or driver context is involved and no labelled value
passes through it.

A repeated Bedrock sign-in leaves a good session alone, and a repeated import says when it has
nothing new, so neither is asked about. A stored gateway key is confirmed before it is replaced,
because the file is rewritten and nothing else holds the old one.

A known service needs no block written first because the endpoint is compiled in
([BACKEND-17](backends.md#BACKEND-17)), so the block would say nothing the program does not already
know. The entry is recorded in the person's own file, as the Bedrock switch is, because a key alone
configures nothing: the services that exist are in a file the person edits, and the machine-level
layer's list of gateways is the whole list where there is one, which is why no known service is
offered under it. The entry holds no field because a variable it named would be removed from the
environment of every program a session starts, and storing a key asks for no change to the variables
a person exported for other tools. It is checked before the key is typed because a key stored and
sent by no session is a sign-in that did nothing, and it is recorded for a key already stored for
the same reason: otherwise the key stays stored and no session sends it. A gateway key is kept out
of `settings.json` because a settings file is one people paste into issues and copy between
machines, and the program rewrites it for reasons that have nothing to do with a credential. It is
typed rather than passed as an argument because an argument is readable by other programs on the
machine and kept in the shell's history. The file holds an id and a key and no host, so the block
decides where the key goes, and a file of keys that will not parse is refused rather than read as
empty, because the next write would make it empty.

Vertex AI is an entry of the gateway list and not a way of its own, because it takes a key typed at
the terminal, stored under an id and recorded in a block, as a known service does, so the replace
question, the held column, `auth status`, `auth logout` and the window's refusals are the ones every
gateway has. It is not a known service, because its endpoint is built from a project and a location
the person chooses, and a known service is reached at one compiled-in host. The project is asked for
before the key because the host the key is sent to depends on it, and the answers are checked before
the key for the reason a service's entry is: a project or location holding `/`, `@`, `?` or `#` would
send the key to another host. The location is written as `global` where none was typed so the file
says where requests go, and reads the same as no location. The environment's route and a block that
names the service are left as they are, because an entry the sign-in wrote would replace what they
configure ([BACKEND-50](backends.md#BACKEND-50)). The window refuses the service where no entry
names it because it has no questions for a project, and recording the express entry there would
replace the choice the person would have made. Signing in to Google Cloud without a key is
[BACKEND-65](backends.md#BACKEND-65) at request time, and this command does not start it. The Google way
runs it and records the project instead ([BACKEND-74](backends.md#BACKEND-74)).

The Brave key, the import and the gateway key are refused in an incognito session for the reason in
[INCOG-7](incognito.md#INCOG-7): each writes to the directory this program owns. The AWS session is
the AWS CLI's, a subprocess [INCOG-8](incognito.md#INCOG-8) leaves outside the mode, and a session
in that mode signs in to it on its first turn, so refusing it here would refuse nothing the session
does not do. Signing out is allowed because it leaves less behind.

An account is signed in to once per profile because the AWS session belongs to the profile. A second
account on the same profile would check the same session again and report it twice. The check is
made again after `aws sso login`, because that command can finish for a profile whose credentials
still cannot be exported, and the export is what a turn signs with.

Picking Bedrock is read as the opt-in because an account signed in to that no session then uses is a
sign-in that did nothing. The switch names a destination, which a settings file may name
([BACKEND-1](backends.md#BACKEND-1)), and `import-providers` writes the same entry for an account it
imports ([IMPORT-3](import.md#IMPORT-3)). It goes in the person's own file, the lowest layer, so the
machine-level layer that turns Bedrock off still does. A checkout's file naming the switch is
ignored and reported by `doctor` whether it says 1 or something else ([BACKEND-33](backends.md#BACKEND-33)),
so it is neither a record nor a veto: only the person's layers, the machine-level layer and an
export decide. The switch is read as on only where a tier variable names a model: without one the
tier variables' account is not one a session could use, and an `AWS_REGION` exported for a provider
block would bring a sign-in to the default AWS profile nobody asked for. It is written only once the
tier variables' account signs in. A provider
block's account needs no switch, and a switch written for an account that failed would turn on a
backend that cannot sign. A value a file already holds is never changed: a file turning Bedrock off
is somebody's decision, and an export over it is for that shell.

**Known costs.** A stored gateway key is read when the program starts, so a session already running
does not send one stored after it began. The key is held in a file the account can read, not in the
platform's keychain, which a later change can move it to. Two sign-ins storing keys at the same time
can lose one, since each rewrites the file. The Bedrock way records the switch and not `AWS_REGION`
or `AWS_PROFILE`, so a region exported only for the sign-in has to be exported for a session too.
The list asks the AWS CLI about each account before it is shown, which takes most of a second per
account whose session has not been checked yet.
Recording the entry rewrites the settings file whole, as the JSON library prints it. Strings,
booleans, nulls, the order of an array and integers that fit in 64 bits are kept. A number written
as a fraction, with an exponent or past 64 bits is rewritten as the nearest 64-bit float (`1e3` as
`1000.0`, `1.50` as `1.5`, `-0` as `-0.0`), the keys of every object are put in order of name, a key
written twice keeps its last value, and the spacing becomes two-space indentation. The file's mode
becomes the private one every file in the state directory has, 0600 on Unix, whatever it was. A file
with a comment or a trailing comma is not a settings document here, so it is refused before the key
is asked for and never rewritten. A key is stored before the entry is recorded, so a failure to
record leaves a key that no session sends until the entry is added by hand. Forgetting a key leaves
the entry the sign-in recorded, and an entry that names no variable, with no key stored, reads as
the person saying the service wants no credential: `auth status` and `doctor` say none is needed,
and a session sends no key until one is stored again. The Known costs of
[backends.md](backends.md#known-costs) record that reading, under a gateway that wants a credential
and was told of none.

`verified-by: bravebot_cli::auth::every_way_is_listed_and_only_a_held_one_says_what_it_holds`
`verified-by: bravebot_agent::sign_in::every_way_reads_back_from_its_own_word`
`verified-by: bravebot_ui_bridge::acp::only_the_ways_the_launcher_passed_are_offered`
`verified-by: bravebot_cli::auth::a_way_is_picked_by_its_number_or_its_name`
`verified-by: bravebot_cli::auth::what_each_way_holds_is_asked_once`
`verified-by: bravebot_cli::brave::a_stored_key_is_replaced_only_on_a_yes`
`verified-by: bravebot_cli::running::auth_login_brave_is_refused_where_a_key_cannot_be_typed_or_kept`
`verified-by: bravebot_cli::running::auth_logout_brave_forgets_the_key_and_only_that_one`
`verified-by: bravebot_cli::auth::each_aws_profile_is_signed_in_to_once`
`verified-by: bravebot_cli::auth::the_switch_is_recordable_where_nothing_ranked_above_the_persons_file_turns_it_off`
`verified-by: bravebot_config::settings::a_default_answers_only_where_no_layer_names_it`
`verified-by: bravebot_cli::auth::a_gateway_is_picked_by_its_number_or_its_id`
`verified-by: bravebot_cli::auth::one_gateway_or_a_named_one_is_not_asked_about`
`verified-by: bravebot_cli::auth::a_stored_key_is_replaced_only_when_asked_to`
`verified-by: bravebot_cli::auth::the_key_forgotten_is_the_one_named_or_the_only_one`
`verified-by: bravebot_cli::auth::a_forgotten_key_names_the_host_it_still_works_at`
`verified-by: bravebot_cli::running::auth_logout_gateway_forgets_a_key_stored_for_a_known_service_no_block_names`
`verified-by: bravebot_cli::auth::a_set_variable_is_named_as_the_one_sent_instead`
`verified-by: bravebot_cli::auth::stored_keys_are_written_private_and_read_back`
`verified-by: bravebot_cli::auth::the_padding_counts_an_id_in_characters`
`verified-by: bravebot_cli::auth::the_gateway_line_names_every_service_bravebot_knows`
`verified-by: bravebot_cli::auth::the_gateway_line_shows_a_key_stored_for_a_service_no_block_names`
`verified-by: bravebot_cli::auth::the_configured_gateways_are_listed_first_and_a_known_id_is_listed_once_with_its_blocks_host`
`verified-by: bravebot_cli::auth::a_known_service_no_block_names_is_listed_and_its_key_is_stored_and_its_block_recorded`
`verified-by: bravebot_cli::auth::a_block_with_the_same_id_keeps_its_host_and_nothing_is_recorded`
`verified-by: bravebot_cli::auth::a_file_that_names_the_id_as_no_service_is_refused_before_the_key_is_asked_for`
`verified-by: bravebot_cli::auth::an_unwritable_settings_file_is_refused_before_the_key_is_asked_for`
`verified-by: bravebot_cli::auth::no_known_service_is_offered_where_the_machine_level_layer_names_the_gateways`
`verified-by: bravebot_cli::auth::a_stored_key_no_block_names_gets_its_block_whichever_way_replacing_it_is_answered`
`verified-by: bravebot_cli::auth::a_block_that_cannot_be_recorded_after_the_key_leaves_it_stored_and_names_the_entry`
`verified-by: bravebot_cli::auth::a_word_naming_no_offered_service_is_not_repeated_and_no_terminal_writes_nothing`
`verified-by: bravebot_cli::auth::a_configuration_lacking_only_credentials_names_no_gateway_and_another_fault_is_refused`
`verified-by: bravebot_cli::auth::a_file_that_cannot_take_the_entry_is_refused_before_replacing_a_key_is_asked_about`
`verified-by: bravebot_cli::auth::a_block_that_cannot_be_recorded_for_a_key_already_stored_fails_and_names_the_entry`
`verified-by: bravebot_cli::auth::a_configured_gateway_with_a_kept_key_ends_well_and_records_nothing`
`verified-by: bravebot_cli::auth::a_variable_the_block_names_is_said_to_win_before_the_key_is_typed`
`verified-by: bravebot_cli::auth::the_list_names_the_machine_level_file_where_it_names_the_gateways`
`verified-by: bravebot_config::import::a_bare_entry_is_empty_and_names_the_endpoint_it_was_given`
`verified-by: bravebot_config::keys::a_stored_key_is_read_back_under_its_id`
`verified-by: bravebot_config::keys::a_file_that_is_not_one_of_keys_is_refused`
`verified-by: bravebot_config::keys::no_file_is_no_keys`
`verified-by: bravebot_config::keys::a_key_json_escapes_is_read_back_unchanged`
`verified-by: bravebot_tui::hidden::enter_takes_what_was_typed_and_backspace_takes_one_off`
`verified-by: bravebot_tui::hidden::escape_and_control_c_stop_without_a_key`
`verified-by: bravebot_tui::hidden::a_release_and_a_control_letter_type_nothing`
`verified-by: bravebot_tui::hidden::control_u_starts_the_key_again`
`verified-by: bravebot_tui::hidden::a_character_typed_with_altgr_is_part_of_the_key`
`verified-by: bravebot_tui::hidden::a_key_longer_than_the_room_made_for_it_is_kept_whole`
`verified-by: bravebot_tui::hidden::echo_is_off_before_the_question_is_written`
`verified-by: bravebot_tui::hidden::nothing_is_asked_where_echo_cannot_be_turned_off`
`verified-by: bravebot_cli::main::a_definition_is_refused_where_nothing_would_work_under_it`
`verified-by: bravebot_cli::running::auth_login_naming_no_way_is_refused_where_nobody_can_pick_one`
`verified-by: bravebot_cli::running::auth_refuses_what_names_no_way_to_sign_in`
`verified-by: bravebot_cli::running::auth_login_in_an_incognito_session_refuses_what_its_command_refuses`
`verified-by: bravebot_cli::running::auth_login_bedrock_is_refused_where_no_aws_account_is_configured`
`verified-by: bravebot_cli::running::auth_login_bedrock_signs_in_to_every_profile_and_names_the_one_that_failed`
`verified-by: bravebot_cli::running::auth_login_bedrock_records_the_opt_in_once_its_account_signs_in`
`verified-by: bravebot_cli::running::auth_login_bedrock_records_the_opt_in_where_only_a_checkout_turns_it_on`
`verified-by: bravebot_cli::running::auth_login_bedrock_signs_in_only_a_provider_block_where_no_tier_names_a_model`
`verified-by: bravebot_cli::running::auth_login_bedrock_in_an_incognito_session_records_nothing`
`verified-by: bravebot_cli::running::auth_login_bedrock_leaves_a_settings_file_it_cannot_record_in_as_it_is`
`verified-by: bravebot_cli::running::auth_login_import_is_the_import_and_refuses_where_it_does`
`verified-by: bravebot_cli::running::auth_login_gateway_is_refused_before_a_key_is_asked_for`
`verified-by: bravebot_cli::running::auth_logout_gateway_forgets_the_key_named_in_an_incognito_session`
`verified-by: bravebot_cli::auth::the_google_way_is_listed_by_number_and_word_and_names_gemini_and_the_cli`
`verified-by: bravebot_cli::running::auth_login_list_shows_google_held_where_the_cli_gives_a_token`
`verified-by: bravebot_cli::running::auth_login_google_signs_in_with_the_cli_and_records_the_project_and_no_key`
`verified-by: bravebot_cli::running::auth_login_google_is_refused_without_a_terminal_and_while_incognito_before_the_cli_starts`
`verified-by: bravebot_cli::running::auth_logout_google_removes_the_recorded_block_and_leaves_the_cli_sign_in`
`verified-by: bravebot_cli::running::auth_logout_google_ends_the_cli_sign_in_only_on_a_yes`
`verified-by: bravebot_cli::running::auth_status_and_logout_gateway_do_not_repeat_a_word_after_the_id`
`verified-by: bravebot_cli::running::auth_login_chatgpt_is_refused_before_a_browser_opens_where_it_cannot_be_done`
`verified-by: bravebot_cli::running::auth_logout_chatgpt_forgets_the_sign_in_and_only_that_one`
`verified-by: bravebot_cli::xai_sign_in::auth_login_xai_is_refused_before_a_code_is_asked_for_where_it_cannot_be_done`
`verified-by: bravebot_cli::xai_sign_in::auth_logout_xai_forgets_the_sign_in_and_only_that_one`
`verified-by: bravebot_cli::xai_sign_in::the_list_of_ways_names_xai_and_says_signed_in_only_where_a_sign_in_is_stored`
`verified-by: bravebot_agent::key_entry::a_gateway_key_is_added_beside_the_others_and_an_unreadable_file_is_left`
`verified-by: bravebot_agent::key_entry::a_block_is_recorded_once_and_not_over_an_entry_the_person_wrote`
`verified-by: bravebot_agent::key_entry::only_a_variable_set_to_something_is_in_force`
`verified-by: bravebot_ui_bridge::key_entry_tests::a_known_service_gets_its_block_recorded_with_its_key`
`verified-by: bravebot_ui_bridge::key_entry_tests::a_block_that_cannot_be_recorded_is_refused_before_the_key`
`verified-by: bravebot_ui_bridge::key_entry_tests::a_configured_gateway_says_its_host_and_the_variable_that_wins`
`verified-by: bravebot_ui_bridge::key_entry_tests::a_request_names_brave_or_a_gateway_with_its_id`
`verified-by: bravebot_ui_bridge::accounts::the_window_stores_a_typed_key_and_says_nothing_of_it`
`verified-by: bravebot_cli::auth::the_gateway_line_names_gemini_on_google_vertex_ai`
`verified-by: bravebot_cli::auth::google_vertex_with_no_project_is_stored_with_the_express_block`
`verified-by: bravebot_cli::auth::google_vertex_with_a_project_is_recorded_with_its_project_and_location`
`verified-by: bravebot_cli::auth::no_project_is_asked_for_beside_another_service_or_a_block_naming_vertex_ai`
`verified-by: bravebot_cli::auth::a_project_or_location_vertex_ai_cannot_be_reached_with_is_refused_before_the_key`
`verified-by: bravebot_cli::auth::the_input_ending_at_the_project_question_stores_and_records_nothing`
`verified-by: bravebot_cli::auth::google_vertex_the_environment_configures_is_stored_a_key_and_given_no_block`
`verified-by: bravebot_cli::auth::an_entry_that_configures_no_vertex_service_is_refused_before_a_project_is_asked_for`
`verified-by: bravebot_cli::auth::an_unreadable_file_of_keys_is_refused_before_a_vertex_project_is_asked_for`
`verified-by: bravebot_cli::auth::google_vertex_is_not_offered_where_the_machine_level_layer_names_the_gateways`
`verified-by: bravebot_cli::auth::a_key_stored_for_google_vertex_is_replaced_only_on_a_yes_and_its_block_is_recorded`
`verified-by: bravebot_cli::running::auth_logout_gateway_forgets_a_key_stored_for_google_vertex_naming_its_host`
`verified-by: bravebot_agent::accounts::google_vertex_is_offered_once_in_express_mode_and_not_under_a_machine_level_list`
`verified-by: bravebot_agent::accounts::a_key_stored_for_google_vertex_is_said_to_work_at_the_host_its_block_or_express_mode_names`
`verified-by: bravebot_agent::key_entry::a_service_whose_block_states_a_project_is_not_ready_for_a_caller_that_asks_for_none`
`verified-by: bravebot_ui_bridge::key_entry_tests::vertex_ai_no_entry_names_is_refused_before_the_key_and_one_an_entry_names_is_stored`
`verified-by: bravebot_config::provider::the_entry_a_sign_in_records_reaches_the_host_it_names`
`verified-by: bravebot_config::lib::the_settings_and_key_a_vertex_sign_in_writes_resolve_the_model_with_no_configuration`
`verified-by: bravebot_tui::inline_select::navigation_moves_clamps_and_confirms`
`verified-by: bravebot_cli::running::auth_login_interactive_selection_dispatches_nondefault_way`
`verified-by: bravebot_cli::running::auth_login_gateway_interactive_selection_stores_key_under_selected_id`
`verified-by: bravebot_cli::running::auth_login_gateway_cancel_in_interactive_list_writes_nothing`
`verified-by: by-construction (the main process is not a crate this workspace compiles, so ui/scripts/key-entry.test.mjs drives its own key gate with a stand-in bridge and key window: an ask is dropped for a way that takes no key, a foreign sender, an unfocused window, a row the bridge does not mark as taking a key, a second ask while a key window is open and in the seconds after a cancel; the bridge is asked before anything is typed; whether to replace comes from the bridge and not the page; the key goes to the bridge alone and the page is told only how the key window ended; a refusal keeps the key window open; and closing it, the main window closing or quitting stores nothing; make check-ui runs the test)`

<a id="CLI-19"></a>
### CLI-19: `--system-prompt` and `--append-system-prompt` put a person's own words in the planner's system prompt for one run

`--system-prompt <prompt>` replaces the opening of the planner's system prompt, the paragraph that
says what kind of assistant it is, and nothing after it. `--append-system-prompt <prompt>` adds the
words as the last standing source, after the project's `AGENTS.md` ([INSTR-10](instructions.md#INSTR-10)).
Each may be given without the other or with it. They apply to an interactive session, a session in
lines (CLI-14) and a one-shot run, and they combine with `--agent`, `--plain`, `-p`, `--json`,
`--resume`, `--continue` and `--fork`. Both are taken out of the arguments before anything
dispatches on them, as `--agent` is.

What stays when the opening is replaced is everything the opening is not: what teaches the planner to
treat what a tool returns as data, what a person is to be told, the facts about the machine, the
mode, the goal of a `/goal` round and the standing instructions. Those are not the person's to
rewrite with a flag, and the clauses that depend on them ([GOAL-14](goal.md#GOAL-14),
[INSTR-5](instructions.md#INSTR-5), [INSTR-9](instructions.md#INSTR-9)) keep holding.

The words apply to every turn of the run: typed lines, `/loop` ticks and `/goal` rounds. A delegate
receives the appended words and not the replaced opening. Nothing else reads either: not the aside,
the summariser, the goal judge, the classifier that vets a slot, a processor or the planner of a
manifest run.

The words grant nothing. A write is still put to the person where it would have been, and plan mode
still refuses it. The record of a session stores no system prompt, so a resume without the flag runs
without the words, and the first turn whose system prompt differs from the recorded turns' pays for
a cache miss.

The flags are refused, with the status for an argument (CLI-6), when no words follow them, when the
words are blank, and when they open with `-` and hold no whitespace, since that is the next flag:
taken as the words, `--json` would be removed and the run would answer in the other format. A
sentence that opens with `-` holds a space and is words. If a flag is given twice, the last is used.
They are refused with `--mode manifest`, and with `doctor`, `bug-report`, `auth`, `mcp`, `permissions`,
`stats`, the retired `import-leo-creds` ([PREM-15](premium-credentials.md#PREM-15)), `import-providers`,
`completion`, `shell-init` and `acp`, which start neither a session nor a task. A refusal writes the
result object of CLI-12 if one was asked for, sends nothing, and says why through the catalogue
([LOCALE-2](localization.md#LOCALE-2)).

**Why.** A person running bravebot from a script or a wrapper has words of their own that the
planner should carry, and with only `AGENTS.md` the words have to be written to a file in the
project first. The words are not labelled, for the reason the user's own message is not: the person
who typed the flag is the person the planner works for ([LABEL-8](labels.md#LABEL-8)).

Replacing only the opening is what keeps the flag from turning the quarantine off. The paragraph
that teaches the planner that a tool's output is data is not in the opening, so a persona cannot
remove it.

**Known costs.** `--append-system-prompt "$(cat notes.md)"` gives the file's bytes the authority of
the person who typed the flag, whatever the file holds and whoever wrote it. Content that should not
have that authority is passed as piped input (CLI-3), which is quarantined. There is no settings
key, no slash command that takes words (`/style` picks a built-in one, the person's own file or a project's the trust map vouches for, [INSTR-12](instructions.md#INSTR-12)), no tool and no `--system-prompt-file`, so words a checkout always wants are
written in its `AGENTS.md`. `auth` is refused as well as the commands that read no words at all,
because no part of `auth` would use them.

`verified-by: bravebot_cli::main::the_system_prompt_flags_are_taken_out_with_the_words_they_gave`
`verified-by: bravebot_cli::main::the_last_system_prompt_named_is_the_one_used`
`verified-by: bravebot_cli::main::a_system_prompt_flag_with_no_words_is_refused`
`verified-by: bravebot_cli::main::words_that_open_with_a_dash_are_taken_when_they_are_a_sentence`
`verified-by: bravebot_cli::main::the_system_prompt_flags_are_refused_where_nothing_would_use_them`
`verified-by: bravebot_cli::running::a_session_in_lines_sends_the_system_prompts_with_a_typed_line`
`verified-by: bravebot_cli::running::a_run_given_system_prompts_sends_them_and_keeps_the_rest_of_the_system_prompt`
`verified-by: bravebot_cli::running::a_system_prompt_flag_with_no_words_exits_with_the_argument_status`
`verified-by: bravebot_cli::running::a_manifest_run_is_refused_the_system_prompt_flags`
`verified-by: bravebot_cli::running::a_command_that_runs_no_turn_is_refused_the_system_prompt_flags`
`verified-by: bravebot_agent::turn::a_replaced_opening_takes_the_place_of_the_opening_alone`
`verified-by: bravebot_agent::turn::words_that_allow_writes_allow_none`
`verified-by: bravebot_tui::app::tests::remainder::a_session_keeps_the_system_prompt_words_it_started_with_through_every_turn`

<a id="CLI-20"></a>
### CLI-20: `completion <shell>` prints a completion script and does nothing else

`bravebot completion bash`, `zsh` or `fish` writes a script to stdout that completes the
subcommands, the words after `auth`, `mcp`, `permissions` and `completion`, and every flag in the usage table.
Anything else completes as a file path. The script is the whole of stdout and stderr is empty:
CLI-5 says stdout carries the reply, and for this command the script is the reply.

The command makes no request and reads and writes nothing under `~/.bravebot`. The scripts are
built from fixed lists in the program, so the output is the same wherever the command runs, and the
script completes names bravebot defines and never a value read from a directory: no session id, no
definition name, no model name. A command line with no shell, a shell this build has no script for
or any argument after the shell is refused with the status for an argument (CLI-6), prints nothing
on stdout and says why through the catalogue ([LOCALE-2](localization.md#LOCALE-2)). `--agent`, `--system-prompt` and `--append-system-prompt` are refused with `completion`, as
with the other commands that start neither a session nor a task.

**Why.** A person who cannot remember a flag's spelling opens `--help` to find it, and a shell can
offer it on Tab. A script that read the state directory would start a process that reads private
files on every keypress, and a completed session id or definition name would put text from a
workspace into the person's command line, so the script completes only what the program itself
names.

**Known costs.** The lists are written out beside the usage table rather than generated from it,
so adding a flag takes two edits. The test that reads `--help` and compares it with each script is
what fails when they differ. Session ids are not completed.

`verified-by: bravebot_cli::running::a_completion_script_names_every_command_and_flag_the_usage_table_lists`
`verified-by: bravebot_cli::running::a_completion_script_reads_and_writes_nothing_under_the_home`
`verified-by: bravebot_cli::running::a_completion_with_no_script_to_print_is_refused_with_the_argument_status`
`verified-by: bravebot_cli::running::completion_refuses_the_agent_and_prompt_flags_behind_a_leading_sandbox_flag`
`verified-by: bravebot_cli::running::the_bash_script_completes_commands_subcommands_and_flags_by_position`
`verified-by: bravebot_cli::main::a_definition_is_refused_where_nothing_would_work_under_it`
`verified-by: bravebot_cli::main::the_system_prompt_flags_are_refused_where_nothing_would_use_them`

<a id="CLI-21"></a>
### CLI-21: `--advisor <name>` offers the planner a second model to consult

`--advisor <name>` names the model the `advisor` tool asks for one run, in the words `--model`
takes, tier words included. Without it the planner is offered the model the `advisorModel` setting
names, if any ([ADVISOR-8](tools/advisor.md#ADVISOR-8)), and otherwise no such tool. The flag
outranks the setting. The flag is refused
before the run starts when it has no name after it, when the name is blank, when the machine-level
settings refuse the model, when nothing is configured to serve it, and with `--mode manifest`,
which has no planner to ask. What the tool then does is [tools/advisor.md](tools/advisor.md).

**Why.** A blank name is refused for the reason a blank `--model` is: a script that computed an
empty variable asked for an advisor, and running without one would not say so. The refusal for a
model the machine refuses is made before the first round so that a run never starts with an advisor
its first question could not reach.

`verified-by: bravebot_cli::main::an_advisor_flag_names_the_model_the_planner_may_consult`
`verified-by: bravebot_cli::main::a_blank_advisor_is_refused_rather_than_read_as_no_choice`
`verified-by: bravebot_cli::main::an_advisor_the_managed_settings_refuse_is_refused_before_the_run`
`verified-by: bravebot_cli::running::an_advisor_nothing_serves_is_refused_before_the_run`
`verified-by: bravebot_cli::running::an_advisor_is_refused_with_a_manifest_run`

<a id="CLI-22"></a>
### CLI-22: `--safe` starts a run that loads none of a person's own customizations

`--safe` starts a session, a resumed session, a session in lines or a one-shot run that does not read
the person's hooks, skills, delegate definitions, MCP server requests or `AGENTS.md`, in the
person's own directory or in the project. The program's own skills and delegate kinds stay. What
the command line itself names stays too: the model, `--system-prompt`, `--append-system-prompt`,
`--settings` and the definitions of `--agents` (CLI-50). Sign-in, the model, permission rules, the trust map and credential protection apply
as they do without the flag, so the flag only removes. Once, before the first turn, it says what was
not loaded.

It is taken out of the line wherever it stands, as `--incognito` is, and is not read as part of a
task. It is refused with `--bg`, which starts the session in another process that would not carry it.

**Why.** When a session misbehaves, the first question is whether the person's own configuration is
the cause, and the answer should not take editing five files and putting them back. A mode that
loaded fewer things but also loosened a rule would be a second way to widen a session, so none of
what it leaves out is permission: nothing is added to what the planner may do.

`verified-by: bravebot_cli::running::a_safe_run_loads_none_of_the_customizations_a_plain_one_loads`
`verified-by: bravebot_cli::running::a_run_without_the_safe_flag_says_nothing_of_safe_mode`
`verified-by: bravebot_cli::running::a_safe_session_sends_no_agents_file_from_its_checkout_a_plain_one_sends`
`verified-by: bravebot_cli::main::the_safe_flag_is_taken_out_wherever_it_appears`
`verified-by: bravebot_agent::safe::a_safe_session_carries_no_stale_sentence_from_the_projects_agents_file`
`verified-by: bravebot_agent::safe::a_safe_session_keeps_only_the_definitions_of_the_command_line`

<a id="CLI-23"></a>
### CLI-23: `auth status` says whether a sign-in is usable, and its exit status says it too

`bravebot auth status [brave|bedrock|gateway [id]|chatgpt|xai|google]` reads what a turn reads, writes nothing, and
prints one line per sign-in: `brave`, `bedrock` for the default AWS profile or `bedrock <profile>`,
`gateway <id>`, `chatgpt`, `xai` and `google`. Each line is one of:

- **signed in**, with a detail. For Brave it is that a premium key is stored and is sent to Brave's
  premium service alone, and never the key. For an AWS account it is that the session gives
  credentials, asked of the AWS CLI without starting a sign-in. For a gateway it is where a key is found, never what it
  is. For ChatGPT it is the instant the access token expires, and a token past it is still signed in, since
  the next request replaces it ([CHATGPT-11](chatgpt-sign-in.md#CHATGPT-11)). For xAI it is the same instant, and
  that the access token is sent to `api.x.ai` alone and the refresh token to `auth.x.ai` alone
  ([XAI-9](xai-sign-in.md#XAI-9)). For Google it is that a sign-in of bravebot's own is held and its file can be read, with the instant
  the access token expires, or else that the Google Cloud CLI gives an access token, asked
  for with `gcloud auth application-default print-access-token`, and never the token, the client or the account.
- **not signed in**, with the way to sign in: no premium key is stored, or this machine has nowhere
  to keep one, the AWS session has lapsed, a gateway has no key, or the Google Cloud CLI gives no token
  (`bravebot auth login google`) or no `google-vertex` block or `GOOGLE_CLOUD_PROJECT` names a project it signs in.
- **unusable**, with the reason and remedy, where signing in again does not fix it: a premium key
  file that cannot be read, which the line names; the AWS CLI missing or the profile unknown; a file of gateway keys that cannot be read; a ChatGPT or xAI
  sign-in file that cannot be read or is another version's; the Google Cloud CLI missing, or one that does
  not answer within twenty seconds.

A gateway whose block names nowhere for a key to live needs none and is signed in. A known service
no block names is asked about where it is named, and where no id is named, where a key is stored for
it. It is not signed in, since a session sends it nothing: the line says that no key is stored for
it, or that a key is stored and no block names it, and names the command that signs in, which
records the block ([CLI-18](#CLI-18)). With no id and nothing to ask about, the one line says that
no gateway key is stored. Google Vertex AI is asked about the same way where no block names it. An express
block of it names no credential and is not signed in while no key is stored, since the service refuses a
request with none, where a block of another gateway naming no credential is signed in. A block that
states a project and names no credential is signed in, since a request to it is signed by the Google
Cloud CLI when no key is found ([BACKEND-65](backends.md#BACKEND-65)). A project the environment names
alone, or a block whose `env` names `GOOGLE_API_KEY` while it is unset, is not signed in although the CLI
would sign a request, because the listing does not ask the CLI. A gateway whose block names an `options.keyFile` that gives no key, where
no variable and no stored key gives one, is not signed in, since a session refuses the request: the
line says that the file the setting names gives no key and that storing a key with
`bravebot auth login gateway <id>` makes the stored key win over the file, and it names no path and
nothing the file holds. A configuration
that cannot be read is reported as unusable on the lines it blocks.

With no way named, brave, bedrock, gateway, chatgpt, xai and google are asked about. The command exits 0 if any sign-in is usable, since
nobody holds every way and a script asking whether bravebot can run is asking about the set. With a
way named, it exits 0 only if every sign-in under it is usable. Otherwise it exits with the
configuration status where a configuration could not be read, and the failure status
([CLI-6](#CLI-6)) where not, after the lines, saying which. `import` is refused with the argument
status, since it keeps no sign-in. So are an unknown way, an option, and a word after the way, or
after the id; a word after a gateway's id is not repeated, as `login` does not repeat it, since it
is most likely the key ([CRED-24](credential-protection.md#CRED-24)). An id the sign-in does not
offer ([CLI-18](#CLI-18)) is refused naming the ids it does and not the word given
([CRED-24](credential-protection.md#CRED-24)), and where the machine-level layer names the gateways
the refusal names that file as what decides them; where that layer names none it is the
configuration status.

It is allowed in an incognito session, since it writes nothing.

Where a Google sign-in file is held, whether or not it can be read, `auth status google` lists the row for that
sign-in alone and does not ask the CLI or list its row, since a turn never uses the CLI then
([BACKEND-65](backends.md#BACKEND-65)); it exits 0 where that sign-in is usable. Where none is held it lists a
row saying so, then the CLI row as described next. The Google line asks the Google Cloud CLI for a token and never for a login, so it starts no browser, and it
asks only where a `google-vertex` block or `GOOGLE_CLOUD_PROJECT` names a project with no key that resolves,
the state in which a turn asks the CLI too ([BACKEND-65](backends.md#BACKEND-65)); with none, no program
is started. A CLI that does not answer is reported as unusable after the wait. The `gateway google-vertex` line
for a block that states a project and names no key is signed in, as the paragraph on gateways says, and does not
ask the CLI.

No line carries a credential, a token, an account id, or content from the workspace: only
counts, ids the person wrote in settings, and fixed sentences
([AGENTS.md](../../agents/AGENTS.md)).

**Why.** `doctor` runs every check and reports each sign-in inside a longer report, so it gives a
script, or a person confirming that a sign-in worked, no short answer and no exit status that means
signed in. A sign-in nobody made is reported as not signed in, where a turn says nothing about it,
because here the person asked. Any-of for the set and all-of for a named way is so that the same
command serves a script that wants to know whether to start and one that wants to know whether a
particular sign-in worked.

`verified-by: bravebot_cli::running::auth_status_brave_with_no_key_is_not_signed_in_and_exits_nonzero`
`verified-by: bravebot_cli::running::auth_status_brave_reports_a_stored_key_without_the_key`
`verified-by: bravebot_agent::accounts::the_brave_key_stands_as_its_file_does`
`verified-by: bravebot_cli::running::auth_status_gateway_says_where_a_key_is_found_and_never_what_it_is`
`verified-by: bravebot_agent::accounts::a_key_file_that_gives_no_key_is_not_signed_in_and_one_that_does_is`
`verified-by: bravebot_cli::running::auth_status_gateway_with_an_unreadable_file_of_keys_is_unusable`
`verified-by: bravebot_cli::running::auth_status_gateway_naming_no_credential_is_signed_in`
`verified-by: bravebot_cli::running::auth_status_gateway_asks_about_a_known_service_no_block_names`
`verified-by: bravebot_cli::running::auth_status_gateway_asks_about_google_vertex_where_no_block_names_it`
`verified-by: bravebot_agent::accounts::google_vertex_stands_as_its_key_is_found`
`verified-by: bravebot_cli::auth::a_known_service_no_block_names_is_not_signed_in_whether_or_not_a_key_is_stored`
`verified-by: bravebot_cli::auth::without_a_name_a_known_service_is_asked_about_only_where_a_key_is_stored_for_it`
`verified-by: bravebot_cli::auth::status_refuses_an_id_the_sign_in_does_not_offer_and_names_the_ids_it_does`
`verified-by: bravebot_cli::running::auth_status_gateway_refuses_an_id_that_names_none_without_repeating_it`
`verified-by: bravebot_cli::running::auth_status_and_logout_gateway_do_not_repeat_a_word_after_the_id`
`verified-by: bravebot_cli::running::auth_status_with_no_way_named_succeeds_when_any_sign_in_is_usable`
`verified-by: bravebot_cli::running::auth_status_where_the_configuration_cannot_be_read_is_a_configuration_failure`
`verified-by: bravebot_cli::running::auth_status_refuses_what_asks_about_no_sign_in`
`verified-by: bravebot_cli::running::auth_status_bedrock_asks_the_aws_cli_without_signing_in`
`verified-by: bravebot_cli::auth::the_verdict_asks_all_of_a_named_way_and_any_of_the_rest`
`verified-by: bravebot_cli::auth::a_lapsed_aws_session_is_not_signed_in_and_a_missing_cli_is_unusable`
`verified-by: bravebot_cli::running::auth_status_google_asks_the_cli_for_a_token_without_signing_in`
`verified-by: bravebot_cli::google_sign_in::status_reports_the_held_sign_in_and_logout_removes_it`
`verified-by: bravebot_agent::accounts::a_held_google_sign_in_is_listed_without_the_cli_row`
`verified-by: bravebot_cli::auth::a_google_line_is_a_fixed_sentence_naming_the_remedy_and_nothing_the_cli_wrote`
`verified-by: bravebot_agent::accounts::the_google_cloud_sign_in_stands_as_the_cli_answers_and_only_where_a_turn_asks_it`
`verified-by: bravebot_agent::accounts::a_google_cloud_cli_that_never_answers_is_reported_as_timed_out_and_one_that_does_as_it_did`
`verified-by: bravebot_agent::accounts::the_google_cloud_cli_is_asked_only_where_its_row_is_asked_for_and_the_check_is_not_skipped`
`verified-by: bravebot_cli::running::auth_status_chatgpt_reports_the_expiry_and_nothing_that_could_sign_a_request`
`verified-by: bravebot_cli::xai_sign_in::auth_status_xai_reports_the_expiry_and_nothing_that_could_sign_a_request`

<a id="CLI-24"></a>
### CLI-24: `--json-stream` writes one event per line as the run goes, then the result object

A one-shot run given `--json-stream` is a `--json` run (CLI-12) that also writes an object, on one
line, to stdout as each of these happens, in the order they happen:

- a tool call finishes: `event` is `call`, with `tool`, `target` and `refused` as CLI-12 gives them
  for each entry of `calls`;
- a gate refuses something: `event` is `refusal`, with `gate`, `principle` and `reason` as CLI-12
  gives them for each entry of `refusals`;
- a task another depends on ends: `event` is `dependency_progress`, with `dependent`,
  `dependency`, `status`, `attempt` and `source` as CLI-12 gives them for each entry of
  `dependency_progress`;
- the run's cumulative token usage changes, which is when a model request finishes: `event` is
  `usage`, with `tokens` holding the counts CLI-12 gives under that name. A report that leaves the
  counts as they were is not an event. The event of a finished model request also holds `request`,
  an object of that request's own `input` (the prompt it sent, the cache read and written figures
  included), `output`, `cache_read` and `cache_written`, `cache_written_1h` (of `cache_written`, what
  the service wrote for the one-hour lifetime, which it charges above the five-minute rate, and 0 where
  the service states no split, [BACKEND-31](backends.md#BACKEND-31)), `delegate_depth` where a delegate made
  the request (1 for one the turn spawned), and `since_previous_request_ms` for every request but
  the first of the turn; `tokens` stays the cumulative counts. `since_previous_request_ms` is the
  whole milliseconds from the end of the latest earlier request of the turn, a delegate's included
  because the turn and its delegates share one prompt cache, to the start of this one. It is 0
  where the two overlapped, it is left out for the turn's first request and not written as 0, and it
  is not the gap between two turns of a run given `--input-format lines`, whose first request has
  none. The driver measures it from its own clock at the moments each request starts and ends, so
  nothing a model wrote reaches it and nothing a request does depends on it. A request that failed,
  and a request with no clock reading, reports no value and does not move the latest request end
  that the next request is measured from. A request that
  leaves the cumulative counts unchanged, such as all-zero usage from a backend that reports none,
  produces no usage event, so the requests the stream holds are the ones that moved the totals.

The last line is the result object of CLI-12, byte for byte what `--json` writes for the same run.
A run given `--input-format lines` runs several turns and writes one result object for each, after
the events of that turn (CLI-36). It has no `event` field, so a caller tells it from an event by
that. Every event carries the
`schema` number of CLI-12 and its add-only rule: within one number a field may be added to an event,
and an event kind may be added, and neither is removed, renamed or given a different meaning.

An event holds only fields the result object already holds, so none carries content the driver has
not already released to that object: a tool is named as the driver matched it, and what a call acted
on is the name it was given. A run that stops before any of those happens writes the result object
alone. Stdout holds nothing but these lines, and progress, the message and the trail stay on stderr
as CLI-5 and CLI-12 say. A failed write to stdout is dropped, so a caller that stopped reading does
not stop the run.

**Why.** The result object exists only when the run ends, so a CI wrapper or an editor cannot show
progress, cannot tell a hung run from a slow one, and learns nothing of a run that is killed. The
events are the same facts the object lists, written when they are known, so a caller that follows
the stream and a caller that waits for the last line read the same fields.

A separate flag rather than a change to `--json`, because a caller written against one object per run
would otherwise receive several lines it never expected.

`verified-by: bravebot_cli::running::a_stream_writes_each_event_as_it_happens_and_ends_on_the_result_object`
`verified-by: bravebot_cli::progress::each_request_usage_event_carries_that_requests_own_figures_and_not_the_cumulative_ones`
`verified-by: bravebot_agent::turn::each_request_of_a_turn_is_reported_with_its_own_cache_read_and_written_figures`
`verified-by: bravebot_agent::shared::a_request_records_the_time_since_the_previous_request_of_the_turn_or_any_delegate`
`verified-by: bravebot_cli::running::each_turn_of_a_run_reading_lines_measures_request_timing_from_its_own_first_request`
`verified-by: bravebot_agent::shared::the_outermost_handles_request_reading_is_the_one_that_reaches_the_reporter`
`verified-by: bravebot_agent::request_end_boundary::a_requests_interval_ends_where_the_backend_returned_and_not_after_the_work_that_follows`
`verified-by: bravebot_cli::running::a_streamed_run_that_stops_before_the_turn_writes_only_the_result_object`
`verified-by: bravebot_cli::json::an_event_carries_the_fields_the_result_object_carries_for_the_same_thing`
`verified-by: bravebot_cli::json::a_refusal_is_streamed_when_the_gate_takes_it`
`verified-by: bravebot_cli::json::a_run_without_a_stream_writes_no_events`
`verified-by: bravebot_cli::json::a_settled_dependency_is_streamed_and_listed_in_the_result_object`

<a id="CLI-25"></a>
### CLI-25: a one-shot run is written down, and `--resume` and `--continue` carry one on with a task

A one-shot run in the default turn mode writes a session record when its turn ends, as an ordinary
session does ([SESSION-1](sessions.md#SESSION-1)), unless `--incognito` is given
([INCOG-3](incognito.md#INCOG-3)). A run that failed writes none. The result object of CLI-12
carries the record's id in `session`, and carries `null` where the run wrote none. Where it wrote
a record it appends the turn's trail to the session's trail file beside it, as an ordinary session
does ([TRACE-5](trace.md#TRACE-5)), so the gates' decisions are readable after the run ends and
not only under `--trace`.

`--resume <id>` and `--continue` given with a task, in either order (`-p "task" --resume <id>` and
`--resume <id> -p "task"`), run the task as one more turn over that record's conversation and write
the record back with the turn added. The turn adds a rewind point behind the ones the record held,
as a turn in a session does ([SESSION-19](sessions.md#SESSION-19)), so `/undo` in the session
resumed next takes back this turn alone, on disk and in the conversation. A program the turn runs,
and a language server the session started, is recorded on each of those points as something a
rewind cannot put back. Everything else in the record stays as it was read. The run is a one-shot
run in every other respect, so the refusals of CLI-1 hold and nothing is asked. What the
session's person vouched for in the trust map comes back, as it does in a session. The commands
they vouched for do not, and the record keeps them for the session that is next resumed
interactively.

A resumed run shows the planner what a resumed session shows it ([SESSION-2](sessions.md#SESSION-2)):
quarantined content stays a reference, and the references are named as no longer naming anything.
A turn after piped input (CLI-3) is therefore given no byte the first turn was not given.

The flags are refused with the status for an argument (CLI-6), before anything is sent, when no id
follows `--resume`, when the id or the directory's latest session names no record, when the record
is a manifest run ([SESSION-10](sessions.md#SESSION-10)) or a session a background process is
running ([BG-9](background-sessions.md#BG-9)), and with `--mode manifest`. A continued run works
under the definition the record names, and a `--agent` given with the flag names one in place of it
(CLI-17). The result object names the definition in `agent`, and the record names it for the next
run. `--resume` and `--continue` with no task open the session
interactively, and a session in lines writes no record (CLI-14).

**Why.** A script chaining a review, a fix and a summary has to restate everything each time while a
one-shot run starts empty and leaves nothing to start from. Reading the id out of the result object
is the only way a script learns which session to name, so a run that wrote a record and did not say
so would be no better than one that wrote none.

The conversation comes back through the same restore an interactive resume uses, so a rule about
what a planner may be shown is held in one place and a continued one-shot run cannot be shown more
than an interactive one would.

The record carries the turn's timing under its number ([SESSION-12](sessions.md#SESSION-12)), as a
turn in a session does, and a continued run adds its own entry beside the earlier ones. The
session's start is when the run began, not when its record was written.

`--continue` and a failed run: the record of a run that failed is not written, so a continuation
after a failure carries on the last turn that completed. What the failed turn did to the working
directory is not in any record, and the result object of a failed run carries `null` for `session`.

A record is written by one process at a time ([SESSION-38](sessions.md#SESSION-38)). A continuation
holds the record from before the task is sent until its turn is written, and is refused before
anything is sent, with exit status 2, where another process holds it: a terminal or window that
resumed it, or a running background session ([BG-9](background-sessions.md#BG-9)).

`verified-by: bravebot_cli::running::a_one_shot_run_is_written_down_and_names_its_session`
`verified-by: bravebot_cli::running::a_one_shot_run_keeps_its_audit_trail_beside_the_record`
`verified-by: bravebot_cli::running::a_task_carries_on_the_session_it_names_and_not_the_newest`
`verified-by: bravebot_cli::running::a_task_continuing_the_latest_session_adds_a_turn_to_its_record`
`verified-by: bravebot_cli::running::a_continued_run_is_never_shown_the_bytes_an_earlier_pipe_carried`
`verified-by: bravebot_cli::running::an_incognito_run_is_not_recorded_and_cannot_be_continued`
`verified-by: bravebot_cli::running::an_incognito_run_over_a_record_leaves_the_record_and_its_trail_as_they_were`
`verified-by: bravebot_cli::running::a_refused_continuation_writes_nothing_under_the_sessions_directory`
`verified-by: bravebot_cli::running::a_one_shot_run_records_its_timing_and_when_it_began`
`verified-by: bravebot_cli::running::a_task_that_cannot_carry_on_a_session_is_refused_before_anything_is_sent`
`verified-by: bravebot_cli::running::a_task_naming_a_manifest_record_is_refused_before_anything_is_sent`
`verified-by: bravebot_cli::running::a_record_a_running_session_holds_is_not_resumed`
`verified-by: bravebot_cli::running::a_record_a_terminal_holds_is_not_resumed_or_started_again`
`verified-by: bravebot_cli::main::a_resume_with_a_task_after_it_runs_the_task_and_one_without_opens_the_session`
`verified-by: bravebot_cli::main::a_task_may_name_the_session_it_carries_on_before_or_after_it`
`verified-by: bravebot_cli::main::a_resume_naming_no_session_is_refused`
`verified-by: bravebot_session::sessions::continuing_a_record_adds_one_turn_and_leaves_what_it_held_as_read`
`verified-by: bravebot_session::sessions::continuing_a_record_with_no_history_gives_it_none`
`verified-by: bravebot_session::sessions::a_completed_turn_starts_over_when_the_conversation_got_shorter`
`verified-by: bravebot_cli::running::a_continued_task_adds_a_rewind_point_behind_the_ones_its_record_held`
`verified-by: bravebot_cli::running::a_continued_run_starts_from_the_trust_map_its_record_held`
`verified-by: bravebot_cli::running::a_failed_run_writes_no_record_and_a_continuation_carries_on_the_last_completed_turn`
`verified-by: bravebot_cli::running::a_continued_run_is_not_handed_the_commands_its_record_vouched_for_and_the_record_keeps_them`

<a id="CLI-26"></a>
### CLI-26: `--tools` and `--no-shell` offer the planner fewer tools for one run

`--tools <a,b,c>` offers the planner the tools it names and no others. `--no-shell` takes away `run`,
`read_output` and `job_output`, which are the tools that start a program and read what one printed.
Both apply to a session, a resumed session, a session in lines and a one-shot run, to every turn of
it and to every delegate it starts, and they may be given together. A tool both flags touch is
removed. The names are those of the tools a turn is offered, and `advisor`.

The flags only remove. A tool the settings, a definition or a delegate's kind already removed is not
offered, whatever the flag names. A call to a tool taken away is answered as a name nobody offered
is, whoever asks and whatever permission mode is in force, so `--dangerously-skip-permissions` does
not bring one back. A delegate is sent its parent's tool list, which the flags already limited, and a
call of its own to a tool taken away is refused by name as one its kind may not call
([DELEGATE-35](delegation.md#DELEGATE-35)). The description of `read_git` does not send the planner to `run` where it is gone. `--tools`
offers no tool of an MCP server, and no question about a server's tool list is put to the person.

Both are taken out of the arguments before anything dispatches on them. `--tools` is refused, with
the status for an argument (CLI-6), when no list follows it, when the list is blank, and when a name
in it is not a tool, so a typo is not read as a smaller list than its author meant. If it is given
twice, the last is used. Both are refused with `--mode manifest`, whose steps are planned and run
from the plan, with `--bg`, which starts the session in another process that would not carry them,
and with `doctor`, `update`, `auth`, `mcp`, `permissions`, `sessions`, `stats`, `schedule`, `skill`, `trigger`,
`attach`, `reply`, `logs`, `import-leo-creds`,
`import-providers`, `completion`, `shell-init` and `acp`, which start neither a session nor a task.
`bug-report` is not refused beside either flag.

**Why.** A harness running the agent on a shared machine needs to say what a run may reach without
editing settings, and a refusal that depends on a mode could be undone by a flag that stops the
asking. The flags remove tools and decide nothing from what a tool returns, so no content can widen
or narrow them.

`verified-by: bravebot_core::tool_set::an_allow_list_allows_what_it_names_and_no_other_tool`
`verified-by: bravebot_core::tool_set::no_shell_removes_the_program_tools_even_where_an_allow_list_names_them`
`verified-by: bravebot_cli::running::a_tools_list_offers_only_what_it_names_and_refuses_a_call_to_any_other`
`verified-by: bravebot_cli::running::a_no_shell_run_offers_no_program_tool_and_refuses_a_call_to_one`
`verified-by: bravebot_cli::running::a_delegate_is_limited_by_the_flags_the_run_was_given`
`verified-by: bravebot_cli::running::a_tools_list_offers_no_tool_of_an_approved_server`
`verified-by: bravebot_cli::running::a_tool_limit_that_limits_nothing_is_refused_by_name`
`verified-by: bravebot_cli::main::the_tool_limit_is_taken_out_wherever_it_appears`
`verified-by: bravebot_cli::running::the_tool_limit_is_refused_beside_each_command_that_starts_no_session_or_task`
`verified-by: bravebot_cli::main::the_commands_that_start_no_session_refuse_every_flag_that_shapes_one`
`verified-by: bravebot_cli::running::a_no_shell_run_does_not_send_the_planner_from_read_git_to_run`

<a id="CLI-27"></a>
### CLI-27: `--locked` starts a run that answers to the person's own settings and nothing in the checkout

`--locked` does everything `--safe` does (CLI-22). It also reads settings from only the person's own
file, the managed file and the file `--settings` names: the project and local layers of the working
directory are not read, so nothing a clone brought changes the run, a refusal it wrote included. It
refuses `--dangerously-skip-permissions` before any request is sent, with the status for an argument
(CLI-6), and makes the bypass mode unreachable in an interface session as `permissions.bypassUnreachable`
does (see [permission-modes.md](permission-modes.md)). A question nobody can answer is declined as CLI-1 says.

It is taken out of the line wherever it stands, as `--safe` is, and is refused with `--bg`, which
starts the session in another process that would not carry it.

**Why.** A harness running the agent on a shared machine needs one switch that says the checkout is
not the authority on how the run behaves. The flag removes what a run may read and refuses the one
flag that stops the asking, so it adds nothing to what the planner may do. It drops a checkout's own
`deny` and `ask` rules too: the answer for a checkout that is not trusted is the person's file and
the managed floor, not a partial read of it.

`verified-by: bravebot_cli::running::a_locked_run_reads_no_settings_layer_from_the_checkout`
`verified-by: bravebot_cli::running::a_locked_run_refuses_the_bypass_flag_and_a_background_start`
`verified-by: bravebot_cli::running::a_locked_run_loads_none_of_the_customizations_a_safe_one_leaves_out`
`verified-by: bravebot_config::locked::a_locked_process_makes_the_bypass_mode_unreachable_whatever_the_layers_said`

<a id="CLI-28"></a>
### CLI-28: `--output-schema` holds a one-shot run's reply to a JSON Schema the caller supplied

`--output-schema <path>` is valid with a one-shot run and names a file holding a JSON Schema. The
file is the person's, trusted as `--settings` is, and the planner never holds its path. The schema is
sent with every request the run's own turn makes to the backend as its `response_format`
(`json_schema`, named `reply`), since the request that produces the final reply cannot be told apart
beforehand. When the turn finishes, the reply is read as one JSON value, with nothing around it, and
held to the schema before anything is written.

A reply that conforms is written as it always is (CLI-5), and with `--json` the same value is also in
the result object's `structured` field (CLI-12), as JSON and not as a string. A reply that does not
conform ends the run on status 6, `BB1006` (CLI-6): stdout carries nothing, `structured` is `null`,
and the message names where the reply broke and which constraint, as a position the schema's own
`properties` and an array index give. It never contains a key or value the reply wrote.

The check covers `type`, `enum`, `const`, `properties`, `required`, `additionalProperties` as a
boolean, `items` as one schema, `minItems`, `maxItems`, `minLength`, `maxLength`, `minimum` and
`maximum`. A schema using any other keyword, or a covered one with a value it cannot take, is refused
when it is loaded, with the status for an argument (CLI-6), because a constraint the run did not hold
the reply to is the failure the flag exists to remove. `$schema`, `$id`, `title`, `description`,
`default` and `examples` constrain nothing and are accepted.

The flag is refused, with the status for an argument and before anything is sent, when no path
follows it, when the file cannot be read or is not a usable schema, with `--mode manifest` (a reply per
step and none for the run), and when the backend or model cannot honour a schema: Bedrock, and a
roster row that states its supported parameters without `structured_outputs` or `response_format`. A
row that states none is not refused, and the check after the turn is what holds there.

**Why.** A script that consumes a reply as data is parsing English with a regular expression. Asking
the service for the shape lowers how often the reply is wrong, and checking it is what makes a wrong
one a status a caller can branch on rather than a parse error three steps later.

`--output-repair 1` allows one request to rewrite a reply that does not match ([CLI-48](#CLI-48)).

The check is made on the finished text the driver already holds, and its answer reaches only an exit
status, one field and, with `--output-repair 1`, whether the one repair request of
[CLI-48](#CLI-48) is made and so which `reply` is written. A reply written by an untrusted page cannot
choose anything by being shaped one way or another: the first two hold nothing it wrote, and the repair
checks only a reply the planner could be shown ([LABEL-5](labels.md#LABEL-5)). Its message is built from
the schema's positions for the same reason.

A subset checked in full beats a larger one checked partly. No JSON Schema crate is a dependency, and
a regular-expression `pattern` would need one the dependency policy bans.

`verified-by: bravebot_agent::output_schema::a_reply_that_matches_comes_back_as_one_line`
`verified-by: bravebot_agent::output_schema::prose_is_not_a_value`
`verified-by: bravebot_agent::output_schema::each_constraint_names_where_it_was_broken`
`verified-by: bravebot_agent::output_schema::a_mismatch_never_carries_what_the_reply_spelt`
`verified-by: bravebot_agent::output_schema::a_keyword_outside_the_subset_is_refused_wherever_it_stands`
`verified-by: bravebot_agent::output_schema::a_delete_character_in_a_string_is_escaped_on_the_way_out`
`verified-by: bravebot_agent::turn::an_output_schema_is_requested_with_the_planners_request`
`verified-by: bravebot_agent::turn::without_an_output_schema_no_response_format_is_requested`
`verified-by: bravebot_aichat::protocol::a_schema_is_sent_as_the_response_format_this_protocol_names`
`verified-by: bravebot_tui::app::tests::remainder::a_schema_is_refused_only_where_the_roster_states_parameters_without_it`
`verified-by: bravebot_cli::main::an_output_schema_flag_naming_no_file_is_refused`
`verified-by: bravebot_cli::json::a_structured_reply_is_a_value_and_not_a_string`
`verified-by: bravebot_cli::running::a_reply_matching_the_output_schema_is_returned_as_a_value`
`verified-by: bravebot_cli::running::a_reply_off_the_output_schema_writes_nothing_to_stdout`
`verified-by: bravebot_cli::running::a_run_given_no_output_schema_has_a_null_structured_field`
`verified-by: bravebot_cli::running::an_output_schema_that_cannot_be_honoured_is_refused_before_the_run`

<a id="CLI-29"></a>
### CLI-29: `update` says the command that updates this copy, and runs one only for `--apply` on a copy a package database proves

`bravebot update` prints the command for the way this copy was installed: the npm package's line
for one the npm launcher started, the install script's own line for the binary that script
recorded putting there, the PowerShell install script's own line for the binary that script
recorded, `brew upgrade --cask bravebot` or `winget upgrade Brave.Bravebot` for one that
Homebrew or WinGet unpacked, and `sudo apt update && sudo apt upgrade bravebot` or
`sudo dnf upgrade bravebot` for the binary at `/usr/bin/bravebot` that apt or dnf owns
([UPDATE-2](updates.md#UPDATE-2)). A copy none of those put here, a build from source above all, is told
there is no update command for it and that a build is updated by building again; that is a success
rather than a failure, since nothing about the machine is wrong. The one argument it takes is
`--apply`, and any other word is refused with the status for an argument (CLI-6).

With no argument nothing is run or fetched, so the command is the same whether or not a newer
version has been published, and the output never names a version. The command is a literal per
installation and no part of it comes from a file, an environment variable or a response.

`bravebot update --apply` runs the update only for a copy proven to be the one apt or dnf
installed. The recognition above takes no part in it: `BRAVEBOT_INSTALLED_VIA`, the install
records and words in a path neither select nor permit anything. The proof is all of these:

- it is Linux, and the running executable is `/usr/bin/bravebot`;
- exactly one of the two databases says the package `bravebot` owns that path: `/usr/bin/dpkg-query
  --search` answering with that one line, so a diverted file is refused, or `/usr/bin/rpm --query
  --file`;
- the file is the one the package recorded. For apt, the package's `md5sums` lists
  `usr/bin/bravebot`, since `dpkg --verify` passes a file it holds no digest for, and
  `/usr/bin/dpkg --verify bravebot` succeeds printing nothing. For dnf, `/usr/bin/rpm --verify
  bravebot` succeeds printing nothing.

Those commands are started with no variable of the person's, since `DPKG_ADMINDIR` or `HOME` would
choose which database or configuration answers. What they print is compared with constants and is
not shown or kept.

A copy not proven is refused with the status for a failure, and nothing is run. A proven copy, on
a terminal for both stdin and stderr, is shown the path and the commands and asked; only `y` or
`yes` runs them, any other line or the end of input is a refusal with that status, and with no
terminal it is refused with the status for an argument. The commands are `/usr/bin/sudo
/usr/bin/apt-get update` then `/usr/bin/sudo /usr/bin/apt-get install --only-upgrade bravebot`,
or `/usr/bin/sudo /usr/bin/dnf upgrade bravebot`, with no part composed, and the first that fails
ends the run. They are given `TERM`, `LANG`, `LC_ALL` and the proxy variables, and a `PATH`
without the directories a stage may write. The answer is to this run and is not remembered, and
bravebot restarts nothing.

**Why.** How to update is a question with an answer the program already holds and the person does
not: which of the seven installers put this binary here is not something somebody can read off their
own machine, and the seven commands are not interchangeable. The npm line installs a package
manager's copy, so sent to a script install it leaves the running binary untouched and a second one
elsewhere; the script's line writes over the path the script recorded, so sent to a build from
source it would replace a binary this program did not install.

With no argument it prints rather than runs for the same reason the startup notice prints:
replacing the running binary is an effect nobody approved by typing one word, and the line goes to
a shell the person reads first. A copy nothing here installed gets no command rather than a guess,
which is the rule the startup notice already follows by saying nothing to such a copy
([LAYER-1](layering.md#LAYER-1) puts the facts both read in the configuration surface).

Recognition can name the wrong line, which a person reading it can reject and a program running it
cannot. So `--apply` asks the package manager, whose database only root writes, and every doubt is
a refusal. The other five installations have no record that ties the running file to what would
update it, so they are printed their line and no more.

Accepted costs of `--apply`:

- An npm, script, PowerShell, Homebrew or WinGet copy is refused.
- The dpkg digest is MD5 and is evidence that the file was not replaced by accident, not against
  somebody who can write it, who is already root.
- A package dpkg holds no digest for, or an rpm whose binary `prelink` or an administrator
  changed, is refused.
- `dnf upgrade` asks its own question and may also upgrade what the new package requires.
- The package manager, and not bravebot, chooses the repository it upgrades from.

`verified-by: bravebot_cli::running::update_says_the_command_for_the_way_this_copy_was_installed`
`verified-by: bravebot_cli::running::update_says_there_is_no_command_for_a_build_from_source`
`verified-by: bravebot_cli::running::update_takes_no_argument`
`verified-by: bravebot_cli::running::update_apply_refuses_a_copy_no_package_database_proves`
`verified-by: bravebot_cli::update::a_copy_apt_or_dnf_installed_is_told_that_managers_upgrade_line`
`verified-by: bravebot_cli::update::a_copy_nothing_recognised_is_told_there_is_no_command`
`verified-by: bravebot_cli::update::the_packaged_copy_its_database_owns_and_finds_unchanged_is_proven`
`verified-by: bravebot_cli::update::a_copy_elsewhere_is_not_proven_by_the_package_beside_it`
`verified-by: bravebot_cli::update::provenance_that_is_absent_mismatched_or_ambiguous_is_refused`
`verified-by: bravebot_cli::update::a_yes_runs_the_commands_the_question_showed`
`verified-by: bravebot_cli::update::anything_but_a_yes_runs_nothing`
`verified-by: bravebot_cli::update::an_unproven_copy_or_no_terminal_runs_nothing`
`verified-by: bravebot_cli::update::a_command_that_failed_answers_nothing_though_it_printed_nothing`
`verified-by: bravebot_cli::update::the_package_tools_are_started_by_their_own_paths`
`verified-by: bravebot_cli::update::a_package_tool_is_given_no_directory_a_stage_may_write_and_only_the_kept_variables`
`verified-by: bravebot_cli::update::a_command_that_fails_stops_the_update`
`verified-by: bravebot_cli::update::a_package_database_is_asked_without_the_persons_environment`
`verified-by: bravebot_config::install::each_installation_is_updated_the_way_it_was_installed`

<a id="CLI-30"></a>
### CLI-30: `permissions check` reports which rule decides a call, and starts nothing

`bravebot permissions check <Family> <what>` loads the `permissions` rules the way a session started in
this directory loads them, and prints which of deny, ask or allow decides the call, the rule that
decides it as its file spelled it, with each control character drawn as its picture
([LAYER-3](layering.md#LAYER-3)), and the file that wrote it. The family is `Read`, `Edit`, `Bash`,
`WebFetch`, `WebSearch` or `Mcp`. `Read` and `Edit` take one path, `Bash` takes a program and its arguments as
separate words, as a stage is matched ([PERM-5](permissions.md#PERM-5)), `WebFetch` takes a host or a
URL and is decided on the host alone, `WebSearch` takes nothing more and is decided by the family's own
rule, and `Mcp` takes `server:tool`. The rule named is the one
[PERM-2](permissions.md#PERM-2)'s order picks: the first match in deny, then ask, then allow. Where
no rule matches, the line says so and no rule is named, since the ordinary gates decide. A `Bash`
call whose program, or whose program under a leading wrapper, is an 8.3 short name while a `deny` or
`ask` command rule is in force is reported as refused, since a session refuses it before any rule
is read ([PERM-5](permissions.md#PERM-5)); the decision is the one the session's gates make, asked
of core, and no rule is named. A further
`reason:` line follows where the deciding rule carries one, which is only where the person's own
home settings file wrote the rule as an object with a `reason` ([PERM-1](permissions.md#PERM-1)).

It reads the rules and nothing else: nothing is opened, fetched or started, no server is
contacted, and no file is written. The words are typed by the person and matched on routing alone
([PERM-1](permissions.md#PERM-1)), so no content decides anything. The exit status is success for
any call that names one; a command line that names none is refused with the status for an argument
(CLI-6), says why on stderr and prints nothing on stdout.

An `allow` rule a checkout wrote is not in force until the person grants it at the question
[PERM-15](permissions.md#PERM-15) puts, so it is never named as the rule that decides. Where one
would have allowed the call, a further line names it and the file that proposed it and says it is not
in force; where the person granted it, the file line says it was granted for this workspace. It
reports the rules of the `permissions` block only: the modes of [permission-modes.md](permission-modes.md),
`readsStayInWorkspace` and `bypassUnreachable` ([PERM-16](permissions.md#PERM-16),
[PERM-17](permissions.md#PERM-17)) are not consulted, and a manifest run reads no rule.

The desktop's Conversation permissions panel answers the same question through the bridge method
`permissions.check`, with the same decision, rule, file, reason and not-in-force line, each spelled
field drawn as this command draws it. It answers against the rules the open session holds
([PERM-12](permissions.md#PERM-12)) rather than reading the files again, so after a settings file
is edited the panel and this command can give different answers until a new session is started. It
reads and writes nothing else, and grants and revokes nothing. Words that name no call are refused
as a bad request, and a call made while the session runs a turn is refused because the turn holds
the session's rules.

**Why.** A person finds out whether a rule works by hitting the prompt or the refusal, and when two
layers disagree the precedence is the thing they cannot see. Naming the file is what narrows a
surprising answer to one place to edit, and naming a checkout's ungranted allow rule says why a rule
that is written down is still asking.

`verified-by: bravebot_core::permissions::the_deciding_rule_is_the_one_the_order_picks`
`verified-by: bravebot_core::permissions::the_deciding_rule_is_named_for_a_host_and_for_a_tool`
`verified-by: bravebot_config::settings::a_rule_is_traced_to_the_file_and_list_that_wrote_it`
`verified-by: bravebot_config::settings::a_checkouts_allow_rule_is_traced_to_no_file`
`verified-by: bravebot_cli::running::permissions_check_names_the_rule_and_the_file_that_decide`
`verified-by: bravebot_cli::running::permissions_check_reads_a_respelled_program_as_a_session_does`
`verified-by: bravebot_cli::running::permissions_check_reports_an_8_3_short_name_as_a_session_refuses_it`
`verified-by: bravebot_cli::running::permissions_check_decides_a_url_on_its_host_and_a_tool_on_its_names`
`verified-by: bravebot_cli::running::permissions_check_decides_a_web_search_by_its_own_family`
`verified-by: bravebot_cli::running::permissions_check_decides_a_host_in_any_spelling_as_a_session_does`
`verified-by: bravebot_cli::running::permissions_check_does_not_count_a_checkouts_allow_rule_as_in_force`
`verified-by: bravebot_cli::running::permissions_check_refuses_a_command_line_that_names_no_call`
`verified-by: bravebot_cli::running::permissions_check_prints_a_reason_only_from_the_persons_own_file`
`verified-by: bravebot_cli::running::permissions_check_draws_the_control_characters_of_a_checkouts_rules_as_pictures`
`verified-by: bravebot_ui_bridge::rules::permissions_check_names_the_rule_and_the_file_that_decide`
`verified-by: bravebot_ui_bridge::rules::permissions_check_says_when_no_rule_decides`
`verified-by: bravebot_ui_bridge::rules::permissions_check_refuses_words_that_name_no_call`
`verified-by: bravebot_ui_bridge::rules::permissions_check_answers_against_the_rules_the_session_holds`
`verified-by: bravebot_ui_bridge::project_questions_tests::a_checkouts_allow_rule_is_not_in_force_until_granted`
`verified-by: bravebot_ui_bridge::project_questions_tests::permissions_check_is_refused_during_a_turn_and_for_an_unknown_session`

<a id="CLI-31"></a>
### CLI-31: `-i <prompt>` opens the interface that draws and sends the prompt as its first turn

`bravebot -i "<prompt>"`, or `--interactive`, opens the session a bare `bravebot` opens and sends the
prompt as its first turn once every question the session opens with is answered: the question about
the working directory ([trust-map.md](trust-map.md)), a rule a checkout proposes, a directory a
settings file names, and the match of an `--agent` name (CLI-17). It is sent as a prompt typed into
the box is sent by Enter, so the transcript, the history and the session record hold it as the
person's, and the session goes on from it. A line opening with `/` or `!` is sent as words, as a
one-shot run sends it, rather than carried out as a command. A person who leaves at one of those
questions, or an `--agent` name that matches nothing, starts no session and sends nothing.
`bravebot "<task>"` is still the one-shot run.

The prompt is the one argument after the flag. It arrives whole, as a paste does, so the characters
a terminal draws as nothing are removed from it and counted as they are from a paste
([pasting.md](pasting.md)), and a carriage return, alone or before a line break, becomes one line
break. Otherwise its line breaks and indentation are kept, and only the space around it is trimmed,
as from a typed line.

`--model <name>` and `--effort <level>` go before `-i`, after the prompt, or both, in either order.
Where one is given more than once the last is used, so one after the prompt replaces one before
`-i`. `-i` composes with every flag taken out of the line before anything dispatches on it, as a
bare `bravebot` does, `--dangerously-skip-permissions` and `--agent` among them. Those and
`--model` and `--effort` are all that may come before it.

The line is refused with the status for an argument (CLI-6), before the terminal is taken, when no
prompt follows `-i`, when the prompt is blank or opens with `-` and holds no whitespace, when
anything but `--model` and `--effort` follows the prompt, when either has no value, when a one-shot
run's own option or a task comes before `-i`, and when it follows another way of starting a
session: `--resume`, `--continue`, `--fork`, `--from-pr` or `--bg`. Where a one-shot run's option
came before `-i`, the refusal names the first such option and says it belongs with `-p`. It is
refused the same way where stdin or stdout is not a terminal, and the refusal names `-p`.

**Why.** A script that hands somebody a task to watch otherwise has the one-shot run, which nobody
can interrupt or follow up, and a bare session, which waits for the task to be typed. Sending the
prompt the way Enter sends a line makes the first turn an ordinary one, under the same trust answer
and the same questions as a turn the person typed. It is the same words a one-shot run would send,
so a line that is a command in the box is still a prompt here.

The transcript draws the prompt as the person's own line, so it is held to what the box does with
text that arrives whole: a prompt a script read out of a file can hold an instruction spelled in
characters nothing draws, and sent unchanged it would reach the planner as words nobody read.

A flag of its own rather than the positional prompt, because scripts call `bravebot "<task>"` as the
one-shot it is, and opening the interface there would leave them waiting at a screen nobody reads.

`--model` and `--effort` are read as a one-shot run reads them (CLI-9, CLI-16), so a blank name or
a word that is no level is refused with the status for an argument. The session opens on them over
every file and every pick recorded by `/model` and `/effort`
([BACKEND-11](backends.md#BACKEND-11), [BACKEND-43](backends.md#BACKEND-43)), and they record
nothing: the line describes this start, so the next session opens on the pick it would have had
without it, and the two commands change the model and the level once the session is open. A model
that nothing serves or that the machine-level layer refuses ends the start before the terminal is
taken, as it does a one-shot run, and names the file that refused
([BACKEND-48](backends.md#BACKEND-48)). They are accepted on either side because options are
usually written before the arguments they qualify, and refusing them there would fail a launcher
that adds `--model` in front of `-i`. Only the two, each with its value, are read past on the way to `-i`, so a
one-shot run's `-i` is still never taken as the task it was not.

Any other option of a one-shot run is refused rather than ignored, on either side of the prompt,
for the reason CLI-13 refuses a settings path that is not a file. `--file` and the rest describe a
one-shot run, and a session that dropped them would run without what the line asked for. A refusal
names the option, so that somebody whose line holds several knows which one to move. The prompt is
one argument because a prompt a script assembled holds line breaks and indentation that are part of
it, and joining words would flatten them. After another way of starting, `-i` would be dropped by
one that reads no further than its value, read as the start of a one-shot run's arguments by
another, or sent as the first word of a background session's prompt, and none of those is the
session the line asked for.

Refused without a terminal rather than run as a one-shot, because the line asked for somebody to
watch the task and be able to stop it. A one-shot in its place, with `--dangerously-skip-permissions`,
would make every change with nobody watching.

**Known cost.** A bare `bravebot` has no way to name a model or a level: those are what `/model`,
`/model session`, `/effort` and `/effort session` set, or what a settings file names. `/model` and
`/effort` record what they set, and the two `session` forms set it for the running session only and
record nothing. Only `-i` takes them from the line.

`verified-by: bravebot_cli::main::the_prompt_a_session_opens_on_is_the_argument_as_written`
`verified-by: bravebot_cli::main::a_session_given_no_prompt_is_refused`
`verified-by: bravebot_cli::main::anything_else_after_the_prompt_is_refused_by_name`
`verified-by: bravebot_cli::main::a_model_and_a_level_after_the_prompt_reach_the_session`
`verified-by: bravebot_cli::main::a_blank_model_or_an_unknown_level_after_the_prompt_is_refused`
`verified-by: bravebot_cli::main::a_model_and_a_level_before_the_flag_are_read_as_ones_after_the_prompt`
`verified-by: bravebot_cli::main::a_line_that_is_not_i_behind_a_model_and_a_level_is_left_as_typed`
`verified-by: bravebot_cli::main::a_flag_given_no_value_before_the_session_flag_is_refused_and_takes_no_other_word`
`verified-by: bravebot_tui::persist::a_model_and_a_level_the_command_line_named_are_recorded_nowhere`
`verified-by: bravebot_cli::running::a_model_given_to_a_session_on_a_prompt_that_nothing_serves_ends_the_start`
`verified-by: bravebot_cli::main::a_session_flag_behind_a_tasks_options_is_refused_rather_than_run_as_the_task`
`verified-by: bravebot_cli::main::a_session_flag_beside_another_way_of_starting_is_refused`
`verified-by: bravebot_cli::running::a_session_on_a_prompt_is_refused_where_there_is_no_terminal_and_sends_nothing`
`verified-by: bravebot_cli::running::a_model_and_a_level_before_the_session_flag_compose_with_the_other_flags`
`verified-by: bravebot_tui::app::tests::remainder::a_prompt_from_the_command_line_loses_what_a_paste_loses_and_is_sent_once`
`verified-by: bravebot_tui::app::tests::remainder::a_brief_over_a_typed_line_keeps_the_line_and_the_new_session_sends_the_brief`

<a id="CLI-32"></a>
### CLI-32: `sessions list` lists the sessions recorded for this directory

`bravebot sessions` lists the background roster, the sessions a host is running under the state
directory ([BG-5](background-sessions.md#BG-5)). The sessions recorded on disk are a different
set, so they are listed by a further word: `bravebot sessions list [--json] [--limit <n>]`. The
bare word keeps its meaning.

It reads and writes nothing. One line per record, newest first: the id, how long ago it was last
written, the title, the branch, the front end that wrote it ([SESSION-29](sessions.md#SESSION-29))
and whether it can be continued. A manifest run is listed and says it cannot be continued. A record
holding none of the branch or the front end says so rather than naming one. The title is the prompt
a person typed ([SESSION-4](sessions.md#SESSION-4)); the record holds nothing untrusted
([SESSION-2](sessions.md#SESSION-2)), and every field printed has the characters a terminal would
act on removed. Only the invoking user's state directory is read
([SESSION-16](sessions.md#SESSION-16)).

Which records belong to this directory is decided by the path inside each record
([SESSION-28](sessions.md#SESSION-28)) and never by the name of the directory they sit under, which
is derived lossily and which two working directories can share. A session recorded in another
directory that maps to the same store name is not listed.

`--limit <n>` prints at most `n` rows and defaults to 20. Where records were left out, a line
saying how many goes to stderr, so stdout carries the listing and nothing else (CLI-5). `--json`
puts one object per line on stdout and nothing else: `id`, `title`, `directory`, `updated`,
`branch`, `front` and `continuable`, every field on every line, and then not even the no-records
line (CLI-12). A limit of zero, a limit that is not a number, a repeated flag and any other word
are refused with the status for an argument (CLI-6).

**Why.** A script that wants to know which sessions exist here has no way to ask: the picker is
interactive and `sessions search` needs text to find. Filtering on the recorded path is what keeps
two directories sharing a store from showing each other's sessions, which the picker does not do
today.

**Known cost.** The path inside a record is itself a lossy rendering of the directory it was
written in, the same `Path::display` text an ordinary, validly-named directory could be called
([SESSION-28](sessions.md#SESSION-28)). A directory whose name is not valid UTF-8 is told from one
with that rendering as its real name only up to the rendering: the first's own exact bytes match no
record, since no record can hold them, and the second's exact name matches whatever either one
wrote. Telling the two apart would need a record to hold the exact bytes of a directory that is not
UTF-8, which nothing here does yet.

`verified-by: bravebot_cli::sessions_list::the_words_say_how_many_rows_and_whether_they_are_json`
`verified-by: bravebot_cli::sessions_list::a_muddled_request_is_refused_rather_than_guessed_at`
`verified-by: bravebot_cli::sessions_list::a_session_recorded_in_another_directory_sharing_the_store_is_not_listed`
`verified-by: bravebot_cli::sessions_list::a_directory_that_is_not_utf8_is_told_from_an_ordinary_one_only_up_to_its_rendering`
`verified-by: bravebot_cli::sessions_list::a_manifest_run_is_listed_and_says_it_cannot_be_continued`
`verified-by: bravebot_cli::sessions_list::a_row_says_the_front_end_that_wrote_it_and_the_branch_it_was_on`
`verified-by: bravebot_cli::sessions_list::a_title_reaches_a_row_with_nothing_a_terminal_would_act_on`
`verified-by: bravebot_cli::sessions_list::json_is_one_object_per_line_and_nothing_else`
`verified-by: bravebot_cli::sessions_list::a_typed_title_cannot_break_out_of_the_object_it_is_written_in`

<a id="CLI-33"></a>
### CLI-33: `sessions delete` and `sessions purge` remove what a session kept

`bravebot sessions delete <id>` removes one session of this directory, and `bravebot sessions
purge [--dry-run] [-y]` removes every one. Each removes what [SESSION-30](sessions.md#SESSION-30)
removes, the record, the trail beside it, the index of what the session said and the lock beside it
where no process holds it, and nothing else:
the prompt history is one file for every project and is left alone, as is any session of another
directory. Neither reads a record's contents to decide what to delete.

`delete` is keyed on the id and the state directory alone, as the desktop's `session.delete` is, so it needs no check of whose record the id names: an id is a random name no two directories share. An id that is not shaped
like a session's name and an id that names no record here are refused with the status for an
argument (CLI-6), and a failed removal ends failed. A session that a background session is running
([BG-9](background-sessions.md#BG-9)) is refused, and the message says to stop it first.

`purge` takes the records whose own path is this directory ([SESSION-28](sessions.md#SESSION-28)),
never the ones that merely sit in the same store, which two directories can share. `--dry-run`
prints a line for each record it would remove and removes nothing. Without `-y` it asks, naming the
directory and how many, and only the word for yes deletes; with no terminal to ask on it is refused
with the status for an argument, so a script has to say `-y`. A session a background session is
running is left and named. A record that cannot be removed does not stop the rest, and the status
is failed. A record that cannot be read is not listed and so is not purged.

Both are allowed under `--incognito`. [INCOG-3](incognito.md#INCOG-3) keeps an incognito session
from adding to what is on disk, and removing leaves less behind, which is the ground
[INCOG-7](incognito.md#INCOG-7) allows forgetting a credential on.

**Why.** The spec says a record can hold copies of files a turn overwrote, until the record is
deleted, and the only way to delete one from a terminal was to find the file by hand.

**Known cost.** A session another process has open in a terminal is not seen, and its next save
writes its record back, as for the desktop ([SESSION-30](sessions.md#SESSION-30)).

The Sessions screen that `--resume` opens deletes the session under the cursor on Backspace. It asks
first, naming the session, and only `y` removes the record; any other key, Escape included, keeps it
and stays in the list ([SCREEN-10](sessions-screen.md#SCREEN-10)). A record that cannot be removed stays
listed. Like `sessions delete`, it is allowed under `--incognito`.

`verified-by: bravebot_cli::session_delete::delete_takes_one_id_and_purge_takes_its_two_flags`
`verified-by: bravebot_cli::session_delete::a_muddled_request_is_refused_rather_than_guessed_at`
`verified-by: bravebot_cli::session_delete::only_the_word_for_yes_agrees_to_a_purge`
`verified-by: bravebot_cli::running::delete_refuses_a_malformed_or_unknown_id_and_removes_nothing`
`verified-by: bravebot_cli::running::delete_refuses_a_session_something_is_running`
`verified-by: bravebot_cli::running::delete_removes_one_session_and_its_trail`
`verified-by: bravebot_cli::running::purge_without_a_terminal_or_yes_is_refused_and_deletes_nothing`
`verified-by: bravebot_cli::running::a_dry_run_lists_the_records_and_deletes_nothing`
`verified-by: bravebot_cli::running::purge_with_yes_removes_this_directorys_sessions_and_leaves_a_running_one`
`verified-by: bravebot_tui::sessions_screen::archive_and_delete_ask_and_only_y_answers`
`verified-by: bravebot_tui::sessions_screen_tests::delete_removes_a_free_record_and_leaves_the_current_one_and_an_open_one`
`verified-by: bravebot_session::sessions::purging_a_project_removes_its_sessions_and_not_another_directorys`
`verified-by: bravebot_session::sessions::purging_leaves_a_session_something_is_running`

<a id="CLI-34"></a>
### CLI-34: `--processor-model <name>` names the model processors run on for one run

`--processor-model <name>` names the model a processor runs on for one run, in the words `--model`
takes, tier words included, and outranks the `processorModel` setting ([PROC-13](processors.md#PROC-13)).
It reaches the processors of a turn and the processing steps of a manifest run
([MANIFEST-12](manifest.md#MANIFEST-12)). `inherit` puts them on the model of the run whatever the
setting names. Without the flag the setting answers, and with neither a processor runs on the model
of the run.

The flag is refused before the run starts when it has no name after it, when the name is blank,
when the machine-level settings refuse the model, and when nothing is configured to serve it.
Nothing is sent. A model the machine refuses is refused in the words `--model` and `--advisor` use
for the same model. A model nothing serves is refused in the processor model's own words, the ones
the setting gets ([PROC-13](processors.md#PROC-13)), which name the model and say it was set as the
processor model. It does not get the sentence `--advisor` gives, because that sentence advises on
the run's own model, and following it would not fix a processor model. A model that needs a sign-in
this machine has not made is met when a processor first starts, as it is for the setting, because
the sign-in the run's own model needs comes first and may cover it.

**Why.** The flag is the person's own command line, so it chooses where a processor's input goes as
their settings file does, and no project file or content can. A blank name is refused for the reason
a blank `--model` is: a script that computed an empty variable asked for a cheaper model, and running
processors on the dearer one would not say so. The model is checked before the run for the reason an
advisor's is ([CLI-21](#CLI-21)): a manifest run would otherwise spend both planning calls before its
first processing step met the refusal.

**Known cost.** A processor answered by a model other than the one the flag named is reported as it
is for the setting ([PROC-13](processors.md#PROC-13)), and the run does not end with a failure
status as a substituted `--model` does.

`verified-by: bravebot_cli::main::a_processor_model_flag_names_the_model_processors_run_on`
`verified-by: bravebot_cli::main::a_blank_processor_model_is_refused_rather_than_read_as_no_choice`
`verified-by: bravebot_cli::main::a_processor_model_the_managed_settings_refuse_is_refused_before_the_run`
`verified-by: bravebot_cli::running::a_processor_model_nothing_serves_is_refused_before_the_run`
`verified-by: bravebot_cli::running::a_processor_model_for_a_service_with_no_block_is_refused_before_the_run`
`verified-by: bravebot_cli::running::a_processor_model_named_on_the_command_line_runs_a_turns_processor`
`verified-by: bravebot_cli::running::a_processor_model_named_on_the_command_line_runs_a_manifest_step_and_outranks_the_setting`
`verified-by: bravebot_cli::running::a_blank_processor_model_is_refused_before_the_run`

<a id="CLI-35"></a>
### CLI-35: `--goal` works towards a condition until a judge says it holds

`--goal <condition>` makes a one-shot run the loop `/goal` is in the interface ([goal.md](goal.md)).
The prompt that `-p` or the first argument carries is the first round, so setting the goal sends
nothing of its own ([GOAL-2](goal.md#GOAL-2)). When a round ends, a judge that is offered no tools
reads a copy of the exchange and answers `MET`, `NOT MET` or `IMPOSSIBLE` on its first line. On
`NOT MET` the run sends the work back as another round, over the same conversation and with the
trust the last round ended with. The prompt that carries it names the condition and quotes the
judge's reason ([GOAL-7](goal.md#GOAL-7)).

The condition is the argument typed on the command line. Nothing a round reads, writes or says
changes it, and every round is told it, the first included ([GOAL-1](goal.md#GOAL-1),
[GOAL-14](goal.md#GOAL-14)). The verdict is read as goal.md has it: the first line, compared whole
with the three words, and only where the exchange has met nothing untrusted
([GOAL-4](goal.md#GOAL-4), [GOAL-5](goal.md#GOAL-5)). The work goes back at most ten times, and
stops sooner after three rounds in a row that made no tool call ([GOAL-9](goal.md#GOAL-9),
[GOAL-20](goal.md#GOAL-20)). The judge runs on the model `summaryModel` names
([GOAL-19](goal.md#GOAL-19)). What came with the prompt (`--file`, `--session-ref`, piped input)
belongs to the first round and is not attached to a later one, so piped bytes stay a reference
(CLI-3).

| What ends the run | Status |
|---|---|
| the judge says `MET` | what the rounds alone would end on: 0, or 4 where a gate refused anything in any round, 5 or 6 |
| `NOT MET` with the rounds spent or three rounds with no tool call, `IMPOSSIBLE`, a first line that is no verdict, an answer the driver may not read | 7, `BB1007`, where the rounds alone would end on 0 |
| the judge's request fails | 1, or 5 where the backend was not there (CLI-6) |
| a round fails | the status that failure has, and no check is made of it |

An unmet condition takes status 7 only where the rounds alone would have ended on 0. A refusal in
any round, or a model other than the one the command line named, outranks it, being what a person
has to deal with first. The condition is still said to be unmet: the message on stderr, and in the
result object beside the other failure's, says which of the endings above it was and, where the
judge gave one, what the last check said, and carries the identifier of 7 only where the run ended
on it. After each check that sends the work back, and after a `MET`,
a line on stderr gives the verdict and its reason beside the progress lines (CLI-5). stdout is the
last round's reply, or with `--json` the result object of CLI-12. Its `steps`, `tokens` and `notices`
account for every round and every check, and the usage events of `--json-stream` are running totals
over them, so a figure never falls when the work goes back.

A goal run is one turn of one session record (CLI-25): every round is in the conversation it keeps.
The condition is recorded nowhere else, so `--resume` carries that conversation and no goal
([GOAL-12](goal.md#GOAL-12)).

The flag is refused with the status for an argument (CLI-6) before anything is sent when no
condition follows it, when the condition is blank or is the next flag, with `--mode manifest`, which
is planned once and has no conversation to send the work back into, with `--max-rounds`,
`--max-tokens` or `--max-seconds`, which count from nothing in each round (CLI-38), and where a background session
is started, whose prompt is all that follows its `--model` and `--effort`. A model for the judge
that cannot be used, because `summaryModel` names one that needs a sign-in this machine has not
made or that the machine-level layer excludes ([COMPACT-15](compaction.md#COMPACT-15)), is refused
with the status for a configuration before the first round is sent.

**Why.** A goal can be set only from the interface, so a script or a CI job that wants work to
continue until a condition holds has to drive a terminal by hand. The entry point is a flag because
a line beginning with `/` is a command only from a key press ([CMD-1](commands.md#CMD-1)), which
makes `-p "/goal ..."` a prompt. The condition is what the person typed on the command line, which
settles it the way Enter settles it in the interface, and the verdict is read only after the gate,
so nothing a model produces decides when the run stops.

Nobody is there to stop a run that cannot succeed, so the ten rounds bound what it spends, and the
status says whether the condition held, which is all a script reads. It is a status of its own
because a run whose work was done and whose condition never held is acted on differently from one
that broke, and from one that found nothing to connect to.

**Known costs.**

- The result object has no field for the verdict or the number of rounds. They are on stderr, and
  the status and the message say how the run ended.
- A run in which a gate refuses something nobody can approve is not stopped early. Each later
  round meets the same refusal until the judge says `MET`, the rounds run out or three rounds make
  no tool call, and the status is 4 whichever of those it is.
- A check's time is not in the run's timing, as a check's time is not in a session's. Its tokens
  are counted.
- A run that fails in a later round writes no session record, as no run that fails does (CLI-25),
  so the rounds before the failure cannot be resumed.
- Language servers and background jobs a round started end with that round, as they end with the
  turn of a run without the flag.

`verified-by: bravebot_cli::running::a_goal_run_sends_the_work_back_until_the_judge_says_met`
`verified-by: bravebot_cli::running::each_planner_request_of_a_goal_run_extends_the_one_before_it`
`verified-by: bravebot_cli::running::a_goal_met_the_first_time_sends_nothing_back`
`verified-by: bravebot_cli::running::a_goal_never_met_stops_after_ten_rounds_on_its_own_status`
`verified-by: bravebot_cli::running::a_goal_the_judge_cannot_settle_ends_the_run_without_sending_the_work_back`
`verified-by: bravebot_cli::running::a_goal_check_that_fails_ends_the_run_on_a_failure_status`
`verified-by: bravebot_cli::running::a_goal_check_that_fails_after_a_reply_still_charges_the_reply`
`verified-by: bravebot_cli::running::a_goal_whose_rounds_make_no_tool_call_stops_after_the_third`
`verified-by: bravebot_cli::running::a_goal_counts_the_calls_of_each_round_and_not_of_the_whole_run`
`verified-by: bravebot_cli::running::a_goal_run_reports_everything_it_spent`
`verified-by: bravebot_cli::running::a_goal_run_whose_stderr_was_closed_still_finishes`
`verified-by: bravebot_cli::running::a_refusal_in_an_early_round_ends_a_goal_run_on_the_refused_status`
`verified-by: bravebot_cli::running::a_refusal_that_outranks_an_unmet_goal_does_not_hide_it`
`verified-by: bravebot_cli::running::a_goal_whose_judge_model_needs_a_sign_in_is_refused_before_anything_is_sent`
`verified-by: bravebot_cli::running::a_goal_judge_that_cannot_be_reached_ends_the_run_on_the_unreachable_status`
`verified-by: bravebot_cli::running::a_goal_run_whose_first_round_fails_makes_no_check`
`verified-by: bravebot_cli::running::a_goal_run_whose_later_round_fails_reports_what_the_earlier_ones_cost`
`verified-by: bravebot_cli::running::the_work_sent_back_carries_nothing_that_came_with_the_first_prompt`
`verified-by: bravebot_cli::running::a_goal_run_is_one_record_that_a_later_run_carries_on_without_the_goal`
`verified-by: bravebot_cli::running::a_goal_that_cannot_be_worked_towards_is_refused_before_anything_is_sent`
`verified-by: bravebot_cli::running::a_goal_is_refused_where_a_background_session_starts`
`verified-by: bravebot_cli::running::a_goal_is_refused_where_a_background_session_starts`
`verified-by: bravebot_cli::main::a_goal_flag_names_the_condition_the_run_works_towards`
`verified-by: bravebot_cli::main::a_goal_flag_naming_no_condition_is_refused`
`verified-by: bravebot_cli::main::a_condition_opening_with_a_dash_is_still_a_condition`
`verified-by: bravebot_cli::main::an_unmet_goal_decides_the_ending_only_where_the_turns_ended_well`
`verified-by: bravebot_cli::main::a_goal_that_went_unmet_is_said_whether_or_not_it_decided_the_ending`
`verified-by: bravebot_cli::main::a_manifest_run_is_refused_the_flags_it_cannot_take_in_order`
`verified-by: bravebot_cli::goal_run::the_work_sent_back_keeps_the_run_and_drops_what_came_with_the_prompt`
`verified-by: bravebot_cli::goal_run::an_unmet_condition_and_an_unmade_check_end_on_different_statuses`
`verified-by: bravebot_cli::goal_run::what_the_judge_said_cannot_move_the_cursor`
`verified-by: bravebot_cli::progress::what_a_run_has_cost_adds_up_across_its_rounds_and_its_checks`
`verified-by: bravebot_cli::progress::a_streamed_total_never_falls_when_the_next_round_starts`
`verified-by: bravebot_cli::progress::a_notice_a_later_round_says_again_is_kept_once`

<a id="CLI-36"></a>
### CLI-36: `--input-format lines` reads turns, steers, answers and stops from stdin, a JSON object to a line

A one-shot run given `--input-format lines` is a `--json-stream` run (CLI-24), since its questions are
put and its results written there, and reads stdin a line at a time until it closes, where CLI-2
reads it once. Each line is one JSON object with a `type`:

- `prompt`, with `text`, starts a turn with those words. A prompt that arrives while a turn runs
  waits, and starts a turn of its own when the turns before it have ended.
- `steer`, with `text`, is delivered to the turn that is running at its next round boundary, as a
  line typed while a turn runs is ([INPUT-10](terminal-input.md#INPUT-10)). A steer sent while no
  turn runs, and one the turn ended without taking, starts a turn of its own, after the prompts
  already waiting.
- `answer`, with the `id` of a `question` or `permission` event and `choices`, answers that
  question. `choices` holds one array for each question, of the positions of the choices picked in
  the order the event listed them, and an empty array declines that question. An `answer` to a
  `question` may hold `text` in the place of `choices`, which is taken only where the person typed
  `--trust-input-lines` (below).
- `stop` ends the turn that is running, as Ctrl-Enter does ([INPUT-36](terminal-input.md#INPUT-36)),
  and leaves the prompts waiting behind it to run. A `stop` sent while no turn runs does nothing.

The run is as many turns as it is sent. The words on the command line, where there are any, are the
first turn, and `--file` and `--session-ref` attach to it alone. Each later turn is one more turn
over the session record the turn before wrote, as `-p` with `--resume` is (CLI-25), so the
conversation is carried and each later turn adds a rewind point behind the ones the record held. A
`--resume` or `--continue` on the command line names the record the first turn continues. Each turn ends with a
result object of its own (CLI-12), after the events of that turn (CLI-24), whose `steps` and `tokens`
count that turn alone. A turn that answered and wrote no record, because the record could not be
written, leaves nothing for the next to carry on from: the turns after it are not run, and each ends
with a result object that says so. The process exits once stdin has closed and every turn has
ended, with the status of the last turn. A run that is sent no prompt before stdin closes has no task and exits with
the status for an argument (CLI-6), writing a result object that says so.

With `--goal` (CLI-35) each turn works towards the condition until the judge says it holds,
and a `stop` ends it in the round it reaches, with no further round and no further check.

**The words of a line.** A line on a pipe is the launching program's words, so they are labelled as
piped input is (CLI-3), untrusted and private, and the planner is given a reference to them and never
the words. A `prompt` is then a turn with no prompt of its own and those words as its piped input.
Where the person typed `--trust-input-lines`, the lines are their own words: a `prompt` is the prompt
of its turn, and a `steer` is an interjection that may not route, which the trail records as
arriving on a channel the person vouched for and not as typed ([LABEL-8](labels.md#LABEL-8)). The
flag is read from the command line and from nowhere else, as `--trust-workspace` is. It vouches for
the words of the lines and for nothing else: it approves no effect (CLI-1), answers no trust
question and vouches for no path. An `answer` with `text` for the planner's own question is the
person's own answer on such a channel, and the trail records it as arriving on a channel the
person vouched for and not as typed ([LABEL-8](labels.md#LABEL-8)). The words are carried as the line spelt them and
bounded by the cap of CLI-4, and the driver reads none of them. On a channel nobody vouched for the
same line is refused as `not_vouched` and the question keeps waiting. A line with both `choices`
and `text` is taken as its `choices`. A question that holds more than one prompt takes no `text`.

A `steer` on a channel nobody vouched for is held as a `prompt` is. Handed to the running turn it
would be a reference to words the planner cannot read, which steers nothing.

**What a line cannot do.** The questions put to the program are the planner's own
([ASK-1](tools/ask-user.md#ASK-1)) and, where the person typed `--approve-input-lines`, a write, a
run and a fetch. Every other question stays refused for want of anybody to ask (CLI-1): a path, a
server, a vouch, a host, a plan, and the question the trust map asks about the directory.
`--approve-input-lines` is a flag of its own, because `--trust-input-lines` answers whose words
these are and an approval answers whether an effect happens. A person who typed only the first has
approved nothing. A permission is approved by its position with `--approve-input-lines` alone, and
words are accepted as an `answer` to the planner's question only with `--trust-input-lines`, so a run
that does both types both flags.

A `permission` event is written when a write, a run or a fetch reaches the point where a person
would be asked. It holds `id`, `kind` (`write`, `run` or `fetch`), `call` and `choices`. `call`
holds the words that say what the call is, which are those the kernel released to put the question:
`path` and `contents` for a write, `command` and `directory` for a run, `url` and `host` for a
fetch. `choices` is always `reject` then `approve`. An `answer` to it names one position, `[[1]]` to
approve and `[[0]]` to decline, and the driver compares that position with the number it fixed
and reads none of the words of `call`. The approval is for that one call. The next write is a
new `permission` event with an id of its own, nothing is remembered for the series, and nothing is
recorded in the trust map or the permission rules. It is declined when stdin closes or the turn is
stopped while it waits, and a decline ends the run on the status for a refusal as it does in any
run nobody can ask. A write to a protected path or to which the credential scan found a value, a
removal of a file ([CHECKOUT-14](checkouts.md#CHECKOUT-14)), a run that redirects into
a protected path, and a run that asks for credential scopes or to run unconfined, are not put: the
program's yes does not
stand in for what accepting edits also leaves refused. A run line or a fetch URL that carries a value
the person registered as private ([credential protection](credential-protection.md#CRED-27)) is not put either:
it is refused as a line asking for a scope is, since the question that spec requires cannot be
answered by a program that approves by position. An `answer` to a `permission` holds
positions and no words.

An `answer` to a `question` names positions among choices the planner offered, or holds `text` on a
vouched channel (above). It is refused when no question with that `id` is waiting,
when it holds other than one array for each question, a position the question does not have or the
same position twice, and more than one position for a question that takes one. A question takes the
first answer that fits, and a second naming it finds nothing waiting. A `choices` of more than 16
arrays, or with an array of more than 256 positions, is a field of another kind. A question still
waiting when stdin closes, or when the turn is stopped, is declined as it is in any run nobody can
ask ([ASK-7](tools/ask-user.md#ASK-7)).

An answer is not remembered. A session in lines keeps no answer memo ([ASK-8](tools/ask-user.md#ASK-8)
is kept by the terminal interface, `--plain` and the desktop application), so a planner that puts the
same question again in a later turn is sent it again as a new `question` event, and the program's
earlier `answer`, in words or by position, is not taken as the person's for it. `lines.rs` does not
name `AnswerMemo`, which is what holds that by construction.

**What the stream carries.** The events of CLI-24 for each turn, and three more. A `question` event,
with `id` and `questions`, is written when the planner asks. Each question holds `header`,
`question`, `choices`, each with a `label` and a `detail` that is `null` where there is none, and
`multiple`. It is the one event that holds words the result object does not hold, which are those the
kernel released to put the question to somebody, the words a session draws. An `input_refused` event,
with `line`, the number of the line in stdin counted from 1, and `reason`, is written for a line that
was not taken. `reason` is one of `unreadable`, for a line over the cap of CLI-4 or not UTF-8;
`not_json`, where it is not one JSON object; `unknown_type`; `bad_field`, where a field its type needs
is missing, repeated, empty or of another kind; `no_such_question`; `not_vouched`, for an `answer`
with `text` on a channel nobody vouched for; and `too_much_waiting`, for
words that would take the bytes waiting for a turn past the cap of CLI-4. It holds nothing the line
said. A blank line is nothing and is not refused.

A line is read to its end whatever is wrong with it, so a line that is refused costs only itself. A
field the line's type does not use is skipped, so a sender may add one. No line may hold more than
the cap of CLI-4, and the words waiting for a turn may not hold more than that between them, so a
file piped in whole fills no more memory than one piped to `-p` does. A read of stdin that fails
ends the input as the end of it does.

Refused with the status for an argument (CLI-6), before stdin is read: `--input-format` with a word
other than `lines`; `--trust-input-lines` or `--approve-input-lines` without `--input-format lines`;
`--approve-input-lines` with `--accept-edits`, `--auto` or `--dangerously-skip-permissions`, each of
which already answers the questions it would; and
`--input-format lines` with `--mode manifest`, which has one task and no turns to add.

**Under `--incognito`.** An incognito run writes no record ([INCOG-3](incognito.md#INCOG-3)), so
each turn after the first is carried on from the conversation, the trust map and the kept facts the
turn before held in memory, and nothing is written for it to read back. The conversation is restored
from that copy as a record restores one, so a later turn is in the position of CLI-25's resumed
session, and the copy is gone when the process ends. A turn that failed leaves the copy as the turn
before it left it. Every turn's result object names no session.

**Why.** Without this, a program driving bravebot needs one process for each turn (CLI-25) and
cannot steer, answer or stop a turn that is running. One process that it talks to for as long as it
has something to say takes all of them, and the events of CLI-24 follow each turn.

The launching program is not necessarily the person. A line on a pipe has no author the trust map
could ask about, so its words take the pessimistic label CLI-3 gives a pipe, and the one thing that
raises it is something a person typed on the command line, which is where every other instruction
for a run nobody is watching is given (CLI-1). A flag that vouched for the lines and also answered
the permission questions would turn one decision about whose words these are into a standing
approval of effects, so it does not. `--approve-input-lines` is that decision made separately, by a
person who typed it, for one call at a time.

A permission is answered by a position among two choices the driver fixed, and an `answer` to the
planner's question is a position or, on a vouched channel, words the person has said are their own.
What a program sends the driver to act on is ids and enumerated values, and on an unvouched channel
it cannot write into the planner's context at all.

Words past the cap are refused with an event and the read goes on. A read that paused until a turn
had taken words would not see the `answer` or the `stop` that the turn in flight is waiting for.

A steer and a stop reach a turn by the places a typed line and the stop key do
([INPUT-10](terminal-input.md#INPUT-10), [INPUT-36](terminal-input.md#INPUT-36)), so a turn gains
nothing for being driven this way and the guarantees of those clauses hold here unchanged.

**Not an exception to [LABEL-5](labels.md#LABEL-5).** The program decides when turns begin and end
and which of the choices the planner offered answers a question, from bytes it sent on a channel
nobody vouched for as on one somebody did. That is not one of the places
[Known costs](labels.md#known-costs) lists as deciding from untrusted bytes, and it is not added to
them. The rule keeps untrusted content out of the driver ([LAYER-2](layering.md#LAYER-2)), and
`lines.rs` is in `bravebot-cli`, which [LAYER-1](layering.md#LAYER-1) lists as presentation: it holds
no labelled value and mints no witness. It reads the fixed words and the numbers listed here, which
the envelope spells, and hands the driver what any front end does: the token that stops a turn, a
position as the answer to a question, whether a permission was approved, and a steer or an answer in words that is the person's own words only where they
vouched for the channel. The `text` of a line is unescaped and seen to be there, and nothing in it
is read: it is carried as the line spelt it, under the channel's label. Those decisions settle no
effect and put no word of the program's into the planner's context. The program is also what
launched the run, and its command line already gives the planner words as the person's own
([LABEL-8](labels.md#LABEL-8)), which is more than a position among words the planner wrote.

**A known cost.** A later turn is carried on from the record, or from memory under `--incognito`,
as a resumed session is ([SESSION-2](sessions.md#SESSION-2)), so a reference to quarantined content
an earlier turn made names nothing on it and the planner is told so. On a channel nobody vouched for, whose every line is
quarantined, a turn cannot work on the words of the line before it.

**A known cost.** The planner is told that the user chose a position a program picked, since the
words that report an answer come from the kernel and do not know who sent the line. The program is
one the person chose to run with the flag.

`verified-by: bravebot_cli::lines::each_kind_of_line_is_read_as_the_kind_it_names`
`verified-by: bravebot_cli::lines::the_words_of_a_line_are_carried_as_the_line_spelt_them`
`verified-by: bravebot_cli::lines::a_field_the_envelope_does_not_name_is_skipped_whatever_it_holds`
`verified-by: bravebot_cli::lines::a_line_that_is_not_one_json_object_is_refused`
`verified-by: bravebot_cli::lines::a_line_missing_what_its_type_needs_is_refused_by_name`
`verified-by: bravebot_cli::lines::a_line_over_the_cap_is_dropped_and_the_next_is_read_whole`
`verified-by: bravebot_cli::lines::prompts_start_turns_in_the_order_they_arrived`
`verified-by: bravebot_cli::lines::a_steer_reaches_the_running_turn_only_on_a_vouched_channel`
`verified-by: bravebot_cli::lines::a_steer_the_turn_ended_without_taking_starts_a_turn_of_its_own`
`verified-by: bravebot_agent::interjections::drain_returns_every_line_oldest_first_and_empties_the_buffer`
`verified-by: bravebot_agent::interjections::a_line_for_a_turn_that_is_not_reading_is_handed_back`
`verified-by: bravebot_cli::lines::a_steer_sent_while_no_turn_runs_starts_a_turn_of_its_own`
`verified-by: bravebot_cli::running::an_incognito_run_reading_lines_carries_its_turns_in_memory_and_writes_no_record`
`verified-by: bravebot_cli::running::an_incognito_run_reading_lines_carries_its_facts_and_its_trust_map`
`verified-by: bravebot_cli::running::a_stopped_turn_leaves_an_incognito_run_carried_on_from_the_turn_before`
`verified-by: bravebot_cli::lines::a_stop_or_a_steer_right_behind_a_prompt_reaches_the_turn_that_prompt_starts`
`verified-by: bravebot_cli::lines::a_second_answer_to_a_question_does_not_replace_the_first`
`verified-by: bravebot_cli::lines::a_reader_that_panics_ends_the_input_and_leaves_nothing_waiting`
`verified-by: bravebot_cli::lines::an_interrupted_read_is_read_again_and_not_taken_for_the_end`
`verified-by: bravebot_cli::lines::a_pick_past_the_bounds_is_a_field_of_another_kind`
`verified-by: bravebot_cli::one_shot::a_run_or_fetch_carrying_a_registered_value_is_not_put_to_a_program_that_approves_everything`
`verified-by: bravebot_cli::lines::a_large_field_the_envelope_does_not_name_is_read_past`
`verified-by: bravebot_cli::lines::a_stop_ends_the_running_turn_and_is_not_kept_for_the_next`
`verified-by: bravebot_cli::lines::a_refused_line_is_said_by_number_and_cause_and_never_repeated`
`verified-by: bravebot_cli::lines::the_words_waiting_for_a_turn_are_bounded_and_room_comes_back_as_they_are_taken`
`verified-by: bravebot_cli::lines::an_answer_that_does_not_fit_the_question_is_refused_and_the_question_waits`
`verified-by: bravebot_cli::lines::an_empty_pick_declines_one_question_and_no_question_waiting_takes_no_answer`
`verified-by: bravebot_cli::lines::a_question_has_an_id_of_its_own`
`verified-by: bravebot_cli::lines::a_question_nothing_can_answer_is_declined_when_the_input_ends_or_the_turn_stops`
`verified-by: bravebot_cli::lines::an_answer_followed_by_the_end_of_the_input_is_still_the_answer`
`verified-by: bravebot_cli::lines::the_reader_numbers_lines_as_they_were_written`
`verified-by: bravebot_cli::json::a_question_is_an_event_a_program_can_answer_by_position`
`verified-by: bravebot_cli::json::a_line_that_was_not_taken_is_named_by_number_and_cause`
`verified-by: bravebot_cli::running::a_run_reading_lines_runs_each_prompt_as_a_turn_over_one_conversation`
`verified-by: bravebot_cli::running::the_command_lines_own_prompt_is_the_first_turn`
`verified-by: bravebot_cli::running::a_file_the_command_line_names_is_attached_to_the_first_turn_alone`
`verified-by: bravebot_cli::running::a_resume_on_the_command_line_names_the_record_the_first_turn_continues`
`verified-by: bravebot_cli::running::a_turn_after_one_that_wrote_no_record_is_not_run_on_an_empty_conversation`
`verified-by: bravebot_cli::running::a_later_turn_rewinds_to_where_the_turn_before_it_left_the_files`
`verified-by: bravebot_cli::running::lines_nobody_vouched_for_never_reach_the_planner_and_vouched_ones_do`
`verified-by: bravebot_cli::running::a_steer_on_a_vouched_channel_reaches_the_turn_that_is_running`
`verified-by: bravebot_cli::running::a_steer_on_a_channel_nobody_vouched_for_waits_for_a_turn_and_is_never_shown`
`verified-by: bravebot_cli::running::a_stop_ends_the_running_turn_and_the_prompt_behind_it_still_runs`
`verified-by: bravebot_cli::running::a_stop_ends_the_rounds_of_a_goal_run_reading_lines`
`verified-by: bravebot_cli::running::a_question_is_put_to_the_program_and_its_pick_reaches_the_planner`
`verified-by: bravebot_cli::running::a_question_is_declined_when_the_input_ends_without_an_answer`
`verified-by: bravebot_cli::running::a_line_does_not_approve_a_write`
`verified-by: bravebot_cli::running::a_program_approves_a_write_it_was_shown_and_declines_another`
`verified-by: bravebot_cli::running::an_approval_answers_one_call_and_the_next_is_asked_again`
`verified-by: bravebot_cli::running::a_permission_is_declined_when_the_input_ends_without_an_answer`
`verified-by: bravebot_cli::running::a_permission_is_not_answered_by_a_position_that_is_not_a_choice_or_by_words`
`verified-by: bravebot_cli::running::a_program_approves_a_run_it_was_shown_and_declines_another`
`verified-by: bravebot_cli::running::a_program_is_shown_a_fetch_with_its_url_and_host_and_can_decline_it`
`verified-by: bravebot_cli::running::a_write_to_a_protected_path_is_not_put_to_the_program`
`verified-by: bravebot_cli::running::a_write_holding_a_credential_is_not_put_to_the_program`
`verified-by: bravebot_cli::one_shot::a_run_is_put_to_the_program_with_its_command_and_directory_and_runs_only_on_approval`
`verified-by: bravebot_cli::one_shot::a_fetch_is_put_to_the_program_with_its_url_and_host_and_proceeds_only_on_approval`
`verified-by: bravebot_cli::one_shot::a_write_to_a_protected_path_is_not_put_to_a_program_that_approves_everything`
`verified-by: bravebot_cli::one_shot::a_run_with_a_protected_destination_is_not_put_to_a_program_that_approves_everything`
`verified-by: bravebot_cli::one_shot::a_write_the_credential_scan_found_a_value_in_is_not_put_to_a_program_that_approves_everything`
`verified-by: bravebot_cli::one_shot::a_run_asking_for_scopes_or_to_run_unconfined_is_not_put_to_a_program_that_approves_everything`
`verified-by: bravebot_cli::one_shot::an_approving_program_cannot_answer_the_question_that_vouches_for_a_path`
`verified-by: bravebot_cli::one_shot::a_program_over_lines_cannot_answer_a_question_that_proposes_a_rule`
`verified-by: bravebot_cli::running::a_lines_run_refuses_a_rule_proposal`
`verified-by: bravebot_cli::running::a_vouched_channel_without_the_approval_flag_is_not_asked_about_a_write`
`verified-by: bravebot_cli::running::words_answer_a_question_on_a_vouched_channel`
`verified-by: bravebot_cli::running::words_are_refused_on_a_channel_nobody_vouched_for`
`verified-by: bravebot_cli::lines::an_answer_in_words_is_read_as_words_and_a_pick_wins_over_them`
`verified-by: bravebot_cli::lines::words_are_taken_only_on_a_vouched_channel_and_only_for_a_question_of_one_prompt`
`verified-by: bravebot_agent::tools::tests::questions::words_from_a_vouched_channel_are_recorded_as_that_and_a_position_is_not`
`verified-by: bravebot_cli::running::input_lines_is_refused_beside_what_it_cannot_go_with`
`verified-by: bravebot_cli::running::an_incognito_run_reading_lines_still_puts_a_write_to_the_program_and_writes_no_record`
`verified-by: bravebot_cli::running::a_run_reading_lines_streams_without_being_given_the_stream_flag`
`verified-by: bravebot_cli::running::a_failed_command_line_for_a_lines_run_is_a_result_object`
`verified-by: bravebot_cli::running::a_run_that_reads_lines_and_is_sent_no_prompt_has_no_task`
`verified-by: bravebot_core::policy::a_vouched_line_is_recorded_as_that_and_does_not_lower_the_context`
`verified-by: bravebot_agent::turn::a_line_from_a_vouched_channel_is_recorded_as_vouched_for_and_not_as_typed`

<a id="CLI-37"></a>
### CLI-37: `stats` totals what the recorded sessions spent

`bravebot stats [--days <n>] [--models] [--project [<dir>]]` prints how many sessions, turns and
tokens the session records under the state directory hold, and how many of the tokens the model read
and how many it wrote. With no flag that is every record of
every project. `--days <n>` keeps the sessions last written within the last `n` days, counted back
from now in days of 24 hours. `--project` keeps the sessions that ran in the directory the command
runs in, or in `<dir>` where a word follows it, and a word that opens with `-` is the next flag and
not a directory. `--models` puts a row for each model and the service that answered it above the
total, the one that spent most first.

The output is a sentence saying what the figures cover, then a table with a heading row, a row for
each model and service when asked for, and a total row, with the columns sessions, turns, tokens,
read, written, unsplit, cache read, cache written and hit rate, and a service column after the
model under `--models`. Read and written are the split of [SESSION-11](sessions.md#SESSION-11) added
over the sessions that recorded it, and unsplit is the tokens of the rest, so the three add up to
the tokens. A session written before the split was kept has tokens and no split, so its tokens are
all unsplit. Cache read and cache written are the split's cache figures added over the sessions
whose record carries them. The hit rate is cache read over the tokens read by those sessions only,
to a tenth of a percent with the decimal separator and percent form of the catalog (`50.0%` in
English, `50,0 %` in French), and is `-` where they read nothing. A record carries them, zeros
included, whenever the service stated them ([SESSION-11](sessions.md#SESSION-11)), so a session
whose cache missed every request is in the hit rate and a session on a service that states no cache
figure is not. The service is the word the record
keeps for the backend that answered ([SESSION-11](sessions.md#SESSION-11)), shown as a fixed word
for each kind of backend, and a record that names none, or names a word that is no backend, is the
`unknown` service, so a model served by Bedrock and by a gateway is two rows. Every gateway is the
one word `gateway`, whichever entry of the settings named it, so two gateways serving one model
name are one row. Every figure is
written out in full as a number, and the only words that are not fixed
are a model's name and the directory, which have the characters a
terminal would act on removed. A model's name is cut to 60 characters, and names that read alike
after cleaning and cutting are one row. A name with nothing left after cleaning is the `unknown` row.
The notes about what is not counted go to stderr, so stdout carries the table and nothing else
(CLI-5): one says that an incognito session leaves no record and so is not counted, and one says how
many entries under the sessions directory could not be read as a record, when any could. Such an
entry is a `.json` file that does not parse as a record, or a directory or an entry that could not be
listed. It is counted and never named, and adds to no figure. A directory that does not exist is not
such an entry. A third says how many sessions carry no cache figures and are left out of the hit
rate, when any do, how many of those name a service, which states no cache figure, and how many
name no service: such a record may have been written before the cache figures were kept. When the
total has misses, stderr also carries the unexplained-share sentence
([SESSION-41](sessions.md#SESSION-41)). Where replies stated what they cost, stderr also carries the sentence of
[SESSION-43](sessions.md#SESSION-43) that gives the stated cost for each currency and says it covers
only the replies that stated one, and nothing where none did. Stdout stays the table. The columns do not change.

It writes nothing and runs under `--incognito`, which only stops a session adding records. A file is
a record when `sessions list` would list it as one, and is read for its directory, when it was last
written, its turns, its tokens, how they divided, the cache figures, the model that answered its
last turn and the service that answered it, and for nothing it says.
Which records belong to a project is decided by the path inside each record and never by the name of
the directory holding them, which two working directories can share. A project that is not a
directory, an empty directory, a count of zero or above 9223372036854775807, a count that is not a
number, a repeated flag and any other word are refused with the status for an argument (CLI-6) and
print no figures.

A session whose record names no model is its own row, named `unknown`: a record written before the
model was kept, one whose turns never reached a server, and one copied in from another program. A
record that holds no turns or tokens counts as a session with none. A record whose split names more
than its own tokens is cut to the tokens, so a figure somebody edited cannot make the tokens left
without a split wrap, and a record whose cache read names more than its read is cut to the read, so
no row's hit rate passes 100%.

The desktop app answers the same totals through the bridge method `session.stats`, which calls the
same totalling and the same grouping into rows of a model and its service as the command, and shows
them in a "Token Spend Across Chats…" dialog, opened from the command list for every project or
from a project heading's menu for that project. `directory` stands for `--project <dir>` and `days`
for `--days <n>`, and the answer always carries the total and a row for each model and service, so
the dialog's "by model" choice only changes which rows it draws. Each row and the total carry the
cache read, cache written and hit-rate figures, and each row carries the service's word, `null` for
the `unknown` service. The bridge also sends the hit rate as the command prints it, each row's
service as the command shows it, and the command's third note, each made by the same function the
command calls, in the `en-US` catalog the bridge's binary chooses
([LOCALE-7](localization.md#LOCALE-7)). The dialog draws those strings as sent, with the cache
columns and, with the model rows, a service column, so a model served by two services is two rows that
name which service each is. A model row with no name has `null` for its model, which the dialog
shows as `unknown`, and the directory sent back is cleaned as the scope sentence's is. A directory
that is not one is refused with `not_a_directory`, and a count of zero, a negative count, one above
9223372036854775807 and one that is not a whole number with `bad_request`, and a refusal carries no
figures. The answer gives the count of entries that could not be read as `unreadable`, and the
counts the command's third note gives, and the dialog says how many entries could not be read when
there were any, says the third note when any session carries no cache figures, and always says that
an incognito session is not counted. The answer also carries that sentence as `reportedCost`, `null` where
no reply stated a cost, and the dialog draws it as sent. The method writes nothing, needs no open session, and answers
the same under incognito. The dialog shows tokens and no price, for the reason under Known costs.
The window may ask about a directory only when the app offered it, as for `session.purge`
([TRUST-20](trust-map.md#TRUST-20)), so a project never opened in the desktop app is counted there
only in the total for every project.

**Why.** `/cost` answers what one session spent, and nothing answers what a week of them spent,
which models took it, or which project it went to without opening each record. The figures are the
ones the program already wrote down, so nothing here is estimated, and a person asking is the one
reading the answer, so none of it goes to a planner.

**Known costs.**

- No price is composed or estimated. The only figure in money is what the replies themselves stated
  they cost ([SESSION-43](sessions.md#SESSION-43)), which covers only the replies that stated one and
  is never added across currencies. [sessions.md](sessions.md) gives the reason a price is not composed:
  no model listing carries one, and the record keeps the cache figures as session totals and not
  per turn.
- Read is the tokens the model was sent, which is the total less what it wrote, so a prompt the
  service answered out of its own cache is counted as read, and cache read is a part of read and
  not added to it. A record that holds tokens and no split counts all of those tokens in the
  unsplit column. The hit rate is taken over the read tokens of the sessions that carry cache
  figures, so a session on a service that states none, and a record from before the figures, lower
  neither cache column nor the rate, and the note on stderr says how many such sessions there are.
  A record from before the figures that this build resumes gets a cache block from its new turns
  while its read count still holds the older turns, so its hit rate reads lower than its cache
  served. A session that moved from a service that states the figures to one that states none
  keeps its block, so the reads of its silent turns are in the denominator and lower the rate.
- A session is counted whole, under the day it was last written and the model and the service that
  answered its last turn. A session that ran over several days is counted when it was last written,
  and one that changed model or service part way is counted under the model and the service it ended
  on, because the record keeps neither a time nor a model nor a service for each turn.
- Each record is counted, and a record can hold spend another record holds. A session forked with
  `--fork` or `/branch` starts with the spend of the original up to the fork, and one moved with
  `/cd` leaves its record in the directory it came from beside the record it writes in the new one,
  which holds the spend so far. Such a session is counted once for each record, so the totals can read
  higher than what was spent. The record keeps no link from a copy to what it was copied from, so
  nothing here can tell them apart.
- The session count includes a session copied in from another program and one whose turns never
  reached a server. Each spent nothing, so the count can read higher than the number of sessions that
  ran here.
- A record keeps its directory as the text `Path::display` gave, so a project whose name is not valid
  UTF-8 is told from an ordinary directory spelled with that rendering only up to the rendering: the
  first's exact bytes match no record, so its total is empty, and the second's matches what either
  wrote. The same holds for `sessions list`.
- A model's name is free text from the server. One cut to 60 characters is one row with every other
  model that begins the same way, one named `unknown` shares the row of the sessions that name none,
  and one named `Total` prints a row labelled like the total.
- `--project` with no directory is this directory, so a script that passes an unquoted variable that
  is empty asks about this directory. A quoted empty one is refused.
- Every record is read whole to find the nine fields, so the time grows with the size of the store.

`verified-by: bravebot_cli::stats::the_words_say_how_far_back_whether_to_split_by_model_and_where`
`verified-by: bravebot_cli::stats::a_flag_after_project_is_a_flag_and_leaves_the_project_as_this_directory`
`verified-by: bravebot_cli::stats::a_muddled_request_is_refused_rather_than_guessed_at`
`verified-by: bravebot_cli::stats::the_most_days_that_can_be_printed_back_are_accepted_and_one_more_is_not`
`verified-by: bravebot_cli::stats::an_empty_directory_after_project_is_refused_and_not_read_as_this_one`
`verified-by: bravebot_cli::stats::the_cache_columns_and_the_hit_rate_count_the_sessions_that_carry_cache_figures`
`verified-by: bravebot_cli::stats::a_model_answered_by_two_services_is_a_row_for_each_service`
`verified-by: bravebot_session::stats::the_hit_rate_is_taken_over_the_sessions_that_carry_cache_figures_only`
`verified-by: bravebot_session::stats::a_record_without_cache_figures_is_older_only_where_it_names_no_service`
`verified-by: bravebot_session::stats::a_model_is_a_row_for_each_service_and_a_word_that_is_no_service_is_none`
`verified-by: bravebot_session::stats::a_stated_miss_is_in_the_hit_rate_and_a_silent_service_is_counted_apart`
`verified-by: bravebot_cli::running::a_stated_cache_miss_is_kept_and_counted_and_a_silent_service_is_counted_apart`
`verified-by: bravebot_cli::running::stats_names_the_service_and_takes_the_hit_rate_over_the_sessions_with_cache_figures`
`verified-by: bravebot_cli::running::stats_writes_the_hit_rate_in_the_number_form_of_its_catalog`
`verified-by: bravebot_cli::stats::a_table_without_models_is_the_total_alone`
`verified-by: bravebot_cli::stats::a_table_with_models_lists_the_one_that_spent_most_first_and_the_total_last`
`verified-by: bravebot_cli::stats::a_model_name_reaches_a_row_with_nothing_a_terminal_would_act_on`
`verified-by: bravebot_cli::stats::a_model_name_with_nothing_left_after_cleaning_is_the_row_for_no_name`
`verified-by: bravebot_cli::stats::a_model_name_of_wide_characters_keeps_the_figures_in_their_columns`
`verified-by: bravebot_cli::stats::the_sentence_says_how_far_back_and_where`
`verified-by: bravebot_cli::stats::a_directory_with_an_escape_in_its_name_is_not_drawn_raw`
`verified-by: bravebot_session::stats::two_records_are_added_into_one_total`
`verified-by: bravebot_session::stats::a_session_last_written_before_the_cut_is_left_out`
`verified-by: bravebot_session::stats::a_project_total_holds_the_sessions_that_ran_there_and_no_others`
`verified-by: bravebot_session::stats::a_record_in_a_shared_store_that_ran_elsewhere_is_not_the_projects`
`verified-by: bravebot_session::stats::a_directory_that_is_not_utf8_is_told_from_an_ordinary_one_only_up_to_its_rendering`
`verified-by: bravebot_session::stats::each_model_is_totalled_on_its_own_and_a_record_naming_none_is_kept_apart`
`verified-by: bravebot_session::stats::a_file_that_is_not_a_record_is_counted_and_adds_to_nothing`
`verified-by: bravebot_session::stats::the_trail_and_the_search_index_beside_a_record_are_not_records`
`verified-by: bravebot_session::stats::a_store_that_cannot_be_listed_is_counted_and_not_read_as_empty`
`verified-by: bravebot_session::stats::a_session_written_the_way_a_front_end_writes_one_is_totalled_as_it_was_written`
`verified-by: bravebot_session::stats::a_record_from_before_spend_was_kept_counts_as_a_session_with_none`
`verified-by: bravebot_session::stats::a_hand_edited_figure_cannot_wrap_or_panic_the_total`
`verified-by: bravebot_session::stats::nothing_recorded_totals_to_nothing`
`verified-by: bravebot_session::stats::the_split_totals_the_records_that_kept_it_and_leaves_the_rest_unsplit`
`verified-by: bravebot_session::stats::a_session_that_went_on_after_an_unsplit_record_is_split_for_the_later_turns_only`
`verified-by: bravebot_session::stats::a_split_past_the_total_is_cut_to_it`
`verified-by: bravebot_session::stats::a_cache_read_past_the_read_is_cut_to_it_in_its_own_row`
`verified-by: bravebot_session::stats::the_stats_total_adds_the_stated_costs_per_currency_and_is_silent_without_one`
`verified-by: bravebot_ui_bridge::stats::session_stats_carries_the_stated_cost_or_null`
`verified-by: bravebot_cli::stats::the_split_is_drawn_under_its_own_headings_beside_the_total`
`verified-by: bravebot_cli::running::stats_adds_up_every_projects_sessions_and_the_day_and_project_narrow_the_total`
`verified-by: bravebot_cli::running::stats_by_model_has_a_row_for_each_model_and_one_for_a_record_that_names_none`
`verified-by: bravebot_cli::running::stats_counts_a_record_it_cannot_read_without_naming_it`
`verified-by: bravebot_cli::running::stats_draws_a_model_name_with_nothing_a_terminal_would_act_on`
`verified-by: bravebot_cli::running::a_muddled_stats_request_is_refused_with_the_argument_status_and_no_figures`
`verified-by: bravebot_cli::running::stats_runs_under_incognito_and_counts_the_records_written_before`
`verified-by: bravebot_cli::running::stats_reports_how_the_tokens_of_one_shot_runs_divided`
`verified-by: bravebot_cli::running::stats_says_how_many_cache_misses_have_no_determined_cause_on_stderr_only`
`verified-by: bravebot_ui_bridge::stats::no_parameters_total_every_project_with_a_row_for_each_model`
`verified-by: bravebot_ui_bridge::stats::a_model_name_reaches_the_answer_cleaned_of_its_escape`
`verified-by: bravebot_ui_bridge::stats::a_directory_keeps_only_the_records_that_ran_in_it`
`verified-by: bravebot_ui_bridge::stats::days_leave_out_a_record_last_written_before_the_cut`
`verified-by: by-construction (the desktop window is not a crate this workspace compiles, so ui/scripts/reports.test.mjs draws the notes under the all-chats table and asserts that the unexplained-share sentence is drawn where the bridge sent one and is absent where it sent none; make check-ui runs it)`
`verified-by: bravebot_ui_bridge::stats::a_count_that_is_no_number_of_days_and_a_path_that_is_no_directory_are_refused`
`verified-by: bravebot_ui_bridge::stats::a_model_answered_by_two_services_is_a_row_for_each_with_its_cache_figures`

<a id="CLI-38"></a>
### CLI-38: `--max-rounds`, `--max-tokens` and `--max-seconds` stop a one-shot run at a limit, on a status of their own

`--max-rounds <n>` is the most rounds of tool calls the run may make, `--max-tokens <n>` is the
most tokens it may have spent when it is about to send a request, and `--max-seconds <n>` is the
most whole seconds it may have been going, counted from the start of the turn, when it is about to
send one. A run that reaches any of them stops
before the round or the request that would pass it ([TURN-14](turns.md#TURN-14)) and ends on status
8 (`BB1008`), with the identifier in front of the message on stderr as CLI-6 has it. The message
says which limit was reached. Without `--json` nothing goes to stdout, as for any failure. With it
the result object (CLI-12) has `reason` `limit` and says what the run had done: the rounds it made
in `steps`, the tokens it spent and the calls it made, with `reply` and `model` empty. `--trace`
puts a line in the trail that says which limit it was.

A run given `--max-tokens` that is projected to pass it is the one exception to "no answer"
([TURN-14](turns.md#TURN-14)): its last request carries no tools, and the answer is written. It
ends on status 8 all the same, with `reason` `limit`, so a script that reads any answer as a
finished run reads the status and finds the limit. The message on stderr says the run answered at the
limit, the answer goes where a run's answer goes (stdout, or `reply` in the result object, with
`model`, `session` and the rounds, tokens and calls filled in as for a finished run), and the
session record is written as for a finished run, so `--resume` and `--continue` carry on from it
([CLI-25](#CLI-25)). `skill eval` reports such a run as stopped, with no score
([SKILLEVAL-5](skill-evals.md#SKILLEVAL-5)).

A firing of a capped schedule entry carries one more limit, what is left of the entry's cap
([SCHEDULE-14](schedule.md#SCHEDULE-14)). It lowers `--max-tokens` to that figure where it is
lower and ends the run as any limit does, and it is not a flag.

A run that finishes within every limit it was given ends as it would without them. A planner that answers after
its last allowed round has not reached the limit, and an answer that carries the total past
`--max-tokens` or the time past `--max-seconds` is still the answer, since the limit stops a request
from being sent and none is left. Where such an answer follows a projection it is the wrapped-up
answer above and ends on status 8. Status 8 is given to a run that was cut short, and to a run
that answered at a limit; a run that finished first ends on 0.

`--max-seconds` also bounds delegation. A run given it starts no delegate while 30 seconds or less
of it is left ([DELEGATE-29](delegation.md#DELEGATE-29)), so the planner has that time to integrate
what its delegates found and report. The refusal is a tool result the planner reads, and the run
goes on. A run not given the flag has no such check. `skill eval` does not take the flag.

Each value is a whole number written in digits, 1 or more. A value that is not, a flag with no
value, a `--max-rounds` of 200 or more, which is the bound a one-shot run carries
([TURN-2](turns.md#TURN-2)), and any of the flags given with `--mode manifest` or `--goal` are refused
with status 2 before anything is sent, and the refusal names the flag. A flag given twice takes the
last value. A session's own limit is the `limit` setting, changed with `/limit` in the terminal
session and with `session.limit` in the desktop window. It applies in those two, which ask the
person when it is reached ([TURN-8](turns.md#TURN-8)), and not in a one-shot run.

**Why.** A CI job that runs the agent cannot say how much it is willing to spend. The only bound is
a constant of 200 rounds, and the run that reaches it answers with what it has and exits 0
([TURN-1](turns.md#TURN-1)), which suits a person reading it. A script needs to tell a run that was
cut short from one that finished, so the limit stops the run and the status says so. Status 1 would
read as something that went wrong, and status 0 as success. A run that was asked to answer at the
limit has an answer, and is still not a finished one: the answer may say that work is left, so it
keeps status 8 for the script to read, and a person who reads the answer gets it.

Refused rather than read as no limit, for the reason CLI-11 gives about two audiences: a script that
computed a bad value asked for a cap, and a run with none costs what the cap was for. Zero is
refused for the same reason, since it would stop the run before its first request, and a script
that means no limit leaves the flag off. 200 and above is refused because the bound that takes a
run's tools away ([TURN-1](turns.md#TURN-1)) ends the run first, on status 0 with an answer, where
the script expects 8.

A manifest run plans the whole run first and makes no rounds of tool calls, so a limit has no round
to stop before. All three flags are refused there, as `--output-schema` is, since the script would
believe it had a limit that nothing enforces.

A goal run (CLI-35) is a turn for each round, and each turn counts rounds of tool calls and tokens
from nothing. A limit given with it would bound each round, and the run could spend it in the first
round and in each of the ten that follow. All three flags are refused there for the reason a manifest
run refuses them: the script would believe it had capped the run.

**Known costs.** A limit in tokens is passed by the request that reached it, as the session limit is
([TURN-8](turns.md#TURN-8)), so it bounds what the run sends next and not what it has spent. It is
counted from the usage the backend reports, so a backend that reports none never stops a run at it.
A limit in seconds is passed by as long as the request in flight takes, and a command or delegate
that is running is not interrupted at it. The final request of a wrap-up is projected from the last
request and not measured, so it can pass the limit. A delegate still running when the run ends is waited for, and what it spends is in the result. No
limit in money is offered, because the tree holds no price table. A run that ends on a limit without
an answer writes no session record, so `--resume` cannot carry it on. No limit applies across the rounds of a
`--goal` run. The flags are refused with it, and the rounds of CLI-35 are what bound its spend.

`verified-by: bravebot_cli::running::a_run_asking_for_a_round_past_max_rounds_ends_on_status_eight`
`verified-by: bravebot_cli::running::a_run_stopped_at_max_rounds_writes_nothing_to_stdout`
`verified-by: bravebot_cli::running::a_run_that_finishes_within_max_rounds_ends_as_it_would_without_it`
`verified-by: bravebot_cli::running::a_run_that_has_spent_max_tokens_sends_no_further_request_and_ends_on_status_eight`
`verified-by: bravebot_cli::running::a_run_that_has_used_max_seconds_sends_no_further_request_and_ends_on_status_eight`
`verified-by: bravebot_cli::running::a_run_that_finishes_within_max_seconds_ends_as_it_would_without_it`
`verified-by: bravebot_cli::running::an_answer_that_passes_max_tokens_is_still_written`
`verified-by: bravebot_cli::running::a_run_projected_past_max_tokens_answers_without_tools_on_status_eight`
`verified-by: bravebot_cli::running::a_wrapped_up_run_writes_its_answer_to_stdout_and_the_limit_to_stderr`
`verified-by: bravebot_cli::running::a_wrapped_up_run_writes_a_session_record_that_a_continuation_carries_on`
`verified-by: bravebot_cli::running::a_gateway_reporting_no_usage_is_not_wrapped_up_by_max_tokens`
`verified-by: bravebot_cli::running::a_limit_that_names_no_count_is_refused_before_anything_is_sent`
`verified-by: bravebot_cli::running::a_manifest_run_refuses_a_limit_and_sends_nothing`
`verified-by: bravebot_cli::running::a_goal_run_refuses_a_limit_and_sends_nothing`
`verified-by: bravebot_cli::main::the_limit_flags_name_the_most_rounds_and_tokens_a_run_may_spend`
`verified-by: bravebot_cli::main::a_rounds_limit_has_to_be_below_the_built_in_bound`
`verified-by: bravebot_cli::running::a_run_asking_for_a_round_past_the_largest_max_rounds_ends_on_status_eight`
`verified-by: bravebot_cli::main::a_limit_flag_that_is_not_a_whole_number_of_one_or_more_is_refused`
`verified-by: bravebot_cli::main::the_last_value_given_for_a_limit_is_the_one_in_force`
`verified-by: bravebot_cli::main::a_manifest_run_refuses_the_limit_flags_by_name`
`verified-by: bravebot_cli::main::a_goal_run_refuses_the_limit_flags_by_name`
`verified-by: bravebot_cli::main::a_limit_flag_may_lead_the_line_like_the_other_task_flags`
`verified-by: bravebot_cli::exit::a_run_stopped_at_its_limit_is_told_apart_from_a_failure`

<a id="CLI-39"></a>
### CLI-39: `acp` serves an editor over the Agent Client Protocol, as `bravebot-acp` does

`bravebot acp` reads newline-delimited JSON-RPC 2.0 on standard input and writes it on standard
output, running the loop `bravebot-acp` runs ([acp.md](acp.md)). It adds nothing to the protocol, so
every clause of that file holds for it. A copy installed without the `bravebot-acp` program serves an editor
with `"command": "bravebot", "args": ["acp"]`.

Standard output holds protocol messages and nothing else ([ACP-6](acp.md#ACP-6)), so a notice from this command goes
to standard error, and an input that ends before any line was sent leaves standard output empty and
ends on status 0. `--settings <file>` names the file the sessions read, as it does for
`bravebot-acp` (CLI-13). The command line settles the process-wide answers before it dispatches, as
for every command (CLI-13), and the command starts the one sweep of what has outlived the retention
period, as the program does.

`--dangerously-skip-permissions` and `--dangerously-bypass-approvals-and-sandbox` are refused with
`acp`, with the status for an argument (CLI-6), before anything is read from standard input, because
an editor is always asked ([ACP-7](acp.md#ACP-7)). Any flag that shapes a session or a task is
refused beside it, as CLI-19 has it for the other commands that start neither. A word after `acp`
is refused the same way, and is never taken as a prompt, except the one flag and way of the next paragraph.

**Why.** The program is built with `bravebot-ui-bridge` and no release ships it, so a person who
installed `bravebot` could not point an editor at anything. A second implementation of the loop in
the command line would be a second path to the agent that the protocol's clauses did not cover, so
the command calls the function the program calls. A bypass flag taken and ignored would let a line
that reads as "never ask" start a program that asks, and one that looks safe in a wrapper script
should fail where it is written.

**Signing in.** `bravebot acp --login <way>` runs `bravebot auth login <way>` for one way of the
list in [CLI-18](#CLI-18) and ends with its status, without starting the loop and without reading
standard input as protocol. It is the command an editor starts from the `args` of an authentication
method it was offered ([ACP-15](acp.md#ACP-15)), appended to `bravebot acp`. The way is named as
`auth login` reads it, and a missing name, a name no way has and any word after the name are
refused as an unknown argument is, with nothing on standard output.

**Known costs.** `bravebot-cli` depends on `bravebot-ui-bridge` for this alone
([layering.md](layering.md)). The command does not call `settle_for_process` of `bravebot-ui-bridge`,
because the command line settles the same answers before it dispatches, and each is settled once.
The `bravebot-acp` program stays, because the tests of the loop start it.

`verified-by: bravebot_cli::acp::acp_answers_initialize_with_one_json_line_and_nothing_else`
`verified-by: bravebot_cli::acp::acp_with_nothing_to_read_writes_nothing_to_standard_output`
`verified-by: bravebot_cli::acp::acp_refuses_the_flags_that_would_stop_the_editor_being_asked`
`verified-by: bravebot_cli::acp::acp_refuses_flags_and_words_that_shape_nothing_it_starts`
`verified-by: bravebot_cli::acp::acp_login_runs_the_way_s_auth_login_and_ends_with_its_status`
`verified-by: bravebot_cli::acp::acp_login_takes_one_way_and_nothing_else`
`verified-by: bravebot_cli::acp::acp_reads_the_named_settings_and_sends_a_slash_word_to_the_model_as_text`
`verified-by: bravebot_cli::acp::acp_treats_an_option_never_offered_as_a_refusal`
`verified-by: bravebot_cli::acp::acp_ending_its_input_with_a_question_waiting_writes_nothing_and_exits`
`verified-by: bravebot_cli::acp::acp_waits_for_the_end_of_an_open_session_before_it_exits`
`verified-by: bravebot_cli::flags::exactly_the_nineteen_commands_that_start_no_session_are_named`

<a id="CLI-40"></a>
### CLI-40: `--issue <url>` and `--pr <url>` give the session the command line opens its links

`--issue <url>` and `--pr <url>` give the interactive session a line opens the issue and pull request
links that `/issue` and `/pr` set. The check, the order the flags are taken in, what a failing value
does, what replaces what and which lines refuse them are in the second paragraph of
[PANEL-12](info-panel.md#PANEL-12). The status for a failing value is the one for an argument
(CLI-6).

**Why.** A link a script or a wrapper already knows should not have to be typed again as a command
in the session. A value that fails the check is refused where it is written. A variable that
expanded to nothing, or to a line holding an escape, would otherwise be dropped without a word, and
a value holding an escape cannot be a link.

`verified-by: bravebot_cli::main::issue_and_pr_flags_are_taken_out_and_set_their_own_link`
`verified-by: bravebot_cli::main::a_value_that_is_not_one_web_address_is_refused_and_not_repeated`
`verified-by: bravebot_cli::main::only_a_line_that_opens_a_session_takes_links`

<a id="CLI-41"></a>
### CLI-41: `skill eval <name>` runs a skill's saved cases with the skill and without it

`bravebot skill eval <name> [--model <model>] [--max-rounds <n>] [--max-tokens <n>]
[--trust-workspace]` runs each saved
case of the skill several times as a one-shot run with nobody to ask (CLI-1), once with the skill in
the catalogue and once with it taken out, and prints a score for each arm and their difference. What
a case is, which skill may be named, how a run is graded and how the scores are made are in
[skills evaluation](skill-evals.md).

Every run carries the limits of CLI-38: the round limit, 12 where `--max-rounds` is not given, and
the token limit where `--max-tokens` is. Each is read as CLI-38 reads it, so a value that is not a
whole number of 1 or more, and a `--max-rounds` of 200 or more, are refused with the status for an
argument. A run that reaches either is reported as stopped and has no score. The command ends on
the status for an argument
(CLI-6) where its words are not the ones above, where the name matches no skill the person could be
offered, where the skill is kept from the planner, and where no case of it is accepted. It ends on 1
after the report when a run ended on an error other than a limit. Status 8 is never used, since a
stopped run does not end the evaluation. Flags that let a run write, `--dangerously-skip-permissions`
among them, are refused with the status for an argument. Standard output holds the report and
nothing else (CLI-5).

**Why.** A run that stops at its cap is a datum of the evaluation and not a failure of the command,
so a script reads the report and not the status for it. A write flag taken would let an evaluation
of a skill change the tree it is graded in.

`verified-by: bravebot_cli::skill_eval::the_name_and_the_four_flags_are_read_and_nothing_else`
`verified-by: bravebot_cli::skill_eval::a_run_that_has_spent_max_tokens_is_stopped_and_has_no_score`

<a id="CLI-42"></a>
### CLI-42: `schedule` installs a recurring one-shot run in the person's crontab, launchd or systemd

`bravebot schedule add --cron "<five fields>" --prompt "<text>" [--dir <path>] [--scheduler <name>] [--deliver-to <path>] [--cap <limit> --per <period> [--zone <name>]]`
writes an entry and has the scheduler it names run `bravebot schedule run-now <id>` at the times the
expression gives: one line of the person's crontab for `crontab`, a plist in `~/Library/LaunchAgents`
loaded with `launchctl load -w` for `launchd`, or a `.service` and a `.timer` in the systemd user
directory enabled with `systemctl --user enable --now` for `systemd`. Without `--scheduler` the
entry is a launchd job on macOS and a crontab line elsewhere, and it holds the choice, so an entry
written before there was one is a crontab line. `list` prints each entry's id, expression, scheduler, directory, what its run may do and its
prompt. `remove <id>` takes the entry's job out of its scheduler and deletes the entry. An id is never given to a second entry: a new entry takes
the id after the highest one the store has a file for, since `remove` keeps the entry's history
under its id. `run-now <id>` starts the entry's
run at once, and `history [<id>]` lists the recorded runs, newest first, each with its status, the
session it recorded and the tokens that session spent ([SESSION-11](sessions.md#SESSION-11)). Any
other word, a number that names no entry, and a flag that `add` does not read are refused with the
status for an argument (CLI-6). `pause <id>`, `resume <id>`, `pending [<id>]` and `clear <id>` pause
an entry, resume it, show the question a firing stopped at and delete that question.
[schedule.md](schedule.md) describes them, the stop at the first question, the skip of a firing that
overlaps the previous one, and the ranges an expression is held to.

An entry holds the expression, the prompt, the directory (this one where `--dir` is not given) and
the mode. The prompt is the person's own text, set at `add` and replaced only by a person's `edit`
([SCHEDULE-15](schedule.md#SCHEDULE-15)). A run is the one-shot run of CLI-1, started with `--json`
in the entry's directory, with the prompt as its task. It writes only where the entry holds
`--accept-edits` or `--dangerously-skip-permissions`, typed on the `add` line, which are the flags
CLI-1 describes and which `add` reads in no other way; `--auto`, and the flag that also switches off
the sandbox, are refused. With neither flag the run reads and reports, and `list` says so in words
for each entry. No other command accepts either flag.

`add` is refused with the status for an argument unless standard input and standard error are a
terminal, so a program a turn runs cannot add an entry. A session's `/schedule` runs the same
subcommands for a typed line, and its `add` stores read mode only ([SCHEDULE-8](schedule.md#SCHEDULE-8)).
`edit` replaces an entry's expression or prompt ([SCHEDULE-15](schedule.md#SCHEDULE-15)). An expression is five fields of digits and
`*`, `/`, `,` and `-` only, so it is never an instruction to the shell, and a prompt is refused when
it is empty, over 64 KiB or begins with `-`. The crontab is read and replaced through the `crontab`
program, `launchctl` and `systemctl` are run for the other two, each found as
[SANDBOX-30](sandboxing.md#SANDBOX-30) says, and only the line that ends with the
entry's own marker is ever replaced or removed. An entry is kept only where its job was installed,
and a job that was written but not loaded leaves no file. A launchd or systemd job is written from
the same five fields: each field's values are listed, `7` is Sunday, and where the day of the month
and the day of the week are both restricted the job has one time set for each, as cron runs on
either. An expression that gives a launchd job more than 2048 times, and a program path that holds a control
character, are refused for those two. The path is escaped for XML in a plist and quoted, with `%` and `$`
doubled, on an `ExecStart=` line. `remove` of a launchd job or systemd timer the scheduler no
longer knows still deletes its files and the entry. A host with no program for the entry's scheduler,
and a platform that is not Unix, refuse `add`, and refuse `remove` of a crontab entry.

The driver reads a run's result for one value, the id of the session it recorded, and accepts it
only where it is a session name. Nothing a run reads or says reaches an entry or the crontab.
`--deliver-to <path>` names the program a run's standard output is handed to when `run-now` has
recorded it, and `list` shows it as `delivers to <path>` or `delivers nowhere`. The bytes are carried
to that program and not read, so the one read above is the only one, and a destination that fails
is said on standard error and changes nothing else ([SCHEDULE-7](schedule.md#SCHEDULE-7)).

`--cap <limit> --per day|week|month|year [--zone <name>]` caps what the entry's runs may spend in a
calendar period counted in a time zone (`UTC` where none is named). `run-now` gives a firing what is
left of the period, as a limit of the kind CLI-38 describes, and skips a firing that finds none
left. `list` shows the cap and what is left ([SCHEDULE-13](schedule.md#SCHEDULE-13),
[SCHEDULE-14](schedule.md#SCHEDULE-14)).

A run is a one-shot run, so a background job its turn started ends with that turn
([RUN-15](tools/run.md#RUN-15)); nothing a job started is left running after the run exits.

**Why.** A recurring job has nobody to ask, so what it may write has to be decided when a person
writes it, in words they typed. The operating system's own scheduler needs no daemon of bravebot's.
Cron runs a job with almost none of the person's environment, so a run that needs a credential
reads it from the state directory, as any run does.

**Known costs.** There is no Windows scheduler. A job that finds no sign-in in the state directory
ends with the status of the one-shot run and records no session. A result goes only to the
program named at `add`, and nothing is sent back to a run.

`verified-by: bravebot_cli::scheduled_runs::an_entry_cannot_be_added_without_a_terminal`
`verified-by: bravebot_cli::scheduled_runs::an_added_entry_is_one_crontab_line_and_listed_with_what_it_may_do`
`verified-by: bravebot_cli::scheduled_runs::a_cron_expression_that_is_not_five_plain_fields_writes_nothing`
`verified-by: bravebot_cli::scheduled_runs::no_command_but_add_accepts_a_write_flag`
`verified-by: bravebot_cli::scheduled_runs::removing_an_entry_takes_its_line_and_its_files_and_no_other`
`verified-by: bravebot_cli::scheduled_runs::a_run_is_recorded_and_listed_by_history`
`verified-by: bravebot_cli::scheduled_runs::a_removed_entrys_id_is_not_given_to_the_next_entry`
`verified-by: bravebot_cli::scheduled_runs::history_is_newest_first_and_shows_the_tokens_the_session_spent`
`verified-by: bravebot_cli::scheduled_runs::an_entry_is_not_kept_where_the_crontab_would_not_take_the_line`
`verified-by: bravebot_cli::scheduled_runs::a_host_with_no_crontab_refuses_add_and_remove`
`verified-by: bravebot_cli::schedule::the_mode_is_read_only_unless_a_flag_was_typed`
`verified-by: bravebot_schedule::schedule::a_directory_that_is_not_utf8_is_refused_and_not_written_as_its_lookalike`
`verified-by: bravebot_schedule::schedule::a_cron_expression_is_five_fields_of_digits_and_the_four_operators`
`verified-by: bravebot_schedule::schedule::a_table_keeps_every_other_line_and_replaces_only_its_own`
`verified-by: bravebot_schedule::schedule::the_session_is_found_outside_the_reply_and_never_inside_it`
`verified-by: bravebot_cli::scheduled_runs::a_systemd_entry_is_a_timer_and_a_service_and_not_a_crontab_line`
`verified-by: bravebot_cli::scheduled_runs::a_launchd_entry_is_a_plist_loaded_and_unloaded_by_its_path`
`verified-by: bravebot_cli::scheduled_runs::removing_a_job_the_scheduler_fails_to_stop_still_deletes_its_files_and_entry`
`verified-by: bravebot_cli::scheduled_runs::an_entry_is_not_kept_where_launchctl_or_systemctl_refuses_the_job`
`verified-by: bravebot_cli::scheduled_runs::an_unknown_scheduler_writes_nothing`
`verified-by: bravebot_schedule::calendar::a_day_and_a_weekday_that_are_both_restricted_run_on_either`
`verified-by: bravebot_schedule::calendar::a_plist_for_more_times_than_the_limit_is_refused`
`verified-by: bravebot_schedule::calendar::a_service_quotes_the_program_and_doubles_what_systemd_would_expand`
`verified-by: bravebot_cli::flags::exactly_the_nineteen_commands_that_start_no_session_are_named`

<a id="CLI-43"></a>
### CLI-43: `trigger` registers a prompt for an event and runs it when a signed delivery arrives

`bravebot trigger add | list | remove | pending | clear | serve` stores a prompt under a name and an
event, and `serve` listens on the loopback address and starts the one-shot run (`-p`, CLI-1) for a
delivery signed with the trigger's secret, giving the run the delivery's body as piped input (CLI-3)
and no byte of it in the prompt. It starts no session and is one of the commands that start none
(CLI-39), so the flags that shape a session are refused beside it. Only `add` takes
`--dangerously-skip-permissions`, and it is the one flag an entry stores. Everything else is
[triggers.md](triggers.md): the signature, the answers, the caps and why the listener decides on
nothing the sender wrote. A trigger is not a `schedule` (CLI-42), which the operating system starts
at a time, and only this command creates one.

**Why.** An event somebody else's service reports should be able to start a prompt without a
terminal left open, and without that service being able to choose what the prompt is, what it may
do or what it is told.

`verified-by: bravebot_cli::trigger::add_takes_the_prompt_after_double_dash_and_no_payload_filter`
`verified-by: bravebot_cli::running::trigger_add_prints_the_secret_once_and_list_and_remove_keep_to_it`
`verified-by: bravebot_cli::running::a_signed_delivery_starts_the_prompt_and_the_planner_never_sees_the_body`
`verified-by: bravebot_cli::flags::exactly_the_nineteen_commands_that_start_no_session_are_named`

<a id="CLI-44"></a>
### CLI-44: `stats compare` sets recorded runs of different swarm sizes side by side, for the same confirmed milestone

`bravebot stats compare <file> --baseline <id>` reads a list of runs the person wrote in `<file>`
and prints how long and how many tokens each took to reach one milestone. The file is a JSON object
with a `runs` list. Each run has an `id`, a `task`, a `model`, a `revision`, a `milestone`, an
`outcome` that is one of `finished`, `failed` and `stopped`, and `workers`, the number of workers it
had at once, at least 1. It may have `setup_ms`, the time before the first worker started,
`confirmed_ms`, the time from the start of setup to the moment the person confirmed the milestone
was reached, and `usage`, one entry for each worker with its `input_tokens` and `output_tokens` up to
that point. Any other key is not read. The file is read only where it is at most 8 MiB. Both words
are required and each is taken once, in either order. A word that opens with `-` other than
`--baseline`, a missing or unreadable file, a file that is not of that shape, two runs with one id, a
run with no workers and a baseline no run is called are refused with the status for an argument
(CLI-6) and print no figures.

`stats compare` also takes the records of swarm runs ([DELEGATE-64](delegation.md#DELEGATE-64))
in place of the file, each named by its path or by the id that names it in the `swarm-runs`
directory, and the baseline is the id of one of them, which is its file name without `.jsonl`. A word
that names a file in the working directory is that file, and is taken for an id only where it names
no file and is made of hexadecimal digits and `-`. A
single file that is not a swarm record is the list of runs above, read as before. A record is read
for the numbers and fixed words of its lines only: `kind`, `at_ms`, `workers`, `delegate`, a
delegate line's `model` and a request line's `input_tokens` and `output_tokens`. No answer's text,
tool call or other key is read, and a line that holds a forged `kind` inside a string is one string,
not a line. [CLI-49](#CLI-49) adds what is read of a run held to an organization. From a record the run's `workers` is the largest `workers` line, `setup_ms` is the least
`at_ms` of a `delegate` line, and the model is the models the delegates ran on, each once, joined by
`+`. The usage has one entry for each delegate: the sum of the `input_tokens` and `output_tokens` of
its `request` lines, whatever their `purpose`, whose `at_ms` is no later than the confirmed time, so
a run's tokens are those spent by the moment the person confirmed, including a delegate's
compactions, processors, checks and server-list checks. A delegate with no `request` line, or with a
`request` line written no later than that time that holds no `input_tokens` and `output_tokens` (the
service stated no usage for that request), has no figure, so the
run's tokens are incomplete and the coverage is drawn out of all its delegates, which can be more
than its `workers`.

A record holds no outcome, milestone or confirmation, because it is written by the run alone. The
person confirms it with `bravebot stats confirm [<record>] --task <word> --milestone <word>
--revision <word> --outcome <finished|failed|stopped> [--at <seconds>]`, each flag once. It writes
the person's typed words, the outcome and the time, `--at` seconds from the start of the turn that
ran the swarm, which is the clock of `at_ms`, as `confirmed_ms` in whole milliseconds, to
`<run>.confirm.json` beside the record, and writes nothing taken from the record, which it opens
only to check that it is one and leaves as it was. A `finished` outcome needs `--at`. For every
outcome, `--at` is refused where it is zero or where its milliseconds do not fit in a number, and
nothing is written. An omitted `<record>` is the latest record in the swarm-runs directory, the
greatest `<seconds>-<hex>` name with the seconds compared as numbers, found from the file names
alone, and `stats confirm` prints its id before the confirmation line. A directory with no record
is refused with status 2 and nothing is written. A swarm run prints no id. The sidecar name replaces the record's extension, so a record `<run>.jsonl` and
a file `<run>.json` in one directory have the same sidecar.
A word that is empty, is more than 60 characters, has a control character or a mark that reorders
text, or has a run of white space or white space at either end is refused and not cleaned, so the
file holds what was typed. A record with no confirmation beside it has no time, so it is not
confirmed: it is listed under `Not compared:` and gives no ratio, and its answer's text, which may
say the milestone was reached, is not read. A confirmation that cannot be read, or that is more than
8 MiB, is refused.

A run is compared when its task, model, revision and milestone are equal to the baseline's, its
outcome is `finished` and its `confirmed_ms` is more than zero. The table has a row for each, the
baseline first, with the workers, the setup time and the elapsed time in whole seconds, the input
and output tokens added over the workers, how many workers have both token figures out of all of
them, the speedup, which is the baseline's `confirmed_ms` over the run's, and the token ratio, which
is the run's input and output tokens over the baseline's. Each ratio is cut to hundredths, not
rounded, and drawn with the decimal separator and `x` of the catalog. The elapsed time includes
setup. A run that does not satisfy the condition is not in the table. It is listed under `Not
compared:` in the order of the file with its reason: the names of the fields in which it differs
from the baseline, that it ended on an error, that it was stopped, or that the milestone was not
confirmed. A run that failed or was stopped is listed so whatever else it carries.

A token figure is complete only where `usage` has exactly one entry for each worker (each delegate,
for a record) and every entry has both figures. Otherwise the run shows `-` for its tokens and for
its token ratio, shows the number of workers that are covered, and keeps its speedup. A baseline
with incomplete tokens gives no run a token ratio. A baseline that failed, was stopped or has no
confirmed time is left out, and no run has a ratio. The output says so, and the runs that match it
are drawn with `-` for both ratios. The sums and the ratios stop at the largest number a count
holds.

`stats compare` writes nothing and starts no worker, and `stats confirm` writes only the one file
above. Neither reads a report or model output: the decisions are comparisons of the equality of
four words, a fixed outcome word and numbers the person wrote or the driver counted, so a report
that claims the milestone was reached confirms nothing, and no figure is extrapolated or rerun. Only
a run's `id`, `task`, `model`, `revision` and `milestone`, which the person wrote or, for the
model, which the run's own `delegate` lines name, are words that are not fixed. The sentence that
says what the figures are draws those five of the baseline, the table and the list under `Not
compared:` draw the `id` of each run, and each word is drawn with the characters a terminal would
act on removed and cut to 60 characters.

**Why.** A person choosing how many workers to give a task needs to know what the extra workers
bought in time and what they cost in tokens, for the same task, model and revision, measured to a
moment a person agreed the work had got to. A ratio over runs that did different work, or that
never got there, or whose usage is partly missing, reads as a result and is not one.

**Known costs.**

- The moment a milestone was reached is the person's to say, with `stats confirm`. The record
  keeps the number of workers, the time of each line and what each request spent, and the
  person's confirmation is a separate file, so a record that was never confirmed cannot be
  compared. The record of a session keeps its total tokens and turn times
  ([SESSION-11](sessions.md#SESSION-11), [SESSION-12](sessions.md#SESSION-12)) and nothing of
  this.
- A run is as comparable as the person says it is. Two runs given equal words for a task are taken
  as one task, and the command cannot tell that they were not.
- A speedup of runs whose setup differs includes the difference, since the elapsed time includes
  setup. The setup time is drawn beside it so the two can be told apart.
- A request that is still running at the confirmed time has no line yet, so the tokens it spends
  are not counted. A request is written when it ends.
- A delegate that waits for a pool slot or for the gate on first requests is already counted in
  `workers`, because the count starts when the driver starts the delegate's thread
  ([DELEGATE-64](delegation.md#DELEGATE-64)). The figure can be more than the number of delegates
  that ran at the same moment.

`verified-by: bravebot_session::compare::five_workers_at_sixty_minutes_and_twenty_at_thirty_read_two_times_and_one_and_a_half`
`verified-by: bravebot_session::recorded::a_delegate_with_a_request_line_holding_no_counts_is_not_measured`
`verified-by: bravebot_session::compare::a_run_that_differs_in_one_of_task_model_revision_or_milestone_is_left_out_by_name`
`verified-by: bravebot_session::compare::one_workers_missing_usage_withholds_the_token_ratio_and_keeps_the_timing`
`verified-by: bravebot_session::compare::a_worker_with_one_figure_is_not_covered_and_an_extra_entry_does_not_cover_for_it`
`verified-by: bravebot_session::compare::a_failed_stopped_or_unconfirmed_run_has_no_ratio_whatever_it_carries`
`verified-by: bravebot_cli::compare::a_file_is_read_up_to_the_most_bytes_and_no_further`
`verified-by: bravebot_cli::compare::the_baselines_other_words_are_cleaned_and_cut_like_its_id`
`verified-by: bravebot_session::compare::a_report_claiming_success_is_not_read_and_confirms_nothing`
`verified-by: bravebot_session::compare::a_baseline_that_failed_or_is_unconfirmed_leaves_every_run_without_a_ratio`
`verified-by: bravebot_session::compare::a_left_out_baseline_is_listed_in_the_order_of_the_file`
`verified-by: bravebot_session::compare::a_baseline_with_incomplete_tokens_gives_no_run_a_token_ratio_and_keeps_the_speedups`
`verified-by: bravebot_session::compare::a_file_with_a_repeated_id_or_no_workers_or_the_wrong_shape_is_refused`
`verified-by: bravebot_session::recorded::a_run_takes_its_workers_setup_and_usage_up_to_the_confirmed_time_from_the_record`
`verified-by: bravebot_session::recorded::a_record_with_no_confirmation_is_left_out_as_unconfirmed`
`verified-by: bravebot_session::recorded::a_delegate_with_no_request_line_is_not_measured_and_withholds_the_token_ratio`
`verified-by: bravebot_session::recorded::delegates_beyond_the_peak_are_each_measured`
`verified-by: bravebot_session::recorded::an_answer_that_claims_success_or_forges_a_line_confirms_and_changes_nothing`
`verified-by: bravebot_session::recorded::the_model_is_the_set_of_models_the_delegates_ran_on`
`verified-by: bravebot_session::recorded::a_typed_word_is_stored_as_typed_or_refused`
`verified-by: bravebot_session::recorded::the_confirmation_file_holds_only_what_was_typed`
`verified-by: bravebot_session::recorded::a_name_that_is_not_utf8_keeps_its_bytes_in_both_paths`
`verified-by: bravebot_cli::confirm::each_part_is_read_once_and_a_finished_run_needs_its_time`
`verified-by: bravebot_cli::running::stats_compare_reads_recorded_swarm_runs_the_person_confirmed`
`verified-by: bravebot_cli::running::stats_confirm_writes_only_what_the_person_typed_beside_the_record`
`verified-by: bravebot_cli::running::stats_confirm_refuses_a_time_of_zero_or_too_large_for_milliseconds`
`verified-by: bravebot_cli::running::stats_confirm_and_compare_take_a_run_by_the_id_that_names_it_in_swarm_runs`
`verified-by: bravebot_cli::running::stats_confirm_with_no_record_confirms_the_latest_and_says_which`
`verified-by: bravebot_cli::running::stats_confirm_with_no_record_and_no_swarm_run_is_refused_and_writes_nothing`
`verified-by: bravebot_session::recorded::the_latest_record_is_the_greatest_name_by_seconds_then_hex`
`verified-by: bravebot_session::recorded::requests_of_every_purpose_are_summed_up_to_the_confirmed_time`
`verified-by: bravebot_session::recorded::a_delegate_with_only_spend_lines_is_measured`
`verified-by: bravebot_cli::running::stats_compare_refuses_a_confirmation_it_cannot_read_and_prints_no_figures`
`verified-by: bravebot_session::compare::a_ratio_is_cut_to_hundredths_and_the_largest_figures_do_not_wrap`
`verified-by: bravebot_cli::compare::a_file_and_a_baseline_are_read_in_either_order_and_anything_else_is_refused`
`verified-by: bravebot_cli::compare::the_table_shows_two_times_the_speed_for_one_and_a_half_times_the_tokens`
`verified-by: bravebot_cli::compare::a_partial_run_shows_its_timing_and_coverage_and_a_left_out_run_says_why`
`verified-by: bravebot_cli::compare::a_baseline_that_never_reached_the_milestone_is_said_and_an_id_is_cleaned`
`verified-by: bravebot_cli::running::stats_compare_shows_the_speedup_and_token_ratio_and_lists_the_runs_it_left_out`
`verified-by: bravebot_cli::running::stats_compare_refuses_what_it_cannot_compare_and_prints_no_figures`

<a id="CLI-45"></a>
### CLI-45: `--answer-shape name=path` gives a delegate definition an answer shape the person declared

`--answer-shape <name>=<path>` names a delegate definition and a file holding an answer shape, a JSON
object in the result-shape grammar of [SERVERS-33](mcp-servers.md#SERVERS-33). It may be given more
than once, one definition each. The file is the person's, trusted as `--output-schema`'s is, and the
planner never holds its path or its text. The shape is read and vetted before anything is sent, and
is set on the definition of that name after every definition file is read, so it replaces any
`answer:` line that definition's file declares. The definition's delegate is then sent one request
with no tools and no servers, and its caller is shown only the driver's text of what fit the shape
([DELEGATE-65](delegation.md#DELEGATE-65), [DELEGATE-66](delegation.md#DELEGATE-66)). The shape holds
for every turn of the run, a delegate's own included.

The flag is refused, with the status for an argument and before anything is sent, when no value
follows it, when the value has no `=`, an empty name or an empty path, when the file cannot be read,
and when what it holds is not a shape the grammar reads. A name that matches no definition of the
run is said once as a notice and sets nothing.

The flag is also refused with `--mode manifest`, as `--output-schema` and `--agent` are, because a
manifest run is not given a definition for the shape to hold an answer to.

**Why.** A definition's own file declares a shape only where it is in the person's own
`~/.bravebot/agents` ([delegation.md](delegation.md#DELEGATE-65)).
A script that starts a run is the person's too, and has no other way to declare a shape for a
definition it did not write. The value reaches the run from the command line, before the first
request, and no tool argument names it, so the planner cannot set or change a shape.

`verified-by: bravebot_cli::main::an_answer_shape_flag_names_a_definition_and_a_file`
`verified-by: bravebot_cli::main::an_answer_shape_file_is_read_as_its_canonical_text_or_refused`
`verified-by: bravebot_cli::main::a_manifest_run_is_refused_an_answer_shape_before_a_goal`
`verified-by: bravebot_agent::turn::a_shape_from_the_command_line_makes_a_definition_answer_through_it`
`verified-by: bravebot_cli::running::an_answer_shape_on_the_command_line_makes_a_definition_answer_once_through_it`
`verified-by: bravebot_cli::running::an_answer_shape_that_cannot_be_used_is_refused_before_the_run`
`verified-by: bravebot_agent::turn::a_shape_from_the_command_line_replaces_the_shape_the_definition_file_declares`
`verified-by: bravebot_agent::turn::a_shape_from_the_command_line_holds_for_a_delegate_a_coordinator_starts`

<a id="CLI-46"></a>
### CLI-46: `-p`'s own line, and a line typed at `--plain`, can run an MCP server's prompt; a piped line never does

The line given to `-p`, and a line typed at a `--plain` session, is read for
`/mcp__<alias>__<word>` exactly as the same line is read at a terminal's box
([CMD-26](commands.md#CMD-26)): where it names a prompt of a server this run reached and its
arguments parse, the turn fetches that prompt with the arguments given and carries it the way
[mcp.md](mcp.md) says, labelled untrusted and private, and the planner is given a reference rather
than the server's words. `-p`'s argument, and a line typed at `--plain`'s own marker, are a line
the person typed into the command they ran or at the session they are in, so each is read for this
the same as a line typed into the box is. Nothing else is: text read from a pipe (CLI-2, CLI-3) is
never read this way, whatever it holds, because a pipe carries bytes nothing vouched for and not a
command somebody typed. Where the arguments after the word do not parse, `-p`'s run is refused
before it starts, on the status CLI-6 gives an argument, and says which word is wrong; a `--plain`
session instead prints that word and the same reason beside the reply and reads the next line,
since the session itself did not fail. Neither sends the line to the planner as the sentence it
would otherwise read as.

A bare `/mcp` typed at `--plain`'s marker lists the prompt each server this session reached
offers, since this mode draws no menu to show them in; words after it make the line a prompt like
any other, since this `/mcp` takes none. Nothing is sent to the planner by it.

**Why.** `-p "/mcp__github__review_pr number=456"`, and the same line typed at `--plain`, are the
same words a person would type at a terminal's box, and what decides whether a line runs a prompt
is the keystroke that sent it, not which surface read it. A pipe is never that keystroke, so it
never runs one, however it reads.

`verified-by: bravebot_cli::running::a_one_shot_prompt_runs_an_mcp_servers_prompt_and_its_text_stays_quarantined`
`verified-by: bravebot_cli::running::a_piped_line_naming_an_mcp_prompt_is_not_run_as_one`
`verified-by: bravebot_cli::running::a_one_shot_line_naming_an_unparsable_mcp_prompt_is_refused_before_anything_runs`
`verified-by: bravebot_cli::running::a_plain_line_runs_an_mcp_servers_prompt_and_its_text_stays_quarantined`
`verified-by: bravebot_cli::running::a_plain_line_naming_an_unparsable_mcp_prompt_is_refused_before_anything_runs`
`verified-by: bravebot_cli::running::a_bare_mcp_word_in_plain_lists_the_servers_prompt_and_asks_the_planner_nothing`
`verified-by: bravebot_cli::running::a_servers_multiline_description_is_flattened_in_the_plain_listing`
`verified-by: bravebot_cli::running::a_later_turn_in_lines_does_not_refetch_an_earlier_turns_mcp_prompt`

<a id="CLI-47"></a>
### CLI-47: `--idempotency-key <key>` runs a one-shot request once, and answers a retry of it with what it ended with

A one-shot run given `--idempotency-key <key>` claims the key before it sends anything. A run without
the option keeps nothing under this clause. A key that is blank, or that is the next flag, is
refused.

**The request.** A key is used for one request: the working directory and every word of the command
line after the program name. Those are the person's typed words and nothing else. No byte of a file,
a tool result or a pipe is part of it ([LABEL-5](labels.md#LABEL-5)), so a file the prompt names that
has changed does not make a new request. Any difference in the words does, their order and `--json`
included.

**Claim, waiting and conflict.** The first run holds the key until its process ends. A second run
with the key and the same request says on stderr that it is waiting, sends nothing, and is given the
result the first ends with. A run with the key and another request is refused at once on status 9
(`BB1009`) with nothing sent, whether or not the first has ended.

**Replay.** Once a run has ended, every later run with the key and the request sends nothing, says on
stderr that it is repeating an earlier result, and exits with that run's status. With `--json` or
`--json-stream` it prints the result object of [CLI-12](#CLI-12) as the first run rendered it, reply,
calls, delegates and refusals included; `--json-stream` events are not repeated. Without either it
prints the reply, and for a run that did not succeed the identifier and message of
[CLI-6](#CLI-6). A reply withheld for being off `--output-schema` stays withheld. Notices and the
`--trace` trail are not repeated. A replay changes nothing and decides nothing again: what the first
run refused stays refused ([CLI-1](#CLI-1)). A failure is a result like any other, a backend that was
not reached among them, so trying such a request again takes a new key. Two ends keep no result: a
turn that finds no credential, and a run whose process ended first, both described below.

**A run that ended with no result.** A run whose process ended first, killed or interrupted, leaves
its request recorded with no result. The next run with the key and the same request takes it over:
it says so on stderr and runs the request from the beginning, under whatever the command line then
allows. What the earlier run changed is not undone, so a key bounds the turns that are sent for a
request that ended, and not the effects of one that was cut short. Another request is still a
conflict.

**What leaves the key unused.** A run refused before its request is sent, for an argument, a file
named to shape the run that cannot be used, or a configuration that cannot be, keeps no record, so
the corrected command may use the key. So does a turn that finds no credential to send, and so
sends nothing: a gateway with no token or an unusable `keyFile`, a Vertex AI gateway with no Google
token, Bedrock with no AWS credentials, or an account not signed in. A turn that had already spent
tokens or made a call keeps its result, and so does one whose token renewal failed. A `--file` is
read by the turn, so one that cannot be read is a result like any other failure. In each case a
record taken over from a run that ended with no result stays, since that run may have sent the
request.

**Refused.** `--idempotency-key` beside `--incognito`, which keeps nothing to answer a retry from
([INCOG-1](incognito.md#INCOG-1)); beside piped input or `--input-format lines` (CLI-2, CLI-3), which
no request is matched on; and on a command that is not a one-shot run, `--bg` included. A record that
cannot be read or written stops the run with nothing sent, since a key whose state is unknown is not
an unused one. A result that cannot be kept is said on stderr. A scheduled run (CLI-42) is given no
key, so each firing runs.

**Retention.** The record is `idempotency/<SHA-256 of the key>.json` in the state directory, beside a
lock of the same name, readable only by the user ([STATE-1](state-directory.md#STATE-1)). It holds a
digest of the request and, once ended, the status and the result object, reply included. It is
removed with the other files the retention period covers ([STATE-4](state-directory.md#STATE-4)),
after which the key is unused again. A run that asks for a key also treats a record past the period,
which no run holds, as unused: one answered from a record starts no session and so no sweep. Where
the period cannot be determined, nothing expires.

**Why.** A script that lost a reply cannot tell it from a request that never started, and running it
again can repeat what it did to the workspace.

`verified-by: bravebot_cli::running::a_keyed_run_is_answered_again_from_its_record_and_another_request_conflicts`
`verified-by: bravebot_cli::running::a_duplicate_of_a_running_keyed_run_waits_for_its_result`
`verified-by: bravebot_cli::running::a_keyed_run_that_was_killed_is_taken_over`
`verified-by: bravebot_cli::running::a_keyed_run_that_failed_is_answered_with_the_same_failure`
`verified-by: bravebot_cli::running::a_key_is_not_used_by_a_run_that_sends_nothing`
`verified-by: bravebot_cli::running::a_key_is_not_used_by_a_run_the_gateway_has_no_token_for`
`verified-by: bravebot_cli::running::a_key_is_not_used_by_a_run_with_no_google_token`
`verified-by: bravebot_cli::running::a_key_is_not_used_by_a_run_with_no_aws_credentials`
`verified-by: bravebot_cli::running::a_key_stays_used_where_the_key_file_goes_missing_during_the_turn`
`verified-by: bravebot_agent::backend::only_a_missing_credential_says_none_was_found`
`verified-by: bravebot_session::idempotency::a_taken_over_record_outlives_a_run_that_sends_nothing`
`verified-by: bravebot_cli::running::a_key_is_refused_on_a_command_that_is_not_a_one_shot_run`
`verified-by: bravebot_cli::running::a_keyed_run_is_answered_again_with_the_delegates_it_started`
`verified-by: bravebot_cli::running::an_old_record_still_answers_where_the_retention_period_cannot_be_determined`
`verified-by: bravebot_cli::running::a_key_whose_record_is_past_the_retention_period_is_unused_again`
`verified-by: bravebot_cli::running::bg_is_refused_with_what_it_cannot_carry_and_without_a_terminal`
`verified-by: bravebot_session::idempotency::a_record_past_the_retention_period_leaves_the_key_unused`
`verified-by: bravebot_session::idempotency::a_record_a_run_holds_is_not_expired_at_any_age`
`verified-by: bravebot_session::idempotency::a_record_of_another_version_is_an_error_and_not_an_unused_key`
`verified-by: bravebot_cli::keyed::a_reply_said_again_to_a_terminal_writes_no_control_character_raw`
`verified-by: bravebot_session::idempotency::bytes_that_are_not_utf8_are_not_merged_with_their_lossy_reading`
`verified-by: bravebot_schedule::schedule::the_stored_prompt_is_the_one_word_after_dash_p_unchanged`
`verified-by: bravebot_session::idempotency::a_record_that_cannot_be_read_is_an_error_and_not_an_unused_key`
`verified-by: bravebot_session::idempotency::a_sweep_removes_ended_records_past_the_cutoff_and_leaves_held_ones`

<a id="CLI-48"></a>
### CLI-48: `--output-repair 1` allows one request, with no tools, to rewrite a reply that is off the output schema

`--output-repair <0|1>` says how many repair requests the finished reply of a turn may get, and is
read before anything is sent. The default is `0`. Any other count, and `1` without
`--output-schema`, are refused with the status for an argument.

With `1`, a turn that would otherwise end as a success, and whose reply does not match the schema
([CLI-28](#CLI-28)), is followed by exactly one request. The request holds a fixed instruction, the
schema and the reply, with no tools, no conversation and nothing else of the run. It is asked of the
processor model where one is named ([PROC-13](processors.md#PROC-13)) and of the run's model
otherwise, and only the latter is also sent the schema as `response_format`. The planner is not
asked again, and the conversation and the session record keep the reply the turn gave. What the
request cost is added to the run's tokens.

A repair asked of the run's model, or of a definition's, and answered by another is reported,
whatever the turn's own requests were compared with. Where its answer is the run's `reply`, it fails a
`--model` run as the turn's own reply would ([CLI-10](#CLI-10)).

Where the answer matches, it is the run's `reply`, on one line as CLI-28 writes a value, and
`structured` holds it. Where it does not, or the request fails, or no request is made, the run ends
as it does with `0`, another model's answer being reported as above. For an off-schema reply on an
otherwise successful turn that is status 6, `structured` null, the turn's own reply, and a message
naming where that reply broke the schema.

No request is made when the reply is empty, when the turn did not otherwise succeed, when a limit
the run was given (`--max-tokens`, `--max-seconds` or a spend limit) is used up, or when the reply is
one the planner could not be shown ([LABEL-5](labels.md#LABEL-5)). The kernel decides the last from
the reply's label, so whether a request is made is never decided by untrusted text.

**Why.** A reply that says the right thing in the wrong shape otherwise costs the caller a whole
second run. Rewriting it is a transformation of one finished text, which needs no tool and no
history, and a count the person fixed before the run is one nothing the run reads can raise.

`verified-by: bravebot_cli::running::one_repair_request_makes_a_reply_match_the_output_schema`
`verified-by: bravebot_cli::running::a_repair_that_does_not_match_keeps_the_reply_and_the_schema_status`
`verified-by: bravebot_cli::running::a_repair_request_is_made_only_when_asked_for_and_needed`
`verified-by: bravebot_cli::running::a_repaired_reply_is_not_given_to_the_planner`
`verified-by: bravebot_cli::running::a_repair_is_asked_of_the_named_processor_model`
`verified-by: bravebot_cli::running::a_repair_answered_by_another_model_says_so_and_fails_a_named_one`
`verified-by: bravebot_cli::running::a_turn_that_did_not_succeed_gets_no_repair_request`
`verified-by: bravebot_agent::output_repair::each_limit_used_up_stops_the_repair`
`verified-by: bravebot_cli::running::an_output_repair_count_other_than_none_or_one_is_refused`
`verified-by: bravebot_agent::output_repair::only_a_reply_the_planner_may_read_is_given_to_the_repair`
`verified-by: bravebot_agent::output_repair::an_unusable_processor_model_sends_no_repair_and_says_so`

<a id="CLI-49"></a>
### CLI-49: `--organization <name>` holds a run to the person's organization, and `stats compare` recommends one from what the person confirmed

`--organization <name>` holds a one-shot run to an entry of `organizations`
([DELEGATE-82](delegation.md#DELEGATE-82)) and records it
([DELEGATE-83](delegation.md#DELEGATE-83)). It is refused before anything is sent with a name the
setting does not define or a record cannot hold, or an unusable entry, with `--mode manifest`,
`--goal`, `--output-repair 1` or `--input-format lines`, and for a run that works under a
definition, since that run starts no delegate of its own choosing. The requests of `--goal`'s judge
and of an output repair are made outside the turn the record covers.

`stats compare` ([CLI-44](#CLI-44)) reads such a record's `organization` line and, for the model,
the model of the run's own `request` lines, so organizations whose delegates use different models
are compared. The run's own tokens count beside its delegates', and a run with no delegate is one
worker. The table gains an organization column. For each organization it says how many of the
confirmed runs that share the baseline's task, model, revision and milestone reached the milestone.
A record with no confirmation counts for none.

It recommends the organization with the largest such share, then the least median elapsed time. It
recommends none with fewer than two organizations, on a tie, where no run reached the milestone, or
where the baseline is not in the table. Token counts take no part. The recommendation is printed
only: nothing stores it or selects an organization from it.

**Why.** How a run ended and when it reached the milestone are the person's typed words. An exit
status or a model's report would let content nobody vouched for decide the answer.

`verified-by: bravebot_cli::organizations::two_organizations_are_recorded_and_compared_with_a_recommendation`
`verified-by: bravebot_cli::organizations::a_run_that_cannot_be_held_to_its_organization_is_refused_before_any_request`
`verified-by: bravebot_session::compare::the_recommendation_is_the_share_that_met_the_milestone_then_the_median_time`
`verified-by: bravebot_session::compare::nothing_is_recommended_where_the_confirmations_do_not_separate_two_organizations`
`verified-by: bravebot_session::compare::a_run_nobody_confirmed_and_a_run_of_another_task_count_for_no_organization`
`verified-by: bravebot_session::recorded::a_run_held_to_an_organization_counts_its_own_requests_and_its_own_model`

## Running a recipe

`bravebot --recipe <name> [name=value ...]` runs a stored recipe in place of a planned run.
[recipes.md](recipes.md) says what it refuses, who approves the plan, and that it asks for no
missing input.

<a id="CLI-50"></a>
### CLI-50: `--agents` gives definitions to a session or a run, and is refused where `--agent` is

`--agents <json|path>` applies to a session, a resumed session, a session in lines and a one-shot
run. What an entry may hold, what it outranks and how its file is held are
[ADDRESS-16](addressing-a-definition.md#ADDRESS-16). The flag is taken out of the arguments before
anything dispatches on them, and if it is given twice the last value is used.

It ends the run on the status CLI-6 gives an argument, before any turn and on the result of a
`--json` run, when no value follows it, when the value is blank or opens with `-`, when the file
cannot be read or is not a file, and when an entry is bad. It is refused beside every command
`--agent` is refused beside, with `--mode manifest`, with `--layout` and on a deep link, and `/bg`
refuses to move such a session, since the process it would start is given no `--agents`.

The line that resumes a session started with it repeats the flag, since a session addressed to one of
its definitions is not found without it. Where the session moved and the absolute path of the file
is not text, the line leaves the flag off and says so. herdr is sent no command to reopen such a
session ([HERDR-10](herdr.md#HERDR-10)).

`verified-by: bravebot_cli::resume_flags::an_agents_file_in_a_directory_that_is_not_text_is_left_off`
`verified-by: bravebot_cli::running::a_run_given_a_bad_entry_exits_before_the_first_turn`
`verified-by: bravebot_cli::given_agents::the_flag_is_taken_out_and_the_last_value_is_used`
`verified-by: bravebot_cli::given_agents::a_flag_with_no_value_is_refused`
`verified-by: bravebot_cli::given_agents::a_value_that_cannot_be_used_is_refused`
`verified-by: bravebot_cli::given_agents::the_flag_is_refused_beside_a_command_that_starts_no_session`
`verified-by: bravebot_cli::main::a_manifest_run_is_refused_the_flags_it_cannot_take_in_order`
`verified-by: bravebot_cli::running::a_manifest_run_given_agents_is_refused`
`verified-by: bravebot_cli::layout_flag::a_line_that_is_not_a_bare_start_is_refused_naming_both_flags`
`verified-by: bravebot_cli::resume_flags::an_agents_value_is_repeated_and_its_file_made_absolute`
`verified-by: bravebot_cli::resume_line::a_session_started_with_agents_prints_the_flag_on_the_line`
`verified-by: bravebot_cli::resume_line::a_session_given_agents_is_neither_reopened_by_herdr_nor_handed_over`
`verified-by: bravebot_cli::running::bg_is_refused_with_what_it_cannot_carry_and_without_a_terminal`
`verified-by: bravebot_cli::running::a_link_that_asks_for_more_or_is_switched_off_starts_nothing`
