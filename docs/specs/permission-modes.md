---
id: MODE
title: How much a session asks before it acts
status: normative
governs:
  - crates/agent/src/permission_mode.rs
  - crates/agent/src/plan_approval.rs
  - crates/agent/src/delegate.rs
  - crates/agent/src/manifest.rs
  - crates/cli/src/main.rs
  - crates/cli/src/invocation.rs
  - crates/cli/src/flags.rs
  - crates/cli/src/one_shot.rs
  - crates/cli/src/workspace.rs
  - crates/tui/src/state.rs
  - crates/tui/src/state/settings.rs
  - crates/ui-bridge/src/bridge.rs
  - crates/ui-bridge/src/manifest.rs
guards:
  - symbol: Confining
  - symbol: PermissionMode
  - symbol: Task::with_permission_mode
  - symbol: Session::starting_in_bypass
  - symbol: Session::make_bypass_unreachable
  - symbol: Session::cycle_permission_mode
documented-by:
  - docs/website/docs/security/permissions.md
  - docs/website/docs/security/permission-modes.md
---

## Scope

A standing answer to the questions a person is otherwise asked one at a time. Six modes: asking,
accepting edits, planning, auto ([auto-mode.md](auto-mode.md)), accepting runs, which is offered only
where the sandbox mode is `off`, and bypassing every check. One key
cycles them, and `/plan` sets planning. The mode in force is
drawn under the input box for as long as it holds.

What each of those questions *is*, and what a prompt owes its reader, is
[prompting.md](prompting.md). This spec covers only who answers them and what an answer amounts to
when nobody is asked.

A mode is not a rule. Rules written in advance in the settings file are
[permissions.md](permissions.md), they decide whether there is anything to prompt about, and a mode
answers a prompt that a rule has already permitted to exist. The two meet in MODE-6.

## What a mode decides

<a id="MODE-1"></a>
### MODE-1: asking is the mode a session opens in unless a flag or the person's own setting says another, and the only one that puts every effect to a person

A session with nothing chosen asks about a write, a run, a command's output, and a file nobody
vouched for, exactly as one does where no mode can be chosen at all. A one-shot run is in this mode
unless a flag in MODE-5 was given.

