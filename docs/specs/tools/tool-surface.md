---
id: TOOL
title: The tool surface
status: normative
governs:
  - crates/agent/src/tools.rs
  - crates/agent/src/tools/offered.rs
  - crates/core/src/excerpt.rs
guards:
  - symbol: Produced::problem
    sites:
      - crates/agent/src/tools.rs: 291
      - crates/agent/src/tools/ctr.rs: 11
      - crates/agent/src/tools/image_generate.rs: 31
      - crates/agent/src/tools/message.rs: 53
      - crates/agent/src/tools/need_input.rs: 4
      - crates/agent/src/tools/team_board.rs: 12
      - crates/agent/src/tools/wait_for_message.rs: 2
      - crates/agent/src/tools/work_items.rs: 11
      - crates/agent/src/tools/link.rs: 6
      - crates/agent/src/tools/recall.rs: 29
      - crates/agent/src/tools/web_search.rs: 8
      - crates/agent/src/tools/tests/job_looks.rs: 2
      - crates/agent/src/tools/tests/reading_together.rs: 1
  - symbol: Produced::refused_with_a_note
    sites:
      - crates/agent/src/tools.rs: 16
      - crates/agent/src/tools/recall.rs: 1
documented-by: docs/website/docs/reference/tools.md
---

## Scope

Which tools exist, and which of each call's arguments are routing and which are content. Each tool
has a spec of its own, linked from the table.

## Clauses

<a id="TOOL-1"></a>
### TOOL-1: every argument is routing or content, and the split is fixed here

Routing decides what a tool touches and must be trusted and public. Content is merely carried and
may be untrusted. No argument is both, and nothing at run time reclassifies one.

