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
  - crates/cli/src/acp.rs
documented-by: docs/website/docs/using/editors.md
---

## Scope

`bravebot-acp` is a program an editor starts and speaks the Agent Client Protocol to on its
standard input and output, as newline-delimited JSON-RPC 2.0. `bravebot acp` is the same server
started from the command line ([CLI-39](cli.md#CLI-39)), for a copy installed without the program.
Both call `acp_loop::serve`, so the loop is one function, and every clause below holds for both.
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

The agent advertises `loadSession: false`, no authentication methods, and prompt capabilities for
text, links and images. It does not call the editor's file or terminal methods, so bytes an editor
holds reach the agent only as a prompt or an attachment.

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
bytes in the words. A list of MCP servers in `session/new` is not acted on, since a server is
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
option never offered and a selection with no option all refuse. A client that selects the standing
option for a question that offered none gets the single allow, which is among the options it was
shown.

**Why.** An approval is the one thing that must never be produced by accident, so an answer that is
unreadable has the same effect as no answer.

`verified-by: bravebot_ui_bridge::acp::a_write_the_editor_approves_lands`
`verified-by: bravebot_ui_bridge::acp::a_client_that_cannot_answer_a_permission_request_refuses_it`
`verified-by: bravebot_ui_bridge::acp::a_cancelled_or_refusing_or_unlisted_answer_is_a_refusal`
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
not put to the editor; the turn continues as it does where nobody could be asked.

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
Bypassing is reachable only where the command line asked for it
([MODE-5](permission-modes.md#MODE-5)), and an editor has no command line, which is the reason
[MODE-11](permission-modes.md#MODE-11) gives for the desktop window. What each mode answers before a
question reaches the editor is [MODE-2](permission-modes.md#MODE-2) for accepting edits and
[MODE-3](permission-modes.md#MODE-3) for planning.

A session opens asking even where the person's `permissions.startInAuto` opens a desktop window's
sessions in auto ([AUTO-1](auto-mode.md#AUTO-1)). The editor is offered no way to leave auto, and it
is the one that answers the questions, so the bridge an ACP server runs opens every session asking,
and no session opens in auto and is moved.

`verified-by: bravebot_ui_bridge::acp::an_editor_selects_three_modes_and_bypass_is_refused`
`verified-by: bravebot_ui_bridge::acp::a_session_an_editor_opens_asks_where_the_setting_opens_a_windows_in_auto`
`verified-by: bravebot_ui_bridge::dispatch::a_bridge_opening_in_ask_opens_every_session_asking_where_the_setting_says_auto`
`verified-by: bravebot_cli::acp::acp_refuses_the_flags_that_would_stop_the_editor_being_asked`

<a id="ACP-9"></a>
### ACP-9: `additionalDirectories` is advertised and opened like `--add-dir`

The agent advertises `agentCapabilities.sessionCapabilities.additionalDirectories` as an empty
object, so an editor with several workspace roots may send every one of them and not only the
`cwd` it names as the session's directory. An editor sends the rest as `session/new`'s
`additionalDirectories`, a list of absolute paths; each is opened the way `--add-dir` opens one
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
which names the command that signs in again where that is the remedy. A refusal that names the account has no status or count after that
sentence, which the terminal's line for a failed turn has, and the wait it asked for is in the sentence as
[CHATGPT-8](chatgpt-sign-in.md#CHATGPT-8) has it. For a failure of any other service it is the name of the
failure's category. A summary of the conversation the account could not make, which the turn goes on
without, and a move to the fallback model after the account failed are told as lines of text in the
window's sentences, as the window narrates them, and not in the terminal's, unless the client
advertised `session.notices`, which tells them as a `notice` each instead ([ACP-14](#ACP-14)).

**Why.** The name of a category says an editor's user nothing they can act on where a sign-in has ended or an
account has reached its usage limit, and the sentence is chosen from a closed value and quotes nothing a
service wrote, as the category's name does not.

`verified-by: bravebot_ui_bridge::acp::a_turn_that_failed_on_the_chatgpt_account_tells_the_editor_which_command_signs_in`
`verified-by: bravebot_ui_bridge::acp::a_turn_that_failed_on_the_xai_account_tells_the_editor_which_command_signs_in`
`verified-by: bravebot_ui_bridge::acp::a_summary_that_failed_on_the_chatgpt_account_is_told_to_the_editor_in_the_windows_words`
`verified-by: bravebot_ui_bridge::acp::an_editor_is_told_the_wait_a_refusal_asked_for_and_no_status`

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
session, immediately after the `session/new` reply that names its `sessionId`, and not again. The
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
and go to the model as a prompt does, and so is a listed name that is not in the first block.
`/compact` takes the argument as the focus ([CMD-34](commands.md#CMD-34)). The table that
advertises the commands is the table the dispatch reads, so a word is run only if it was advertised.

**The result.** No model request is made for the command itself. `/status` says the session's
title, id, directory, directories also open, model, agent, permission mode, sandbox mode, turns and
tokens, one `Label: value` line each in the terminal's labels, and no line for a value the session
does not have yet (a session that has sent nothing has no id or title), always as one
`agent_message_chunk`: it is not a notice, and nothing here reads `session.notices`. `/compact` is
the bridge's own compaction ([COMPACT-1](compaction.md#COMPACT-1)). Where it adopted a summary and
the client advertised `session.compaction`, the result is a `compaction_update` and the summary in
`compaction_summary_chunk` updates ([ACP-14](#ACP-14)); otherwise, and where it found nothing to
shorten, was stopped, or failed, the result is the sentence the terminal ends it with, as one
`agent_message_chunk`. Either way the prompt ends `end_turn`. A command that fails says why as agent
text and ends the prompt the same way.

**While a prompt runs.** A prompt, a command or not, sent while another is running is refused with
invalid parameters, and the running prompt goes on. The refusal does not depend on the text: the
first block is parsed, which reads nothing, and the refusal is made before the command is looked up
or carried out, so a command is never carried out in the middle of a turn.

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
`verified-by: bravebot_ui_bridge::acp::a_command_while_a_prompt_runs_is_refused_like_a_second_prompt`
`verified-by: bravebot_ui_bridge::acp::an_editor_selects_three_modes_and_bypass_is_refused`
`verified-by: bravebot_config::settings::only_a_boolean_true_under_acp_turns_the_slash_commands_on`
`verified-by: bravebot_config::settings::a_checkout_layer_cannot_turn_the_slash_commands_on`
`verified-by: bravebot_config::settings::a_managed_file_cannot_turn_the_slash_commands_on`

<a id="ACP-14"></a>
### ACP-14: a client that advertises `session.compaction` or `session.notices` is told a compaction and the program's notices as such

`initialize`'s `clientCapabilities.session` is read once, the way `additionalDirectories` is a
capability this agent advertises for the same request: `compaction` present as an object means the
client advertises `session.compaction`, and `notices` present as an object means it advertises
`session.notices`. Absent, `null`, or any other shape means neither, on the footing a client that
named neither capability already has from [ACP-8](#ACP-8) and ACP-13.

**A compaction.** Where `/compact` adopts a summary and the client advertised `session.compaction`,
the editor is sent one `compaction_update` naming a compaction id this agent mints and unique within
the session, with `status` `completed`, and the summary itself in one `compaction_summary_chunk`
naming the same id, cut as a reply is ([ACP-6](#ACP-6)). Finding nothing to shorten, being stopped,
and failing are none of them a compaction with a summary to show as one, and are told exactly as
ACP-13 has them, whatever the client advertised.

**A notice.** Where the client advertised `session.notices`, the sentence [ACP-8](#ACP-8) narrates
for a summary the account could not make and for a move to the fallback model after the account
failed is sent as one `notice` each, with `severity` and `title` the sentence, and no
`description`. `severity` is chosen from which of the two this is and never from the sentence:
`warning` for a summary that could not be made, `info` for a move to the fallback model. A client
that advertised neither capability is told both exactly as it always was, in the lines of text
[ACP-8](#ACP-8) and ACP-13 describe.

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
`verified-by: bravebot_ui_bridge::notice_tests::a_summary_that_could_not_be_made_is_tagged_summary_failed_whoever_failed`
