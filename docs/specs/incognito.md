---
id: INCOG
title: A session that leaves nothing behind
status: normative
governs:
  - crates/core/src/incognito.rs
  - crates/agent/src/home.rs
  - crates/agent/src/remembered.rs
  - crates/agent/src/reach.rs
  - crates/agent/src/bedrock_refusals.rs
  - crates/agent/src/model_windows.rs
  - crates/agent/src/swarm_record.rs
  - crates/agent/src/trusted.rs
  - crates/session/src/store.rs
  - crates/session/src/sessions.rs
  - crates/cli/src/main.rs
  - crates/cli/src/invocation.rs
  - crates/cli/src/flags.rs
  - crates/cli/src/auth.rs
  - crates/cli/src/brave.rs
documented-by:
  - docs/website/docs/using/sessions.md
  - docs/website/docs/using/incognito.md
---

## Scope

`bravebot --incognito`: a session that runs normally and adds nothing to `~/.bravebot`. What is
ordinarily kept there is [sessions.md](sessions.md): the record of a session and the prompts a
person typed. This is the mode that declines to keep it. The audit trail's contents are
[trace.md](trace.md); this governs only whether it is written down.

Four files in that directory are still written, and [INCOG-8](#INCOG-8) states them: the ChatGPT
sign-in and the xAI sign-in, which a session rewrites when it replaces an access token, the record
[MEMORY-5](definition-memory.md#MEMORY-5) keeps of a definition's memory the session left
untrusted, and the record [TRUST-4](trust-map.md#TRUST-4) keeps of a staged write while its file is
on disk.

Neither does it write the diagnostic log ([diagnostic-log.md](diagnostic-log.md)): there is no
directory to write one into.

The boundary here is the directory this process owns. It is not confinement:
[sandboxing.md](sandboxing.md) is the operating-system boundary, it applies to subprocesses running
code we did not write, and it is a different mechanism answering a different question. A mode that
claimed to stop everything on the machine from writing would be claiming something it cannot
deliver.

## Clauses

<a id="INCOG-1"></a>
### INCOG-1: a prompt typed in an incognito session is not written down

Neither appending one prompt nor rewriting the whole history reaches the file. A history that
existed before the session is left exactly as it was, rather than trimmed or rewritten in passing.

**Why.** The prompt is the thing most worth not keeping. It is what a person typed, in their own
words, and it is the part of a session that most often names something private.

`verified-by: bravebot_tui::incognito::no_prompt_is_written_down`

<a id="INCOG-2"></a>
### INCOG-2: a choice applies to the session and outlives nothing

Choosing a model, a theme or an effort level inside an incognito session takes effect for that
session and is not recorded. The recorded choice a previous ordinary session made is still read at
startup and is still there afterwards. A language chosen with `/language` applies from the next
start, which an incognito session does not record, so the command saves nothing and says so.

**Why.** Both halves are the point. Without the first, the mode would be a session in which nothing
can be changed; without the second, entering it once would quietly overwrite settings the person
made deliberately.

`verified-by: bravebot_tui::incognito::a_choice_applies_to_the_session_and_is_not_recorded`
`verified-by: bravebot_tui::incognito::a_choice_takes_effect_for_the_session_and_the_startup_reads_the_recorded_one`
`verified-by: bravebot_tui::incognito::the_startup_opens_an_incognito_session_on_the_recorded_theme`
`verified-by: bravebot_tui::app::tests::remainder::a_theme_chosen_in_an_incognito_session_takes_effect_and_is_not_recorded`
`verified-by: bravebot_tui::incognito::a_language_chosen_is_not_saved_and_the_command_says_so`
`verified-by: bravebot_cli::running::an_incognito_start_opens_in_the_language_the_person_recorded`

<a id="INCOG-3"></a>
### INCOG-3: no record of the session, and none that it happened

No session record is written, no title is written, and the directory the records would live in is
not created. A session that ran incognito does not appear in the resume list and cannot be resumed,
including by the session itself. A swarm run's record ([DELEGATE-64](delegation.md#DELEGATE-64))
is not written either, and its directory is not created. A run reading input lines ([CLI-36](cli.md#CLI-36)) holds its
conversation in memory between turns and writes none of it.

An ordinary session from before may still be resumed and read. It stops being updated for as long
as the incognito session runs, so what is on disk afterwards is what the last ordinary session left
there.

[MEMORY-5](definition-memory.md#MEMORY-5) leaves one trace: a definition's memory the session left untrusted is recorded by its path, which says the project was
worked in.

RECALL ([recall.md](recall.md)) adds nothing to that: an incognito session saves no fact, proposes no rule, and makes no `~/.bravebot/projects/<id>/` directory. It still reads rules and facts, so the session is the one the person configured. Condition records ([CTR-2](ctr-memory.md#CTR-2)) behave the same way: they are recalled and none is kept. An approved procedure record is still given ([PROCMEM-4](procedures.md#PROCMEM-4)) and nothing is approved, rejected or revoked ([PROCMEM-5](procedures.md#PROCMEM-5)).

`verified-by: bravebot_agent::incognito::a_private_session_recalls_a_condition_record_and_keeps_none`

**Why.** An empty directory is a record. It says a session ran, in this project, at this time, which
is most of what the record was for. The directory is therefore asked about before it is created
rather than after.

`verified-by: bravebot_tui::incognito::no_session_record_is_written`
`verified-by: bravebot_tui::incognito::naming_a_session_records_nothing`
`verified-by: bravebot_agent::swarm_record_incognito::an_incognito_swarm_run_writes_no_record`
`verified-by: bravebot_tui::incognito_resume::an_ordinary_sessions_record_and_audit_are_left_as_they_were_by_an_incognito_one`

<a id="INCOG-4"></a>
### INCOG-4: the audit trail stays in the session

Gate decisions are shown on screen as always and are not appended to a trail on disk.

**Why.** The trail holds no content ([trace.md](trace.md) is what keeps it that way), but it does
hold gate names and paths, which is a record of a session having happened and what it touched.

`verified-by: bravebot_tui::incognito::no_audit_trail_is_written`

<a id="INCOG-5"></a>
### INCOG-5: reading is unchanged, apart from the one answer named here

An incognito session reads the settings, the recorded model and theme, the standing instructions,
the skills, the stored premium key and the stored ChatGPT and xAI sign-ins, exactly as an ordinary one
does. What is refused is writing, apart from the four files [INCOG-8](#INCOG-8) names, and one read, named below. A new incognito session reads `quarantine.enabled` from the home settings file as any new session does ([QUARANTINE-2](quarantine-off.md#QUARANTINE-2)), and stores nothing, since it writes no record. The record of
command lines somebody asked to be remembered past a session, which [tools/run.md](tools/run.md)
governs, is read here on the same terms: a line already in it stops the asking as it does anywhere,
and the key that would add one is not offered. The files in that record a write may create a
credential in ([CRED-13](credential-protection.md#CRED-13)) are read the same way, and the key that
would add one is not offered either. So is the record of reach a person remembered for a command,
which [sandboxing.md](sandboxing.md#SANDBOX-23) governs: a grant already in it is attached as it is
anywhere, and `/reach` adds none and says so. So is the record of answers to the startup question
somebody asked to be kept, which [trust-map.md](trust-map.md#TRUST-23) governs: a kept answer settles
the question here as anywhere, the session says so as it opens, a yes is not kept and the question
says so, and `/forget-trust` writes nothing and names the file. So is the record of Bedrock models that
refused the ask to show thinking, which [BACKEND-63](backends.md#BACKEND-63) governs: a refusal already
in it settles the ask here as anywhere, and one this session finds is not written. So is the window a
listing last reported for a model, which [BACKEND-64](backends.md#BACKEND-64) governs: a window
already kept settles what a start compacts against here as anywhere, and one this session's listing
reports is not written. So is the record of
directories a confined stage may write, which [sandboxing.md](sandboxing.md#SANDBOX-30) governs: a
directory already in it is left out of the search for programs as it is anywhere, and a directory this
session opens or grants is not appended. So is the record of answers about another agent's skill
directories, which [instructions.md](instructions.md#INSTR-18) governs: a kept answer settles it here
as anywhere, and an answer given here holds for this session alone and the question says so.

**The one read refused is the standing answer about whether a check answers in somebody's place.**
The word a person's own directory holds about that is not read in this mode, so a session here asks
as one on a machine with nothing recorded does, unless the command line or the home settings layer
says otherwise for this run. [vetting.md](vetting.md) owns that answer and decides the refusal; what
puts it on this side of the line is what it does rather than where it is kept. Reading the model and
the theme back is what makes this the session somebody configured, because those decide what it
looks like. That one decides whether they are asked before content nobody vouched for reaches the
planner, and a private session inheriting it would have stopped asking without having been told to.

**Why.** A session that could not read its own configuration would not be private, it would be
broken, and one that could not read a credential could not reach a backend at all. This is the same
division a browser's private window makes: the promise is about what survives, not about what the
session may know. The exception is the one place that division does not hold. A standing answer
about what to ask is not something the session knows, it is a decision somebody made in a session
that recorded decisions, and inheriting it changes what this one does rather than what it knows.

The split is in the source rather than in a convention: `home::directory` is the reading answer and
`home::writable` is the writing one, so a call site says which it is doing and a new write site that
reaches for the wrong one is visible in review. The refused read resolves through the writing answer,
and is the only read that does, which is what makes it one site to review rather than a convention
to remember.

`verified-by: bravebot_tui::incognito::the_standing_answer_about_vetting_is_not_read`
`verified-by: bravebot_tui::incognito::no_prompt_is_written_down`
`verified-by: bravebot_tui::incognito::a_choice_applies_to_the_session_and_is_not_recorded`
`verified-by: bravebot_agent::incognito::no_remembered_line_is_written_down`
`verified-by: bravebot_agent::incognito::no_file_a_credential_may_be_created_in_is_written_down`
`verified-by: bravebot_agent::incognito::a_line_an_earlier_session_recorded_is_still_honoured`
`verified-by: bravebot_agent::incognito::no_remembered_reach_is_written_down`
`verified-by: bravebot_agent::incognito::a_reach_an_earlier_session_remembered_is_still_honoured`
`verified-by: bravebot_agent::incognito::no_bedrock_refusal_is_written_down`
`verified-by: bravebot_agent::incognito::a_bedrock_refusal_an_earlier_session_kept_is_still_honoured`
`verified-by: bravebot_agent::stage_record_incognito::an_incognito_session_reads_the_record_and_adds_nothing_to_it`
`verified-by: bravebot_cli::window_lookup::an_incognito_session_reads_a_window_an_earlier_session_kept`
`verified-by: bravebot_cli::window_lookup::an_incognito_session_writes_no_kept_window`
`verified-by: bravebot_cli::quarantine_off::an_incognito_run_with_the_home_setting_off_says_so_and_writes_no_record`

<a id="INCOG-6"></a>
### INCOG-6: asking is one way, and composes with every other way of starting

The mode is engaged once, from the entry point, before anything can have written. There is no way
to turn it off for the life of the process. `--incognito` is taken out of the arguments before
anything dispatches on them, so it combines with `-p`, `--resume`, `--mode` and a bare invocation
alike, and repeating it asks for the same thing once.

**Why.** A flag that could be cleared would oblige every write site to reason about when it was
cleared and by what, and one missed ordering writes the thing the mode exists not to write.

`verified-by: bravebot_core::incognito::engaging_is_idempotent`
`verified-by: bravebot_core::incognito::nothing_is_incognito_until_it_is_asked_for`
`verified-by: bravebot_cli::main::the_incognito_flag_is_taken_out_wherever_it_appears`
`verified-by: bravebot_cli::main::asking_for_incognito_twice_is_asking_once`
`verified-by: bravebot_cli::main::incognito_alone_leaves_the_interactive_session`
`verified-by: bravebot_cli::main::an_invocation_without_the_flag_is_left_alone`
`verified-by: bravebot_cli::running::the_mode_is_engaged_by_the_flag_wherever_it_stands_and_by_nothing_else`

<a id="INCOG-7"></a>
### INCOG-7: signing in, storing a key and importing are refused rather than silently skipped

In an incognito session, storing a premium key with `bravebot auth login brave` is refused, before
the key is asked for, and forgetting one with `bravebot auth logout brave` is allowed
([PREM-16](premium-credentials.md#PREM-16)). Storing a gateway key with
`bravebot auth login gateway` is refused the same way, before the key is asked for, and forgetting
one with `bravebot auth logout gateway` is allowed. Importing
model services from other tools with `bravebot import-providers` is refused the same way
([IMPORT-8](import.md#IMPORT-8)). Signing in with a ChatGPT account with
`bravebot auth login chatgpt` is refused the same way, before the listener binds and before a browser
opens, and `bravebot auth logout chatgpt` is allowed
([CHATGPT-12](chatgpt-sign-in.md#CHATGPT-12)). Signing in to xAI with `bravebot auth login xai` is refused
the same way, before the code is asked for, and `bravebot auth logout xai` is allowed
([XAI-10](xai-sign-in.md#XAI-10)). Storing a premium key or a gateway key in the desktop window's key
window is refused the same way, before the key window opens
([PREM-16](premium-credentials.md#PREM-16), [CLI-18](cli.md#CLI-18)).
Deleting a stored session with `bravebot sessions delete` or `sessions purge` is allowed for the same
reason ([CLI-33](cli.md#CLI-33)).

**Why.** Signing in, storing a key and importing are writes by definition: one that did not outlive
the session would not have happened. Doing one and discarding the result would leave a person who
was signed in once and never again, so the refusal comes before anything is asked or opened. Forgetting is permitted because
removing a stored secret leaves less behind rather than more, which is the direction this mode
points.

Signing in to Google with `bravebot auth login google` is refused the same way, before the OAuth client id and the project are
asked for and before the listener binds, a browser opens or the Google Cloud CLI starts, since it stores a sign-in and records the project in the person's settings
([BACKEND-74](backends.md#BACKEND-74)). `bravebot auth logout google` and `bravebot auth status google` are
allowed ([BACKEND-75](backends.md#BACKEND-75), [CLI-23](cli.md#CLI-23)).

`verified-by: bravebot_cli::running::import_providers_is_refused_while_incognito`
`verified-by: bravebot_cli::running::auth_login_brave_is_refused_where_a_key_cannot_be_typed_or_kept`
`verified-by: bravebot_cli::running::auth_logout_brave_forgets_the_key_and_only_that_one`
`verified-by: bravebot_cli::brave::the_sign_in_is_refused_where_a_key_cannot_be_asked_for_or_kept`
`verified-by: bravebot_cli::running::auth_login_gateway_is_refused_before_a_key_is_asked_for`
`verified-by: bravebot_cli::running::auth_logout_gateway_forgets_the_key_named_in_an_incognito_session`
`verified-by: bravebot_cli::running::auth_login_chatgpt_is_refused_before_a_browser_opens_where_it_cannot_be_done`
`verified-by: bravebot_cli::running::auth_logout_chatgpt_forgets_the_sign_in_and_only_that_one`
`verified-by: bravebot_cli::xai_sign_in::auth_login_xai_is_refused_before_a_code_is_asked_for_where_it_cannot_be_done`
`verified-by: bravebot_cli::xai_sign_in::auth_logout_xai_forgets_the_sign_in_and_only_that_one`
`verified-by: bravebot_ui_bridge::key_entry_tests::a_key_is_refused_in_order_before_it_is_typed`
`verified-by: bravebot_cli::running::auth_login_google_is_refused_without_a_terminal_and_while_incognito_before_the_cli_starts`
`verified-by: bravebot_cli::google_sign_in::no_client_and_no_cli_is_refused_with_nothing_started`
`verified-by: bravebot_cli::auth::the_google_sign_in_refuses_before_asking_or_starting_anything`
`verified-by: bravebot_cli::running::auth_logout_google_removes_the_recorded_block_and_leaves_the_cli_sign_in`
`verified-by: bravebot_cli::running::auth_status_google_asks_the_cli_for_a_token_without_signing_in`

<a id="INCOG-8"></a>
### INCOG-8: what the mode does not cover, and says so

Eleven things still reach the filesystem in an incognito session, each because refusing it would cost
more than what it leaves behind:

- **The workspace.** `write_file` and `edit_file` go on editing the project. Those edits are the
  work rather than a trace of it, and a mode that silently declined them would be a broken agent
  rather than a private one. [tools/write-file.md](tools/write-file.md) governs them.
- **Subprocesses.** A program the user asked for runs with the access their own shell would give it
  and may write whatever it likes. Confining it is [sandboxing.md](sandboxing.md)'s question, not
  this one.
- **The editor hand-off.** Opening the input box or the transcript in `$EDITOR` writes a scratch
  file, because there is no way to hand an editor a buffer instead of a path. It goes to a directory
  of its own under the account's cache directory rather than `~/.bravebot` or the system temporary
  directory, which every stage of `run` may write ([SANDBOX-12](sandboxing.md#SANDBOX-12)), so a
  stage cannot replace it. It is created `0600` and refuses to reuse an existing name, is unlinked
  on every path out of the function including the failing ones, and is not made where the account has
  no cache directory. A process killed with the editor open leaves the directory, and nothing removes
  it later. [INPUT-14](terminal-input.md#INPUT-14) governs it.
- **The session's own scratch directory.** Somewhere to put a file that is not part of the project
  is something a turn needs, and this mode does not take it away. It sits in the system temporary
  directory, is created at a mode that lets nobody else in, refuses to reuse a name, and goes with
  the session. Its name says which program made it and nothing about which project or which session,
  so an empty one records that this program ran at this time. [trust-map.md](trust-map.md) governs it.
- **A language server's index.** A server indexes the workspace to answer anything at all, and the
  index is too large to hold in memory and rebuild per question. It is not kept, which is what this
  mode asks for: it goes to a directory of its own under the account's cache directory, not in the
  system temporary directory, which every stage of `run` may write
  ([SANDBOX-12](sandboxing.md#SANDBOX-12)), and it goes with the session, so the next one indexes
  again. What it must not do instead is land in the workspace, which is
  [LSP-10](tools/lsp.md#LSP-10)'s rule and holds in this mode as in any other. A session killed
  outright leaves it behind, and nothing removes it later.
- **A local MCP server's home.** A runner keeps its cache under `HOME`, and one with nowhere to
  write it does not start. It is not kept: it goes to a directory of its own in the system temporary
  directory, on the same terms as the scratch directory above, and goes once the server has
  stopped, so a runner fetches its package again each session.
  [SERVERS-10](mcp-servers.md#SERVERS-10) governs it.
- **A ChatGPT sign-in whose access token was replaced.** A stored sign-in is used as in any session,
  and when its access token is replaced the new tokens are written to `chatgpt-account.json` under
  `~/.bravebot`, and a sign-in that OpenAI has ended is removed from it. The refresh token is replaced
  each time it is used, so tokens that were not written would leave the file holding one the service no
  longer accepts, and the person would find the sign-in ended at the first turn of the next session.
  What the file ends up holding is the tokens of a sign-in made before the session, and nothing about
  which project or which prompts. Replacing a token is not signing in, which [INCOG-7](#INCOG-7)
  refuses outright, and the file is governed by [chatgpt-sign-in.md](chatgpt-sign-in.md)
  ([CHATGPT-14](chatgpt-sign-in.md#CHATGPT-14)).
- **An xAI sign-in whose access token was replaced.** A stored sign-in is used as in any session, and
  when its access token is replaced the new tokens are written to `xai-account.json` under `~/.bravebot`,
  and a sign-in that xAI has ended is removed from it, by the renewer both sign-ins share. The refresh
  token was replaced when it was used, observed once with one account, so tokens that were not written
  could leave the file holding one the service no longer accepts, and the person would find the sign-in
  ended at the first turn of the next session. What the file ends up holding is the tokens of a sign-in
  made before the session, and nothing about which project or which prompts. Replacing a token is not
  signing in, which [INCOG-7](#INCOG-7) refuses outright, and the file is governed by
  [xai-sign-in.md](xai-sign-in.md) ([XAI-6](xai-sign-in.md#XAI-6)).
- **The copy of a picture a person is asked to open.** A vetting prompt about a picture hands them a
  file to open in their own viewer, whether or not a terminal also draws the picture on the prompt. It goes to `bravebot/vetting`
  under their cache directory rather than `~/.bravebot` or the system temporary directory, is
  created `0600` and refuses to reuse an existing name, and is removed when the prompt closes. A
  process killed with the prompt open leaves it behind. [VET-4](tools/vet-content.md#VET-4) governs
  it.
- **The record of a memory left untrusted.** A write that leaves a definition's memory untrusted is
  recorded under `~/.bravebot`, naming its path and nothing else, so that no later session reads
  what this one left untrusted as trusted. [MEMORY-5](definition-memory.md#MEMORY-5) governs it.
- **The record of a staged write.** While a write of untrusted bytes fills the file it renames over
  its destination, that file's path is recorded under `~/.bravebot`, and the record is removed once
  the file is gone. One left by a crash stays for as long as the file does, so that no later session
  reads those bytes as trusted, and the next session in that directory that finds the file gone
  removes it. [TRUST-4](trust-map.md#TRUST-4) governs it.

[CHECKOUT-6](checkouts.md#CHECKOUT-6) adds a twelfth: a delegate's
checkout, made in the system temporary directory and gone with the session, and its entry under
the person's `.git/worktrees/`, which goes with it and which a session killed outright leaves.

**Why.** A stated limit is worth more than an unstated one. Someone who knows the third of these
can decide not to open an editor; someone who assumed the mode covered it has been misled by their
own tool.

`verified-by: bravebot_tui::editor::the_scratch_file_does_not_outlive_the_edit`
`verified-by: bravebot_lsp::server::an_index_a_session_keeps_nothing_of_goes_with_the_session`
`verified-by: bravebot_lsp::server::a_session_that_keeps_nothing_indexes_under_the_place_it_was_given_and_not_the_temporary_directory`
`verified-by: bravebot_agent::incognito::a_private_session_goes_on_creating_and_editing_files_in_the_project`
`verified-by: bravebot_agent::incognito::a_memory_left_untrusted_is_still_recorded`
`verified-by: bravebot_agent::workspace::a_stage_record_lasts_only_as_long_as_the_stage`
`verified-by: bravebot_agent::workspace::a_stage_is_recorded_in_an_incognito_session`
`verified-by: bravebot_agent::workspace::a_record_is_removed_once_its_stage_is_gone_from_a_directory_that_is_there`
`verified-by: bravebot_agent::servers::a_started_server_in_a_session_that_keeps_nothing_has_a_home_that_goes_with_it`
`verified-by: bravebot_cli::chatgpt_account::an_incognito_session_writes_the_renewal_of_its_sign_in`
`verified-by: bravebot_cli::chatgpt_account::an_incognito_session_removes_a_sign_in_whose_refresh_is_refused_as_ended`
`verified-by: bravebot_cli::xai_sign_in::an_incognito_session_writes_the_renewal_of_its_sign_in`
`verified-by: bravebot_cli::xai_sign_in::an_incognito_session_removes_a_sign_in_whose_refresh_is_refused_as_ended`
`verified-by: bravebot_skus::chatgpt::renew::a_refresh_refused_as_ended_removes_the_sign_in`