| Tool | Routing arguments | Content arguments | Result |
|---|---|---|---|
| [`read_file`](read-file.md) | `path`, `path_ref`, `offset`, `column`, `limit` | none | the lines, or a reference |
| [`list_files`](list-files.md) | `directory`, `pattern`, `depth`, `read` | none | the paths, or a reference per entry |
| [`search`](search.md) | `pattern`, `directory`, `include`, `offset`, `case_sensitive`, `context`, `output`, `read` | none | matching lines, files or counts, or a reference |
| [`repo_map`](repo-map.md) | `directory`, `budget` | none | the map text, from files a person vouched for |
| [`read_git`](read-git.md) | `query`, `repository`, `revision`, `path`, `pattern`, `count`, `skip`, `offset`, `limit`, `messages`, `since`, `until` | none | the answer, or a reference |
| [`lsp`](lsp.md) | `operation`, `path`, `line`, `character`, `query` | none | locations, with their text shown or referenced |
| [`write_file`](write-file.md) | `path`, `path_ref`, `contents_ref` | `contents` | confirmation |
| [`edit_file`](edit-file.md) | `path`, `path_ref`, `replace_all`, `cell`, `cell_action`, `cell_type` | `old_text`, `new_text`, `edits` | confirmation |
| [`apply_checkout`](../checkouts.md#CHECKOUT-14) | `checkout`, `paths` | none | the files brought back, one confirmation each |
| [`spawn_processor`](spawn-processor.md) | `reads`, `about`, `choose_upto`, `read` | `instruction` | a reference |
| [`spawn_agent`](spawn-agent.md) | `kind`, `mcp_servers` | `task`, `each` | one report per delegate |
| [`run`](run.md) | every stage's program and arguments, `directory`, `background`, `deadline_seconds`, `stdin_ref` | standard input | a reference |
| [`read_output`](read-output.md) | the reference naming the result, `offset`, `pattern` | none | the bytes, if a person allows it |
| [`vet_content`](vet-content.md) | the reference naming the slot | none | the bytes, if a person allows it |
| [`job_output`](run.md#RUN-15) | `job`, `kill`, `wait_seconds`, `until_exit`, `read` | `send` | a slice of what it has printed since the previous look, with the count of lines that begin in it, the number of the first, and the references of the earlier looks |
| [`fetch_url`](fetch-url.md) | `url`, `read` | none | a reference |
| [`web_search`](web-search.md) | `service`, `country`, `search_lang`, `ui_lang`, `count`, `offset`, `safesearch`, `spellcheck`, `freshness`, `text_decorations`, `result_filter`, `units`, `extra_snippets`, `operators`, `operators_fallback`, `include_fetch_metadata`, `maximum_number_of_urls`, `maximum_number_of_tokens`, `context_threshold_mode`, `maximum_number_of_tokens_per_url`, `latitude`, `longitude`, `radius`, `read` | `q`, `location` | a reference |
| [`download_url`](download-url.md) | `url`, `path` | none | the path and the byte count |
| [`image_generate`](image-generate.md) | `path`, `output_format`, `frame_count`, `frame_duration_ms` | `prompt` | the path, byte count, and model |
| [`load_skill`](load-skill.md) | `name` | none | the skill's text |
| [`search_skills`](search-skills.md) | `query` | none | matching skills' names and descriptions, or a count of further matches |
| [`load_tool`](#TOOL-8) ([SERVERS-16](../mcp-servers.md#SERVERS-16) for a server's tool) | `name` | none | confirmation that the tool, a built-in held back or a server's tool, is offered from the next request for the rest of the session |
| [`todo_write`](todo-write.md) | none | `todos` | confirmation |
| [`team_board`](team-board.md) (offered only with `swarm` on) | `tasks[].kind`, `tasks[].isolation`, `kind`, `peer_count`, `open_work`, `groups` | `tasks[].id`, `tasks[].title`, `tasks[].instruction`, `tasks[].dependencies`, `goal`, `fields` (the declaration of the values a message of the board may carry, [TEAMBOARD-12](team-board.md#TEAMBOARD-12)) | the task count and the ids that start at once |
| [`work_items`](team-board.md#TEAMBOARD-9) (offered only to the delegates of a shared-goal board with `open_work`) | `action`, `item` | `title`, `description` | the list, or whether the change was made |
| [`schedule_next`](schedule-next.md) | `delay_seconds`, `noop` | `reason` | the wait that will happen |
| [`watch_file`](watch-file.md) | `path` | none | confirmation that the watch exists |
| [`advisor`](advisor.md) | none | `question` | the advisor's reply |
| [`message_session`](../session-messages.md#MSG-1) | `target`, `to`, `group` (a delegate of a team board only, [DELEGATE-56](../delegation.md#DELEGATE-56), [DELEGATE-57](../delegation.md#DELEGATE-57)) | `text`; for a delegate of a team board also `refs`, a list of reference ids, strings, carried unread into the receiver's quarantine ([DELEGATE-45](../delegation.md#DELEGATE-45)); a `refs` of another type, or with an entry that is not a string, refuses the call, and `fields`, values the board declares in the shape grammar ([DELEGATE-43](../delegation.md#DELEGATE-43)) | confirmation that the message is queued in the other session's process |
| [`wait_for_message`](team-board.md#TEAMBOARD-10) (offered only to the delegates of a shared-goal board, [DELEGATE-57](../delegation.md#DELEGATE-57)) | `timeout_seconds` | none | `message`, `timeout` or `cancelled` |
| [`ask_user`](ask-user.md) | `questions` | none | what the user answered |
| [`request_path`](request-path.md) | `path`, `write` | none | what the person answered |
| [`propose_plan`](../permission-modes.md#MODE-14) | `plan` | none | what the person answered, and whether plan mode ended |
| [`remember`](remember.md) | `key`, `scope`, `supersedes`, `new` | `text` | confirmation, and the kept facts close to the new one |
| [`remember_ctr`](../ctr-memory.md) | `scope`, `condition`, `supersedes` | `transition`, `reasoning` | confirmation, and the competing records of the same condition |
| [`propose_rule`](propose-rule.md) | `scope` | `text`, `reason` | what the person answered, and whether the rule was written |
| [`set_link`](set-link.md) | `kind`, `url` | none | confirmation that the address was recorded, or that it was not a word the person typed |
| [`recall`](recall.md) | `query`, `key` | none | the kept facts that match, or the one fact read |

A retry of a failed or stopped board task is not a tool and has no row: the person selects it in the
terminal ([WATCH-26](../watching.md#WATCH-26)) and no planner or delegate can call it, so it has no
routing field to approve. With `swarm` off nothing offers it, and a call that names one is answered
as an unknown tool name ([TEAMBOARD-4](team-board.md#TEAMBOARD-4)).

Every tool also takes `why`, which is content on every one of them and is left out of the table for
that reason. [TOOL-5](#TOOL-5) is where that is settled.

Reads return content when it is trusted and a reference when it is not. Writes are silent or shown
according to the trust map.

A flag or a number that shapes a call is routing rather than content: nothing carries it anywhere, so
it is on the same footing as the fields beside it and must be trusted and public. The driver reads
one off the call as the JSON literal it is, since a literal names nothing and holds no text, and
there is nothing in it to promote or to endorse. A routing *string* does name something, and none is
ever read straight off the call: a gate in the policy layer is what hands it over.

Some of those strings name a reference the driver minted instead of a path or a program the planner
composed. Trusted binds them as it binds the rest, but on the context the planner named the
reference in rather than on the string, which arrives as pessimistically wrapped as any other
routing string: a turn whose context has met untrusted content can name no reference at all.
[routing.md](../routing.md) is where that is settled.

`lsp` is the one tool whose result is split across both footings rather than being one or the other:
the line and character of a location are structure, while the name of the file and the text at the
location are content, labelled from the files the answer names and the file it was asked at, and
quarantined when any is not
vouched for. [LSP-3](lsp.md#LSP-3) is where that is settled.

`spawn_agent`'s `task` and `each` are the content arguments that may not be untrusted. It decides no
destination, so it is not routing, but it becomes a second planner's prompt rather than a payload
something carries, and a planner's context holds nothing untrusted.
`job_output`'s `send` is content that may not be untrusted for the same reason: it chooses no
destination, since `job` names the delegate, and it becomes part of a running delegate's prompt
([DELEGATE-71](../delegation.md#DELEGATE-71)).
[delegation.md](../delegation.md) is where that is settled.

`verified-by: bravebot_core::policy::routing_refuses_untrusted_values`
`verified-by: bravebot_core::policy::routing_refuses_private_values`
`verified-by: bravebot_core::policy::fetched_content_can_be_written_but_cannot_choose_the_path`
`verified-by: bravebot_agent::tools::tests::editing::a_reference_destination_is_refused_once_the_context_has_met_something_untrusted`

<a id="TOOL-2"></a>
### TOOL-2: before adding a tool, ask what its routing field is

If a person could not approve that field alone, the tool does not get built. A shell string is
destination and payload at once, which is why the planner has no shell and why `apply_patch` is
excluded. An argument vector passes the test, which is why running a pipeline of stages does not.

`verified-by: bravebot_agent::tools::tests::the_tool_table::the_tool_set_is_reads_plus_gated_writes`
`verified-by: bravebot_agent::tools::tests::the_tool_table::only_run_takes_a_command_line`

<a id="TOOL-3"></a>
### TOOL-3: an unknown tool or an undeclared argument is reported to the planner rather than ignored

A call to a built-in tool that names an argument the schema it was offered with does not declare
is refused before the tool runs, and nobody is asked about it. It is not read ahead with the
reads beside it ([TURN-10](../turns.md#TURN-10)) either, so nothing on disk is read for it. The
refusal names the argument and lists the ones the tool takes. For `run` it also says that a
variable is set as `NAME=value` in
front of the program, and, in the mode where
[CMDLINE-17](command-line.md#CMDLINE-17) accepts it, that `NAME=$VAR` and
`NAME="$(cmd)"` are accepted there too. An argument given as `null` reads as absent. A server's
tool is not checked, and neither is a name a tool reads to give its own answer: `path_ref` for
`watch_file`, `download_url`, and `image_generate`, `read` for `fetch_url` and `spawn_processor` where
`vet_content` is not offered, `read` for `spawn_processor` as its misnamed `reads`
([SPAWN-5](spawn-processor.md#SPAWN-5)), and `stop` for `schedule_next` in
a turn arranging a look ([SCHED-4](schedule-next.md#SCHED-4)).

A call to a built-in the turn holds back and has not loaded ([TOOL-8](#TOOL-8)) is refused as an
unknown name is, with the sentence to call `load_tool` with its name first. It is refused before
its arguments are checked, it runs nothing, nobody is asked about it, and it is not read ahead.

A call is kept in the conversation under a name a wire takes. Every backend takes a name of 1 to 64
letters, digits, `_` and `-`, and refuses the whole request for one outside that, so a name
the model invented that does not fit (a sentence, a path, `tools:weather/get`) would be refused with
every later request. The driver therefore stores such a call under the fixed word `unknown_tool`,
which no tool answers to, and sends that word on every wire. A name that fits is stored as it was
written, whether or not a tool answers to it, so a call to a tool that is offered but refused (a
delegate's tool the kind does not hold, one taken away by `--tools`, one not yet loaded) keeps its
own name. The group some models put in front of a name (`functions.todo_write`) is dropped as
dispatch drops it, and the name that remains is stored. The call keeps its id, and the result that
answers it says `no such tool` with the name the model wrote, so the model still reads what it
asked for. The decision is whether the name fits the pattern, a test of the driver's own on a
string from outside, and the stored name is the name unchanged, the name without the group, or the
fixed word. The text of a name that does not fit is not in the stored call, the offered tools, or
any message but that result. A conversation restored from a record, or written by an earlier
version, that holds such a name is spelled the same way when its request is built on every wire
([BACKEND-37](../backends.md#BACKEND-37)).

`verified-by: bravebot_agent::turn::an_unknown_tool_is_reported_to_the_model`
`verified-by: bravebot_agent::turn::a_refused_call_is_reported_as_one`
`verified-by: bravebot_agent::turn::each_tool_call_is_announced_before_it_runs_and_summarised_after`
`verified-by: bravebot_agent::turn::an_undeclared_run_argument_is_refused_and_names_the_prefix`
`verified-by: bravebot_agent::turn::an_undeclared_run_argument_in_bypass_mode_names_the_variable_form`
`verified-by: bravebot_agent::turn::an_undeclared_argument_is_refused_by_any_built_in_tool`
`verified-by: bravebot_agent::turn::a_call_giving_why_is_not_refused_as_undeclared`
`verified-by: bravebot_agent::turn::a_stdin_ref_that_is_not_a_string_keeps_its_own_refusal`
`verified-by: bravebot_agent::turn::a_download_given_a_path_reference_gets_its_own_refusal_and_a_blank_one_none`
`verified-by: bravebot_agent::turn::a_call_with_an_undeclared_argument_is_not_read_ahead`
`verified-by: bravebot_agent::mcp::a_server_tool_is_sent_an_argument_its_schema_does_not_declare`
`verified-by: bravebot_agent::deferred_tools::a_call_to_a_held_back_tool_is_refused_runs_nothing_and_asks_nobody`
`verified-by: bravebot_agent::turn::a_call_to_an_invented_tool_name_is_sent_back_under_a_fixed_word`
`verified-by: bravebot_agent::turn::the_conversation_keeps_an_invented_tool_name_only_in_the_result`
`verified-by: bravebot_agent::turn::a_namespaced_or_ordinary_tool_name_is_stored_as_it_dispatches`
`verified-by: bravebot_aichat::protocol::a_name_is_taken_by_a_wire_only_as_one_to_sixty_four_letters_digits_underscores_and_hyphens`

<a id="TOOL-7"></a>
### TOOL-7: a call whose arguments are not valid JSON is not run, and its error quotes what was received

A call whose arguments do not parse as JSON is not run and is reported failed
([BACKEND-44](../backends.md#BACKEND-44)). The error says the call was not run, names the tool, and
keeps the parser's reason with its line and column. The tool is named by the driver's own string for
it: the name of a schema offered this turn, or the wire name a server's tool was offered under,
where the call's name is one of those. Where it is neither, the error says "a tool call" and does not
repeat the name the call gave. It quotes a piece of the arguments as they were received: at most 40
characters before the character the parser's position falls in and 20 from it, counted in characters
so that none is split, with `…` at an end that was cut. Each control character, each character a
terminal draws as nothing, and each backtick is written out, so the error is one line and the piece
cannot end the backticks it is quoted in. A position one past the last byte, which is where a parser
stops at the end of the input, is read as the end, and the piece is the last 40 characters. Where the
position names no other character of the text, the piece is its first 60 characters. For a built-in
tool the error lists the arguments the schema it was offered with declares, as [TOOL-3](#TOOL-3)
does. A server's tool, and a name no schema was offered under, get no list. The error says that the
conversation may show the call with empty arguments and that its arguments were the text quoted,
because the next request carries an unparsed call with an empty object for its arguments on every
wire that takes only an object there. It ends by asking for the whole call again, with its arguments
written as valid JSON.

The piece is the planner's own text, so it is read through `Policy::read_planner_argument`. Where the
context has met untrusted content that gate refuses, the trail records the refusal, and the error
says the call was not empty and that its text is not repeated. A result that quotes the piece is
labelled as what the planner wrote ([LABEL-5](../labels.md#LABEL-5)), from the context, and not with
the trusted public label a refusal has. The person watching is shown the first sentence alone, which
holds no quote, because the line on a screen carries no label and the quote may be private.

**Why.** A bare parser error does not say that the call did not run, which tool it was for, or where
the mistake is, and on the wires that resend the call as `{}` the model reads its own call back as
empty. The quote shows the bad key, and the cap keeps a long `write_file` body out of the
conversation. The name a call gave is what the planner wrote, and in a context that has met
untrusted content it is untrusted, so the error names a tool only with a string the driver holds.

`verified-by: bravebot_agent::tools::tests::arguments::a_call_whose_arguments_do_not_parse_fails_and_writes_nothing`
`verified-by: bravebot_agent::tools::tests::arguments::the_text_of_an_unparsed_call_is_not_repeated_once_the_context_has_met_something_untrusted`
`verified-by: bravebot_agent::tools::tests::arguments::the_text_of_an_unparsed_call_keeps_the_label_of_the_context_that_wrote_it`
`verified-by: bravebot_agent::turn::a_call_that_did_not_parse_is_resent_whole_and_the_resend_runs`
`verified-by: bravebot_core::excerpt::the_window_stays_inside_the_text_and_under_the_cap`
`verified-by: bravebot_core::excerpt::a_column_in_bytes_is_read_as_the_character_it_falls_in`
`verified-by: bravebot_core::excerpt::a_position_at_either_end_or_outside_the_text_quotes_whole_characters`
`verified-by: bravebot_core::excerpt::a_long_text_is_cut_around_the_position`
`verified-by: bravebot_core::excerpt::a_newline_or_a_control_character_is_written_out`
`verified-by: bravebot_core::excerpt::a_position_at_the_end_quotes_the_end`
`verified-by: bravebot_core::excerpt::the_byte_a_column_names_is_inside_the_text_or_none`
`verified-by: bravebot_core::excerpt::a_backtick_is_written_out`

<a id="TOOL-4"></a>
### TOOL-4: a refusal is worded by the driver

The sentence a call fails or is refused with is written here. Its wording is this repository's, and
the values in it are ones the driver may name: a routing argument a gate released, a reference the
driver minted, a name out of a fixed set, what this machine said about a call this process made, and
a piece of the planner's own call text that `Policy::read_planner_argument` released. That gate
releases it only from a context that has met nothing untrusted, which is what makes the piece
trusted, and the result quoting it carries the label of that context ([TOOL-7](#TOOL-7)). A sentence
somebody on the other side of the call composed is not part of it, whether it
arrived as a server's error message, as a page, or as what a program printed, and however well it
would explain the failure.

A directory or a file named in a refusal is spelled as the planner wrote it. Where a symbolic link in
a tree nobody vouched for led is a name whoever wrote the tree chose, so it is not among the values
above, and a refusal never spells it.

Where their own account of what went wrong is worth keeping, it reaches the person watching through
the release that puts content on a screen, or it is quarantined and named by a reference. The
planner is told the fact of the failure, the call it was about, and what to do differently.

**Why.** A refusal is the one result that is trusted whatever the call touched. A read of a file
nobody vouched for comes back as a reference, and the refusal of that same read comes back as prose
the planner is sent verbatim and uncapped with the driver's attribution on it. So an error type that
carries somebody else's sentence in a plain string, and a call site that formats that error into a
refusal, are together a way into the planner's context that every other road out of a tool closes,
and both ends of it read as ordinary code. Dropping the account altogether would leave a person no
way to find out that their own server is misconfigured, which is why it goes to a screen rather than
nowhere.

The places a refusal is built are pinned in this spec's front matter, so a new one is an edit here
and whoever reviews it is asked what footing its text is on.

`verified-by: bravebot_mcp::lib::a_failing_tools_detail_stays_out_of_the_error_message`
`verified-by: bravebot_lsp::server::a_server_failure_reports_a_code_and_not_the_servers_words`
`verified-by: bravebot_agent::turn::a_failed_fetch_names_the_url_that_was_asked_for_and_not_where_a_redirect_went`
`verified-by: bravebot_agent::turn::a_fetch_refused_for_leaving_its_host_names_no_host_the_server_chose`
`verified-by: bravebot_agent::turn::a_credential_created_as_a_whole_file_is_not_created_and_the_planner_is_told_so`
`verified-by: bravebot_agent::tools::tests::editing::a_failed_listing_names_the_directory_as_typed_and_not_where_it_landed`
`verified-by: bravebot_agent::turn::a_background_line_that_did_not_start_names_the_directory_as_typed`
`verified-by: bravebot_agent::turn::a_credential_refusal_names_the_redirection_under_the_directory_as_typed`
`verified-by: bravebot_agent::turn::a_refused_redirection_is_named_under_the_directory_as_typed`
`verified-by: bravebot_agent::turn::an_unopened_redirection_is_named_under_the_directory_as_typed`

<a id="TOOL-5"></a>
### TOOL-5: every tool asks why it is called, and only a screen reads the answer

Every tool the planner or a delegate is offered takes `why`, one line in the planner's own words
saying what the call is for, and lists it as required. It is asked of each call rather than of each
round, because a round of calls made for different reasons is explained by one line before it only
as far as the reason that line happened to give.

`why` is content. It is labelled as the planner's own output and released to the screen that draws
the call, on the line the call starts with and on the line it finishes with, and it is kept with the
call for a resumed transcript to draw. No tool reads it and nothing decides on it: a call runs the
same with any reason or with none, and whether there is anything to draw is the screen's question to
ask of the text. [VIEW-25](../terminal-transcript.md#VIEW-25) is what each screen draws.

A server's tool is offered as the server describes it and is not asked for a reason, because the
server is sent the arguments as they stand and the person approving the call reads them.

**Why.** A person watching sees every call and what it touches, and without this nothing of what it
was for, so a session reads as a list of commands.

`verified-by: bravebot_agent::tools::tests::the_tool_table::every_tool_offered_asks_why_it_is_being_called`
`verified-by: bravebot_agent::deferred_tools::a_loaded_tool_is_offered_from_the_next_request_to_the_end_of_the_turn_and_asks_why`
`verified-by: bravebot_agent::turn::each_call_is_announced_and_summarised_with_its_own_reason`
`verified-by: bravebot_agent::tools::tests::held_calls::a_held_call_is_drawn_with_the_reason_the_planner_gave`
`verified-by: bravebot_agent::tools::tests::held_calls::a_held_call_to_a_servers_tool_is_drawn_with_its_target`

<a id="TOOL-6"></a>
### TOOL-6: what a tool says names only the tools the same turn is offered

A description and a refusal are read in the turn they were written for, and two turns are not offered
the same list. A delegate that may read files and not run programs is offered `read_git` and no
`run`; a turn a person addressed to a definition is offered what that definition kept.
[delegation.md](../delegation.md) and
[addressing-a-definition.md](../addressing-a-definition.md) are where those two lists are settled. So
a sentence that sends the planner to another tool is written against this turn's own list, and where
that tool is not on it the sentence says what can be done without it instead.

The same holds for what the planner is told about content it may not read. A reference names
`vet_content`, `spawn_processor`, `write_file` and, for output kept whole past a cap, `read_output`
only where the turn's list holds them. So does the answer to a read of a reference to a file the
planner may not read, which names `spawn_processor` and `write_file`. The processor's description
names `write_file`, `vet_content`, `run` and `read_output` only where it does, and the output's names
`vet_content` only where it does. What the processor's description says about text made from
content the planner was not shown names `run` only where the list holds one, and sends the answer
to a program through a file, which names `write_file`, only where the list holds it
([SPAWN-6](spawn-processor.md#SPAWN-6)). `fetch_url` names `spawn_processor`, `write_file` and
`vet_content` only where it does, `job_output` names `read_output`, `spawn_processor` and
`write_file`, and `run` names those three in what it says to do with output that comes back as a
reference, and `job_output` in its `background` argument. The sentence in the output of `run` that
sends text made from it to the processor names `spawn_processor` only where the list holds it.

The texts a tool writes into its result are written the same way. The advice on a run's quarantined
result names `read_output`, `spawn_processor` and `read_file` each only where the list holds it, and
says only what the quarantine is about where it holds none of them ([RUN-14](run.md#RUN-14)). It
and the account of an ended job say that a delegate cannot read the output either only where the
list holds `spawn_agent`, and that sentence names no other tool, since the reference it follows
names `spawn_processor` wherever the list holds it. The
sentence on git history names `read_git`, and the account of an ended job names `read_output` and
`read_file`, only where the list holds them. The notes that start a job, move a line to the
background and remind a later turn of a kept job name `job_output` only where the list holds it,
and keep the sentence not to start the job again. The note on a file past the size cap that
`read_git` shows, in a file, a diff or a show of a commit, names `read_file` and `run`, in a search
names `search` and `run`, the note on a line a show of a file shortened names `run`, and the heading
over the files it could not compare names `run`, each only where the list holds them. The sentence a
`search` writes about the lines it cut names `read_file` only where the list holds it, and ends
after the marker without it ([SEARCH-16](search.md#SEARCH-16)). The refusal of an empty `old_text` names
`write_file`, the refusal of an untrusted file by `edit_file` names `write_file`, `run` and
`read_file` ([EDIT-2](edit-file.md#EDIT-2)), the refusal of an editor names `edit_file`, the
refusal of a line of more than 8,192 bytes names `write_file` and `edit_file`, the
refusal of `read_output` for a
reference no program printed names `vet_content`, the refusals of `vet_content` and the empty-`reads`
error of `spawn_processor` name `spawn_processor` and `write_file`, the refusal of `lsp` for a server
that cannot be confined names `search` and `read_file`, and the refusal of a processor after private
content names `run`, `read_output` and `vet_content`, each only where the list holds the tool. The
listing of the files kept beside a skill names `read_file` only where the list holds it and gives
the path either way. The sentences about `request_path` in the description of `run` and in the
refusals and notices of confinement are said only where the list holds `request_path`
([PATHREQ-5](request-path.md#PATHREQ-5), [SANDBOX-19](../sandboxing.md#SANDBOX-19),
[SANDBOX-22](../sandboxing.md#SANDBOX-22)).

The descriptions are written from the list as well. `run` names `read_file` and `job_output` in the
paragraph on watching it carries where the skill `watching` cannot be loaded
([RUN-18](run.md#RUN-18)), and `read_output` in its `read` argument, each only where the list
holds it. `read_file` says that a picture or a PDF in a directory the user vouched for is attached
to the next message for the model to look at ([READ-5](read-file.md#READ-5)), whichever tools the
list holds, and names `spawn_processor` for any other picture, a PDF and the saved outputs of a
notebook cell, and `edit_file` for a notebook, `write_file` names `spawn_processor` in its
`contents_ref` argument, `edit_file` names `write_file`, `repo_map` and `lsp` name `read_file`, and
`vet_content` names `spawn_processor`, each only where the list holds it. The description of
`spawn_agent` names `vet_content`, `ask_user`, `fetch_url` and `download_url`, as the tools a
delegate cannot call, each only where the list holds it, and says nothing of them where it holds
none. A delegate's list is its parent's, so these four are listed to a delegate and a call to one is
refused at dispatch. The description names `spawn_processor`, for output a delegate cannot read either, only where the list
holds it ([AGENT-1](spawn-agent.md#AGENT-1)).

`load_skill` names `search_skills`, in its description and in its `name` argument, and
`search_skills` names `load_skill`, each only where the list holds it. `download_url` names
`fetch_url` only where the list holds it, and says "any file that is not text" otherwise. `fetch_url`
and the result of a fetch say that a body that is not text comes back altered, and name `download_url`
as the tool to save it with only where the list holds it. Where the turn holds `download_url` back
they send the planner to the tool `load_tool` lists for downloading a URL to a file and name neither
tool, and where the turn has neither they name no tool ([FETCH-5](fetch-url.md#FETCH-5)). The
`contents_ref` argument of `write_file` says that a fetched page is written as the text it was
decoded to, and applies the sentence on writing a file as it is encoded only to a picture or PDF that
a file read or a tool returned as one ([WRITE-9](write-file.md#WRITE-9)). `ask_user`
names each of `list_files`, `search`, `read_file` and `run`, as the tools to look with before
asking, only where the list holds it, and where it holds none of them says to report what could not
be found out. `watch_file` names `schedule_next`, `remember` names `recall` in its `supersedes`
argument, and `propose_rule` names `remember`, each only where the list holds it.

A turn that holds built-ins back for `load_tool` ([TOOL-8](#TOOL-8)) writes every one of these
texts from the tools it offers in full, so no description in a request names a tool that request
does not hold. A held-back tool's description is written once, from that same list and not from the
other held-back tools, so a tool loaded later names no tool that is still held back. Where
`watch_file` is held back, `read_file` drops the sentence that names it; where `schedule_next` is
held back, `read_file` drops the half that names it beside `watch_file`, and the sentences of
`read_file` and `run` that arrange the next look send the planner to the tool `load_tool` lists for
it and name neither. A result where a held-back tool's situation arises names `load_tool` with the
tool's name: the line after a failed step names `request_path` only through `load_tool`, and only
where the session would accept a request, and the note of a kept checkout names `apply_checkout`
after the step that loads it. Where `request_path` is neither offered nor held back, the line after
a failed step names no `request_path`, and where `apply_checkout` is neither, the note of a kept
checkout says only where the files stay until the person brings them back another way.

`search`, `list_files` and `spawn_processor` lose their `read` argument where the list lacks
`vet_content`, since `read` asks for the release `vet_content` makes
([VET-6](vet-content.md#VET-6)).

`job_output` names `read_output` in its `read` argument only where the list holds it, as `run`
does ([RUN-22](run.md#RUN-22)).

Two refusals are written from the list rather than from the policy's general denial. That denial
ends "Use a reference to it instead", which neither tool can follow: neither returns a reference at
the point of refusal, and a turn offered no processor cannot use one. The
refusal of `read_file` with `output_of` for a notebook the driver may not examine says the outputs
are closed to `read_file`, prints the label the driver assigned, and names the routes the turn is
offered: a plain read of the file for a reference to give to `spawn_processor`, said only where the
turn is offered a processor, and `run`,
said only where the turn is offered it. The refusal of `read_git` for an answer the driver may not
examine says the answer is closed to `read_git`, prints the label, and names `run` only where the
turn is offered it. Both name the person vouching for the path or the repository on every turn, a
delegate's included, and a turn offered none of the other routes is told that only the person can
open it. Neither names `read_output`, which refuses a reference no program printed. Both are fixed
text about the state of the path, with no byte of the file and no name from it. Neither is reached
while the trust map is unchanged: a read of a path nobody vouched for is answered with a reference
before `output_of` is looked at ([READ-1](read-file.md#READ-1)), and `read_git` examines only an
answer labelled trusted. The refusals are built by functions of their own so that a test can give
them a label the call site would not.

The general denial, which about thirty callers inside the driver receive as an error and do not
show, is not written from the list: any other tool that shows it to a planner says "Use a reference
to it instead" whatever the list holds.

The turn settles its list once and writes these from it ([VET-2](vet-content.md#VET-2)), so a
delegate, a definition's tools line and the command line's `--tools` all give the same result. A
run offered every tool is told every one of these names, in each of these texts.

The description of `job_output` says that a call hands back a slice of what the job printed since the
planner's previous look, that the result gives how many lines begin in the slice and the number the
first has, and that the
earlier slices are in the earlier references the result lists. It names no tool in saying so, so the
wording is the same for every list.

**Why.** A turn told to use a tool nobody offered it spends a round calling a name that is not there
and is refused for a reason it cannot act on, and then has a question to report back on unanswered.
It was also told in its own prompt what it cannot do, so it holds both answers at once and the one in
the tool list is the one that is true.

Not every text is written this way yet. The body of the built-in skill `watching` names `read_file`,
`run` and `job_output` whatever the turn that loads it holds. Some checkout notes of `spawn_agent` still name
`apply_checkout` or `read_git` without reading the list. A refusal of a checkout names `read_git`
as the reader it would have used only where the caller gives no other name:
`checkout_for_cause_as` and `checkout_in_temporary_directory_cause_as` let `spawn_agent` name the
reader this turn's own list holds, `read_git` where it does and a name that turn can act on where
it does not, and `offered` does the same for `apply_checkout` and `apply_kept_checkout`. A text
of this kind is to be written from the list when it is found, and the test for it is the one the
sites above have: a list without the tool, and a list with every tool as the control.

The checkout notes of `spawn_agent` name `lsp` only where the collecting turn's own list holds it,
since a call to `lsp` from a checkout's delegate is refused (the tool is listed to it, as its
parent's list holds it, but the driver refuses the call at dispatch), but that is a fact about the delegate and not about the turn being told the note: a turn that is
itself a delegate collecting another delegate's checkouts must not be told, in its own words, to
use a tool it may not call. The note a kept checkout gets names `apply_checkout` the same way,
since a delegate may not call `apply_checkout` either (it is in `NEVER_DELEGATED`, so a call is
refused at dispatch): where
the collecting turn's list lacks it, the note says only where the files are, which stays true
without naming a tool to fetch them with.

`verified-by: bravebot_agent::tools::tests::delegate_offers::read_git_names_run_only_where_the_delegate_holds_one`
`verified-by: bravebot_agent::tools::tests::delegate_offers::a_declined_repository_names_run_only_where_the_turn_holds_one`
`verified-by: bravebot_agent::tools::tests::arguments::a_query_off_the_list_names_run_only_where_the_turn_holds_one`
`verified-by: bravebot_agent::tools::tests::arguments::read_output_and_job_output_refusals_name_run_only_where_the_turn_holds_one`
`verified-by: bravebot_agent::tools::tests::asking_the_user::ask_user_names_run_only_where_the_turn_holds_one`
`verified-by: bravebot_agent::tools::tests::tool_descriptions::the_text_made_from_content_not_shown_names_run_only_where_the_turn_holds_one`
`verified-by: bravebot_agent::turn::an_addressed_reader_reads_a_read_git_that_names_no_run`
`verified-by: bravebot_agent::turn::an_addressed_turn_without_run_reads_an_ask_user_that_names_no_run`
`verified-by: bravebot_core::reference::a_reference_made_for_a_run_without_spawning_or_writing_names_only_the_tools_it_has`
`verified-by: bravebot_core::reference::a_file_reference_names_read_file_only_where_the_run_is_offered_it`
`verified-by: bravebot_core::policy::a_reference_names_spawn_processor_and_write_file_exactly_when_the_run_is_offered_them`
`verified-by: bravebot_agent::turn::a_reference_an_addressed_turn_is_handed_names_spawn_processor_and_write_file_only_if_offered`
`verified-by: bravebot_agent::tools::tests::tool_descriptions::a_list_holding_every_tool_gets_the_processor_and_read_output_descriptions_it_always_had`
`verified-by: bravebot_agent::tools::tests::tool_descriptions::the_processor_description_names_only_the_tools_the_list_holds`
`verified-by: bravebot_agent::tools::tests::tool_descriptions::the_planner_is_told_a_delegate_cannot_call_vet_content_ask_the_user_or_fetch`
`verified-by: bravebot_agent::tools::tests::tool_descriptions::the_write_to_a_file_is_described_only_where_the_list_holds_write_file`
`verified-by: bravebot_agent::tools::tests::tool_descriptions::the_read_output_description_names_vet_content_only_where_the_list_holds_it`
`verified-by: bravebot_agent::turn::the_descriptions_of_the_processor_and_read_output_follow_the_tools_a_turn_is_offered`
`verified-by: bravebot_agent::turn::a_delegate_is_not_told_to_use_a_tool_it_is_not_offered`
`verified-by: bravebot_agent::turn::a_cut_line_sentence_names_read_file_only_for_a_turn_offered_it`
`verified-by: bravebot_agent::turn::sentences::lines_cut_are_counted_beside_the_reference_and_none_cut_means_no_note`
`verified-by: bravebot_agent::turn::the_refusal_to_edit_an_untrusted_file_names_only_the_tools_the_turn_is_offered`
`verified-by: bravebot_agent::tools::tests::tool_descriptions::a_list_holding_every_tool_gets_the_fetch_job_and_run_texts_it_always_had`
`verified-by: bravebot_agent::tools::tests::tool_descriptions::the_fetch_description_names_only_the_tools_the_list_holds`
`verified-by: bravebot_agent::tools::tests::tool_descriptions::fetch_url_says_it_decodes_text_and_names_download_url_only_as_the_list_allows`
`verified-by: bravebot_agent::turn::a_fetch_result_says_the_body_is_decoded_as_text_for_a_page_and_for_binary_alike`
`verified-by: bravebot_agent::turn::sentences::a_fetch_result_names_download_url_only_as_the_turn_allows`
`verified-by: bravebot_agent::tools::tests::tool_descriptions::the_job_output_description_names_only_the_tools_the_list_holds`
`verified-by: bravebot_agent::tools::tests::tool_descriptions::the_job_output_description_says_a_look_is_a_slice_and_earlier_slices_are_earlier_references`
`verified-by: bravebot_agent::tools::tests::tool_descriptions::the_run_description_names_only_the_tools_the_list_holds`
`verified-by: bravebot_agent::turn::the_descriptions_of_fetch_job_output_and_run_follow_the_tools_a_turn_is_offered`
`verified-by: bravebot_agent::turn::reading_a_reference_to_a_file_names_spawn_processor_and_write_file_only_if_offered`
`verified-by: bravebot_agent::turn::a_delegate_reading_a_reference_to_a_file_is_told_only_what_it_can_do`
`verified-by: bravebot_agent::turn::a_reference_to_the_whole_of_a_long_output_names_read_output_only_if_offered`
`verified-by: bravebot_core::reference::kept_output_made_for_a_run_without_read_output_names_no_read_output_and_keeps_the_other_moves`
`verified-by: bravebot_core::policy::a_reference_to_kept_output_names_read_output_exactly_when_the_run_is_offered_it`
`verified-by: bravebot_core::policy::the_policy_says_what_a_reference_may_be_given_to`
`verified-by: bravebot_core::policy::a_branch_makes_references_for_the_run_the_policy_was_told_about`
`verified-by: bravebot_agent::turn::sentences::a_list_holding_every_tool_reads_the_text_it_always_did`
`verified-by: bravebot_agent::turn::sentences::a_list_without_read_output_is_not_pointed_at_it_in_any_arm`
`verified-by: bravebot_agent::turn::sentences::a_list_without_read_output_keeps_what_names_no_missing_tool`
`verified-by: bravebot_agent::turn::sentences::a_list_without_read_output_is_pointed_at_spawn_processor_only_where_it_holds_it`
`verified-by: bravebot_agent::turn::sentences::a_list_without_read_file_is_not_pointed_at_it`
`verified-by: bravebot_agent::turn::sentences::the_history_sentence_is_left_out_where_the_list_lacks_read_git`
`verified-by: bravebot_agent::turn::sentences::a_result_no_command_printed_has_no_advice_on_a_short_list`
`verified-by: bravebot_agent::tools::tests::tool_descriptions::beside_is_read_off_the_list_the_turn_holds`
`verified-by: bravebot_agent::tools::tests::job_looks::the_notes_that_start_a_job_name_job_output_only_where_it_is_offered`
`verified-by: bravebot_agent::tools::tests::tool_descriptions::the_run_description_on_watching_names_only_the_tools_the_list_holds`
`verified-by: bravebot_agent::tools::tests::tool_descriptions::the_run_read_argument_names_read_output_only_where_the_list_holds_it`
`verified-by: bravebot_agent::tools::tests::tool_descriptions::search_and_list_files_are_offered_read_only_where_vet_content_is_and_name_no_check_word`
`verified-by: bravebot_agent::tools::tests::tool_descriptions::the_job_output_read_argument_names_read_output_only_where_the_list_holds_it`
`verified-by: bravebot_agent::tools::tests::tool_descriptions::the_read_file_description_names_only_the_tools_the_list_holds`
`verified-by: bravebot_agent::tools::tests::tool_descriptions::the_read_file_description_says_a_picture_in_a_vouched_directory_is_attached`
`verified-by: bravebot_agent::tools::tests::tool_descriptions::the_write_file_reference_argument_names_spawn_processor_only_where_the_list_holds_it`
`verified-by: bravebot_agent::tools::tests::tool_descriptions::the_write_file_reference_text_does_not_offer_a_processors_answer_as_a_free_write`
`verified-by: bravebot_agent::tools::tests::tool_descriptions::the_edit_file_description_names_write_file_only_where_the_list_holds_it`
`verified-by: bravebot_agent::tools::tests::untrusted_refusals::the_notebook_refusal_names_only_the_routes_the_turn_holds`
`verified-by: bravebot_agent::tools::tests::untrusted_refusals::a_notebook_nobody_vouched_for_is_refused_in_the_helpers_words`
`verified-by: bravebot_agent::tools::tests::untrusted_refusals::the_git_refusal_names_run_only_where_the_turn_holds_it`
`verified-by: bravebot_agent::tools::tests::untrusted_refusals::an_untrusted_git_answer_is_refused_in_the_helpers_words`
`verified-by: bravebot_agent::tools::tests::tool_descriptions::the_repo_map_lsp_and_vet_content_descriptions_name_only_the_tools_the_list_holds`
`verified-by: bravebot_agent::tools::tests::tool_descriptions::a_checkout_refusal_names_read_git_only_where_the_list_holds_it`
`verified-by: bravebot_agent::workspace::a_checkout_refusal_names_the_reader_its_caller_gives`
`verified-by: bravebot_agent::tools::tests::editing::an_empty_old_text_names_write_file_only_where_the_list_holds_it`
`verified-by: bravebot_agent::tools::tests::arguments::the_confinement_statement_names_request_path_only_where_the_list_holds_it`
`verified-by: bravebot_agent::tools::tests::arguments::a_refused_read_of_a_non_output_reference_does_not_name_vet_content_off_the_list`
`verified-by: bravebot_agent::tools::tests::arguments::the_processor_and_vet_pointers_name_only_the_tools_the_list_holds`
`verified-by: bravebot_agent::tools::tests::arguments::the_lsp_refusal_names_search_and_read_file_only_where_the_list_holds_them`
`verified-by: bravebot_agent::tools::tests::tool_descriptions::the_files_beside_a_skill_name_read_file_only_where_the_list_holds_it`
`verified-by: bravebot_agent::git::the_note_for_a_file_past_the_size_cap_names_only_the_tools_the_turn_holds`
`verified-by: bravebot_agent::git::the_notes_for_a_file_past_the_diff_and_search_caps_name_only_the_tools_the_turn_holds`
`verified-by: bravebot_agent::git::the_not_compared_heading_names_run_only_where_the_turn_holds_it`
`verified-by: bravebot_agent::tools::tests::delegate_offers::a_stopped_answer_names_only_the_arguments_its_question_takes`
`verified-by: bravebot_agent::replace::the_empty_pattern_refusal_names_write_file_only_where_the_list_holds_it`
`verified-by: bravebot_agent::cmdline::the_refusal_of_an_editor_names_edit_file_only_where_the_list_holds_it`
`verified-by: bravebot_agent::cmdline::the_refusal_of_a_long_line_says_its_length_and_to_use_a_file`
`verified-by: bravebot_agent::confine::tests::no_sentence_names_request_path_where_the_list_lacks_it`
`verified-by: bravebot_agent::confine::tests::the_profile_line_names_request_path_only_where_the_list_holds_it`
`verified-by: bravebot_agent::turn::a_quarantined_run_result_names_no_tool_the_definition_was_not_offered`
`verified-by: bravebot_agent::turn::what_an_ended_job_printed_names_no_tool_the_definition_was_not_offered`
`verified-by: bravebot_agent::turn::the_notes_of_a_kept_job_name_job_output_only_where_the_turn_is_offered_it`
`verified-by: bravebot_agent::turn::the_note_of_a_moved_line_names_job_output_only_where_the_turn_is_offered_it`
`verified-by: bravebot_agent::turn::a_turn_not_offered_request_path_never_names_it`
`verified-by: bravebot_agent::turn::a_processor_given_nothing_names_write_file_only_where_the_turn_was_offered_it`
`verified-by: bravebot_agent::turn::the_files_beside_a_named_skill_name_read_file_only_where_the_turn_was_offered_it`
`verified-by: bravebot_agent::turn::a_mode_change_to_off_names_request_path_only_where_the_turn_was_offered_it`
`verified-by: bravebot_agent::turn::delegate_end::the_apply_checkout_clause_names_the_tool_only_where_the_list_holds_it`
`verified-by: bravebot_agent::tools::tests::tool_descriptions::the_checkout_notice_names_lsp_only_where_the_list_holds_it`
`verified-by: bravebot_agent::lsp::outside_location_names_read_file_only_where_offered`
`verified-by: bravebot_agent::tools::tests::reading_files::request_path_approval_names_only_offered_file_tools`
`verified-by: bravebot_agent::tools::tests::confinement::a_refused_write_without_run_omits_unconfined_way_out`
`verified-by: bravebot_agent::workspace::error::not_utf8_names_read_file_only_where_offered`
`verified-by: bravebot_agent::preamble::skills_intro_names_load_and_search_only_where_offered`
`verified-by: bravebot_agent::turn::skills_overview_notice_names_search_skills_only_where_offered`
`verified-by: bravebot_agent::conversation::kept_skill_names_load_skill_only_where_offered`
`verified-by: bravebot_agent::turn::prompts::planning_and_for_a_person_name_only_offered_tools`
`verified-by: bravebot_agent::preamble::environment_and_missing_dependency_name_run_only_where_offered`
`verified-by: bravebot_agent::turn::round_steps::nothing_run_nudge_names_spawn_agent_only_where_offered`
`verified-by: bravebot_agent::tools::tests::tool_descriptions::the_skill_download_and_ask_user_descriptions_name_only_the_tools_the_list_holds`
`verified-by: bravebot_agent::tools::tests::tool_descriptions::a_held_back_tool_names_no_tool_the_offered_list_lacks`
`verified-by: bravebot_agent::tools::tests::tool_descriptions::watch_file_names_schedule_next_only_in_a_turn_offered_it`
`verified-by: bravebot_agent::tools::tests::tool_descriptions::the_read_and_run_descriptions_name_a_held_back_watch_or_schedule_through_load_tool`
`verified-by: bravebot_agent::confine::tests::a_held_back_request_path_is_named_with_load_tool_after_a_failure`

<a id="TOOL-8"></a>
### TOOL-8: a fixed core list is offered in full, and every other built-in is loaded by its exact name

Every request a turn makes offers in full the built-ins of a fixed list, the core list, that the turn
would offer: `read_file`, `list_files`, `search`, `write_file`, `edit_file`, `run`, `job_output`,
`read_output`, `vet_content`, `spawn_processor`, `spawn_agent`, `load_skill`, `search_skills`,
`ask_user`, `todo_write`, `fetch_url` and `read_git`. Every other built-in the turn would offer is held
back, and the turn offers `load_tool`, whose description lists the held-back names. A tool the turn
would not offer is neither offered nor listed, so it cannot be loaded. A delegate's turn is split the
same way, from the list its kind and definition give it. A name a definition's `tools:` line or
`--tools` names is offered in full, so a turn whose list such a line settled holds nothing back.
A tick of a self-paced loop is offered `schedule_next` in full, because its preamble and the `loop`
skill ask for it on every tick. What decides it is the turn's scheduling mode alone
([SCHED-6](schedule-next.md#SCHED-6)): every other turn that would offer it holds it back, and a
turn that would not offer it neither lists nor loads it.
A turn in plan mode is offered `propose_plan` in full, because its preamble asks for it once the
plan is settled ([MODE-14](../permission-modes.md#MODE-14)). What decides it is the permission
mode alone, read where the turn settles its list, as the scheduling mode is read for
`schedule_next`; a turn in any other mode is not offered it and does not list it.
A manifest run's planning requests carry no tool list ([MANIFEST-5](../manifest.md#MANIFEST-5)), so
nothing is held back from them and no plan has a load step.

`load_tool` takes `name` as routing and nothing else, released as a skill's name is
([LOAD-1](load-skill.md#LOAD-1)), and matched exactly against the held-back names and, where a
server's tools are offered by name, against their `alias:tool` ([SERVERS-16](../mcp-servers.md#SERVERS-16)).
A name one character out, in another case, or a prefix of one loads nothing
([LOAD-2](load-skill.md#LOAD-2)), and the planner is told that the listed names are the only ones. A
load asks nobody. It offers the tool's definition as it was written when the turn started
([TOOL-6](#TOOL-6)), from the next request for the rest of the session, appended after every tool
already offered, so the list in front of it is sent unchanged. The planner is told so in the load's
answer and in `load_tool`'s description, and does not load the tool again. The turn hands back the
names it loaded, in the order it loaded them, and a client passes them to each later turn of the
session. Such a turn offers a name it was passed from its first request, after `load_tool` and in that
order, only where it holds the tool back and would offer it by name; any other name is ignored, so it
is neither offered nor an error, and a call to it is refused as an unknown name is. A delegate's turn
is not passed them: a delegate with its own list loads for itself, and one that inherited its
parent's list is sent it as it was. A delegate with its own list is told in the load's answer and in
`load_tool`'s description that a load lasts until it finishes its task, since its loads are not handed
back to the session's record. A session's loads end with the session: `/clear` and a new
session start with none, and a resumed session keeps the names its record holds. From the first
request a result whose situation is a loaded tool's names the tool itself and does not send the
planner to `load_tool`.
A loaded tool takes `why` and lists it as required, as
every tool does ([TOOL-5](#TOOL-5)). A call to a held-back tool that is not loaded is refused
([TOOL-3](#TOOL-3)).

Which tools are offered in full is decided by the core list, which is a constant in the source, by
the names a person wrote in a `tools:` line or `--tools`, by the turn's scheduling mode and
permission mode, and by the
`name` arguments the planner passed to `load_tool`. No byte of a file, a result or a server's reply
is read to decide it.

**Why.** Sending every built-in in full on every request costs about 73,000 bytes in a one-shot
`--safe` turn's first request, most of it for tools the turn never calls.

**Known cost.** The tool list is the front of the cached prefix, so the request after a load writes
the cache from the first byte past the tools it held before. Appending the loaded definition keeps
the earlier list identical, so only that one request pays the write. A later turn of the session
sends the loaded tools after `load_tool` from its first request, so its list is the previous turn's
last list and it writes no more of the cache for them.

`verified-by: bravebot_agent::deferred_tools::a_turns_first_request_offers_the_core_list_in_full_and_the_rest_by_name`
`verified-by: bravebot_agent::deferred_tools::a_loaded_tool_is_offered_from_the_next_request_to_the_end_of_the_turn_and_asks_why`
`verified-by: bravebot_agent::deferred_tools::a_tool_loaded_on_one_turn_is_offered_from_the_first_request_of_the_next`
`verified-by: bravebot_agent::deferred_tools::a_retained_name_the_turn_does_not_hold_back_offers_nothing`
`verified-by: bravebot_agent::mcp::a_retained_server_tool_is_not_loaded_where_the_server_is_offered_in_full`
`verified-by: bravebot_agent::mcp::a_retained_name_the_server_does_not_list_offers_nothing`
`verified-by: bravebot_agent::mcp::a_retained_server_tool_named_twice_is_offered_and_handed_back_once`
`verified-by: bravebot_agent::deferred_tools::a_delegate_sends_the_list_of_a_turn_that_offered_the_tools_the_session_loaded`
`verified-by: bravebot_agent::deferred_tools::a_delegate_with_its_own_list_is_not_given_the_tools_the_session_loaded`
`verified-by: bravebot_agent::deferred_tools::a_loaded_tool_is_named_directly_in_a_later_result`
`verified-by: bravebot_agent::deferred_tools::the_description_and_the_answer_of_a_load_say_it_lasts_for_the_session`
`verified-by: bravebot_agent::deferred_tools::a_delegate_is_not_told_its_load_lasts_for_the_session`

`verified-by: bravebot_cli::running::a_tool_loaded_in_one_round_of_a_goal_run_is_offered_from_the_first_request_of_each_later_round`
`verified-by: bravebot_cli::running::a_tool_loaded_on_one_line_is_offered_from_the_first_request_of_each_later_line`
`verified-by: bravebot_cli::running::a_tool_loaded_on_one_plain_line_is_offered_from_the_first_request_of_the_next`
`verified-by: bravebot_cli::running::a_continued_run_offers_the_tool_the_session_loaded_from_its_first_request`
`verified-by: bravebot_session::sessions::the_loaded_tools_survive_resume_in_order`
`verified-by: bravebot_session::sessions::an_old_record_reads_with_no_loaded_tools`
`verified-by: bravebot_tui::app::tests::instructions::clearing_empties_the_loaded_tools`
`verified-by: bravebot_tui::app::tests::instructions::a_turn_is_begun_with_the_tools_the_record_holds_as_loaded`
`verified-by: bravebot_tui::app::tests::instructions::a_tool_the_planner_loads_in_a_turn_is_held_by_the_record_afterwards`
`verified-by: bravebot_ui_bridge::goal_tests::a_tool_loaded_in_one_desktop_turn_is_offered_in_full_from_the_first_request_of_the_next`
`verified-by: bravebot_agent::deferred_tools::a_load_leaves_the_tools_offered_before_it_unchanged`
`verified-by: bravebot_agent::deferred_tools::a_name_close_to_a_held_back_tool_loads_nothing`
`verified-by: bravebot_agent::deferred_tools::a_call_to_a_held_back_tool_is_refused_runs_nothing_and_asks_nobody`
`verified-by: bravebot_agent::tools::tests::the_tool_table::a_held_back_tool_is_named_only_by_its_exact_name`
`verified-by: bravebot_agent::deferred_tools::the_tools_a_turn_adds_for_its_situation_are_held_back_and_each_loads`
`verified-by: bravebot_agent::deferred_tools::a_tool_the_turn_would_not_offer_is_not_listed_and_does_not_load`
`verified-by: bravebot_agent::deferred_tools::a_delegate_is_offered_the_core_list_and_loads_the_rest_by_name`
`verified-by: bravebot_agent::deferred_tools::a_delegate_definition_naming_a_held_back_tool_is_offered_it_in_full`
`verified-by: bravebot_agent::deferred_tools::download_url_and_request_path_are_held_back_and_each_loads`
`verified-by: bravebot_agent::manifest::the_planner_is_shown_capabilities_and_no_tool_names`
`verified-by: bravebot_agent::deferred_tools::a_self_paced_tick_is_offered_schedule_next_in_full_and_other_turns_are_not`
`verified-by: bravebot_agent::turn::propose_plan_is_offered_to_the_planner_in_plan_mode_only`
`verified-by: bravebot_agent::tools_named_in_full::a_held_back_tool_named_by_the_command_line_is_offered_in_full`
`verified-by: bravebot_agent::deferred_tools::a_loaded_tool_is_named_directly_in_a_later_result`
`verified-by: bravebot_agent::deferred_tools::a_one_shot_turns_first_request_offers_tools_within_a_budget`
