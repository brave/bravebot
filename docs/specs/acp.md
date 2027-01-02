---
id: ACP
title: Hosting a session in an editor over the Agent Client Protocol
status: normative
governs:
  - crates/ui-bridge/src/acp.rs
  - crates/ui-bridge/src/account_words.rs
  - crates/ui-bridge/src/turn.rs
  - crates/ui-bridge/src/bin/bravebot-acp.rs
  - crates/ui-bridge/src/acp_loop.rs
  - crates/ui-bridge/src/acp_auth.rs
  - crates/ui-bridge/src/acp_envelope.rs
  - crates/ui-bridge/src/acp_form.rs
  - crates/ui-bridge/src/acp_keys.rs
  - crates/ui-bridge/src/acp_status.rs
  - crates/agent/src/sign_in.rs
  - crates/cli/src/acp.rs
documented-by: docs/website/docs/using/editors.md
---

## Scope

`bravebot-acp` is a program an editor starts and speaks the Agent Client Protocol to on its
standard input and output, as newline-delimited JSON-RPC 2.0. `bravebot acp` is the same server
started from the command line ([CLI-39](cli.md#CLI-39)), for a copy installed without the program.
Both call `acp_loop::serve`, so the loop is one function, and every clause below holds for both.
The desktop bundle carries `bravebot-acp` in its resources directory, beside `bravebot-rpc`.
On Windows, where each version is installed into a directory of its own, the installer also copies the
active version's to the install root, so the path in an editor's settings stays the same across updates.
The editor draws the conversation and the agent runs it. The program is a projection of the
session the desktop window uses, so the turn
engine, the trust map and every question are the ones described in [prompting.md](prompting.md),
[trust-map.md](trust-map.md) and [layering.md](layering.md), and this spec decides only what the
protocol adds: where each message comes from, and what an answer is allowed to grant. The one
thing it changes about a turn is the sentence in the system prompt naming the front end: a session
an editor hosts says the person is using an editor that hosts it over this protocol, and not the
desktop app ([INSTR-9](instructions.md#INSTR-9)).

Before it reads a line the program settles the same process-wide sandbox answers `bravebot-rpc`
does, the network its programs keep, the lists of paths a person wrote and the hosts a stage is held
to ([SANDBOX-20](sandboxing.md#SANDBOX-20), [SANDBOX-25](sandboxing.md#SANDBOX-25) and
[SANDBOX-24](sandboxing.md#SANDBOX-24)), so a session an editor hosts is confined as one in a
window is.

The usage ping is the one thing the two launchers do differently before `acp_loop::serve`.
`bravebot acp` writes the usage-ping notice to standard error and sends the ping as `cli`
([PING-6](usage-ping.md#PING-6), [PING-7](usage-ping.md#PING-7)). `bravebot-acp` does neither.
It ships with the desktop app and an editor starts it, so nobody reads its standard error. If it
took the notice, the shared marker would record it as shown and the desktop window would never say
it, so the notice stays due for the window.

The agent advertises `loadSession: false`, the authentication methods of [ACP-15](#ACP-15), and
prompt capabilities for text, links and images. It does not call the editor's file or terminal
methods, so bytes an editor holds reach the agent only as a prompt or an attachment. The options of
[ACP-14](#ACP-14) are not
a capability: the agent advertises nothing for them, and an editor reads them from the reply to
`session/new`, or to `session/fork` ([ACP-28](#ACP-28)). The agent reads these capabilities of the editor from `initialize`: `elicitation.form`,
with which it puts the planner's own questions to the editor as forms ([ACP-16](#ACP-16));
`session.compaction` and `session.notices` ([ACP-17](#ACP-17)); `session.agents`
([ACP-22](#ACP-22)); and `auth.terminal`, which decides how the sign-in methods are offered
([ACP-15](#ACP-15)).
It advertises `auth.status`, and tells an editor whether signing in is needed with `auth/status` and
`auth/status_update` ([ACP-27](#ACP-27)).

The first prompt of a launch that is reporting crashes is preceded by one message of the session
saying so, as [CRASH-12](crash-reports.md#CRASH-12) has it. It is a notification like any other
text, so it is subject to [ACP-6](#ACP-6), and the program writes nothing about it outside one.

## Clauses

<a id="ACP-1"></a>
### ACP-1: a prompt is a line a person typed

The text blocks of a `session/prompt` are the words of a prompt the person typed, on the footing
a typed line has. A slash word in them is text for the model, and no command runs, unless
`acp.slashCommands` is on and the word is one of the closed list [ACP-13](#ACP-13) names. With the
setting off, absent, or turned on only in a file inside the checkout, every slash word is text.

**A block for the person alone.** A text block whose `annotations.audience` names `user` and does
not name `assistant` is for the editor's screen. It is left out of the words before its text is
read, so it is not sent to the model and cannot be a command. The audience list is protocol metadata
the editor wrote, and it is read only to leave a block out: it does not vouch for any other
content, and a block that names `assistant` or has no audience is the typed words as before. A
prompt whose blocks are all left out, and has no picture or link either, is refused with invalid
parameters and starts no turn.

`verified-by: bravebot_ui_bridge::acp::a_user_only_command_is_neither_run_nor_sent_to_the_model`
`verified-by: bravebot_ui_bridge::acp::a_later_user_only_block_is_left_out_and_a_shared_one_is_kept`
`verified-by: bravebot_ui_bridge::acp::a_prompt_of_user_only_blocks_is_refused`
`verified-by: bravebot_ui_bridge::acp::a_slash_word_in_a_prompt_is_text`
`verified-by: bravebot_ui_bridge::acp::a_status_word_is_text_when_the_setting_is_off`
`verified-by: bravebot_ui_bridge::acp::a_word_that_is_not_a_listed_name_reaches_the_model`
`verified-by: bravebot_cli::acp::acp_reads_the_named_settings_and_sends_a_slash_word_to_the_model_as_text`

<a id="ACP-2"></a>
### ACP-2: what an editor attaches is carried as a paste or a drop is

An image block is carried as a pasted picture and a link to a `file:` URI is carried as a dropped
file, both on the footing those gestures have ([pasting.md](pasting.md),
[dropping.md](dropping.md)). The driver never reads the bytes: the agent reads a dropped file into
a message of its own, and nothing from it enters the words the editor sent. A link to anything but
a local file, a link to a file on another host, an embedded resource and audio are refused with
invalid parameters before a turn starts, because the only way to carry them would be to put their
bytes in the words. A list of MCP servers in `session/new` or `session/fork` is not acted on, since a server is
declared in a person's own directory and asked about before it starts.

`verified-by: bravebot_ui_bridge::acp::what_an_editor_attaches_is_carried_as_a_paste_and_a_drop_are`
`verified-by: bravebot_ui_bridge::acp::a_block_that_could_only_be_carried_as_words_is_refused`
`verified-by: bravebot_ui_bridge::acp::a_list_of_servers_in_a_new_session_is_not_started`

<a id="ACP-3"></a>
### ACP-3: a question is put as a permission request, and only a selected approval approves

Every question a turn raises that is a permission is sent as `session/request_permission`, carrying
what the drawn prompt shows: the call, its target, and the change, the command, the address, the
server or the tools, in the lines the terminal draws for them. Those lines are worded once, in
`bravebot-approval`, and the terminal and this side both call that crate. What the agent words in
its own catalog (the confinement a run is under, and the sentence for each access a run reaches)
crosses the bridge as the sentence or as a name this side maps back, and a name it does not know
refuses the question. Content nobody vouched for, which is
a command's output, a file's text and what a server says about its tools, is behind the margin
the terminal puts in front of it and has its control characters pictured. The text is sent as a
code block no content of its own can end. The request as the bridge sent it is not sent, since
its fields hold whole files and an approval given on them is not one anybody read. A question this
side has no lines for is refused without being put to the editor. The options are the single allow and the refusal, and a standing allow only where the question
offers something to record. An answer approves only when it selects an approving option the question
offered. A cancelled outcome, an error from a client that cannot answer, a refusing option, an
option never offered and a selection with no option all refuse. An answer that holds an `error`
refuses whatever `result` is beside it. A client that selects the standing
option for a question that offered none gets the single allow, which is among the options it was
shown. Only a line [ACP-25](#ACP-25) reads as an answer is one: any other leaves the question
waiting, neither approved nor refused.

**Why.** An approval is the one thing that must never be produced by accident, so an answer that is
unreadable has the same effect as no answer.

`verified-by: bravebot_ui_bridge::acp::a_write_the_editor_approves_lands`
`verified-by: bravebot_ui_bridge::acp::a_client_that_cannot_answer_a_permission_request_refuses_it`
`verified-by: bravebot_ui_bridge::acp::a_cancelled_or_refusing_or_unlisted_answer_is_a_refusal`
`verified-by: bravebot_ui_bridge::acp::an_answer_with_an_error_beside_an_approval_refuses`
`verified-by: bravebot_ui_bridge::acp::a_standing_answer_to_a_question_that_offers_none_is_the_single_yes`
`verified-by: bravebot_ui_bridge::acp::every_question_the_bridge_raises_is_shown_in_words`
`verified-by: bravebot_ui_bridge::acp::a_write_question_reads_to_the_editor_as_it_reads_in_the_terminal`
`verified-by: bravebot_ui_bridge::acp::the_other_questions_read_to_the_editor_as_they_read_in_the_terminal`
`verified-by: bravebot_ui_bridge::acp::the_editor_is_told_the_reference_a_run_is_fed`
`verified-by: bravebot_ui_bridge::acp::content_nobody_vouched_for_is_drawn_behind_the_margin_with_its_escapes_pictured`
`verified-by: bravebot_ui_bridge::acp::a_question_it_cannot_show_is_refused_and_not_put_to_the_editor`
`verified-by: bravebot_ui_bridge::acp::a_fence_is_longer_than_any_run_of_backticks_in_what_it_holds`
`verified-by: bravebot_ui_bridge::acp::a_question_is_put_as_words_in_a_block_and_not_as_the_request_the_bridge_sent`
`verified-by: bravebot_cli::acp::acp_treats_an_option_never_offered_as_a_refusal`

<a id="ACP-4"></a>
### ACP-4: a question nobody answers is refused, and stopping a prompt refuses it

A turn waiting on a permission request waits for the editor. `session/cancel` stops the turn, the
question is refused with no effect, and the prompt ends with the stop reason `cancelled`. The end of
the input refuses every question still waiting, so a write that was waiting does not happen.

`verified-by: bravebot_ui_bridge::acp::cancelling_a_prompt_that_waits_on_a_question_refuses_the_question`
`verified-by: bravebot_ui_bridge::acp::the_end_of_the_input_refuses_a_question_still_waiting`

<a id="ACP-5"></a>
### ACP-5: the trust question comes first, and the planner's own questions are not permissions

The first prompt of a session whose directory has no recorded answer puts the trust question to the
editor as a permission request, and no turn starts and no model is asked until it is answered. A
refusal is an answer: the session runs with no path trusted. The question is put once per session.
A yes is kept as it is at the other front ends' question ([TRUST-23](trust-map.md#TRUST-23)), and
the question says so before the editor is asked: the option reads "Trust and remember" and the
question names the file the yes is written to, or the option reads "Trust for this session" and the
question says the answer cannot be kept here. A refusal is never kept. Stopping the prompt at that question answers it no, so the session still takes a prompt afterwards. A question of the planner's own is not a permission, so it is
never put to the editor as one. Where the client advertised `elicitation.form` it is put as a form
([ACP-16](#ACP-16)), and where it did not it is not put to the editor at all: the turn continues
as it does where nobody could be asked.

The trust question is sent as a permission request of kind `other`. An editor that approves such
requests without showing them, or that has been set to approve every request, answers it and every
later question for the person, and nothing here can tell that from a person choosing. Which
requests an editor passes on to its user is the editor's setting, and the person who turns that on
has turned the confirmations off. The mode `acceptEdits` likewise answers writes inside the
directory before they reach the editor ([MODE-2](permission-modes.md#MODE-2)), so no question is
put for them. The editor is still sent the diff of such a write once it has landed
([ACP-12](#ACP-12)).

`verified-by: bravebot_ui_bridge::acp::no_turn_starts_before_the_trust_question_is_answered`
`verified-by: bravebot_ui_bridge::acp::a_session_asks_about_trust_once`
`verified-by: bravebot_ui_bridge::acp::a_yes_is_kept_where_the_question_says_so_and_a_later_session_is_not_asked`
`verified-by: bravebot_ui_bridge::acp::a_refusal_at_the_trust_question_is_not_kept`
`verified-by: bravebot_ui_bridge::acp::a_client_that_did_not_advertise_forms_is_put_none`
`verified-by: bravebot_ui_bridge::acp::the_trust_question_says_when_a_yes_cannot_be_kept`
`verified-by: bravebot_ui_bridge::acp::a_session_stopped_at_the_trust_question_can_still_take_a_prompt`
`verified-by: bravebot_ui_bridge::acp::a_question_of_the_planners_is_not_put_to_the_editor_as_a_permission`
`verified-by: bravebot_ui_bridge::acp::the_trust_question_is_of_kind_other_and_a_standing_answer_to_it_is_not_kept`

<a id="ACP-6"></a>
### ACP-6: the standard output holds protocol messages and nothing a model said as one

Everything written to standard output is one JSON-RPC message on one line. Text a model or a tool
produced reaches the editor only as a string inside a notification, whatever it looks like, and
nothing read from a model or a tool is ever interpreted as a message of the protocol. Only the
messages an editor writes are read as requests, notifications and answers.

Text a model wrote is also sent without what makes an editor fetch something on arrival. A
markdown image and every HTML tag, closing tag, comment and instruction are cut by a space, except
a bare tag, one with no attribute, whose kind loads nothing (so `<script>`, `<style>` and `<img>`
are cut even bare), so that an address the model built from what it read is shown and not
requested, and a control character is pictured as in the terminal. A link is sent as written,
since drawing one loads nothing.

`verified-by: bravebot_ui_bridge::acp::a_reply_that_looks_like_a_protocol_message_is_only_text`
`verified-by: bravebot_ui_bridge::acp::a_reply_that_would_make_an_editor_fetch_something_is_cut`
`verified-by: bravebot_ui_bridge::acp::an_image_or_a_tag_that_loads_something_is_cut_and_a_link_is_not`
`verified-by: bravebot_ui_bridge::acp::the_binary_writes_only_protocol_messages_to_stdout`
`verified-by: bravebot_cli::acp::acp_answers_initialize_with_one_json_line_and_nothing_else`
`verified-by: bravebot_cli::acp::acp_with_nothing_to_read_writes_nothing_to_standard_output`
`verified-by: bravebot_ui_bridge::acp::the_agent_advertises_what_it_carries_and_nothing_more`

<a id="ACP-7"></a>
### ACP-7: an editor may select asking, accepting edits or planning, and never bypassing

`session/new` offers three modes and `session/set_mode` accepts those three: `ask`, `acceptEdits`
and `plan`. A request naming `bypass`, or any other word, is refused with invalid parameters.
Bypassing is a choice the person makes where bravebot itself draws the mode
([MODE-5](permission-modes.md#MODE-5), [MODE-11](permission-modes.md#MODE-11)). An editor is another
program, and bravebot cannot tell whether a person there chose the mode or saw its name, so a request
from one does not stop the questions. What each mode answers before a
question reaches the editor is [MODE-2](permission-modes.md#MODE-2) for accepting edits and
[MODE-3](permission-modes.md#MODE-3) for planning.

A session opens asking even where the person's `permissions.startInAuto` opens a desktop window's
sessions in auto ([AUTO-1](auto-mode.md#AUTO-1)). The editor is offered no way to leave auto, and it
is the one that answers the questions, so the bridge an ACP server runs opens every session asking,
and no session opens in auto and is moved.

The `mode` option `session/new` lists in `configOptions` offers the same three modes and never
`bypass` or `auto`, and `session/set_config_option` for it refuses the same words as
`session/set_mode`. The reply to `session/new` keeps `modes` with the session's own mode in
`currentModeId`, and `session/set_mode` keeps answering, for an editor that reads those.

Every change of the session's mode is told to the editor as a `current_mode_update` naming the new
mode: one made with `session/set_mode`, one made with `session/set_config_option`, and one the
bridge makes without being asked, such as the mode a plan's approval chooses
([MODE-14](permission-modes.md#MODE-14)). A change that did not come in a
`session/set_config_option`, whose reply carries the options, is also told as a
`config_option_update` holding all of them, so a selector drawn from either shows it. A request
that is refused, and one naming the mode the session is already in, tell the editor nothing.

`verified-by: bravebot_ui_bridge::acp::an_editor_selects_three_modes_and_bypass_is_refused`
`verified-by: bravebot_ui_bridge::acp::an_editor_changes_the_mode_through_the_options_the_session_lists`
`verified-by: bravebot_ui_bridge::acp::a_change_of_mode_is_told_to_the_editor_whichever_request_made_it`
`verified-by: bravebot_ui_bridge::acp::a_mode_the_bridge_moved_is_told_as_a_mode_and_as_the_options`
`verified-by: bravebot_ui_bridge::acp::a_session_an_editor_opens_asks_where_the_setting_opens_a_windows_in_auto`
`verified-by: bravebot_ui_bridge::dispatch::a_bridge_opening_in_ask_opens_every_session_asking_where_the_setting_says_auto`
`verified-by: bravebot_cli::acp::acp_refuses_the_flags_that_would_stop_the_editor_being_asked`

<a id="ACP-9"></a>
### ACP-9: `additionalDirectories` is advertised and opened like `--add-dir`

The agent advertises `agentCapabilities.sessionCapabilities.additionalDirectories` as an empty
object, so an editor with several workspace roots may send every one of them and not only the
`cwd` it names as the session's directory. An editor sends the rest as `session/new`'s, or
`session/fork`'s ([ACP-28](#ACP-28)), `additionalDirectories`, a list of absolute paths; each is opened the way `--add-dir` opens one
([CLI-11](cli.md#CLI-11)): reachable for the rest of the session, and vouched for by nobody, so
the trust question answers for `cwd` alone ([ACP-5](#ACP-5)) and a write anywhere in the rest is
still asked about as a write outside `cwd` is asked about elsewhere. An entry that is not an
absolute path to an existing directory refuses the whole request with invalid parameters before
a session starts, as a link `session/new` cannot carry is refused ([ACP-2](#ACP-2)), rather than
opening a session with some of the list silently missing. The list comes only from what the
editor sent; nothing in the checkout is read to make it or to add to it. An entry that is a network
path is refused the same way, from its text, before the file system is asked about it
([TRUST-18](trust-map.md#TRUST-18)), by the check a settings file's names are held to, so this
machine's own share (`\\localhost\C$\work`) is refused with the rest: the exception a typed name has for
it is a person's, and an editor's list is not typed here. The adapter words that refusal as invalid
parameters and decides nothing of its own.

That refusal is outside the Verus setup, as the rest of `bravebot-ui-bridge` is. The property it
holds is that no entry classified as a network or device name, this machine's own share included,
reaches session creation or directory resolution; the classifier's contract
(`network_path::is_network_path`) does not verify that ordering, and the test below pins it.

A `cwd` that starts with two separators, each `\` or `/`, is a network path on Windows
([DROP-10](dropping.md#DROP-10)), and asking the file system whether it is a directory connects to
the host it names. It is refused with invalid parameters from its text, on every host, before the
request is forwarded and again before the bridge calls `is_dir`, so no session starts and nothing
is asked of the host.

`verified-by: bravebot_ui_bridge::acp::a_cwd_that_spells_a_network_path_is_refused_before_the_bridge_is_asked`
`verified-by: bravebot_ui_bridge::bridge::session_new_refuses_a_network_path_without_asking_the_file_system`
`verified-by: bravebot_ui_bridge::acp::the_agent_advertises_what_it_carries_and_nothing_more`
`verified-by: bravebot_ui_bridge::acp::additional_directories_are_opened_like_add_dir`
`verified-by: bravebot_ui_bridge::acp::additional_directories_refuses_an_entry_it_cannot_open`
`verified-by: bravebot_ui_bridge::acp::additional_directories_refuses_a_network_path_including_this_machines_own_share`
`verified-by: bravebot_ui_bridge::bridge::session_new_opens_every_directory_it_is_given`
`verified-by: bravebot_ui_bridge::bridge::session_new_refuses_a_directory_that_does_not_exist`
`verified-by: bravebot_ui_bridge::bridge::session_new_refuses_a_network_path_before_resolving_it`

<a id="ACP-8"></a>
### ACP-8: a prompt whose turn failed ends saying the account's sentence where the account failed

A prompt whose turn failed ends with an error that says `the turn failed: ` and then why. Where it was the
ChatGPT account or the xAI account that failed, why is the sentence the window is given for that failure
([CHATGPT-8](chatgpt-sign-in.md#CHATGPT-8), [XAI-15](xai-sign-in.md#XAI-15)): one sentence in sentence case,
which names the command that signs in again where that is the remedy. That command is the one an editor is offered
as an authentication method for the same way ([ACP-15](#ACP-15)). A refusal that names the account has no status or count after that
sentence, which the terminal's line for a failed turn has, and the wait it asked for is in the sentence as
[CHATGPT-8](chatgpt-sign-in.md#CHATGPT-8) has it. For a failure of any other service it is the name of the
failure's category. A summary of the conversation the account could not make, which the turn goes on
without, and a move to the fallback model after the account failed are told as lines of text in the
window's sentences, as the window narrates them, and not in the terminal's, unless the client
advertised `session.notices`, which tells them as a `notice` each instead ([ACP-17](#ACP-17)).

The error also carries `data` of `{ "kind": <category> }`, where the category is the closed name the window is
sent as `category` and nothing a service wrote. `data.status` is the HTTP status of the refusal and
`data.retryAfterMs` is the wait the service asked for, in milliseconds, where it asked for one longer than the
client waits itself, each as the number the engine parsed and
left out where there is none. A failure of the unauthorized category, which includes an account whose sign-in
has ended, has the code `-32000`, the one ACP gives an error that asks for authentication
([ACP-15](#ACP-15)); any other failure has `-32603`. The code is chosen from the category's name and not from
the status or the sentence. A failure with no category has `-32603` and no `data`. A stopped turn is not an
error and is unchanged.

**Why.** The name of a category says an editor's user nothing they can act on where a sign-in has ended or an
account has reached its usage limit, and the sentence is chosen from a closed value and quotes nothing a
service wrote, as the category's name does not.

`verified-by: bravebot_ui_bridge::acp::a_turn_that_failed_on_the_chatgpt_account_tells_the_editor_which_command_signs_in`
`verified-by: bravebot_ui_bridge::acp::a_turn_that_failed_on_the_xai_account_tells_the_editor_which_command_signs_in`
`verified-by: bravebot_ui_bridge::acp::a_summary_that_failed_on_the_chatgpt_account_is_told_to_the_editor_in_the_windows_words`
`verified-by: bravebot_ui_bridge::acp::an_editor_is_told_the_wait_a_refusal_asked_for_and_no_status`
`verified-by: bravebot_ui_bridge::acp::a_failed_prompt_carries_its_category_and_the_sign_in_failure_has_the_auth_required_code`
`verified-by: bravebot_ui_bridge::acp::a_failed_prompt_with_no_category_has_no_data_and_a_cancelled_one_is_not_an_error`
`verified-by: bravebot_agent::sign_in::the_login_command_is_the_auth_login_command_and_the_way`

<a id="ACP-10"></a>
### ACP-10: a session an editor opens is told the settings keys that were not read

Before the reply to its first prompt, a session says as messages each key of the settings in force
that nothing reads, each key a settings file or the managed file wrote twice and a managed
`retrieval` value that pins nothing, once each. The sentences are the ones `doctor` uses, made from
the key path or the value and the file and never from what a key was set to, with each control
character drawn as its picture. They come with the file `--settings` names being read as a
checkout's file where the platform cannot hold it back ([PERM-14](permissions.md#PERM-14) has the
reason), which is said in the same place.

**Why.** An editor has no terminal and its person does not run `doctor`, so a misspelled key in a
file the editor's session reads would otherwise read to its writer as a restriction in force.

`verified-by: bravebot_ui_bridge::acp::a_session_an_editor_opens_is_told_the_keys_its_settings_dropped`

<a id="ACP-11"></a>
### ACP-11: a task that is waiting reaches the editor as pending

The editor's plan has three statuses: pending, in progress and completed. A task the planner marked
`waiting` is open and is not being worked on, so it is sent as pending. It is not sent as in progress,
which would tell the editor work is going on, and not as completed. Any other status the bridge does
not name is sent as pending.

`verified-by: bravebot_ui_bridge::acp::a_waiting_task_is_sent_to_the_editor_as_pending`

<a id="ACP-12"></a>
### ACP-12: a finished call sends the editor the diff of its write and the output of its command

The `tool_call_update` that closes a call carries `content` where the call has something to show.

A write that landed carries one `diff` item: the path, the text of the file before the write
(`oldText`, null for a file the write created) and the text after (`newText`). The path is the
session's directory joined with the name as the terminal spells it ([PROMPT-1](prompting.md#PROMPT-1)),
so a name that draws as another is visible. The two texts are the whole file as the write found
it and left it, for the editor's diff, and are sent as they are. The terminal draws condensed hunks
of the same comparison, so this is more than the terminal showed, and it is sent whether or not a
person was asked about the write. The item is sent whatever answered the write, so a write that
`acceptEdits` answered ([MODE-2](permission-modes.md#MODE-2)) sends it as one the editor approved
does. A write that failed, was refused or changed nothing, a write over a file that was not valid
UTF-8 (its earlier text is not known), and a write whose text is over 256 KiB on either side,
carries none.

A command that finished carries one `content` item of type `text`, whether it succeeded or failed.
The text is the rows the output prompt draws for the same lines ([OUTPUT-1](tools/read-output.md#OUTPUT-1)):
each line behind the margin with its control characters pictured, and a sentence for the lines the
engine did not keep. It is cut as a reply is ([ACP-6](#ACP-6)). A command that printed nothing
carries none. A call that holds both sends the diff first.

The whole text of a file the agent wrote and the lines of a command's output are released to the
editor for its screen only, and none of it reaches the model. This is more than the terminal draws:
the file texts are whole, bounded by the 256 KiB figure above and not by the hunks the terminal
condenses to. [ACP-3](#ACP-3) keeps whole files out of a permission request, which is the other
direction of the same traffic: that is what the agent asks a person to approve, and this is what it
sends about a write that already landed. The output lines are the last 2000, each cut to 400
characters as the terminal's view of them is, and then cut as a reply is. The bridge does not read
the texts: it measures the length of each file text against the bound and moves them into the item.
That measurement is a length and not a branch on content
([reviewing-for-the-rule.md](../development/reviewing-for-the-rule.md)). No terminal is created
and no item of type `terminal` is sent. The note of a call is not sent
([DOWNLOAD-3](tools/download-url.md#DOWNLOAD-3)). A finish is paired to its start by the call's id, and
a finish for a call the editor was not told of sends nothing.

`verified-by: bravebot_ui_bridge::acp::a_landed_write_sends_the_editor_a_diff_of_the_file`
`verified-by: bravebot_ui_bridge::acp::a_created_file_is_sent_as_a_diff_with_no_old_text`
`verified-by: bravebot_ui_bridge::acp::the_diff_path_is_the_file_as_spelled`
`verified-by: bravebot_ui_bridge::acp::a_write_that_did_not_land_sends_no_diff`
`verified-by: bravebot_ui_bridge::acp::a_diff_for_an_unknown_call_is_not_sent_and_none_is_a_terminal`
`verified-by: bravebot_ui_bridge::acp::a_finished_command_sends_its_output_behind_the_margin`
`verified-by: bravebot_ui_bridge::acp::a_failed_command_sends_its_output_and_a_diff_keeps_its_place`
`verified-by: bravebot_ui_bridge::acp::a_command_with_no_output_sends_no_item_and_an_unknown_call_sends_nothing`
`verified-by: bravebot_ui_bridge::written_tests::a_written_text_is_sent_within_its_bound_and_kept_out_of_the_view`
`verified-by: bravebot_ui_bridge::written_tests::a_commands_output_is_sent_and_kept_out_of_the_view`
`verified-by: bravebot_agent::turn::a_write_file_call_carries_the_old_and_new_text_of_the_file`
`verified-by: bravebot_agent::turn::a_write_over_a_file_that_is_not_text_carries_no_text`
`verified-by: bravebot_agent::turn::a_finished_command_carries_what_it_printed_and_another_call_carries_none`
`verified-by: bravebot_agent::turn::a_command_that_printed_more_than_the_kept_lines_carries_the_last_of_them_and_the_count`

<a id="ACP-13"></a>
### ACP-13: an editor may run two commands of a closed list, only where the person turned them on

**The setting.** `acp.slashCommands` is a boolean, false when absent. It is read from the person's
own `~/.bravebot/settings.json` and from the file `--settings` names, and from no other file: a
file inside the checkout that sets it is not obeyed and `doctor` says so, and the managed file is
not read for it, which `doctor` says where the file names it ([backends.md](backends.md), as for
`permissions.startInAuto`, [AUTO-1](auto-mode.md#AUTO-1)). It is read once when the server starts.

**The advertisement.** With the setting on, the agent sends one `available_commands_update` for a
session, immediately after the `session/new` or `session/fork` reply that names its `sessionId`, and
not again. The
list is closed and held in code: `compact`, with an input hint for its optional focus, and `status`, which takes no input. A command
that takes a path, changes a model or a mode, or widens what the session reaches (`add-dir`, `cd`,
`model`, `mode`) is not in it. With the setting off, nothing is advertised, and the editor sees
the agent as [ACP-1](#ACP-1) describes it.

**The dispatch.** With the setting on, a `session/prompt` is a command when its first block is a
text block whose text is `/` and the whole name of a command in the list, then the end of the text
or a space ([CMD-2](commands.md#CMD-2)). The text is trimmed first, as the terminal trims a line,
so a leading space or a trailing newline does not stop a command, and the one function that reads
it is `bravebot_core::slash_word::argument_to`, which the terminal's command table calls too. The
argument is the rest, trimmed. `/status` takes none, so `/status` followed by words is text. `/statuses`, `/model` and a name not in the list are text
and go to the model as a prompt does, and so is a listed name that is not in the first block. A first
block for the person alone ([ACP-1](#ACP-1)) is not read, and the block after it is not the first:
only the first block the editor sent can be a command.
`/compact` takes the argument as the focus ([CMD-34](commands.md#CMD-34)). The table that
advertises the commands is the table the dispatch reads, so a word is run only if it was advertised.

**The result.** No model request is made for the command itself. `/status` says the session's
title, id, directory, directories also open, model, agent, permission mode, sandbox mode, turns and
tokens, one `Label: value` line each in the terminal's labels, and no line for a value the session
does not have yet (a session that has sent nothing has no id or title), always as one
`agent_message_chunk`: it is not a notice, and nothing here reads `session.notices`. `/compact` is
the bridge's own compaction ([COMPACT-1](compaction.md#COMPACT-1)). Where it adopted a summary and
the client advertised `session.compaction`, the result is a `compaction_update` and the summary in
`compaction_summary_chunk` updates ([ACP-17](#ACP-17)); otherwise, and where it found nothing to
shorten, was stopped, or failed, the result is the sentence the terminal ends it with, as one
`agent_message_chunk`. Either way the prompt ends `end_turn`. A command that fails says why as agent
text and ends the prompt the same way.

**While a prompt runs.** A prompt, a command or not, sent while another is running is refused with
invalid parameters, and the running prompt goes on. The exception is a prompt sent again unchanged
under a key the session has recorded, which waits or is answered from its record
([ACP-26](#ACP-26)). The refusal does not depend on the text: the first block is parsed, which reads
nothing, and the refusal is made before the command is looked up or carried out, so a command is
never carried out in the middle of a turn.

**Bypass.** `session/set_mode` still refuses `bypass` and every word but the three of
[ACP-7](#ACP-7). No command in the list changes the mode.

**Why a comparison of the text is allowed.** Reading the first block is the same act as the
terminal's reading of a line the person typed ([CMD-1](commands.md#CMD-1)): the bytes are the
person's own words from the editor's input box, and the set of words they are compared with is
fixed in code. Nothing a model wrote, a tool returned, a file held or a transcript replayed
reaches the comparison, so it is not a branch on untrusted content
([reviewing-for-the-rule.md](../development/reviewing-for-the-rule.md), shape 1). The argument of
`/compact` is the person's text also, and is carried to the bridge's compaction as a focus and
read by nothing in between. What the editor shows is cut as any agent text is ([ACP-6](#ACP-6)).
`/status` leaves out the row of a field that is empty (the title, the project, the directories
also open), which is presentation of the bridge's own report and is decided by whether the
field is empty, as the emptiness check of `say()` is.

`verified-by: bravebot_ui_bridge::acp::the_closed_list_is_advertised_once_after_session_new_when_the_setting_is_on`
`verified-by: bravebot_ui_bridge::acp::nothing_is_advertised_when_the_setting_is_off_absent_or_only_in_the_checkout`
`verified-by: bravebot_ui_bridge::acp::a_status_command_runs_without_a_model_request`
`verified-by: bravebot_ui_bridge::acp::a_compact_command_runs_without_a_model_turn`
`verified-by: bravebot_ui_bridge::acp::a_word_that_is_not_a_listed_name_reaches_the_model`
`verified-by: bravebot_ui_bridge::acp::a_command_is_read_as_the_terminal_reads_a_line`
`verified-by: bravebot_core::slash_word::the_word_is_whole_and_the_line_is_trimmed`
`verified-by: bravebot_core::slash_word::a_command_without_an_argument_is_not_typed_when_words_follow`
`verified-by: bravebot_ui_bridge::acp::a_status_word_is_text_when_the_setting_is_off`
`verified-by: bravebot_ui_bridge::acp::a_command_in_a_later_block_is_text`
`verified-by: bravebot_ui_bridge::acp::a_user_only_command_is_neither_run_nor_sent_to_the_model`
`verified-by: bravebot_ui_bridge::acp::a_prompt_of_user_only_blocks_is_refused`
`verified-by: bravebot_ui_bridge::acp::a_command_while_a_prompt_runs_is_refused_like_a_second_prompt`
`verified-by: bravebot_ui_bridge::acp::an_editor_selects_three_modes_and_bypass_is_refused`
`verified-by: bravebot_config::settings::only_a_boolean_true_under_acp_turns_the_slash_commands_on`
`verified-by: bravebot_config::settings::a_checkout_layer_cannot_turn_the_slash_commands_on`
`verified-by: bravebot_config::settings::a_managed_file_cannot_turn_the_slash_commands_on`

<a id="ACP-14"></a>
### ACP-14: an editor picks the model, the mode and the effort level of a session, and the picks are the session's alone

**The options.** The reply to `session/new`, and to `session/fork` ([ACP-28](#ACP-28)), carries
`configOptions` beside `modes`. Each option is
a `select` with an `id`, a `name`, a `category`, a `currentValue` and the `options` it takes, each
of those a `value` and a `name`. The ids are fixed words and the names are sentences of the
catalog; a model's name is the roster's, cut as any name is ([ACP-6](#ACP-6)). There are three:

- `mode`, category `mode`, takes the three modes of [ACP-7](#ACP-7) and never `bypass` or `auto`.
- `model`, category `model`, takes the id of each model in the roster `models.list` gives for the
  session's directory, the list the model picker of the window shows
  ([BACKEND-64](backends.md#BACKEND-64)). It is asked once, as `session/new` is answered, and not
  again for the session. Its value is the model the session's turns would use until the editor
  picks another. A roster that could not be read leaves the option out, and the session still
  opens.
- `thought_level`, category `thought_level`, takes `default` and the five levels `low`, `medium`,
  `high`, `xhigh` and `max`, and is listed only while the model the session is on reads an effort
  level ([BACKEND-22](backends.md#BACKEND-22)). For a model that reads none the option is left out,
  and a request to set it is refused. Its value is `default` until the editor picks a level.

**The request.** `session/set_config_option` takes `sessionId`, `configId` and `value`, changes the
one option and answers `{"configOptions": [...]}` with all of them as they stand. A value the
option did not offer is refused with invalid parameters (-32602), for each of the three: a mode
other than the three, a model whose id is not in the roster (the value is never a name typed
freely and is compared whole), a level that is not one of the six words as they are listed
(`HIGH`, `high ` and `none` are refused), and any level while the model reads none. So is a
`configId` that is none of the three, and a session the program did not open. A refused request
changes nothing.

**What a pick applies to.** A model pick and a level pick belong to the session that made them and
are recorded nowhere: they write nothing under `~/.bravebot`, as `/model session`
([commands.md](commands.md)) and `/effort session` ([CMD-35](commands.md#CMD-35)) write nothing,
and they do not change what the terminal or the window records
([SESSION-15](sessions.md#SESSION-15)). The adapter holds them and sends each with every turn it
starts; the model is the turn's model, and a level is sent only while the model reads one and
`default` sends none. A level sent with a turn outranks the recorded level and the settings files,
as a level chosen for the running session does ([BACKEND-43](backends.md#BACKEND-43)). The reply
to `session/new` and the `model` option name the model the settings would have chosen, so an
editor that never picks sees the model a turn runs on. The turn's `effort` is a parameter of the
in-process `turn.send` only; the host's allowlist does not list it, so a window or a device cannot
send it ([layering.md](layering.md)).

**What the editor is told.** Every change of the session's mode is sent as a `current_mode_update`
([ACP-7](#ACP-7)). A mode the bridge moved without a request, and one made with `session/set_mode`,
is also sent as a `config_option_update` holding every option. A mode changed with
`session/set_config_option` is not sent as one, since its reply carries the options. The model and
the effort level change only through `session/set_config_option`: the bridge has no event that
changes either, so there is nothing else to send. Where one is added, it sends a
`config_option_update` the same way.

**Not in the options.** Nothing a model wrote, a tool returned or a file held reaches an option:
the ids are fixed words, the model ids and names are the roster of the person's own configuration,
and a value is accepted or refused by comparing it with what the option offers. The editor is the
person's own client, as `session/set_mode` already treats it.

`verified-by: bravebot_ui_bridge::acp::an_editor_changes_the_mode_through_the_options_the_session_lists`
`verified-by: bravebot_ui_bridge::acp::an_editor_picks_a_model_from_the_roster_and_the_next_turn_runs_on_it`
`verified-by: bravebot_ui_bridge::acp::an_editor_picks_an_effort_level_that_rides_on_the_turns_and_is_recorded_nowhere`
`verified-by: bravebot_ui_bridge::acp::a_model_that_reads_no_effort_is_offered_no_thought_level`
`verified-by: bravebot_ui_bridge::acp::a_change_of_mode_is_told_to_the_editor_whichever_request_made_it`
`verified-by: bravebot_ui_bridge::acp::a_mode_the_bridge_moved_is_told_as_a_mode_and_as_the_options`
`verified-by: bravebot_ui_bridge::effort::a_turn_names_a_level_of_its_own_or_none_and_a_bad_word_is_refused`
`verified-by: bravebot_ui_bridge::allowlist::a_parameter_the_method_does_not_name_is_refused`

<a id="ACP-15"></a>
### ACP-15: an editor is offered the ways to sign in as authentication methods, and `authenticate` takes only those

**The methods.** `initialize` answers `authMethods` with one method for each sign-in way the
launcher passed to `acp_loop::serve`. `bravebot acp` passes every way of the closed list of
[CLI-18](cli.md#CLI-18) (`brave`, `bedrock`, `import`, `gateway`, `chatgpt`, `xai`, `google`), in
that order, and `bravebot-acp` passes none, so it advertises `authMethods: []`: it has no command
that runs `auth login`, and a method it could not run would send the editor to a terminal that
cannot start it. The list is `bravebot_agent::sign_in::Way`, which `bravebot auth` reads too, since
`bravebot-ui-bridge` may not depend on `bravebot-cli` ([layering.md](layering.md)).

Each method has an `id`, which is the word `bravebot auth login` takes for the way; a `name`; and a
`description`. The names and descriptions are messages of the catalog. None holds a value read
from a setting, the environment, a stored sign-in or a service, and `env` is never sent: nothing a
person's configuration holds reaches the editor through a method.

**With a terminal.** A client that sent `clientCapabilities.auth.terminal: true` is offered each
method with `type: "terminal"` and `args: ["--login", "<id>"]`. The client appends `args` to the
command it started the agent with, so for an agent started as `bravebot acp` it runs
`bravebot acp --login brave` in a terminal, which is [CLI-39](cli.md#CLI-39). The agent does not
start the terminal and does not read what is typed in it.

**Without one.** Any other client (the capability absent, false or not a boolean) is offered the
same methods without `type`, `args` or `env`, and the description ends with the sentence "Run
this in a terminal: bravebot auth login <id>", so a person can read what to type. Offering none
would leave the person with no hint that the agent needs a sign-in.

**`authenticate`.** A `methodId` that is none of the ids the agent advertised in this process is
refused with invalid parameters (-32602), whatever it is: another case (`BRAVE`), a way
`bravebot auth login` takes that this launcher did not offer, an empty string, a value that is not
a string, or none. The comparison is exact, against ids built from constants, and no id is built
from a setting, a provider block's id or a service's reply: `leo` and the ids of the blocks a
settings file names are refused like any other word. A refused request has no effect.

For an advertised id the agent answers whether `bravebot auth status` finds that way signed in
now, which is the standing [CLI-23](cli.md#CLI-23) reports: `bravebot_agent::accounts::signed_in`
lists the rows `Which::of` names for the way, and the answer is `{}` where there is at least one
row and every row is usable. Where not, including where there is no row, the error is -32000
(authentication required), and its message is the catalog's sentence naming the way and
`bravebot auth login <id>`, to be run in a terminal before authenticating again. The settings read are the file
`--settings` named or the person's own, and no project's. A listing that cannot be made, a
configuration that cannot be read and a check that times out are each "not signed in". For
`gateway` the rows are those of `auth status gateway` with no id, so every configured gateway has
to be usable, and for `bedrock` every AWS account. `import` keeps no sign-in of its own and
`auth status import` is refused ([CLI-23](cli.md#CLI-23)), so it is advertised and answers
success where at least one gateway row or Bedrock account is usable, since those are what an
import writes: a Brave key or a ChatGPT, xAI or Google account made some other way does not
count. Only the answer leaves the agent: no key, token, account or path crosses the protocol, and
the sign-in itself runs in the person's terminal.

`verified-by: bravebot_ui_bridge::acp::a_client_that_runs_terminals_is_offered_a_terminal_method_for_each_way`
`verified-by: bravebot_ui_bridge::acp::every_method_has_a_name_and_a_description_from_the_catalog`
`verified-by: bravebot_ui_bridge::acp::a_client_that_runs_no_terminal_is_offered_methods_that_name_the_command_to_type`
`verified-by: bravebot_ui_bridge::acp::a_launcher_that_runs_no_sign_in_offers_no_method`
`verified-by: bravebot_ui_bridge::acp::only_the_ways_the_launcher_passed_are_offered`
`verified-by: bravebot_ui_bridge::acp::authenticate_refuses_an_id_the_agent_did_not_advertise`
`verified-by: bravebot_ui_bridge::acp::authenticate_succeeds_only_for_a_way_that_is_signed_in`
`verified-by: bravebot_ui_bridge::acp::the_method_ids_are_the_closed_list_whatever_the_settings_name`
`verified-by: bravebot_cli::acp::acp_authenticate_reports_the_stored_sign_in_and_never_the_key`
`verified-by: bravebot_cli::acp::acp_methods_carry_nothing_the_environment_or_the_settings_hold`
`verified-by: bravebot_agent::accounts::signed_in_is_the_ending_auth_status_gives_for_a_way`
`verified-by: bravebot_agent::accounts::import_is_signed_in_by_a_usable_gateway_or_bedrock_account_and_nothing_else`
`verified-by: bravebot_ui_bridge::acp::the_binary_writes_only_protocol_messages_to_stdout`
`verified-by: bravebot_agent::sign_in::every_way_reads_back_from_its_own_word`
`verified-by: bravebot_agent::sign_in::the_login_arguments_are_the_flag_and_the_way`

<a id="ACP-16"></a>
### ACP-16: a client that advertised forms is put the planner's own question as one form

**When one is put.** `initialize` keeps whether `clientCapabilities.elicitation.form` is an object
(`{}` counts, `null`, `false` and a missing key do not). When a turn's `ask_user` reaches the
bridge as an `ask.request` and the client advertised forms, one `elicitation/create` with
`mode: "form"`, the `sessionId`, a `message` and a flat `requestedSchema` is sent for the call's
whole series. Only the planner's own `ask_user` is put this way: the driver sets `closesWhenIdle`
in the `ask.request` for it ([ASK-9](tools/ask-user.md#ASK-9)) and for no other question, and the
bridge puts a form only where it is `true`. A plan to approve, a spend limit and a rule to keep are
never a form, and keep the refusal [ACP-5](#ACP-5) gives. Where the client advertised no forms, the
question is declined with `answers: []` and the editor is sent nothing, as [ACP-5](#ACP-5) says.

**What the form says.** The prompts are those of the `ask.request`, so the form says what the
gate checked ([ASK-1](tools/ask-user.md#ASK-1)), and every string sent is cut as a reply is
([ACP-6](#ACP-6)). The `message` is the sentence of a lone question and the catalog's
`acp-form-message` for a series. The schema has one property for each question, named `q1`, `q2`
and so on by position. A question with options is a string with `oneOf`, a question that allows
several is an array whose `items` are `anyOf` the options, and a question with no options is a
plain string. Each option's `const` is the index of its row, written as a decimal string, and its
`title` is the label, with the detail in parentheses where there is one. The tag of a question is
its `title`, and its sentence is the `description` unless it is the message. No property is
required, since a question may be skipped ([ASK-6](tools/ask-user.md#ASK-6)).

**What is put.** A series is put whole: the form holds the questions the call leaves outstanding
after what the session answered earlier ([ASK-8](tools/ask-user.md#ASK-8)), never a part of them,
and a series answered wholly from memory is put to nobody. An answer from a form is remembered as
a window's is and a form that gave no answer is not, so the same question is put again.

**The answer.** Only a reply whose `result.action` is exactly `accept` and that holds no `error`
carries answers. A `decline`, a `cancel`, a JSON-RPC `error` from a client that cannot answer (also
one that holds a `result` beside it), an `action` that is missing or any other word, and a reply of
any other shape give no answer, which is what a session where nobody can be asked gives
([ask-user.md](tools/ask-user.md)). A reply is a line [ACP-25](#ACP-25) reads as an answer: any
other line leaves the form waiting. An accepted form is read for each question in order. A choice
is read only when its value is one of the indexes this side listed, so a label, another way of
writing a number (`01`, `+1`, ` 1`) and an index that was not offered answer nothing, and the
bridge never compares a person's words with a planner's. Every pick of a multiple choice is kept,
in the order the editor gave, and a list given for a single choice (or a string for a multiple one)
answers nothing. Words typed for a question with no options are carried as typed, and an empty or
absent value is no answer. The answers travel to the bridge as the `chosen` and `typed` shapes a
window sends in `ask.reply`, where the driver checks and records them as it does a window's
([ASK-5](tools/ask-user.md#ASK-5)); nothing here branches on a word a person typed.

**Open question.** The field names and nesting of the `elicitation/create` request (`mode`,
`sessionId`, `message`, `requestedSchema`) and of its reply (`result.action`, `result.content`) are
not confirmed against the published Agent Client Protocol schema. A mismatch shows as an editor
that declines or fails every form.

`verified-by: bravebot_ui_bridge::acp::a_client_that_advertised_forms_is_put_the_planners_question_as_one`
`verified-by: bravebot_ui_bridge::acp::a_client_that_did_not_advertise_forms_is_put_none`
`verified-by: bravebot_ui_bridge::acp::a_planners_question_is_declined_where_the_editor_took_no_forms`
`verified-by: bravebot_ui_bridge::acp::only_the_question_the_driver_marked_as_the_planners_is_a_form`
`verified-by: bravebot_ui_bridge::acp::the_wire_marks_only_the_planners_question`
`verified-by: bravebot_ui_bridge::acp::a_form_that_is_dismissed_or_fails_is_no_answer`
`verified-by: bravebot_ui_bridge::acp::a_series_is_one_form_and_each_answer_goes_to_its_own_question`
`verified-by: bravebot_ui_bridge::acp::a_form_holds_only_the_questions_still_open`
`verified-by: bravebot_ui_bridge::acp::an_answer_from_a_form_is_remembered_and_the_question_is_not_put_again`
`verified-by: bravebot_ui_bridge::acp::a_form_that_gave_no_answer_is_put_again`
`verified-by: bravebot_ui_bridge::acp_form::what_the_editor_is_sent_is_cut_as_a_reply_is`
`verified-by: bravebot_ui_bridge::acp_form::a_lone_question_is_the_message_and_a_series_has_the_catalogs_words`
`verified-by: bravebot_ui_bridge::acp_form::a_question_that_allows_several_keeps_every_pick`
`verified-by: bravebot_ui_bridge::acp_form::a_row_is_picked_only_by_the_value_this_side_listed`
`verified-by: bravebot_ui_bridge::acp_form::words_are_carried_as_typed_and_nothing_is_a_decline`
`verified-by: bravebot_ui_bridge::acp_form::a_request_with_no_question_is_no_form`
`verified-by: bravebot_ui_bridge::acp_form::a_row_with_no_index_makes_the_series_no_form`
`verified-by: bravebot_ui_bridge::acp::a_turn_that_ends_forgets_its_pending_form_and_only_its_own`
`verified-by: bravebot_ui_bridge::acp::stopping_a_prompt_drops_the_form_it_waits_on`
`verified-by: bravebot_ui_bridge::acp::the_end_of_the_input_gives_a_waiting_form_no_answer`

<a id="ACP-17"></a>
### ACP-17: a client that advertises `session.compaction` or `session.notices` is told a compaction and the program's notices as such

`initialize`'s `clientCapabilities.session` is read once, the way `additionalDirectories` is a
capability this agent advertises for the same request: `compaction` present as an object means the
client advertises `session.compaction`, and `notices` present as an object means it advertises
`session.notices`. Absent, `null`, or any other shape means neither, on the footing a client that
named neither capability already has from [ACP-8](#ACP-8) and [ACP-13](#ACP-13).

**A compaction.** Where `/compact` adopts a summary and the client advertised `session.compaction`,
the editor is sent one `compaction_update` naming a compaction id this agent mints and unique within
the session, with `status` `completed`, and the summary itself in one `compaction_summary_chunk`
naming the same id, cut as a reply is ([ACP-6](#ACP-6)). Finding nothing to shorten, being stopped,
and failing are none of them a compaction with a summary to show as one, and are told exactly as
[ACP-13](#ACP-13) has them, whatever the client advertised.

**A notice.** Where the client advertised `session.notices`, the sentence [ACP-8](#ACP-8) narrates
for a summary the account could not make and for a move to the fallback model after the account
failed is sent as one `notice` each, with `severity` and `title` the sentence, and no
`description`. `severity` is chosen from which of the two this is and never from the sentence:
`warning` for a summary that could not be made, `info` for a move to the fallback model. A client
that advertised neither capability is told both in the lines of text [ACP-8](#ACP-8) and
[ACP-13](#ACP-13) describe.

**Why.** A `notice` is read by the person and is no part of the session's history, so a sentence an
editor would otherwise store and show as the agent's own words is read for what it is instead: news
about the program, and not something the agent said. A `compaction_update` and the summary it
carries let a client that understands compaction show one happening, rather than reading it out of
a line in the agent's reply.

`verified-by: bravebot_ui_bridge::acp::initialize_reads_the_two_capabilities_and_nothing_else_turns_them_on`
`verified-by: bravebot_ui_bridge::acp::a_tagged_narration_is_a_notice_where_advertised_and_text_otherwise`
`verified-by: bravebot_ui_bridge::acp::a_compaction_a_client_advertised_is_one_update_and_text_otherwise`
`verified-by: bravebot_ui_bridge::acp::a_client_advertising_compaction_is_told_the_summary_as_a_compaction_update`
`verified-by: bravebot_ui_bridge::acp::a_client_advertising_notices_is_told_a_summary_failure_as_notices`
`verified-by: bravebot_ui_bridge::notice_tests::a_move_to_the_fallback_after_the_account_failed_reaches_the_window_as_its_own_sentence`
`verified-by: bravebot_ui_bridge::notice_tests::a_summary_that_could_not_be_made_is_tagged_summary_failed_for_the_account_and_untagged_otherwise`

<a id="ACP-18"></a>
### ACP-18: a usage update follows each round against the conversation budget, with no cost invented for a session that spent none, and none sent where no window is known or chosen

After the planner's own request of each round answers, the session is sent a `usage_update`: the
tokens its conversation now holds in context and, as `size`, the conversation budget
[BACKEND-7](backends.md#BACKEND-7) holds for the model that answered. Where that budget is a guess
nobody set by hand and no model advertised (`Config::budget_is_guessed`), no update is sent at
all, because a guess is not a window to measure usage against and a `size` sent against one would
read as if it were. Where the session has spent a credential of its own
([TURN-8](turns.md#TURN-8)), the cumulative count is sent too, as a cost whose amount is that
count and whose currency is `credits`; a session that has spent none carries no `cost` field at
all. Every figure is a count the driver already keeps for the model in force and the session's own
spend, and none of them is read from a reply.

**Why.** A figure invented for a session that spent nothing would read as money or credentials
spent that never were, and the protocol's own cost field is optional for exactly that reason. A
guessed budget is not a window either, and sending one as `size` would read as a figure nobody
chose for the model in force.

`verified-by: bravebot_ui_bridge::usage_tests::a_round_sends_a_usage_update_with_the_tokens_in_context_and_the_window`
`verified-by: bravebot_ui_bridge::usage_tests::a_reporter_given_no_window_sends_no_usage_update`
`verified-by: bravebot_ui_bridge::usage_tests::a_usage_update_carries_no_cost_until_the_session_spends_one`
`verified-by: bravebot_ui_bridge::usage_tests::a_usage_updates_cost_is_the_sessions_cumulative_credits_once_it_has_spent_one`
`verified-by: bravebot_ui_bridge::acp::a_usage_event_is_sent_as_a_usage_update_with_no_invented_cost`
`verified-by: bravebot_ui_bridge::acp::a_usage_events_cost_crosses_as_the_bridge_sent_it`
`verified-by: bravebot_ui_bridge::acp::a_turn_sends_a_usage_update_and_the_sessions_title`
`verified-by: bravebot_ui_bridge::acp::a_turn_whose_model_states_no_window_sends_no_usage_update`

<a id="ACP-19"></a>
### ACP-19: a session info update follows the title the first time it is set, and again on a rename

The session is sent a `session_info_update` naming its title the first time it is derived from
the person's own first prompt, as [SESSION-4](sessions.md#SESSION-4) describes, and again whenever
it is renamed. The title crosses as the record's own words, with its control characters pictured
as any text sent over ACP is ([ACP-6](#ACP-6)). A session whose title does not change between two
turns is told nothing a second time.

`verified-by: bravebot_ui_bridge::acp::a_title_is_sent_on_first_set_and_again_on_rename`
`verified-by: bravebot_ui_bridge::acp::a_titles_control_characters_are_pictured`
`verified-by: bravebot_ui_bridge::bridge::the_title_is_announced_once_set_and_again_on_rename`
`verified-by: bravebot_ui_bridge::acp::a_turn_sends_a_usage_update_and_the_sessions_title`

<a id="ACP-20"></a>
### ACP-20: a started call names its kind and, where it has one, its path

The `tool_call` a call's start sends carries a `kind` chosen from a closed table of the tool's own
name: `read_file`, `list_files`, `read_git`, `repo_map`, `lsp`, `read_output`, `vet_content`,
`job_output` and `recall` are `read`, `write_file`, `edit_file`, `apply_checkout`, `download_url`
and `image_generate` are `edit`, `search`, `search_skills` and `web_search` are `search`, `run`,
`spawn_agent` and `propose_plan` are `execute`, `spawn_processor` and `advisor` are `think`,
`fetch_url` is `fetch`, and every other name, including a server's own tool, is `other`. The table
sits beside the one the permission request's own kind comes from ([ACP-3](#ACP-3)), and gives the
same kind to the same action: a write is `edit` there too, `run` is `execute`, `fetch_url` is
`fetch`.

The same update carries `locations`, one `{ path }`, where the tool's own routing field names a
path or a directory, the same field that decides whether a screen spells the call's target as a
file's name ([PROMPT-1](prompting.md#PROMPT-1)). The path is `shownFile`, the target with the
`ref:N(label):` slot a reference was drawn under and a leading `./` taken off, joined onto the
session's directory as a landed write's diff path is ([ACP-12](#ACP-12)), so the editor is offered
an absolute path and not the slot, and then pictured, so a control character the target carried
does not reach the editor raw ([ACP-6](#ACP-6)). A call whose routing field is not a path, such as
`run` or `fetch_url`, and a call whose target is empty, sends no `locations`.

Both are decided from the tool's own name and routing field, which dispatch matched and a person
could approve, and never from anything the call returned.

`verified-by: bravebot_ui_bridge::acp::a_tool_calls_kind_comes_from_the_closed_table`
`verified-by: bravebot_ui_bridge::acp::a_call_whose_tool_names_a_file_sends_the_editor_a_location_with_the_path_pictured`
`verified-by: bravebot_ui_bridge::acp::an_activity_naming_a_file_sends_a_location_through_wires_own_json`
`verified-by: bravebot_ui_bridge::acp::a_call_with_a_reference_slot_in_its_shown_target_opens_the_file_the_slot_names`
`verified-by: bravebot_ui_bridge::acp::a_call_whose_tool_names_no_file_sends_no_locations`
`verified-by: bravebot_ui_bridge::acp::a_call_with_namesafile_true_and_an_empty_target_sends_no_locations`
`verified-by: bravebot_ui_bridge::wire::a_call_naming_a_file_sends_its_tool_and_names_a_file_under_those_names`

<a id="ACP-21"></a>
### ACP-21: a request waiting to be sent again sends the editor its attempt and the times of the next try and of giving up, and the status is cleared when the wait or the prompt ends

When a `phase` event carries a wait to send a request again, the session is sent a
`session_info_update` whose `_meta` holds `bravebot/retry`: the `attempt` that follows the wait, `nextRetryAt`
and `givesUpAt`. Both are UTC times (`2026-10-28T09:30:00Z`) found by adding the milliseconds the
bridge sent to the bridge's own clock and rounding up to the second. `givesUpAt` is `null` where a count
and not a window decides how long the request goes on. A wait whose figures differ from the last
one sent is sent again, though the phase has not changed. A `phase` event names the delegate it
belongs to, or null for the turn's own, and each run's wait is kept apart, so the end of one run's
wait, by its next phase or by its delegate finishing, does not clear another's: the status shown is
that of a run that still waits. Nothing the service wrote is sent, and the update has no error
object.

The status is cleared by an update whose `bravebot/retry` is `null`, sent once, when no run waits
any longer, and before the prompt is answered whether the turn ended well, ended in an error
or was stopped, so a turn that fails while it waits does not leave the status showing. A session
that was not told a wait is sent no such update.

The figures are counts and timers the driver kept ([BACKEND-54](backends.md#BACKEND-54)) and are
read as numbers, so none is cut ([ACP-6](#ACP-6)) and nothing is decided from a reply.

`verified-by: bravebot_ui_bridge::acp::a_retry_status_is_the_attempt_and_the_two_times_worked_out_from_the_clock`
`verified-by: bravebot_ui_bridge::acp::each_retry_is_sent_and_the_next_phase_clears_the_status_once`
`verified-by: bravebot_ui_bridge::acp::a_turn_that_never_waited_sends_no_retry_update`
`verified-by: bravebot_ui_bridge::acp::a_turn_that_ends_while_waiting_clears_the_status_before_the_prompt_answers`
`verified-by: bravebot_ui_bridge::acp::one_runs_wait_ending_does_not_clear_another_runs_status`

<a id="ACP-22"></a>
### ACP-22: a client that advertises `session.agents` is told the session's agents and where each stands, and nothing they printed

`initialize`'s `clientCapabilities.session.agents` is read once, as `compaction` and `notices` are
([ACP-17](#ACP-17)): present as an object means the client advertises `session.agents`, and absent,
`null` or any other shape means it does not. A client that did not advertise it is sent no
`agents_update`.

Where it did, each `agents` event the bridge sends ([VIEW-35](terminal-transcript.md#VIEW-35)) is
sent as one `agents_update` on the session that started the agents. It carries the whole list, as
the event does, and the counts `started` and `working`. Each entry holds `position`, its index in
the list, `id`, `kind`, `task`, `state` (`working`, `finished` or `failed`) and `note`. The `id` is
the driver's spelling of the delegate's number and can recur, since a number used again after its
first agent ended is a second agent, so an editor tells two entries apart by `position`. Neither is
an address: this agent has no method that takes either, a delegate is not a session an editor can
prompt, stop, answer for or send to, and nothing an editor sends is matched against an `id` or a
`position`. An agent a turn or plan run cut off is sent as `failed` before the turn ends, as the
event has it.

`id`, `kind`, `task`, `state` and `note` are cut as a reply is ([ACP-6](#ACP-6)). The update is built
from those five fields of each entry and the two counts, so a key the event carried beyond them is
not sent. The event carries no line a delegate printed, no thought, no tool call and nothing it
reported back ([VIEW-35](terminal-transcript.md#VIEW-35)), and nothing here reads the task or the
note to decide anything. What a delegate says between its tool calls is not sent as a message to
any client, as it is drawn nowhere ([WATCH-6](watching.md#WATCH-6)).

**Not built:** a child session for an agent, so an editor cannot open, prompt, cancel or answer for
one, and an update for each start or finish on its own. The list is sent whole, as the event is.

**Why.** A person watching an editor has no other way to know that work is going on beside the
turn. The window and the terminal draw the same list from the same event, so the editor is told what
they are and no second rule decides when an agent starts, ends or is counted. Sending nothing a
delegate printed keeps content that may have met untrusted bytes out of an editor's message, and an
id that is not an address keeps a delegate out of the set of things a person addresses
([ADDRESS-1](addressing-a-definition.md#ADDRESS-1)).

`verified-by: bravebot_ui_bridge::acp::initialize_reads_the_agents_capability_only_as_an_object`
`verified-by: bravebot_ui_bridge::acp::an_advertising_client_is_sent_the_agents_with_a_position_and_nothing_a_delegate_said`
`verified-by: bravebot_ui_bridge::acp::a_client_that_did_not_advertise_agents_is_sent_nothing_for_them`
`verified-by: bravebot_ui_bridge::acp::an_agents_event_with_no_list_is_not_sent`
`verified-by: bravebot_ui_bridge::reporting::what_a_delegate_says_between_its_calls_is_not_a_message`

<a id="ACP-23"></a>
### ACP-23: a call a delegate made names the kind it holds and the call that started it

A call made by a delegate is sent to the editor with a `_meta` object on its `tool_call` and on its
`tool_call_update`, the extension field the protocol gives every update. `_meta` holds `subagentType`,
the capability kind the delegate holds, and `parentToolCallId`, the editor id of the `spawn_agent`
call that started it. Each is left out where it cannot be established, and `_meta` is left out where
both are. The turn's own calls send none.

The kind is one of `reader`, `checker` and `worker`, taken from the closed set the delegate's
definition resolved to and never from the definition's own name, which is sent nowhere. Any other
value sends no `subagentType`. The parent is resolved from the id dispatch gave the spawning call to
the editor id of a `spawn_agent` call whose start was sent this turn. The id is kept after the
call's finish, because the call finishes before its delegates start. An unknown or absent parent,
such as the one of a delegate a board task started, or one that is not a `spawn_agent` call, sends
no `parentToolCallId`. The resolution is made when the delegate's call starts, and its finish sends what its start sent and
reads nothing of its own.

Both come from the driver's record of the delegate when it started, which holds the spawning call
and the kind it was given, and never from a call's arguments, results or output. Overlapping
delegates each name their own parent, and a nested delegate names the call of the delegate that
started it.

`verified-by: bravebot_agent::tools::tests::delegate_offers::every_delegate_a_call_starts_is_reported_with_that_call_and_its_capability_kind`
`verified-by: bravebot_agent::tools::tests::delegate_offers::a_delegate_a_board_task_starts_is_reported_with_no_spawning_call`
`verified-by: bravebot_agent::delegate_parent_call::a_delegate_is_reported_with_the_id_of_the_spawn_call_that_started_it_at_each_depth`
`verified-by: bravebot_ui_bridge::acp::a_delegates_call_names_its_kind_and_the_call_that_started_it`
`verified-by: bravebot_ui_bridge::acp::overlapping_delegates_name_their_own_parents`
`verified-by: bravebot_ui_bridge::acp::a_call_sends_only_the_metadata_it_can_prove`
`verified-by: bravebot_ui_bridge::acp::a_finish_sends_the_metadata_its_start_was_sent_with_and_none_it_names_itself`
`verified-by: bravebot_ui_bridge::reporting::a_delegates_call_crosses_with_its_kind_and_spawning_call_and_the_turns_does_not`

<a id="ACP-24"></a>
### ACP-24: `$/cancel_request` for a waiting prompt stops it as `session/cancel` does

ACP version 1 defines `$/cancel_request`, a notification naming in `requestId` a request whose
answer is no longer wanted. Where the editor's `requestId` is the id of a `session/prompt` that is
waiting, that prompt's session is stopped as [`session/cancel`](#ACP-4) stops it: the turn or the
`/compact` is cancelled and asks the model nothing more, a question still waiting is refused with no
effect, and the prompt ends with the stop reason `cancelled`. At the trust question the answer is no
and no turn starts. The session takes its next prompt as usual.

Ids are compared as JSON values, so the number `3` and the string `"3"` are two ids. Only the ids of
waiting prompts are compared, a prompt waiting as a retry under an idempotency key among them. An
`auth/status` is answered later too, and a cancel naming it does nothing. Every other request of the
editor's is answered before the next line is read, and the ids of the questions the agent puts are a
separate set. A notification that names no
waiting prompt, or has no `requestId`, does nothing and is answered with nothing. Where two sessions
wait on prompts of the same id, both are stopped.

The agent sends no `$/cancel_request` for its own questions, and ignores an answer to a question of a
stopped prompt. It advertises nothing for the notification, which the protocol has no capability for.
A request the editor gives up on without sending this notification or `session/cancel` is not
detected, and no timeout stands in for either.

**Why.** An editor that gives up on a prompt reads no more of its turn, and a turn left running
spends tokens and runs tools. The stop follows from the id in the editor's own message, so nothing a
model or a tool wrote is read to decide it ([labels.md](labels.md)). The protocol also permits
an error in answer to a cancelled request. `cancelled` is what an editor already reads for a stopped
prompt.

`verified-by: bravebot_ui_bridge::acp::cancelling_the_prompt_request_refuses_a_waiting_write_and_asks_the_model_no_more`
`verified-by: bravebot_ui_bridge::acp::cancelling_the_prompt_request_stops_a_model_request_that_is_still_out`
`verified-by: bravebot_ui_bridge::acp::cancelling_the_prompt_request_at_the_trust_question_answers_it_no`
`verified-by: bravebot_ui_bridge::acp::a_cancel_request_that_names_no_waiting_prompt_does_nothing`
`verified-by: bravebot_ui_bridge::acp::cancelling_one_prompt_request_leaves_another_sessions_prompt_running`
`verified-by: bravebot_ui_bridge::acp::a_cancel_request_stops_every_prompt_waiting_under_its_id`
`verified-by: bravebot_ui_bridge::acp::a_cancel_request_matches_a_string_id_and_one_with_no_id_does_not_match_null`
`verified-by: bravebot_ui_bridge::acp::cancelling_a_compact_prompt_request_stops_the_summary`

<a id="ACP-25"></a>
### ACP-25: a line reaches a handler only as a well-formed message of ACP version 1

What a line from the editor is, and which handler it may reach, is decided from its structure and
from the two tables below, before any handler sees it. This check compares two values with fixed
text, `jsonrpc` and `method`, and of every other member it reads only whether it is there and its
JSON type. No text in a line adds a method or a route to the tables.

A line with a `method` member, of any type, is a request where it has an `id` member (a null one
included) and a notification where it has none. A line with no `method` and any of `id`, `result`
and `error` is an answer or nothing. Every message says `"jsonrpc": "2.0"`, and an id is a string,
an integer or null.

- **A request** or a notification has a string `method`, no `result` and no `error`, and `params`
  that are an object, absent or null. Absent and null `params` are read as `{}`.
- **An answer** has an id and a `result` or an `error`, and no `method`. One with both an `error`
  and a `result` is an answer, which refuses ([ACP-3](#ACP-3)) or gives a form no answer
  ([ACP-16](#ACP-16)).

The methods an editor may send, with the members of `params` each one takes. A member marked
optional may be left out. A null there passes this check and is left to the method's handler. A
member the table does not name is not checked, so `_meta` and other additions pass.

| Method | Class | Required | Optional |
|---|---|---|---|
| `initialize` | request | `protocolVersion` integer | `clientCapabilities` object |
| `authenticate` | request | `methodId` string | |
| `auth/status` | request | | |
| `session/new` | request | `cwd` string | `mcpServers` list, `additionalDirectories` list |
| `session/fork` | request | `sessionId`, `cwd` strings | `mcpServers` list, `additionalDirectories` list |
| `session/set_mode` | request | `sessionId`, `modeId` strings | |
| `session/set_config_option` | request | `sessionId`, `configId`, `value` strings | |
| `session/prompt` | request | `sessionId` string, `prompt` list | |
| `session/cancel` | notification | `sessionId` string | |
| `$/cancel_request` | notification | `requestId` id | |

A method the agent sends, such as `session/update` or `session/request_permission`, is in neither
table, so it is unknown from an editor.

**What is answered.** A line that is not JSON gets the error -32700. A request, or a line that is
neither a message with a `method` nor an answer (a batch, a value that is not an object, an object
with none of `method`, `id`, `result` and `error`), gets one error: -32600 for a bad envelope,
-32601 for a method the request table does not have (a notification's method sent with an id
included), and -32602 for `params` that are a list or a parameter that is missing or of another
type. The error is under the line's `id` where that is an id, and under null where it is not.

A notification or an answer that fails these checks has no effect and no reply. A question it
names is still waiting, and `session/cancel`, `$/cancel_request` and the end of the input refuse it
as they refuse any other ([ACP-4](#ACP-4)).

**Why.** An editor's answer can approve a write, so what counts as one is a shape checked in one
place and not whatever a handler can read out of a line. A bad answer gets no reply because an
error under its id would be read as the answer to the editor's own request of that number. It
leaves its question waiting because it says nothing about what the person decided.

`verified-by: bravebot_ui_bridge::acp_envelope::a_line_that_is_no_object_or_names_nothing_is_an_invalid_request`
`verified-by: bravebot_ui_bridge::acp_envelope::a_request_with_a_bad_envelope_is_refused_under_its_own_id_where_that_id_is_one`
`verified-by: bravebot_ui_bridge::acp_envelope::a_string_an_integer_and_null_are_ids`
`verified-by: bravebot_ui_bridge::acp_envelope::a_notification_with_a_bad_envelope_is_ignored`
`verified-by: bravebot_ui_bridge::acp_envelope::a_method_of_the_wrong_class_is_unknown`
`verified-by: bravebot_ui_bridge::acp_envelope::each_method_takes_the_params_its_row_names`
`verified-by: bravebot_ui_bridge::acp_envelope::absent_and_null_params_are_an_empty_object`
`verified-by: bravebot_ui_bridge::acp_envelope::the_listed_notifications_are_read`
`verified-by: bravebot_ui_bridge::acp_envelope::only_a_versioned_line_with_an_id_and_an_outcome_is_an_answer`
`verified-by: bravebot_ui_bridge::acp::a_bad_envelope_is_answered_only_where_the_line_is_a_request`
`verified-by: bravebot_ui_bridge::acp::a_prompt_with_a_bad_envelope_starts_no_turn`
`verified-by: bravebot_ui_bridge::acp::a_line_that_is_not_an_answer_leaves_the_question_waiting`
`verified-by: bravebot_ui_bridge::acp::a_question_left_waiting_by_a_bad_answer_is_refused_by_a_cancel`
`verified-by: bravebot_ui_bridge::acp::a_question_left_waiting_by_a_bad_answer_is_refused_by_the_end_of_the_input`
`verified-by: bravebot_ui_bridge::acp::a_cancel_with_a_bad_envelope_stops_nothing_and_is_not_answered`
`verified-by: bravebot_ui_bridge::acp::a_form_waits_past_a_line_that_is_not_an_answer`
`verified-by: bravebot_ui_bridge::acp::the_binary_writes_only_protocol_messages_to_stdout`

<a id="ACP-26"></a>
### ACP-26: a `session/prompt` sent again under its idempotency key starts no second turn

A version 1 `session/prompt` may carry an idempotency key in `params._meta["bravebot/idempotencyKey"]`,
so that a client which saw no answer can send the prompt again. The key is read from that member
and nowhere else. In particular a top-level `idempotencyKey`, which protocol version 2 defines and
this version 1 server does not negotiate, is ignored, and so is anything the prompt's blocks spell.
`initialize` says keys are read with `agentCapabilities._meta["bravebot/promptIdempotency"]`, set
to `true`.

**The key.** A key is 1 to 64 ASCII letters, digits, `-` or `_`, the rule a desktop or web client's
[send id](session-view.md) follows. A member that holds anything else,
null included, is refused with invalid parameters before anything is done, and is not read as no key.

**The record.** A session keeps, for each keyed prompt it takes on, the SHA-256 of its `prompt`
serialised with its members in sorted order, the `messageId` it was given, and how it ended. It is
recorded when the prompt is taken on, before a question is put, a command is run or a turn is sent.
A prompt refused before that, because its key or its blocks were refused, its session is unknown or
another prompt is running, is recorded under no key. One session's keys say nothing to another. The
record lasts as long as the session in this process and no longer.

**A prompt sent again.** A `session/prompt` whose key the session has recorded, with an equal
`prompt`, puts no question, runs no command, sends no turn, adds nothing to the conversation and
sends no update again.

- While the first one runs, its request waits, and is answered with the same outcome when that one
  ends. A `$/cancel_request` naming a waiting retry stops the prompt as one naming the first does
  ([ACP-24](#ACP-24)).
- After it has ended, it is answered at once with the same outcome, also while another prompt runs.

The outcome is the result or the error, `data` included. A prompt the editor stopped ended
`cancelled` ([ACP-4](#ACP-4)) and stays so: sending it again starts nothing, and asking for the work
again takes a new key. A failed turn is the same, and is replayed as it failed
([ACP-8](#ACP-8)). A result, the first and each replay, holds the prompt's `messageId` in
`_meta["bravebot/messageId"]`. The result of a prompt sent without a key
holds no `_meta`.

**Another prompt under a used key** is refused with invalid parameters, in words that quote neither
prompt, and the record and any running turn are left as they were. Only `prompt` is compared, so a
retry whose `_meta` or other members differ is the same prompt.

**The limit.** A session records at most 4096 keys, as many as it records
[send ids](session-view.md). The next new key is
refused with invalid parameters and starts nothing, and a prompt under a key already recorded is
still answered from its record. No record is dropped to make room, since a dropped key could be sent again and run twice.

**Why a key outlasts a cancel and a failure.** A turn that was stopped or that failed may already
have written a file or run a command. A retry is sent by a client that does not know what happened,
so it is answered with what happened, and doing the work again takes a person's decision.

**Why reading the key is not a branch on untrusted content.** The key is the editor's own metadata
about its request, and the digest is compared only with a digest of the same editor's earlier
prompt. Neither is read from anything a model wrote, a tool returned or a file held, and neither
reaches the model.

`verified-by: bravebot_ui_bridge::acp::the_agent_advertises_prompt_keys_on_version_one`
`verified-by: bravebot_ui_bridge::acp::a_keyed_prompt_sent_again_is_answered_as_before_and_runs_no_turn`
`verified-by: bravebot_ui_bridge::acp::a_retry_while_the_turn_runs_waits_for_it_and_gets_its_outcome`
`verified-by: bravebot_ui_bridge::acp::a_cancelled_keyed_prompt_stays_cancelled_when_sent_again`
`verified-by: bravebot_ui_bridge::acp::a_cancel_request_for_a_prompt_or_its_retry_is_recorded_as_cancelled`
`verified-by: bravebot_ui_bridge::acp::a_retry_at_the_trust_question_asks_nothing_more`
`verified-by: bravebot_ui_bridge::acp::a_keyed_prompt_stopped_at_the_trust_question_stays_cancelled`
`verified-by: bravebot_ui_bridge::acp::a_failed_keyed_turn_is_replayed_as_it_failed`
`verified-by: bravebot_ui_bridge::acp::a_keyed_prompt_the_send_refuses_keeps_its_refusal`
`verified-by: bravebot_ui_bridge::acp::a_keyed_command_sent_again_does_not_run_again`
`verified-by: bravebot_ui_bridge::acp::only_the_meta_member_is_a_key`
`verified-by: bravebot_ui_bridge::acp::a_key_that_is_not_one_is_refused_before_anything_is_done`
`verified-by: bravebot_ui_bridge::acp::a_key_is_spent_only_by_a_prompt_its_session_took`
`verified-by: bravebot_ui_bridge::acp_keys::a_new_key_past_the_limit_is_refused_and_no_record_is_dropped`
`verified-by: bravebot_ui_bridge::acp_keys::a_prompt_with_its_members_in_another_order_is_the_same_prompt`

<a id="ACP-27"></a>
### ACP-27: an editor is told whether signing in is needed, in fixed words, and again when that changes

`initialize` advertises `agentCapabilities.auth.status`, set to `{}`, whether or not the launcher
offers a way to sign in. It is the stable `auth/status` and `auth/status_update` of ACP version 1,
so the protocol version stays 1 and nothing is negotiated.

**The answer.** `auth/status` is a request with no parameters. It writes nothing, opens no session
and is never answered with the authentication error. The result, and the `params` of an
`auth/status_update`, are one complete snapshot:
`{"state": ..., "accounts": [{"label": ..., "active": ...}]}`. Neither names a session.

**`state`** is about the default model under the person's own settings, or the file `--settings`
names, and no project's. What serves that model is decided as a session's start decides it
([backends.md](backends.md)).

| What serves the default model | `state` |
|---|---|
| a way that is signed in: a key, an account, an AWS session or API key, a Google token | `authenticated` |
| a way that is not signed in, or has lapsed | `unauthenticated` |
| a gateway that lists no key, or an endpoint that is not Brave's | `not_required` |
| a model of Brave's with no premium key | `not_required` |
| a model whose service is not configured, or Bedrock with no model named | `unauthenticated` |
| a way that cannot be read or did not answer, a refused model, or a configuration that cannot be read | `unknown` |

The fourth row is not `unauthenticated`: a turn an editor sends in that state goes to the free
endpoint.

**`accounts`** holds one entry for each way that is signed in, however many AWS accounts or gateway
keys it has. `label` is the name the way's authentication method has ([ACP-15](#ACP-15)), from the
catalog. `active` is true on the way serving the default model. Importing is not a way of its own,
and a gateway that needs no key is not listed.

**What is not in it.** Both messages are built from those four states, the catalog's names and a
boolean. No key, token, expiry, account or profile name, gateway id, address, model name, error
text or anything a program printed is held where they are built, so no planner text, file content
or service response can reach them.

**When it is read.** One thread for the connection reads the standings, so a slow check holds up no
other request. Nothing is read and no CLI is started until the editor first sends `auth/status`. From then, every
10 seconds it reads what is held in files and the environment. Every 60 seconds, on each `auth/status` and after
an `authenticate`, it also asks the AWS and Google Cloud CLIs, each AWS profile for up to 5
seconds and afresh, not from an export kept earlier. Between those, such a way stands as its CLI
last said. A `gcloud` that has not answered is not started again beside itself.

**When an update is sent.** `auth/status_update` is sent once when a snapshot differs from the last
one the editor was answered or sent. Several changes between two
readings are one update, and requests and wakes waiting together are served by one reading. Nothing
is sent for an unchanged snapshot.

**The end.** When the input ends, a waiting `auth/status` is given up to a second, then answered
`unknown` with no accounts, and no update follows.

**Which programs run.** `bravebot-acp` leaves the directory it was started in, and the checkout
holding it, out of program lookup before it reads a line
([sandboxing.md](sandboxing.md)), as `bravebot acp` does, so the `aws` asked is not one a
checkout holds.

`verified-by: bravebot_ui_bridge::acp::the_agent_advertises_the_authentication_status`
`verified-by: bravebot_ui_bridge::acp::auth_status_reads_and_writes_nothing`
`verified-by: bravebot_ui_bridge::acp::a_sign_in_made_outside_the_connection_is_told_once`
`verified-by: bravebot_ui_bridge::acp::a_change_is_told_to_the_connection_and_not_to_each_session`
`verified-by: bravebot_ui_bridge::acp::a_gateway_is_listed_by_a_fixed_label_and_nothing_it_holds`
`verified-by: bravebot_ui_bridge::acp::a_session_in_a_project_does_not_change_the_status`
`verified-by: bravebot_ui_bridge::acp::an_aws_that_does_not_answer_holds_up_nothing`
`verified-by: bravebot_ui_bridge::acp::an_editor_that_goes_is_answered_and_told_nothing_more`
`verified-by: bravebot_ui_bridge::acp::the_binary_starts_no_cli_from_the_checkout_it_runs_in`
`verified-by: bravebot_ui_bridge::acp::a_hung_cli_is_not_started_again`
`verified-by: bravebot_ui_bridge::acp::a_vertex_default_with_no_state_directory_stands_as_the_cli_does`
`verified-by: bravebot_ui_bridge::acp::an_editor_that_never_asks_is_told_nothing`
`verified-by: bravebot_ui_bridge::acp::authenticate_starts_no_reading_for_an_editor_that_never_asked`
`verified-by: bravebot_ui_bridge::acp_status::each_standing_is_one_fixed_class`
`verified-by: bravebot_ui_bridge::acp_status::the_state_is_that_of_the_way_serving_the_default_model`
`verified-by: bravebot_ui_bridge::acp_status::accounts_are_the_signed_in_ways_once_each_under_fixed_labels`
`verified-by: bravebot_ui_bridge::acp_status::the_account_serving_the_default_model_is_the_one_marked_active`
`verified-by: bravebot_ui_bridge::acp_status::a_way_not_asked_about_stands_as_the_cli_last_said`
`verified-by: bravebot_ui_bridge::acp_status::a_tick_asks_no_cli_until_the_longer_period_has_passed`
`verified-by: bravebot_ui_bridge::acp_status::wakes_waiting_together_are_served_by_one_reading`
`verified-by: bravebot_ui_bridge::acp_status::a_lapsed_or_unreadable_way_is_not_listed`
`verified-by: bravebot_cli::acp::acp_tells_an_idle_editor_of_a_key_stored_from_outside`
`verified-by: bravebot_cli::acp::acp_reports_an_aws_session_and_says_when_authenticate_finds_it_lapsed`

<a id="ACP-28"></a>
### ACP-28: `session/fork` makes a second session holding the whole conversation of an open one

The agent advertises `agentCapabilities.sessionCapabilities.fork` as an empty object.
`session/fork` takes the `sessionId` of a session this connection holds and the `cwd` the new one
works in, and may list `additionalDirectories` and `mcpServers`. It answers what `session/new`
answers, with a new `sessionId`, and sends no `session/update` for anything said before the fork.

**What the fork holds.** The conversation as the source holds it at that moment, not cut: every
message with its labels, what compaction took out, and words copied from another program, which
stay where they were ([sessions.md](sessions.md)). It keeps what a fork made in the
desktop window keeps: the source's file decisions and answer to the trust question, a refusal
included, the rules it was told, the commands vouched for ([RUN-9](tools/run.md#RUN-9)), and the
names of the files its tools reached. It goes by the
source's title, which the editor is sent with the fork's first save ([ACP-19](#ACP-19)).

**What it does not hold.** It asks before it acts, whatever mode the source is in, and takes no
model, effort or sandbox pick. Nothing waits for an answer in it, and no approval of a server or a
secret file comes with it. It has no prompt running, no idempotency key
([ACP-26](#ACP-26)), no rewind point and no checkout, and none of the rules copied for a checkout
([checkouts.md](checkouts.md)). Its spend starts at nothing, as a desktop fork's does,
so its usage updates carry no cost until it spends some ([ACP-18](#ACP-18)).

**Its directory.** `cwd` is refused where `session/new` refuses it, and where it is not the
source's directory, compared as the file system resolves both. The folders opened beside it are the
ones this request lists, each as [ACP-9](#ACP-9) has it. A folder of the source's that the request
does not list is not opened, and the fork keeps no rule that trusts anything beneath it, unless the
folder holds the session's directory. A folder the request lists whose name now leads to another
directory than the source opened is opened, and keeps no such rule either. A rule that distrusts a
path stays.

**Refusals.** Each is answered with invalid parameters and makes no session: a `sessionId` the
connection does not hold, a source with a prompt running or a turn still ending, a source with no
turn written down, and a `cwd` or a folder refused as above.

The source is not written to. The fork's record is written with its first turn, so a fork that is
never prompted leaves none.

`verified-by: bravebot_ui_bridge::acp::the_agent_advertises_what_it_carries_and_nothing_more`
`verified-by: bravebot_ui_bridge::acp::a_fork_carries_the_conversation_and_leaves_the_source_as_it_was`
`verified-by: bravebot_ui_bridge::acp::a_fork_asks_whatever_its_sources_mode_and_keeps_a_refused_trust_answer`
`verified-by: bravebot_ui_bridge::acp::a_fork_that_cannot_be_made_is_refused_and_makes_no_session`
`verified-by: bravebot_ui_bridge::acp::a_fork_opens_only_the_folders_its_request_lists`
`verified-by: bravebot_ui_bridge::acp::a_fork_keeps_a_command_its_source_vouched_for`
`verified-by: bravebot_ui_bridge::acp::a_fork_is_told_what_a_new_session_is_told`
`verified-by: bravebot_ui_bridge::acp::a_fork_is_titled_as_its_source_is_and_sends_its_own_usage`
`verified-by: bravebot_ui_bridge::bridge::a_whole_fork_keeps_the_labels_and_name_and_none_of_what_only_the_source_holds`
`verified-by: bravebot_ui_bridge::bridge::a_whole_fork_keeps_no_yes_beneath_a_folder_it_does_not_open`
`verified-by: bravebot_ui_bridge::bridge::a_whole_fork_refuses_a_network_path_without_asking_the_file_system`
`verified-by: bravebot_ui_bridge::bridge::a_whole_fork_refuses_a_directory_whose_name_only_draws_as_the_sources`
`verified-by: bravebot_ui_bridge::checkouts::a_fork_starts_with_no_checkout_and_the_session_it_was_cut_from_keeps_its_own`