A session opens in another mode in two cases, and both are the person's own choice. A mode flag on
the line opens it in that mode (MODE-5). Otherwise `permissions.startInAuto` in the home settings
file, or in the file `--settings` names, opens in auto a session the terminal client or the desktop
window opens ([AUTO-1](auto-mode.md#AUTO-1)). No other key, no checkout's file and no managed file
opens a session in any mode but asking. An editor's session over ACP and a local-host client's
session open asking whatever the setting says, and so does a session a `bravebot://open` link starts
([LINK-2](deep-links.md#LINK-2)), and so do a one-shot run, a scheduled run, a trigger,
`skill eval` and a background session, which never read the key. A delegate has the mode of the turn
that spawned it (MODE-9).

Asking is what the mode does, and not a promise that every one of those questions is reached. The run
question is not put again where the person answered it earlier in the session, where a rule they wrote
in advance covers the line ([permissions.md](permissions.md)), or where the audited table proves it
([tools/command-line.md](tools/command-line.md)); the record [tools/run.md](tools/run.md) specifies
is a fourth such road and one a one-shot run does not read. A fifth is the person's trust of the directory,
for a line the sandbox holds ([tools/run.md](tools/run.md#RUN-5)). None of them is a mode, and choosing this
one takes nothing back.

**Known cost.** In a directory the person trusted at a question that said so, a plain line the sandbox holds
runs in this mode without being asked about, so there this mode does not put every run to a person. The rule
`Bash(*)` in `permissions.ask` restores asking for every line ([permissions.md](permissions.md#PERM-2)).

**Why.** The mode nobody selected cannot be one that stops asking. Every other mode here is a
decision somebody made; this one is what holds when they have made none.

`verified-by: bravebot_agent::permission_mode::the_default_mode_asks_about_everything`
`verified-by: bravebot_agent::permission_mode::asking_puts_a_write_a_run_an_output_a_file_and_a_vouch_to_the_person`
`verified-by: bravebot_tui::state::tests::a_session_starts_by_asking_about_everything`
`verified-by: bravebot_tui::app::tests::permissions::a_session_opens_asking_unless_the_line_or_the_persons_setting_says_auto`
`verified-by: bravebot_cli::auto_start::the_flag_opens_a_session_in_auto_and_a_start_without_it_asks`
`verified-by: bravebot_cli::running::a_one_shot_run_with_no_flag_and_no_setting_opens_asking`
`verified-by: bravebot_cli::scheduled_runs::a_scheduled_run_opens_asking_where_the_home_settings_open_sessions_in_auto`
`verified-by: bravebot_cli::skill_eval::a_run_that_would_write_is_refused_where_the_home_settings_open_sessions_in_auto`
`verified-by: bravebot_cli::auto_start::only_the_terminal_client_and_the_windows_bridge_read_the_setting`
`verified-by: bravebot_cli::running::a_trigger_run_opens_asking_where_the_setting_opens_sessions_in_auto`
`verified-by: bravebot_cli::running::a_background_session_opens_asking_where_the_setting_opens_sessions_in_auto`

<a id="MODE-2"></a>
### MODE-2: accepting edits answers the write prompt and no other, except where the write would create a credential or lands on a protected path

A write goes through unasked. A run, a command's output, a file nobody vouched for and the removal
of a file a delegate's checkout deleted ([CHECKOUT-14](checkouts.md#CHECKOUT-14)) are still put
to the person. Under the sandbox mode `read-only` a write is refused before there is a prompt to
answer ([SANDBOX-22](sandboxing.md#SANDBOX-22)), so this mode lets none through there.

A write the credential scan found a value in that a person decides about
([CRED-16](credential-protection.md#CRED-16)) is put to the person as well. The mode is not the
person, and the approval is for the exact bytes they were shown. Where nobody is there to be shown
them, the write is refused and the planner is told nothing was created
([CRED-13](credential-protection.md#CRED-13)). The person may answer for the file for the rest of
the session or past it, and the credential spec says how far each answer reaches. What decides this is the
finding the policy layer produced, never the body of the write.

A write to a protected path is put to the person as well ([PERM-9](permissions.md#PERM-9) lists the
paths). The list is fixed: any `.git` component, any `.bravebot` component, any `.husky` component,
and the files `.gitmodules`, `.gitconfig` and `.pre-commit-config.yaml` wherever they are. A file
there is code that runs later with the person's own rights, such as a git hook the next `git commit`
starts. The mode is not the person, so it does not answer it; where nobody is there to ask, the
write is refused ([PROMPT-9](prompting.md#PROMPT-9)). The match is on the path the planner named and
on the path it lands on once links are followed, so a write through a link to `.git` asks. A file
with a hard link is matched on each of its other names, and one whose name lands on a name that is
not UTF-8 asks. The decision reads no byte of the body.
The file `--settings` named is in the protected set, wherever it sits and also where it does not
exist yet, so accepting edits does not answer a write to it and an `Edit` allow rule does not
either; where nobody can ask, the write is refused. Bypassing answers it as it answers any protected
path, and the sandbox profile on macOS still refuses a stage the file under bypassing
([SANDBOX-14](sandboxing.md#SANDBOX-14)).
Putting old bytes back with a rewind or `/hunks` is such a write, and this mode does not answer it
either; only bypassing does ([SESSION-19](sessions.md#SESSION-19)).

A run whose line redirects into a protected path is put to the person in the same way, in accepting
edits, auto and plan mode alike, and refused where nobody can be asked. The question cannot be
remembered. It reads the destinations of the plan and the file system, never what a stage wrote.

`verified-by: bravebot_agent::permission_mode::only_bypassing_answers_a_run_with_a_protected_destination`
`verified-by: bravebot_agent::turn::accepting_edits_and_ask_put_a_redirection_into_a_hook_to_the_person`
`verified-by: bravebot_agent::turn::an_unattended_turn_refuses_a_run_into_a_protected_path_and_tells_the_planner`
`verified-by: bravebot_agent::turn::accepting_edits_and_an_allow_rule_do_not_answer_a_write_to_the_named_settings_file`

**Why.** A write and a run are not the same risk. A write lands in a tree the person can read
afterwards, and `git diff` shows them all of it; a program runs with everything their own shell has,
leaves no diff, and its output is what the next stage reads. A mode named for edits that also
stopped asking about programs would be granting the larger thing quietly.

A one-shot run can open in this mode with `--accept-edits` ([MODE-5](#MODE-5)). Nobody is there to
be shown a credential write, so it is refused and the planner is told nothing was created; a run, a
fetch and a vouched-for file are refused as they are in any run nobody can ask
([CLI-1](cli.md#CLI-1)).

A credential is the exception on the write side. The diff shows the person the value, and by then it
is in the tree, which is the one place [credential-protection.md](credential-protection.md#CRED-13)
says it must not reach unasked. The question has to come before the write, and a mode chosen to
stop reviewing diffs one at a time is not somebody saying they will not look at a secret, so the
mode cannot be what answers it. Bypassing is that statement (MODE-4).

`verified-by: bravebot_agent::permission_mode::accepting_edits_lets_writes_through_but_not_commands`
`verified-by: bravebot_cli::running::an_accept_edits_run_refuses_a_write_that_would_create_a_credential`
`verified-by: bravebot_cli::running::an_accept_edits_run_refuses_a_command`
`verified-by: bravebot_agent::permission_mode::accepting_edits_puts_a_protected_write_to_the_person_and_bypassing_answers_it`
`verified-by: bravebot_agent::turn::accepting_edits_and_an_allow_rule_do_not_answer_a_write_that_runs_code_later`
`verified-by: bravebot_agent::turn::a_write_through_a_hard_link_to_a_hook_is_put_to_the_person`
`verified-by: bravebot_agent::tools::tests::confinement::a_name_that_lands_on_a_name_that_is_not_text_is_held_by_every_file_tool_predicate`
`verified-by: bravebot_agent::turn::accepting_edits_puts_an_edit_of_a_hook_to_the_person`
`verified-by: bravebot_agent::workspace::accepting_edits_does_not_answer_a_restore_onto_a_protected_name`
`verified-by: bravebot_agent::turn::accepting_edits_puts_a_download_into_a_hook_to_the_person`
`verified-by: bravebot_agent::manifest::accepting_edits_puts_a_planned_write_to_a_hook_to_the_person`
`verified-by: bravebot_agent::turn::under_read_only_the_file_tools_write_nothing_in_any_permission_mode`
`verified-by: bravebot_agent::permission_mode::accepting_edits_puts_a_credential_write_to_the_person_and_bypassing_answers_it`
`verified-by: bravebot_agent::turn::only_bypassing_answers_a_credential_write`
`verified-by: bravebot_agent::turn::only_bypassing_answers_an_edit_that_leaves_a_file_holding_a_credential`
`verified-by: bravebot_agent::turn::a_yes_to_a_credential_write_covers_no_write_after_it`
`verified-by: bravebot_agent::turn::always_for_a_credential_write_covers_that_file_and_no_other`
`verified-by: bravebot_agent::manifest::approving_a_plan_is_not_approving_a_credential_it_writes`
`verified-by: bravebot_tui::credential_mode_tests::always_for_a_credential_covers_a_later_write_to_the_same_file`
`verified-by: bravebot_tui::credential_mode_tests::always_for_a_credential_does_not_follow_the_session_through_cd`
`verified-by: bravebot_tui::credential_mode_tests::always_for_a_credential_does_not_outlive_clear`

<a id="MODE-3"></a>
### MODE-3: plan mode refuses a write rather than asking about one

The refusal does not depend on how the person would have answered, nor on whether they would have
been asked at all: writing is refused where the prompt would have been approved, and equally where
a path the trust map already covers, or a path a rule in the settings file allows, would have
raised no prompt. Commands, output and vouching are put to the person as they are in every other
mode, and what a command does once it is approved is bounded by that prompt rather than by this
clause.

A manifest run the session starts ([manifest.md](manifest.md#MANIFEST-11)) is refused from its
frozen plan, before the plan is put to the person, where any step in it writes a file or acts on an
account through a connector. The plan is
where the mode has to be answered for the same reason the prompt is not: a body the plan carried,
going to a path the person vouched for, raises no write prompt at all, so a refusal that waited for
one would let the whole run through. A plan that writes nothing runs, since there is nothing in it
for this clause to refuse. A call to a server's tool is not a write: the plan runs and the call is
put to the person at its step, as it is in a turn ([MANIFEST-15](manifest.md#MANIFEST-15)).

A run the person moves into plan mode after approving its plan ([MODE-8](#MODE-8)) is refused at the
step: the step reads the mode when it is reached, so a write step that has not run yet is refused
before any prompt, and a step that already ran is not undone.

The planner is told, in the system prompt, that writing is refused for the turn and why.

**Why.** A mode whose only difference was that somebody keeps saying no is a session where the
planner proposes writes and reads back refusals it cannot account for, and a planner that cannot
tell a policy from a mistake retries. Stating it once is what turns a series of refusals into a
constraint the planner can work inside.

A refusal that waited for the prompt would be no refusal in the sessions most likely to be in this
mode. Somebody planning work in a tree they vouched for at startup is exactly the person whose
writes raise no prompt, so the mode has to hold where the prompt is absent or it holds where it is
least needed.

Commands keep their prompt because research is most of what planning is. `git log`, a search and a
test run are how a plan is arrived at, and a mode that could not read the tree would produce plans
made from less than the person can see themselves.

`verified-by: bravebot_agent::permission_mode::plan_mode_refuses_a_write_the_person_would_have_approved`
`verified-by: bravebot_agent::permission_mode::plan_mode_still_lets_a_command_be_asked_about`
`verified-by: bravebot_agent::permission_mode::only_plan_mode_says_anything_to_the_planner`
`verified-by: bravebot_agent::turn::plan_mode_writes_nothing_even_where_writes_are_approved`
`verified-by: bravebot_agent::turn::plan_mode_refuses_a_write_the_trust_map_would_have_let_through`
`verified-by: bravebot_agent::turn::plan_mode_refuses_an_edit_the_trust_map_would_have_let_through`
`verified-by: bravebot_agent::turn::plan_mode_refuses_a_write_a_settings_rule_would_have_let_through`
`verified-by: bravebot_agent::manifest::plan_mode_refuses_a_plan_that_writes`
`verified-by: bravebot_agent::manifest::plan_mode_refuses_a_plan_that_acts_through_a_connector`
`verified-by: bravebot_agent::manifest::plan_mode_runs_a_plan_that_writes_nothing`
`verified-by: bravebot_agent::manifest_server_calls::plan_mode_runs_a_plan_that_calls_a_server_and_asks_at_the_step`
`verified-by: bravebot_agent::manifest::plan_mode_chosen_while_the_run_walks_refuses_a_later_write`
`verified-by: bravebot_ui_bridge::manifest::a_session_in_plan_mode_refuses_a_plan_that_writes`

<a id="MODE-4"></a>
### MODE-4: bypassing answers every permission question, including the ones that decide trust

A write, a run, a command's output and vouching for a file nobody vouched for are all approved
without being put to anybody, a write to a protected path and a run redirecting into one included,
the latter also where an earlier part of the line linked the destination to a protected path
([RUN-5](tools/run.md#RUN-5)), and
the question a session opens with about trusting the working
directory is not put either: the workspace is trusted, which is what answering it yes would have
recorded ([trust-map.md](trust-map.md) is what that record means). A directory a settings file
asked for is opened and vouched for without being put either, and so is a directory a
`request_path` is granted for, which is opened for the file tools as `/add-dir` would open it
([PATHREQ-7](tools/request-path.md#PATHREQ-7)). A path outside the workspace that a tool names is
reachable to the file tools, to `run`'s `directory` and to a redirection with no call and no
directory opened, wherever the account can reach it and outside the refusals a granted request
has ([PATHREQ-7](tools/request-path.md#PATHREQ-7)). The source of a `<` in a `run` line is judged as a read
by the same refusals in every mode, bypass included, so a line that reads from `~/.ssh` or from a path
the person's `denyRead` covers is refused when it is approved or answered unasked
([CMDLINE-5](tools/command-line.md#CMDLINE-5)). The file a reference to a listed or searched
file stands for is opened under the same reach, so `vet_content` and `spawn_processor`
are given the file where a call of `read_file` for its path would be. So are the three questions about a
server a checkout asks for: whether to start it, whether to offer its list of tools, and whether to
make a call to one of them ([SERVERS-13](mcp-servers.md#SERVERS-13)), except a call to a server
whose declaration says every call is asked about, which is put to the person in this mode as in every
other ([SERVERS-21](mcp-servers.md#SERVERS-21)). The question before an external worker is started
is put in this mode too ([WORKER-9](external-workers.md#WORKER-9)), and so is each permission request
the started worker makes, since this mode answers no form
([WORKER-11](external-workers.md#WORKER-11)). A request for input a server makes while a call
waits is not answered either: the server is sent `cancel`, nobody is asked, and the person is told in a
notice ([SERVERS-28](mcp-servers.md#SERVERS-28)). Whether a remote server moved
where its reply pointed is not answered: a yes would rewrite the person's declaration to a url the
server wrote, so the hop is refused unasked ([SERVERS-11](mcp-servers.md#SERVERS-11)).
Whether programs may reach a host the allowed-hosts list does not cover is not answered either: the
host is a name a program chose and a yes would open the network to it for every later command, so
`onUnlisted: ask` behaves as `refuse` here ([SANDBOX-24](sandboxing.md#SANDBOX-24)).
The question before a hook an installed plugin carries first fires is not answered either, and neither
is the first-use question of a server a plugin carries: a yes is recorded against a program somebody
else wrote, so only a person's `y` approves either, and where nobody can be asked no plugin hook fires
and no plugin server starts ([HOOK-11](hooks.md#HOOK-11),
[SERVERS-27](mcp-servers.md#SERVERS-27)).

**A web search is answered as a fetch is.** A search the planner proposed is approved without
being put to anybody, and in auto it is not put to the classifier, so the question goes to the person
([WEBSEARCH-2](tools/web-search.md#WEBSEARCH-2), [AUTO-3](auto-mode.md#AUTO-3)).

**A program's write is answered in advance.** Under the sandbox mode `workspace-write` on macOS and Linux,
in a workspace the person has trusted, the stages of a `run`, a delegate's included, are given at the start
every path a `request_path` for writing would be granted ([SANDBOX-28](sandboxing.md#SANDBOX-28)), so
a run does not fail on a sibling directory before the planner can ask. A workspace that is not trusted
accepts no request ([PATHREQ-5](tools/request-path.md#PATHREQ-5)), so its stages are given none. The
refusals of that request hold: the home directory and the directories above it as wholes, `~/.ssh`,
`~/.bravebot`, the credential locations, the places where a write becomes code that runs later (a
shell's startup files, a per-user job, git's own configuration) and the person's `denyRead` and
`denyWrite`. This widens `workspace-write`'s writes, which
is the one way the permission mode widens a sandbox mode ([SANDBOX-22](sandboxing.md#SANDBOX-22)).
The mode never changes which sandbox mode is in force, so `strict` keeps the per-path request, and
bypass does not approve a line that asks to start with no profile
([SANDBOX-29](sandboxing.md#SANDBOX-29)). Bypass approves
the start of a language server only where the sandbox mode is `off`, since a server runs with no
profile and a confining sandbox mode would otherwise be widened for it
([LSP-5](tools/lsp.md#LSP-5)), and a delegate that holds `lsp` is answered as the lead session is
([MODE-9](#MODE-9)). Under
`read-only` the mode answers no write at all: the file tools' writes, a manifest plan that writes
and a spawn asking for a checkout are refused before there is a question to answer
([SANDBOX-22](sandboxing.md#SANDBOX-22)).

**A write that would create a credential is answered too.** A value the credential scan inferred is
a question for the person under MODE-2, and here the flag is the person's answer to it, as it is to
every other question the scan raises: the write lands, with nobody asked and in an unattended run as
in the terminal ([CRED-13](credential-protection.md#CRED-13)). The yes writes nothing down, so
neither of the longer answers a person is offered is recorded by the mode. A value that declared
itself is refused before the mode is reached, here as everywhere.

**A read the credential scan flagged is answered too.** The question put before a flagged file
reaches the planner ([credential-protection.md](credential-protection.md)) is answered yes here, and
the trail names this mode as what answered it rather than recording a person's agreement
([TRACE-7](trace.md#TRACE-7)).

The two prompts that promote one slot's bytes are answered yes unless the run also asked for
auto-vetting ([CHECK-11](vetting.md#CHECK-11)). Where it did, the check's word is what answers in the
absent person's place, and a word that is not `safe` refuses: the alternative is promoting content a
check objected to, which is the one thing the screening was asked for to stop. Refusing is the answer
a check that did not complete gets as well as one that objected, because content has some influence
over the call that reads it and an answer that promoted on a failure is an answer an attacker can
reach. The planner is told the bytes were kept back and is told nothing about what decided that, as
[CHECK-9](vetting.md#CHECK-9) requires of every route. The person is told, beside the refusal, that
auto-vetting kept it back, since in this mode nobody was asked and the transcript would otherwise
show only the planner's sentence. That line is drawn from the mode and the setting and never from
the word, so an unsafe word and a check that could not be made read alike; it is for the person
only ([CHECK-9](vetting.md#CHECK-9)).

**A release this mode made is recorded as this mode's.** The two promotions are the only answers
here that are written into the audit trail as somebody's word about bytes, and where nothing
screened them there is no such word: nobody was shown the bytes and no check was made about them.
So the trail names the mode rather than a person or a check
([CHECK-8](vetting.md#CHECK-8), [OUTPUT-1](tools/read-output.md#OUTPUT-1)). Where screening was
asked for, the check's word is what answered, and the trail names that instead. What the mode
authorises is the promotion; what this decides is what the record of it says.

Vouching is not one of those two. It writes a standing rule about a path rather than promoting one
read, which is a larger question than the one a check answered, so it is approved here however a
check about today's contents came out.

The two about trust are the ones that cost the most. Vouching is what lets a file's contents be
shown to the planner rather than held behind a reference, so in this mode every file the planner
asks to read is shown to it, and the startup question grants that over the whole tree at once
rather than a file at a time. A command's output still goes behind a reference, since a run approved
here vouches for nothing, and a run that asks with `read` has it released in its own result where no
screening was asked for, or where the check made for it finds nothing ([RUN-22](tools/run.md#RUN-22)).

A run approved this way vouches for no program. The list of commands a person said to stop asking
about is written into the session record and outlives the mode, and a record claiming somebody
approved programs they were never shown would be a standing permission nobody granted. The same
holds of a server: a start, a list and a call approved this way write nothing to `mcp-approved`,
`mcp-projects` or `mcp-tools`, and a call is approved once rather than for the rest of the session.

**No check is made where nothing would read its word.** [CHECK-10](vetting.md#CHECK-10) puts a
confined check in front of every prompt that would promote quarantined content, and this is the one
mode where those prompts are answered without being shown to anybody. Where the run asked for no
screening, a check would be a model call whose word nobody reads, so it is not made and the verdict
filled in is the one that claims nothing. Where it asked for screening, the word is read on the two
promotion prompts, so the check is made there; the vouch offer and a server's list read no word in
this mode whatever was asked for, so no check is made before either. This is the only exemption
from that clause.

**The trail names the mode for the vouch offer.** The bypassing mode answers the offer to vouch for a
file without showing the person anything, so the trail records the mode's answer and not a person's
([TRACE-7](trace.md#TRACE-7)): one `approval` entry that names the mode and says nobody was asked,
and a `trust` entry that says the mode answered and the user did not name the file. No entry says the
user was offered the chance, and none says the head of the file was shown. The mode reports its name
with the answer, so the entry is written for the answer that was given, and a delegate lent the
session's confirmer is recorded the same way ([MODE-9](#MODE-9)).

**Why.** The mode is for a place where the blast radius is bounded by something other than these
prompts, which in practice means a container with no network and nothing in it worth losing. It is
the wrong mode everywhere else, and it is named `--dangerously-skip-permissions` for that reason.

`verified-by: bravebot_agent::permission_mode::bypassing_answers_every_permission_question`
`verified-by: bravebot_agent::web_search::bypass_answers_a_search_and_auto_leaves_it_to_the_person_without_a_classifier_word`
`verified-by: bravebot_agent::permission_mode::no_mode_answers_the_question_about_a_plugins_hook`
`verified-by: bravebot_agent::servers::plugin_tests::nothing_but_a_yes_to_that_server_approves_it`
`verified-by: bravebot_agent::turn::under_bypass_the_file_tools_reach_a_sibling_directory_with_no_request`
`verified-by: bravebot_agent::turn::outside_bypass_a_sibling_directory_is_refused_and_no_refusal_names_request_path`
`verified-by: bravebot_agent::tools::tests::arguments::a_redirection_reading_from_a_credential_location_is_refused_in_every_mode`
`verified-by: bravebot_agent::turn::under_bypass_a_reference_to_a_listed_file_beside_the_session_is_opened`
`verified-by: bravebot_agent::turn::outside_bypass_a_reference_to_a_listed_file_beside_the_session_is_refused`
`verified-by: bravebot_agent::turn::a_reference_made_under_bypass_is_refused_once_the_mode_leaves_bypass`
`verified-by: bravebot_agent::turn::under_bypass_a_path_in_each_refusal_category_is_still_refused_and_reaches_nothing`
`verified-by: bravebot_agent::permission_mode::a_language_server_is_answered_unasked_only_by_bypass_with_the_sandbox_off`
`verified-by: bravebot_agent::lsp::a_language_server_start_is_still_asked_about_outside_bypass_with_the_sandbox_off`
`verified-by: bravebot_agent::turn::a_bypass_run_writes_beside_the_session_without_a_request_and_the_trail_says_so`
`verified-by: bravebot_agent::turn::in_an_untrusted_workspace_a_bypass_run_is_given_no_write_a_request_would_add`
`verified-by: bravebot_agent::confine::tests::a_stage_outside_workspace_write_bypass_on_the_lead_session_is_given_no_extra_row`
`verified-by: bravebot_agent::confine::a_bypass_stage_still_cannot_write_a_credential_a_file_run_later_or_a_new_entry_in_home`
`verified-by: bravebot_agent::turn::under_read_only_the_file_tools_write_nothing_in_any_permission_mode`
`verified-by: bravebot_agent::manifest::under_read_only_a_plan_that_writes_is_refused_and_one_that_writes_nothing_runs`
`verified-by: bravebot_agent::turn::under_read_only_a_spawn_asking_for_a_checkout_makes_none`
`verified-by: bravebot_agent::permission_mode::bypassing_promotes_quarantined_content_where_nothing_screens_it`
`verified-by: bravebot_agent::permission_mode::an_unscreened_unattended_release_is_credited_to_the_mode`
`verified-by: bravebot_agent::turn::an_unscreened_unattended_run_credits_the_mode_for_the_output`
`verified-by: bravebot_agent::turn::an_unscreened_unattended_run_credits_the_mode_for_a_promoted_slot`
`verified-by: bravebot_agent::turn::an_unscreened_unattended_run_that_asks_to_read_is_handed_its_output_in_the_same_result`
`verified-by: bravebot_agent::permission_mode::screening_under_bypass_refuses_what_a_check_would_not_pass`
`verified-by: bravebot_agent::permission_mode::screening_under_bypass_still_promotes_what_a_check_found_nothing_in`
`verified-by: bravebot_agent::permission_mode::screening_does_not_reach_the_vouch_offer`
`verified-by: bravebot_agent::permission_mode::a_check_before_promoting_is_made_wherever_its_word_is_read`
`verified-by: bravebot_agent::turn::bypassing_makes_no_check_before_promoting_content`
`verified-by: bravebot_agent::turn::bypassing_fills_in_a_verdict_that_claims_nothing`
`verified-by: bravebot_agent::turn::screening_an_unattended_run_keeps_back_content_a_check_objected_to`
`verified-by: bravebot_agent::turn::screening_an_unattended_run_promotes_content_a_check_found_nothing_in`
`verified-by: bravebot_agent::turn::screening_an_unattended_run_keeps_back_output_a_check_objected_to`
`verified-by: bravebot_agent::turn::screening_an_unattended_run_keeps_back_output_no_check_could_be_made_about`
`verified-by: bravebot_agent::turn::a_read_kept_back_under_bypass_with_auto_vetting_tells_the_person_why`
`verified-by: bravebot_agent::turn::a_read_kept_back_for_no_verdict_says_the_same_to_the_person`
`verified-by: bravebot_agent::turn::a_read_kept_back_where_a_person_was_asked_says_nothing_extra`
`verified-by: bravebot_tui::trust_prompt::bypassing_trusts_the_workspace_instead_of_asking`
`verified-by: bravebot_tui::trust_prompt::every_other_mode_leaves_the_question_to_the_person`
`verified-by: bravebot_agent::opening::bypassing_asks_nothing_and_writes_nothing`
`verified-by: bravebot_ui_bridge::project_questions_tests::bypass_opens_the_named_directories_unasked`
`verified-by: bravebot_ui_bridge::project_questions_tests::bypass_says_a_named_directory_it_could_not_open`
`verified-by: bravebot_agent::turn::under_bypass_a_granted_path_is_open_to_the_file_tools`
`verified-by: bravebot_agent::servers::skipping_permissions_starts_the_server_unasked_and_records_nothing`
`verified-by: bravebot_agent::mcp::bypassing_answers_both_prompts_and_records_nothing`
`verified-by: bravebot_agent::permission_mode::bypassing_refuses_to_move_a_server`
`verified-by: bravebot_agent::permission_mode::bypassing_answers_a_call_to_a_server_unless_it_is_declared_to_ask_every_call`
`verified-by: bravebot_agent::permission_mode::a_host_question_is_asked_in_every_mode_but_bypass_which_refuses`
`verified-by: bravebot_agent::permission_mode::accepting_edits_puts_a_credential_write_to_the_person_and_bypassing_answers_it`
`verified-by: bravebot_agent::turn::only_bypassing_answers_a_credential_write`
`verified-by: bravebot_agent::turn::only_bypassing_answers_an_edit_that_leaves_a_file_holding_a_credential`
`verified-by: bravebot_agent::manifest::bypassing_answers_a_credential_a_plan_writes`
`verified-by: bravebot_tui::credential_mode_tests::bypassing_writes_a_credential_without_asking`
`verified-by: bravebot_agent::mcp::screening_asked_for_makes_no_check_of_a_servers_list_under_bypass`
`verified-by: bravebot_agent::turn::screening_asked_for_makes_no_check_before_a_vouch_under_bypass`
`verified-by: bravebot_agent::turn::a_flagged_read_bypass_mode_let_through_is_recorded_as_the_modes_answer`
`verified-by: bravebot_agent::turn::a_flagged_read_in_a_delegate_under_bypass_is_recorded_as_the_modes_answer`
`verified-by: bravebot_agent::permission_mode::bypassing_names_itself_for_a_flagged_read_and_no_other_mode_does`
`verified-by: bravebot_agent::turn::a_vouch_bypass_mode_answered_is_recorded_as_the_modes_answer`
`verified-by: bravebot_agent::turn::a_vouch_in_a_delegate_under_bypass_is_recorded_as_the_modes_answer`
`verified-by: bravebot_agent::permission_mode::bypassing_names_itself_for_the_offer_to_vouch_and_no_other_mode_does`
`verified-by: bravebot_agent::turn::bypassing_writes_through_a_link_an_earlier_part_made_to_a_protected_file`
`verified-by: bravebot_agent::external_worker::a_worker_nobody_approved_is_not_started`
`verified-by: bravebot_agent::external_worker::a_bypassing_turn_asks_to_start_a_worker_and_puts_its_permission_form`

## Choosing one

<a id="MODE-5"></a>
### MODE-5: bypassing is one rung of the ladder the key walks, and a flag opens the session on it, unless a layer made it unreachable

The key walks asking, accepting edits, planning, auto and bypassing, in that order, and back to asking,
in every session. Where the sandbox mode is `off` it stops on accepting runs between auto and
bypassing ([MODE-15](#MODE-15)). `--dangerously-skip-permissions` does not put the mode on the ladder; it opens the
session in it. Without the flag a session opens asking, unless `--auto` or `permissions.startInAuto`
opened it in auto (MODE-1), and reaches bypass by pressing the key four times from asking and once
from auto, or one more of each where the sandbox mode is `off`. Nothing is asked when it gets there: the line under the input box draws the mode in colour
([INPUT-13](terminal-input.md#INPUT-13)), and that is the only notice, except where auto-vetting is
on: the step that enters bypass then adds one line to the transcript, that a read a check does not
pass is refused and not asked about ([CHECK-11](vetting.md#CHECK-11)). A session opened in bypass
by the flag says the same line at its top when auto-vetting is on, and the plain and one-shot
clients print it after the notice that permissions are skipped.

The flag is taken out of the arguments before anything dispatches on it, so it composes with a
bare invocation, `-p`, `--resume`, `--continue`, `--mode` and `--incognito` alike, and repeating it
asks for the same thing once. A one-shot run has no key to press, so the flag is the whole of what
can say.

**`--accept-edits`** opens a one-shot run in accepting edits ([MODE-2](#MODE-2)), the narrower of
the two flags: writes go through unasked, and everything else is refused as in
[CLI-1](cli.md#CLI-1). It is taken out of the arguments before dispatch on the same footing, so it
composes with `-p`, `--json` and `--settings`. It is refused together with
`--dangerously-skip-permissions`, since a line holding both does not say which was meant, and it is
refused where the line starts no one-shot run, since a session has the key. A `deny` rule still
holds ([MODE-6](#MODE-6)), and an `allow` rule decides a run or a fetch here as it does in a
one-shot run without the flag ([CLI-1](cli.md#CLI-1)). It is not bypassing, so
`permissions.bypassUnreachable` does not refuse it.

**`--auto`** opens a one-shot run in auto ([AUTO-1](auto-mode.md#AUTO-1)), and opens a session in it
where the line starts one in the terminal: a bare `bravebot`, `-i`, `--fork`, `--from-pr`, `--resume`
and `--continue` with no task. A session opened this way draws the mode under the input box and has
the key. It is refused together with `--dangerously-skip-permissions` and with `--accept-edits`,
and on a line that starts neither a one-shot run nor a session, such as `--plain`, `--bg` and
`--handle-uri`. A bypass flag on the line wins over `permissions.startInAuto`, and `--auto` on the line
wins over the setting set to `false`, so a session opens in the one mode the line asks for and the
setting decides only where the line asks for none. `permissions.bypassUnreachable` has no bearing on
`--auto`: it removes bypassing from the ladder, so the key from auto, or from accepting runs where it
is on the ladder, then goes to asking.

**Unless a layer made the mode unreachable.** Where a settings layer in force wrote
`permissions.bypassUnreachable` ([PERM-17](permissions.md#PERM-17)), the mode is not on the ladder and
the key cannot reach it however many times it is pressed. The flag is **refused**: the run stops
before it dispatches, and what it says names `permissions.bypassUnreachable` and the file that asked
for it, so that a flag which is documented and works elsewhere is not left looking like a fault in the
program. Nothing is downgraded to asking, because a run told to stop asking and carried on with a
notice is a run whose author believes it is unattended.

The layers are read again where the session moves to another directory with `/cd` or reads its rules
again with `/clear`. If one of them now wrote the key, the mode comes off the ladder and a session in
it goes back to asking, with a line in the transcript saying why. The ladder does not regain the mode
when a later directory wrote nothing: a restriction a session could lift by moving is not one.

Where the flag was given, moving the key off bypass does not leave the screen blank. The line under
the input box and `/status` name asking, which they do for no session started without the flag: there
asking is what has always happened, and here it is the answer to whether the session stopped skipping
permissions. A session that reached bypass with the key draws nothing when it leaves, as it drew
nothing before it entered, except the line above where auto-vetting was on. Leaving the mode prints
nothing in the transcript, and neither does any other step of the key.

**Why.** The key is pressed by a person looking at the line that draws the mode, so it is as much a
choice as the flag is. Gating the key behind the flag would make a person who decides mid-session to
stop being asked restart the session.

What holds against that choice is `permissions.bypassUnreachable`, which any layer may write
and an administrator may pin ([PERM-18](permissions.md#PERM-18)). It is checked where the flag is
read and where the key is read, so the two cannot disagree about whether the mode is available.

`verified-by: bravebot_agent::permission_mode::bypass_is_reachable_unless_a_layer_made_it_unreachable`
`verified-by: bravebot_agent::permission_mode::the_key_reaches_auto_after_planning_and_before_bypass`
`verified-by: bravebot_cli::main::the_bypass_flag_is_refused_where_a_layer_made_the_mode_unreachable`
`verified-by: bravebot_cli::running::the_skip_permissions_flag_is_refused_where_a_layer_made_bypass_unreachable`
`verified-by: bravebot_tui::app::tests::permissions::the_key_reaches_bypass_without_the_flag`
`verified-by: bravebot_tui::app::tests::permissions::the_key_cannot_reach_bypass_where_a_layer_made_it_unreachable`
`verified-by: bravebot_tui::state::tests::entering_bypass_with_auto_vetting_on_says_what_bypass_refuses`
`verified-by: bravebot_tui::state::tests::entering_bypass_with_auto_vetting_off_says_nothing_extra`
`verified-by: bravebot_tui::state::tests::leaving_bypass_and_other_steps_say_nothing_about_vetting`
`verified-by: bravebot_tui::state::tests::a_session_opened_in_bypass_with_auto_vetting_says_what_bypass_refuses`
`verified-by: bravebot_cli::progress::bypass_with_auto_vetting_says_what_bypass_refuses_after_the_flags_line`
`verified-by: bravebot_cli::progress::bypass_without_auto_vetting_or_without_the_flag_says_nothing_extra`
`verified-by: bravebot_cli::running::a_one_shot_run_in_bypass_says_what_bypass_refuses_only_with_auto_vetting_on`
`verified-by: bravebot_tui::app::tests::permissions::a_session_in_bypass_is_put_back_to_asking_when_a_layer_takes_bypass_away`
`verified-by: bravebot_tui::app::tests::permissions::reading_the_rules_of_a_checkout_that_forbids_bypassing_takes_bypass_away`
`verified-by: bravebot_tui::app::tests::permissions::the_flag_opens_the_session_in_bypass_and_can_be_cycled_out_of`
`verified-by: bravebot_tui::status::named_mode_names_asking_where_the_session_began_in_bypass`
`verified-by: bravebot_tui::render::tests::the_hint_line_names_asking_after_a_session_leaves_bypass`
`verified-by: bravebot_tui::render::tests::the_hint_line_says_nothing_about_the_ordinary_mode`
`verified-by: bravebot_cli::main::permissions_are_enforced_unless_the_flag_is_given`
`verified-by: bravebot_cli::main::the_skip_permissions_flag_is_taken_out_wherever_it_appears`
`verified-by: bravebot_cli::main::the_flag_leaves_every_other_way_of_starting_intact`
`verified-by: bravebot_cli::main::it_composes_with_incognito`
`verified-by: bravebot_cli::running::auto_is_refused_with_the_other_mode_flags_and_where_nothing_opens_in_it`
`verified-by: bravebot_cli::auto_start::a_mode_typed_on_the_line_beats_the_setting`
`verified-by: bravebot_tui::app::tests::permissions::a_session_opens_asking_unless_the_line_or_the_persons_setting_says_auto`

<a id="MODE-6"></a>
### MODE-6: no mode answers a question a rule already refused

A deny rule from the settings file holds in every mode, including the one that asks about nothing. It
refuses before there is anything to prompt about, so there is no prompt for a mode to answer. A mode
stops the asking; it does not discard what somebody wrote down.

**Why.** This looks like the mode working, which is what makes it worth stating. A flag that quietly
undid a `deny` rule would take protection away at the moment somebody was relying on a mode to save
them keystrokes, and the file they wrote it in is the place they would go to check.

`verified-by: bravebot_agent::turn::a_deny_rule_holds_where_every_permission_check_is_bypassed`

<a id="MODE-7"></a>
### MODE-7: no mode answers a question that is not a permission

A question the planner posed, and a line the person typed unprompted, reach the person in every mode.
Neither asks for consent: the first asks for information, and the second is the person speaking.
A request for input an MCP server makes while a call waits is a request for information too, so
bypassing does not answer it: the server is sent `cancel` with nobody asked, and the person is told
([SERVERS-28](mcp-servers.md#SERVERS-28)).

The confirmation of a board retry ([WATCH-26](watching.md#WATCH-26)) is the person's own keystroke
and no mode, rule or allow answers it. It is not a permission: the attempt it starts is gated by the
mode in force when it starts, like any other start ([DELEGATE-10](delegation.md#DELEGATE-10)), so a
mode that asks nothing grants nothing here and one that asks still asks.

**Why.** An answer invented on somebody's behalf is reported to the planner as their own words, so a
mode that answered these would be putting words in the mouth of a person sitting in front of the
session. That a mode stops prompts is not a reason to think they wanted this one stopped.

`verified-by: bravebot_agent::permission_mode::no_mode_answers_a_question_that_is_not_a_permission`
`verified-by: bravebot_agent::permission_mode::no_mode_answers_for_a_line_the_person_typed`
`verified-by: bravebot_tui::app::tests::board::no_mode_answers_a_board_retry_for_the_person`

<a id="MODE-8"></a>
### MODE-8: a mode chosen while a turn runs applies to the rest of that turn

The mode is the session's, and a turn reads it again at each decision rather than once when the
prompt is sent. A mode chosen while a turn runs governs every question and every refusal the turn
reaches after that, and the planner is told when the change matters to it: a change into plan mode
repeats the plan-mode instruction, and a change out of it says the refusal has ended. A change
between the other modes says nothing, as MODE-1 says nothing of them. The system prompt of a turn
says nothing for a mode other than plan, and a notice stays in the conversation after the turn that
pushed it. The driver tags each such notice with whether it says plan mode is on, and the
conversation reads whether plan mode was last told from the newest tagged notice still in its
request, never from the words of a message. The first request of a later turn is compared against
that: a turn that starts outside plan mode says the refusal has ended, and a turn that starts in
plan mode says nothing more, since its system prompt says it. A notice that leaves the request takes
what it said with it, so a compaction that moves it to the archive, a rewind to before it and a fork
cut in front of it leave a turn with nothing to retract, and a cut that keeps a plan-on notice the
parent later retracted leaves the child to retract it. The notices are part of the stored messages,
so a resumed session is told the same; a record written before the tag existed has no tagged notice
and carries the flag it stored. An answer is credited in the trail to the mode the question was put
in, so a mode chosen over a prompt already on screen does not take credit for the answer given to
it.

**Why.** A person who presses the key while a turn runs is telling the session what they want from
then on. A turn that kept the mode it began with would go on writing after the person pressed the
key to stop it, and nothing on screen would say the key had not applied yet. A question already on
screen is left as it is: the answer to it is the person's, and the mode they chose over it does not
withdraw it.

`verified-by: bravebot_agent::turn::a_mode_chosen_during_a_turn_applies_to_the_rest_of_it`
`verified-by: bravebot_agent::turn::leaving_plan_mode_during_a_turn_lets_the_rest_of_it_write`
`verified-by: bravebot_agent::turn::an_answer_given_over_a_mode_change_is_not_credited_to_the_new_mode`
`verified-by: bravebot_agent::turn::a_turn_moved_into_plan_mode_is_not_told_to_write`
`verified-by: bravebot_agent::turn::a_turn_moved_out_of_plan_mode_is_told_to_write`
`verified-by: bravebot_agent::turn::a_turn_started_outside_plan_mode_after_a_stopped_one_in_plan_mode_is_told_it_ended`
`verified-by: bravebot_agent::turn::a_turn_started_outside_plan_mode_after_a_finished_one_in_plan_mode_is_told_it_ended`
`verified-by: bravebot_agent::turn::plan_mode_ending_is_said_to_the_planner_once`
`verified-by: bravebot_agent::turn::a_turn_started_in_plan_mode_after_a_notice_of_plan_mode_is_told_nothing_more`
`verified-by: bravebot_agent::turn::a_turn_started_in_another_mode_than_the_last_one_outside_plan_mode_is_told_nothing`
`verified-by: bravebot_agent::turn::a_turn_after_a_compaction_that_removed_the_plan_notice_is_not_told_it_ended`
`verified-by: bravebot_agent::turn::a_turn_after_a_compaction_that_kept_the_plan_notice_is_told_it_ended`
`verified-by: bravebot_ui_bridge::fork::a_cut_leaves_the_child_recording_that_its_last_plan_mode_notice_said_plan_mode_is_on`
`verified-by: bravebot_ui_bridge::fork::a_cut_that_takes_the_plan_mode_notice_away_leaves_the_child_with_nothing_to_retract`
`verified-by: bravebot_ui_bridge::fork::a_cut_that_keeps_a_plan_mode_notice_the_parent_later_retracted_leaves_the_child_to_retract_it`
`verified-by: bravebot_ui_bridge::fork::a_cut_inside_the_archive_reads_the_notices_it_puts_back`
`verified-by: bravebot_agent::conversation::a_restored_conversation_remembers_that_its_last_notice_said_plan_mode_is_on`
`verified-by: bravebot_agent::conversation::a_tagged_notice_outranks_the_flag_an_untagged_record_stored`
`verified-by: bravebot_agent::conversation::compacting_away_the_plan_mode_notice_leaves_nothing_to_retract`
`verified-by: bravebot_agent::conversation::compacting_around_the_plan_mode_notice_keeps_it_to_be_retracted`
`verified-by: bravebot_agent::conversation::the_newest_mode_notice_decides_whether_plan_mode_is_on`
`verified-by: bravebot_agent::conversation::restoring_an_earlier_snapshot_reports_what_its_messages_said`
`verified-by: bravebot_agent::conversation::taking_a_turn_back_leaves_the_plan_mode_notice_and_what_it_said`
`verified-by: bravebot_tui::undo_tests::undoing_a_turn_that_went_into_plan_mode_leaves_no_plan_mode_to_retract`
`verified-by: bravebot_agent::permission_mode::a_confirmer_follows_the_mode_chosen_after_it_was_made`
`verified-by: bravebot_agent::permission_mode::the_planner_is_told_only_of_a_change_into_or_out_of_plan_mode`
`verified-by: bravebot_tui::app::tests::permissions::the_mode_can_be_changed_while_a_turn_runs`
`verified-by: bravebot_ui_bridge::permission_mode::a_mode_chosen_while_a_turn_runs_applies_to_that_turn`
`verified-by: bravebot_ui_bridge::permission_mode::planning_chosen_while_a_turn_runs_refuses_the_rest_of_that_turn`

<a id="MODE-9"></a>
### MODE-9: a delegate inherits the mode of the turn that spawned it

Both halves: the prompts a delegate's work raises are answered against that mode, and the delegate's
own planner is told it. A delegate holds the same handle on the mode as the turn that spawned it, so
a mode chosen while it runs applies to it too (MODE-8).

**Why.** A delegate is the spawning turn's work done somewhere else, so a session that is planning
must not write through one. The enforcing half holds because a delegate's prompts travel back to the
same person; the telling half has to be passed deliberately, and without it a delegate's planner
reads refusals it cannot account for and retries.

**A delegate of a bypass turn has what the session has.** Its file tools, its redirections and its
`run` directory reach a path outside the workspace as the session's do
([PATHREQ-7](tools/request-path.md#PATHREQ-7)), its programs are given what a request for writing
would be granted ([SANDBOX-28](sandboxing.md#SANDBOX-28)), and a `checker` or `worker` that holds
`lsp` is answered as the lead session is. It is offered no `request_path` and no way to ask
([DELEGATE-12](delegation.md#DELEGATE-12)), and needs none. A delegate started restricted keeps every
restriction it was started with: its kind (a `reader` holds no `run` and writes nothing), a `tools:`
line (a call to a tool the line leaves out is refused at dispatch with a text that names the tool
and says the kind may not call it ([DELEGATE-35](delegation.md#DELEGATE-35),
[DELEGATE-19](delegation.md#DELEGATE-19)); that holds for `write_file` and `edit_file` too where the
delegate holds file-write, while a kind that holds none is told it writes nothing
([DELEGATE-31](delegation.md#DELEGATE-31))), a `writes:` limit
([DELEGATE-28](delegation.md#DELEGATE-28)) that refuses a file its patterns do
not cover wherever the file is, a checkout that keeps it out of the working directory and every other
checkout ([CHECKOUT-7](checkouts.md#CHECKOUT-7)), the sandbox mode, and any `denyRead`, `denyWrite` or
`permissions.readsStayInWorkspace` the person wrote.

**What the mode is read beside travels with it.** Where the spawning turn asked for screening
([MODE-4](#MODE-4)), so did the delegate. The confirmer a delegate is lent is that turn's, screening
by what that turn was asked for, so a delegate left at the default is the one run whose check is not
made and whose filled-in verdict is read anyway: every release inside it refused on a word nothing
said.

`verified-by: bravebot_agent::turn::a_delegate_inherits_the_mode_of_the_turn_that_spawned_it`
`verified-by: bravebot_agent::turn::a_mode_chosen_while_a_delegate_runs_applies_to_the_rest_of_its_work`
`verified-by: bravebot_agent::turn::screening_reaches_a_delegate_of_an_unattended_run`
`verified-by: bravebot_agent::turn::a_delegate_inherits_no_always_for_a_credential_write`
`verified-by: bravebot_agent::turn::a_worker_of_a_bypass_turn_reaches_a_sibling_directory_and_one_of_an_asking_turn_does_not`
`verified-by: bravebot_agent::turn::a_limited_delegate_of_a_bypass_turn_is_refused_a_sibling_directory_its_patterns_do_not_cover`
`verified-by: bravebot_agent::workspace::a_delegate_in_a_checkout_is_not_reached_into_the_working_directory_or_another_checkout`
`verified-by: bravebot_agent::delegate_sandbox_lists::a_bypass_worker_is_refused_the_paths_the_persons_deny_lists_cover`
`verified-by: bravebot_agent::delegate_sandbox_lists::a_bypass_worker_is_kept_inside_the_workspace_where_the_person_asked`
`verified-by: bravebot_agent::delegate_sandbox_lists::a_delegate_whose_definition_leaves_out_write_file_cannot_call_it`
`verified-by: bravebot_agent::delegate_sandbox_lists::a_delegate_cannot_call_a_tool_its_tools_line_leaves_out_though_one_it_shares_a_capability_with_is_named`
`verified-by: bravebot_agent::delegate_sandbox_lists::a_delegate_whose_line_names_read_file_is_refused_every_other_tool_of_its_group_by_name`
`verified-by: bravebot_agent::delegate_sandbox_lists::a_delegate_whose_line_names_run_is_refused_read_output_and_job_output_by_name`
`verified-by: bravebot_agent::turn::a_definition_names_the_delegate_a_turn_runs_and_says_what_it_is_for`
`verified-by: bravebot_agent::turn::a_delegate_runs_its_programs_under_the_mode_of_the_turn_that_spawned_it`

<a id="MODE-10"></a>
### MODE-10: a mode belongs to the sitting it was chosen in

A mode is not written into the session record. A resumed session opens asking unless the line or the
setting below says otherwise, whatever the session that wrote the record was doing when it ended,
and `--resume` with the flag in MODE-5 opens in bypass because the flag was given again. The same holds for `--auto`, and for the person's
`permissions.startInAuto` ([MODE-1](#MODE-1)): a resume opens in auto because the line or the setting
says so today, and never because the record says the earlier sitting ended there. This holds for
`--continue`, for `--fork` and for the next session of an in-process `/resume`.

**Why.** The two standing grants a resume restores, the trust map and the vouched commands, are
decisions about the future that their owner made deliberately ([sessions.md](sessions.md) is what
keeps them). A mode is an answer somebody gave while watching one piece of work. Coming back
tomorrow into a session that had stopped asking about writes, with nothing chosen today, is the
wrong direction for this to be wrong in. For the same reason the record says whether bypass was on
at any point of the sitting, and a resume without the flag restores neither the map nor the
directories that sitting held, since the mode answered for them ([TRUST-6](trust-map.md#TRUST-6)).

`verified-by: bravebot_tui::state::tests::cycling_the_mode_changes_nothing_a_resume_would_read`
`verified-by: bravebot_cli::auto_start::a_resumed_session_asks_unless_the_line_or_the_setting_says_auto`
`verified-by: bravebot_session::sessions::a_resumed_session_asks_about_writes_whatever_the_record_says`
`verified-by: bravebot_session::sessions::a_record_does_not_keep_a_permission_mode`

The trail names the mode of the sitting and each change of it ([TRACE-12](trace.md#TRACE-12)), so a
person can read back what the record does not keep.

<a id="MODE-11"></a>
### MODE-11: the desktop offers asking, accepting edits, planning, auto and bypassing, one mode per open session

The desktop window offers five of the six modes: asking, accepting edits, planning, auto
([AUTO-1](auto-mode.md#AUTO-1)) and bypassing. Accepting runs is not among them, because it needs the
sandbox mode `off`, which no window reaches ([MODE-15](#MODE-15)). A request naming it, or any other
word, is refused rather than read as another mode. No session opens in bypass, since a window
has no flags. The person chooses it in an open session, and nothing is asked when they do.

**Where bypass cannot be reached.** A request for bypass is refused where
`permissions.bypassUnreachable` or locked mode forbids it ([PERM-17](permissions.md#PERM-17)). The
refusal names the key and the file that set it, or says that locked mode is the reason. It is also
refused by the bridge behind an editor's ACP server and the one behind the local host
([ACP-7](acp.md#ACP-7), [HOST-2](local-host.md#HOST-2)). A refused request leaves the session in the
mode it was in. The replies that open a session, and the reply to a request for a mode, say whether
bypass can be reached. The window is also told when a restriction is first found after the session
opened, in whichever mode it is, so it stops offering bypass.

The window's shortcut asks for the next mode without naming one, and the bridge answers it from the
order the terminal's key walks (MODE-5), past bypass where it cannot be reached. The bridge behind an
editor's ACP server and the one behind the local host refuse that request.

The settings files, the managed file and locked mode are read when the session opens, when a window
asks for bypass or for the next mode, and at the start of each turn and each manifest run. A restriction found at any of
these holds until the session is closed, and removing the key does not lift it. A session found in
bypass goes back to asking, and the window is told before the turn or the run starts. This is
stricter than the terminal, which reads the files again on `/cd` and `/clear` (MODE-5). The desktop
has neither command. A turn or a run already going keeps its mode until a request for bypass or for
the next mode finds the restriction.

Where auto-vetting is on, the reply that moves a session into bypass from another mode carries the
line MODE-5 adds to the transcript there.

The mode belongs to one open session. A session opens asking, unless the person's
`permissions.startInAuto` opens it in auto ([MODE-1](#MODE-1)), and that holds for `session.new`,
`session.open` and `session.fork` alike: a resumed session and a fork included (MODE-10). The reply
to each names the mode the session is in, read from the same handle the turn runs on, so the two
cannot differ. A fork opens in the mode the setting gives and never in the mode its parent was in.
The bridge holds the mode, rather than each turn's request carrying it, because a watch starts a
turn that no request asked for, and that turn runs in the mode the window shows. A turn or a
manifest run holds the session's own handle on the mode, so a change while one runs is accepted and
applies to the rest of it (MODE-8).

**Why.** A person who picks bypass by its name in the window makes the choice MODE-5 accepts from the
key, so the window offers the mode. Refusing a mode rather than reading it as asking keeps a window
from drawing a mode its session is not in. The start of a turn or a run is when a restriction written
since can still be applied before anything acts. A fork opens in auto when the setting is `true` and asking otherwise, for MODE-10's reason: a mode
is an answer somebody gave while watching one piece of work, and a fork is a session begun again. The setting is the person's own, read from the home file and from the file the window selected,
and a checkout's copy opens nothing ([AUTO-1](auto-mode.md#AUTO-1)).

`verified-by: bravebot_ui_bridge::permission_mode::every_way_of_opening_a_session_opens_asking`
`verified-by: bravebot_ui_bridge::permission_mode::the_persons_setting_opens_a_new_session_a_fork_and_a_resume_in_auto`
`verified-by: bravebot_ui_bridge::permission_mode::a_checkouts_copy_of_the_setting_opens_nothing_in_auto`
`verified-by: bravebot_ui_bridge::permission_mode::a_window_cannot_choose_accepting_runs_or_a_word_that_names_no_mode`
`verified-by: bravebot_ui_bridge::wire::a_window_chooses_auto_and_bypass_and_never_accepting_runs`
`verified-by: bravebot_ui_bridge::permission_mode::a_turn_in_bypass_writes_and_runs_with_no_question`
`verified-by: bravebot_ui_bridge::permission_mode::a_run_that_asks_to_be_unconfined_is_put_to_the_window_in_bypass`
`verified-by: bravebot_ui_bridge::permission_mode::no_way_of_opening_a_session_opens_it_in_bypass`
`verified-by: bravebot_ui_bridge::permission_mode::bypass_is_refused_where_a_settings_file_makes_it_unreachable`
`verified-by: bravebot_ui_bridge::permission_mode::a_key_found_when_bypass_is_asked_for_holds_after_it_is_removed`
`verified-by: bravebot_ui_bridge::permission_mode::the_next_mode_walks_the_ladder_and_skips_bypass_where_it_is_out_of_reach`
`verified-by: bravebot_ui_bridge::permission_mode::a_key_written_while_in_bypass_puts_the_next_turn_back_to_asking`
`verified-by: bravebot_ui_bridge::permission_mode::a_key_written_while_in_bypass_puts_a_manifest_run_back_to_asking`
`verified-by: bravebot_ui_bridge::permission_mode::entering_bypass_with_auto_vetting_on_carries_a_notice`
`verified-by: bravebot_ui_bridge::permission_mode::bypass_chosen_while_a_turn_runs_applies_to_the_rest_of_it`
`verified-by: bravebot_ui_bridge::acp::an_editor_selects_three_modes_and_bypass_is_refused`
`verified-by: bravebot_ui_bridge::permission_mode::auto_writes_unasked_and_lets_the_classifier_answer_a_command`
`verified-by: bravebot_ui_bridge::permission_mode::accepting_edits_writes_unasked_and_still_asks_about_a_command`
`verified-by: bravebot_ui_bridge::permission_mode::planning_writes_nothing_and_asks_nothing_about_a_write`
`verified-by: bravebot_ui_bridge::permission_mode::a_mode_chosen_while_a_turn_runs_applies_to_that_turn`

<a id="MODE-12"></a>
### MODE-12: `/plan` sets plan mode, with the same standing as the key, and sends only its task

`/plan` sets the session to plan mode from whichever mode it is in, and `/plan <task>` also starts a
turn on the task. The turn begins in plan mode, and what it is sent is the task
after the word, never the typed line. Typed while a turn runs it waits for that turn to end. No command sets bypassing, which stays reachable only as MODE-5 and MODE-11 say.

**Why.** Plan mode only narrows what is permitted, so a typed word carries the same endorsement as
the key that reaches it, and a person who wants one read-only request has one line to say so. A
typed word for bypassing would be another way to the one mode that asks nothing, beside the flag, the
key and the window's mode control.

`verified-by: bravebot_tui::app::tests::permissions::the_plan_command_sets_plan_mode_and_sends_only_its_task`
`verified-by: bravebot_tui::app::tests::permissions::the_plan_command_without_a_task_sets_the_mode_and_sends_nothing`
`verified-by: bravebot_tui::app::tests::permissions::the_plan_command_sets_plan_mode_rather_than_cycling_to_the_next`
`verified-by: bravebot_tui::app::tests::permissions::the_plan_command_waits_for_the_turn_in_flight`
`verified-by: bravebot_ui_bridge::permission_mode::a_window_plan_line_sets_plan_mode_and_its_turn_is_sent_only_the_task`

<a id="MODE-13"></a>
### MODE-13: `--dangerously-bypass-approvals-and-sandbox` is the bypass flag and the sandbox mode `off`, given together

The flag opens the session in bypassing (MODE-5) and settles the sandbox mode as `off`
([SANDBOX-22](sandboxing.md#SANDBOX-22)), as `--dangerously-skip-permissions --sandbox off` does. Nothing
is asked and no program is confined, so a `run` line that asks for `unconfined` is refused by the mode
and is not put to the person ([SANDBOX-29](sandboxing.md#SANDBOX-29)), and the start of a language
server is answered by the mode ([LSP-5](tools/lsp.md#LSP-5)). It is read from the command
line only, as the flag in MODE-5 is, so no settings file, recorded session or command inside a session
turns it on, and a resumed session or a background session must be given it again, or refuses it as
MODE-5 says.

It is refused wherever `--dangerously-skip-permissions` is refused: with `--locked` and where a layer
wrote `permissions.bypassUnreachable`, and the refusal names this flag. It is refused beside a
`--sandbox` that names a mode other than `off`, because the two disagree about whether programs are
confined. A managed floor on the sandbox mode refuses it as it refuses `--sandbox off`.

The two settings stay separate afterwards. The mode key moves between modes as MODE-5 says and
leaves the sandbox mode as it was settled, so a session that leaves bypassing is still unconfined.
The trail records the sandbox mode the programs ran in, so a session started with this flag can be told
from one that ran in bypassing with a sandbox. The session record does not keep either setting.

**Why.** A permission mode never widens a sandbox mode, so bypassing alone still puts every
`unconfined` request to the person. A person who has decided to answer nothing and confine nothing
says it once, on the command line, where no content can say it for them.

**Known cost.** The desktop does not offer it. A window has no command line, and the sandbox mode
`off` is not available in one ([SANDBOX-22](sandboxing.md#SANDBOX-22)). A person there can choose
bypassing alone (MODE-11).

`verified-by: bravebot_cli::running::the_bypass_and_unconfine_flag_opens_a_run_with_the_sandbox_off`
`verified-by: bravebot_cli::running::the_bypass_and_unconfine_flag_is_refused_where_the_bypass_flag_is_and_beside_a_sandbox_mode`
`verified-by: bravebot_cli::running::a_one_shot_run_starts_a_language_server_only_under_bypass_with_the_sandbox_off`

<a id="MODE-14"></a>
### MODE-14: a finished plan is put to the person, who chooses the mode the work continues in

In plan mode the planner is offered `propose_plan` in full from the turn's first request, decided by
the permission mode alone and never held back for `load_tool`
([TOOL-8](tools/tool-surface.md#TOOL-8)); a turn in any other mode is not offered it. It takes the
plan text and shows it to the
person with these answers: accept edits, ask before each edit, auto where the client can take a
session into auto and out of it ([AUTO-1](auto-mode.md#AUTO-1)), and keep planning. The approving
answers end plan mode for the mode they name, and the planner is told the plan was approved. Any
other answer, including a typed reply or a skip, leaves the session in plan mode and tells the
planner it was not approved. A call outside plan mode, from a delegate, or where nobody can be
asked, asks nobody and changes nothing. Bypassing is not offered (MODE-5). Auto is offered only to a
client that has a way out of it: the terminal client and the desktop window, and not an editor's
ACP server, the local host, a background session, a one-shot run or the plain client. That is a fact
about the client, fixed when its session is opened, and neither the planner nor a key moves it. The
prompt is put every
time: an answer to it is not remembered for the session as an answer to a planner's question is
([ASK-8](tools/ask-user.md#ASK-8)), so the same plan proposed after the person has gone back to
plan mode is asked again.

The mode applies to the rest of the turn as any change of mode does (MODE-8), so the planner starts
the work in the same turn and the person types nothing. A desktop window is told the mode the
approval chose before the turn ends, and its mode control shows that mode and its mode key moves on
from it.

**Why.** Without it the planner cannot say a plan is finished, and the person has to press the mode
key and type a request to carry it out. The routing field is the mode, picked from a list of fixed
choices drawn by the driver and shown in full, so a person can approve it alone. The plan is the
planner's own text and goes through the same gate as a question
([ASK-3](tools/ask-user.md#ASK-3)): once the planner's context has met something untrusted the
plan is refused rather than shown.

**Known cost.** The prompt is a permission to change mode, not an answer to a question the planner
invented (MODE-7), so no mode answers it for the person.

`verified-by: bravebot_agent::tools::tests::questions::approving_a_plan_leaves_plan_mode_for_the_mode_chosen`
`verified-by: bravebot_agent::tools::tests::questions::a_plan_not_approved_leaves_plan_mode_in_force`
`verified-by: bravebot_agent::tools::tests::questions::auto_is_offered_only_where_the_client_can_reach_it_and_chosen_by_name`
`verified-by: bravebot_agent::tools::tests::questions::a_handle_nobody_vouched_for_does_not_offer_auto`
`verified-by: bravebot_agent::tools::tests::questions::a_plan_from_an_untrusted_context_is_refused_where_auto_is_offered`
`verified-by: bravebot_agent::plan_approval::auto_is_reached_only_through_the_choice_that_is_drawn_for_it`
`verified-by: bravebot_ui_bridge::scope_tests::a_session_says_it_reaches_auto_unless_its_bridge_opens_every_session_asking`
`verified-by: bravebot_ui_bridge::bridge::a_reopened_session_says_it_reaches_auto_unless_its_bridge_opens_every_session_asking`
`verified-by: bravebot_ui_bridge::bridge::a_desktop_fork_says_it_reaches_auto_unless_its_bridge_opens_every_session_asking`
`verified-by: bravebot_tui::state::tests::a_terminal_session_says_it_reaches_auto`
`verified-by: bravebot_agent::tools::tests::questions::the_same_plan_proposed_again_is_put_under_a_new_key`
`verified-by: bravebot_agent::tools::tests::questions::a_plan_proposed_outside_plan_mode_asks_nobody`
`verified-by: bravebot_agent::tools::tests::questions::a_plan_from_an_untrusted_context_is_refused_and_changes_no_mode`
`verified-by: bravebot_agent::tools::tests::the_tool_table::propose_plan_takes_a_plan_and_a_reason_and_is_not_in_the_table`
`verified-by: bravebot_agent::tools::tests::questions::a_delegate_dispatching_propose_plan_asks_nobody_and_changes_no_mode`
`verified-by: bravebot_agent::turn::propose_plan_is_offered_to_the_planner_in_plan_mode_only`
`verified-by: bravebot_agent::plan_approval::no_answer_selects_bypassing_or_leaves_plan_mode_without_a_choice`
`verified-by: bravebot_tui::ask::a_long_plan_leaves_every_choice_and_the_keys_on_screen`
`verified-by: bravebot_tui::ask::page_keys_scroll_a_long_question_to_its_last_line_and_back`
`verified-by: bravebot_ui_bridge::permission_mode::approving_a_plan_tells_the_window_the_mode_before_the_turn_ends`
`verified-by: bravebot_ui_bridge::permission_mode::keeping_planning_tells_the_window_no_new_mode`
`verified-by: bravebot_ui_bridge::permission_mode::the_next_mode_after_an_approved_plan_follows_from_the_mode_it_chose`
`verified-by: by-construction (the desktop window is not a crate this workspace compiles; ui/scripts/plan-approval-mode.test.mjs holds the window's reducer to taking the mode a session.mode event or a turn.started carries as the session's mode, and to keeping the mode it had when turn.started carries none; make check-ui runs it)`

<a id="MODE-15"></a>
### MODE-15: accepting runs is offered under the sandbox mode `off`, and answers a write and the runs no profile holds

The mode key reaches accepting runs only where the sandbox mode is `off`, on the rung after auto and
before bypassing (MODE-5). Under every other sandbox mode the ladder does not have it. A move of the
sandbox mode away from `off` takes a session that is in it back to asking, says so in the
transcript, and the trail records the change `because the sandbox mode left off`
([TRACE-12](trace.md#TRACE-12)); a turn running then follows it from its next question (MODE-8).

In it a write is answered as in accepting edits (MODE-2), and a run's question is answered where the
sandbox does not confine the line, which under `off` is every line. Three lines are put to the person
as in asking, and a fourth case with it:

- a line a profile holds, which is none under `off` but is what is left where the sandbox mode moved
  while a question was on the screen;
- a line that hands the person's own data to a program, through a reference fed to it or a `<`
  redirection ([RUN-6](tools/run.md#RUN-6)), since that asks in every mode but bypass;
- a line whose `>` or `>>` lands on a protected path, since the file runs code later with the
  person's rights (MODE-2, [PERM-9](permissions.md#PERM-9)).

A line carrying a value the person registered as private is put to the person as well, in every mode
but bypassing, the sandbox mode `off` included ([CRED-27](credential-protection.md#CRED-27)).

A line that asks to start with no sandbox is answered as any other line where the request is accepted
and dropped, which under `off` is in a workspace the person trusted. In a workspace the person has not
trusted the request is refused before any question is put ([SANDBOX-29](sandboxing.md#SANDBOX-29)).

It answers the question a run asks and nothing a run leads to. A line approved this way vouches for
no program, so what it prints is quarantined as an unproven line's is ([RUN-4](tools/run.md#RUN-4))
and reading it is asked about, unless auto-vetting answers it ([RUN-22](tools/run.md#RUN-22)). A
request to reach a path, a fetch, a web search, an offer to vouch for a file, the start of a server,
the questions about a server's tools and calls, a plan, and the questions a session opens with are
put to the person as in asking. A `deny` rule still refuses (MODE-6). An `ask` rule makes a line a
question, and the mode answers it as it answers any other line, as bypassing does
([permissions.md](permissions.md)). The trail credits the mode for each line it answered
([TRACE-7](trace.md#TRACE-7)).

It sits after auto and before bypassing on the ladder. Of the two it is the one that starts programs
with nobody asked, and bypassing stays the last press, so a press past it is the only way into the
mode that asks nothing. The key and a click on the mode reach it ([MOUSE-14](mouse.md#MOUSE-14)), the
desktop window does not offer it (MODE-11), `/bg` refuses it ([BG-8](background-sessions.md#BG-8)),
and no flag or setting opens a session in it. A resumed session opens asking (MODE-10).

**Why.** Under the sandbox mode `off` no line is held by a profile, so neither the trust of the
directory nor auto's classifier answers one ([RUN-5](tools/run.md#RUN-5),
[AUTO-3](auto-mode.md#AUTO-3)), and a mode short of bypassing put every run to the person. Under a
sandbox mode that confines, those two already answer the lines a person has least to add to, and a
mode that answered a confined line on nobody's word would be a second auto with no classifier, so the
mode is not offered there. The question a run asks under `off` is the one a person has least to add
to: an approved line already writes and reads whatever their account can. What they can still
protect is what reaches the planner. Bypassing shows the planner every file it asks for and every
output, as vouched; this mode keeps both behind a reference, so an instruction in a file or an
output cannot reach the planner unless a person or a check releases it.

**Known cost.** A line approved this way can do anything the person's account can, with nobody
asked first. The output is quarantined after the line has run, so it protects the planner and not the
machine. Without auto-vetting, reading the output is still a prompt, so a session whose planner reads
most of what it runs is asked about output in place of about runs.

`verified-by: bravebot_agent::permission_mode::accepting_runs_is_the_rung_after_auto_only_where_the_sandbox_is_off`
`verified-by: bravebot_tui::app::tests::permissions::shift_tab_reaches_accepting_runs_only_where_the_sandbox_is_off`
`verified-by: bravebot_tui::app::tests::permissions::a_sandbox_mode_that_confines_takes_accepting_runs_back_to_asking`
`verified-by: bravebot_tui::mode_trail_tests::leaving_accepting_runs_for_a_sandbox_that_confines_names_the_sandbox_in_the_trail`
`verified-by: bravebot_agent::permission_mode::accepting_runs_answers_a_run_the_sandbox_does_not_confine_and_only_that`
`verified-by: bravebot_agent::permission_mode::accepting_runs_puts_three_kinds_of_line_to_the_person`
`verified-by: bravebot_agent::permission_mode::no_mode_but_bypassing_answers_a_question_carrying_a_registered_value`
`verified-by: bravebot_agent::permission_mode::accepting_runs_answers_a_write_as_accepting_edits_does`
`verified-by: bravebot_agent::permission_mode::accepting_runs_answers_no_question_but_a_run_and_a_write`
`verified-by: bravebot_agent::turn::accepting_runs_starts_an_unconfined_line_unasked_and_keeps_its_output_quarantined`
`verified-by: bravebot_session::jobs::each_refusal_of_a_hand_over_is_its_own_and_comes_in_one_order`
`verified-by: bravebot_tui::app::tests::mouse_controls::a_click_on_the_permission_mode_moves_as_the_key_does_into_auto_and_bypass`

## Known costs

- **Bypassing is two key presses past planning, and auto is the one between, or three where the
  sandbox mode is `off` and accepting runs is the second.** The ladder ends at bypassing, so a person
  leaving plan mode with the key passes through auto, and through accepting runs where it is on the
  ladder (MODE-15), and a press that is one too many after that lands in the mode that asks about
  nothing. The line under the box names it in colour, and the next press returns to asking. A machine
  that should not allow this says so with `permissions.bypassUnreachable` (MODE-5).
- **Accepting edits accepts a write to any path the workspace reaches.** The mode answers the write
  prompt, and the prompt is the only thing that would have shown the person the path. A rule in the
  settings file is what narrows it, and a `deny` rule still holds (MODE-6); the mode itself does not
  distinguish one file from another, except for the fixed list of protected paths in
  [PERM-9](permissions.md#PERM-9), which it asks about. The other write it does not accept is one the
  credential scan found something in, and that is decided by the finding, not the path.
- **Accepting edits still stops on a file that is only one rare value.** The shape a created
  credential takes is also the shape of a file holding only a commit id, a UUID or a digest, so
  those writes are put to the person in a mode chosen so as not to be asked about writes. `a` is
  what stops it asking again about that file. The alternative was the mode approving a value nobody
  saw, which is the shape most prompt reports have taken: an answer given in one place covering
  something the person was never shown.
- **A body nobody vouched for is written unasked by a mode that answers writes.** The scan does not
  read content that arrived as quarantined bytes, so a write carrying one through a reference raises
  no finding and the mode answers it as it answers any other write. Scanning it would be the driver
  deciding on untrusted bytes. The credential spec's Known costs record the same bound.
- **Bypassing gives up injection containment for files that are read.** Vouching is what decides
  whether a file's contents are shown to the planner or held behind a reference, so in that mode a
  file holding instructions rather than data is read as instructions. The guarantee that untrusted
  content cannot *decide* what happens is structural and still holds; what goes is the narrower
  protection of not showing the planner bytes nobody vouched for. A session started with quarantine
  off ([QUARANTINE-3](quarantine-off.md#QUARANTINE-3)) gives that protection up in every mode, and
  this bullet describes a session with it on. This is why the mode is for a
  sandbox rather than for a working machine. The file tools reach every path outside the workspace
  the refusals of a granted request leave ([PATHREQ-7](tools/request-path.md#PATHREQ-7)), so a file
  another account or program wrote, such as one in `/tmp`, is shown to the planner as vouched and
  instructions in it are read as instructions. A delegate of a bypass session has the same reach with
  nobody asked ([MODE-9](#MODE-9)), and a `worker`'s programs write every path the lead session's do.
- **Plan mode constrains writes, not everything a turn can do.** Commands are asked about, or
  answered by a rule written in advance, and an approved command may write whatever it likes: it
  runs with the access the person's own shell has. The mode refuses the write tools rather than
  making the turn incapable of changing anything. [sandboxing.md](sandboxing.md) is what confines a
  process.
- **`defaultMode` in the settings file selects no mode.** The key is parsed so a file carrying it is
  not rejected, and a person who wrote `acceptEdits` there gets the prompts they would have got
  without it. The command line, the mode key and `permissions.startInAuto` are what choose a mode,
  and the last chooses only auto. It is a different key because it is read from fewer layers: a
  checkout's file or a managed file can write `defaultMode`, and neither can choose who answers the
  prompts ([AUTO-1](auto-mode.md#AUTO-1)).
- **An administrator cannot stop a person's home file from opening sessions in auto.** The managed
  file's copy of `permissions.startInAuto` is not read, and the key that would narrow the mode for a
  layer is not built ([#3568](https://github.com/brave/bravebot/issues/3568)). A machine that must not
  have sessions answered by a classifier has no setting that says so.
- **A value that is not a boolean opens a session asking, and nothing says so.** `"true"` in quotes,
  a number and `null` are read as the key being absent, as the other boolean keys read them. The
  mistake costs the person the mode they wanted and nothing else.
