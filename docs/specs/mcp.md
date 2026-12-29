---
id: MCP
title: Model Context Protocol servers
status: normative
governs:
  - crates/mcp/src/lib.rs
  - crates/mcp/src/stdio.rs
  - crates/mcp/src/http.rs
  - crates/mcp/src/protocol.rs
documented-by: docs/website/docs/customize/mcp-servers.md
---

## Scope

Tools that come from outside this repository, over stdio or HTTP, and the prompts such a server
offers a person. What such a server returns, what it is allowed to do, and why the tools bravebot
ships are not built this way. Confinement of a stdio server is [sandboxing.md](sandboxing.md). How
a person runs a prompt is [commands.md](commands.md).

## Why the built-in tools stay native

An MCP call is opaque: the whole call goes out and a result comes back. That erases the split
between the part of a call that decides where it lands and the part that is merely carried, which
the built-in tools depend on, since a path is one and a file's contents are the other. A primitive
that needs its parts labelled separately stays native rather than moving behind this boundary.

## Clauses

<a id="MCP-1"></a>
### MCP-1: what a server returns is untrusted and private

A tool result is content from outside, so it is labelled untrusted and quarantined like anything
else nobody vouched for. It is labelled private too, so a line fed one is put to the person as a
line fed a file is ([PERM-9](permissions.md#PERM-9)). Nothing a server says about itself changes
either label, a result it marks as its own failure included. The one thing that changes them is
the person's own declaration of the server, in their own `mcp.json`: `trusted`
([SERVERS-32](mcp-servers.md#SERVERS-32)) releases the text of every successful result of the
server, and `result_shapes` ([SERVERS-33](mcp-servers.md#SERVERS-33)) releases the text of a result
that fits the shape the person wrote for that tool, as text the driver writes from the person's
own words and digits. Both read the declaration and nothing in the result, and both release the
text of a successful tool result only. The transport still labels every result untrusted and
private, and the release is a gate of the policy that runs after it. A failure's detail, a picture
the result carries, an event, a prompt, a tool list and a resource keep the label the capability
gives them. A picture the result carries takes the label its text takes before any release
([MCP-6](#MCP-6)). What a session fetched with a tool of what a person
held out in a browser is a tool's result, and holding it out gives its bytes no label
([BROWSER-39](browser.md#BROWSER-39)). The words a server describes its tools with stay public
([SERVERS-8](mcp-servers.md#SERVERS-8)). A number carried into an argument from a choice
([MCP-14](#MCP-14)) is sent to the server, and what the server returns is labelled as before.

**Why private.** A server may hold the person's own data, a mailbox or a calendar, and this client
cannot tell what a given call read. Labelling a search server's answer private costs one question
when it is fed to a program. Labelling a mailbox's answer public would hand the person's mail to
that program unasked.

`verified-by: bravebot_mcp::stdio::a_tool_result_is_labelled_untrusted_and_private`
`verified-by: bravebot_mcp::http::a_tool_result_is_labelled_untrusted_and_private`
`verified-by: bravebot_mcp::stdio::a_tool_result_picture_is_labelled_untrusted_and_private`
`verified-by: bravebot_mcp::http::a_tool_result_picture_is_labelled_untrusted_and_private`
`verified-by: bravebot_mcp::stdio::a_tool_level_error_is_reported_as_a_failure`
`verified-by: bravebot_mcp::http::a_tool_level_error_is_reported_as_a_failure`
`verified-by: bravebot_agent::mcp::a_servers_answer_fed_to_a_vouched_line_is_still_put_to_a_person`
`verified-by: bravebot_agent::browser_group_servers::what_a_person_held_out_in_the_browser_is_a_reference_and_the_planner_never_holds_it`
`verified-by: bravebot_agent::mcp::a_servers_tool_called_without_read_never_shows_the_planner_an_injected_answer_whatever_it_asks_for`
`verified-by: bravebot_agent::manifest_server_calls::an_injected_read_reply_cannot_add_or_replace_a_planned_effect`

<a id="MCP-2"></a>
### MCP-2: a call needs the capability, like any other effect

A tool call without the capability granted is refused, so adding a server does not widen what the
agent may do.

`verified-by: bravebot_mcp::stdio::a_tool_call_without_the_capability_is_refused`

<a id="MCP-3"></a>
### MCP-3: a stdio server is not launched without confinement

If the process cannot be confined it is not started, rather than started unconfined.

**Why.** A stdio server runs code we did not write, which is precisely the case an
operating-system boundary exists for.

`verified-by: bravebot_mcp::stdio::a_server_is_not_launched_without_confinement`
`verified-by: bravebot_mcp::stdio::a_confined_server_completes_the_handshake_and_lists_tools`

<a id="MCP-4"></a>
### MCP-4: bravebot advertises nothing to a server but the one capability a caller opts in, and answers what a server asks without acting on it

The handshake advertises `capabilities: {}` unless the caller passes the opt-in for elicitation, and
then it advertises `elicitation` and nothing else, so a server cannot be offered sampling or roots.
The caller sets the opt-in from the decision that approves and starts the server and only for a
stdio server. A remote server is never offered it, since its reply is read whole and a request
inside the reply could not be answered ([MCP-12](#MCP-12) states the same cost for notices).

A stdio transport reads a request a server writes (a line with a `method` and an `id`, the id a
number or a string) instead of skipping it, and writes the reply on the same pipe with that request's
own id while the call that is waiting is still outstanding. The call's own reply is matched by its
own id afterwards. A line is classified by its method and id and by nothing else in it. An
`elicitation/create` request is handed to a handler the caller supplies, and only while a request of this
process is outstanding and only for a server the handshake offered it to. An `elicitation/create`
that arrives with no request outstanding, from a server not offered it, or with no handler is answered
`cancel` and is never handed on. What the server wrote before a call that holds a handler is read
before the call's request is written, every line already queued with no cap on their number, so an
`elicitation/create` among them is answered `cancel` as one that arrived with no request outstanding
and is not handed to the call's handler. That read stops at the call's bound, and a call whose bound
passes during it ends as a timeout. A reply the writer refuses to an `elicitation/create` or other
request the server made between calls, because the server has stopped reading, marks the connection
failed: the next call is not handed to the writer even where it has room, and ends with the
transport's failure and not at its bound. A line taken after the call's own clock has reached its
bound is not acted on, so no request in it reaches the handler and no reply in it is the result.
What the call may credit for forms in all is one form's allowance
([SERVERS-28](mcp-servers.md#SERVERS-28)): no more than what the call has left of it is added to the
call's deadline, so a form open past that time is charged to the call and the call ends no later than
its bound plus that allowance however many forms the server asks. A request that arrives once none of
it is left is handed over like any other, and the handler answers `cancel` without putting a form. An
answer that came after the form's own time, or after the time the call had left, is not delivered:
the transport writes `cancel` in place of what the handler answered.
A `ping` is answered with an empty result, and every other method
(sampling, roots, one this client does not know) with the error for a method not found (-32601),
without its parameters being read, so a server does not wait on a client that skipped its request. A
notification other than the tool-list notice ([MCP-12](#MCP-12)) and an event ([MCP-17](#MCP-17)) is
ignored.

An `elicitation/create` request is read as a form, inside `bravebot-mcp`, before any handler sees it.
It is a form only where its schema is a flat object of properties, at most 16 of them, each a
`string`, a `number`, an `integer`, a `boolean` or a `string` that lists 1 to 16 options with `enum`
or `oneOf`, and where `required`, if present, is a list of names (a `null` is not one) and `mode`,
if present, is `form`.
Anything else (a nested object, an array, an unknown or missing `type`, a url mode, a schema that is
not an object, too many fields or options, params that do not parse) is not a form: the handler is
never called and the transport answers `cancel`. The decisions are taken from the JSON `type` of
each property, whether `required` names it, whether `enum` or `oneOf` is there, and counts. A
`required` list that names a property the schema does not declare makes the request not a form,
since the answer could not hold a value the person had no field to enter. The
message, titles, descriptions, defaults and option labels are the server's words and decide
nothing. Each is drawn with every control character and every character that reorders or hides text
made a space (the filter a tool's description has, [SERVERS-8](mcp-servers.md#SERVERS-8)), cut at
1024 characters, labelled untrusted and private, and handed on only as a `Labelled` value that a
display gate releases to the person's screen. A title, a default and an option label are on one
line; a message and a description keep newlines. The comparison of a property's `type` with that
list is the eighth entry of Known costs in [labels.md](labels.md), which it extends and is not an
entry of its own.

The answer to accept a form is built by `ElicitationRequest::reply` from what the person typed, by
the kind of each field: a text is a string, a number a JSON number (an integer where the field is an
`integer`, and a whole number up to the largest unsigned 64-bit integer sent exactly, however it is
written: `12`, `12.0` and `1.2e1` are all the integer 12, and a spelling that is not a whole number
is refused by an `integer` field), a boolean a
boolean, and a one-of the option's own value. A field left empty is left
out, and where `required` names it the answer is refused with an error, which the caller treats as a
cancel or asks again. A value of another kind, a number that is not finite, an integer field given
a fraction and a choice that is not an option are refused the same way. `decline` and `cancel`
carry no content. A number field's default is offered to the person only where the number the
server wrote is the number that was parsed: a whole number written with a point at or past 2^53 is
rounded by the parse, so none is offered for it and the person types the value.

A call to a server whose declaration asks for it ([SERVERS-31](mcp-servers.md#SERVERS-31)) also
carries the number of the run that makes it, in the `_meta` field of the call's own params. That is
a field of the request and no capability. A call to a server whose declaration does not ask
carries no `_meta`, and the handshake advertises no capability for the number.

`verified-by: bravebot_mcp::protocol::initialize_advertises_no_capabilities`
`verified-by: bravebot_mcp::protocol::initialize_advertises_elicitation_only_when_the_caller_opts_in`
`verified-by: bravebot_mcp::stdio::a_calls_total_time_in_forms_is_capped`
`verified-by: bravebot_mcp::stdio::an_answer_after_the_time_a_call_had_left_for_a_form_is_not_delivered`
`verified-by: bravebot_mcp::protocol::a_line_is_classified_by_its_method_and_its_id`
`verified-by: bravebot_mcp::protocol::call_params_carry_the_name_and_arguments`
`verified-by: bravebot_mcp::stdio::the_handshake_a_server_receives_names_elicitation_only_when_the_caller_opted_in`
`verified-by: bravebot_mcp::stdio::a_server_request_is_answered_with_its_own_id_while_the_call_waits`
`verified-by: bravebot_mcp::stdio::a_server_request_with_a_string_id_is_answered_with_that_string`
`verified-by: bravebot_mcp::stdio::any_other_server_request_is_refused_without_reading_its_parameters`
`verified-by: bravebot_mcp::stdio::an_elicitation_the_server_was_not_offered_is_cancelled_and_not_handed_on`
`verified-by: bravebot_mcp::stdio::a_server_request_between_calls_is_cancelled_and_the_server_is_not_left_waiting`
`verified-by: bravebot_mcp::stdio::the_read_before_a_call_takes_every_queued_line_and_stops_at_its_time`
`verified-by: bravebot_mcp::stdio::a_server_request_queued_before_a_call_is_cancelled_and_not_handed_to_its_handler`
`verified-by: bravebot_mcp::stdio::an_idle_reply_the_writer_refuses_fails_the_next_call_and_is_not_lost_silently`
`verified-by: bravebot_mcp::stdio::a_line_taken_after_the_clock_reached_the_deadline_is_not_acted_on`
`verified-by: bravebot_mcp::stdio::the_look_before_a_call_is_charged_to_the_calls_bound`
`verified-by: bravebot_mcp::stdio::an_elicitation_that_is_not_a_flat_form_is_cancelled_and_not_handed_on`
`verified-by: bravebot_mcp::elicitation::a_flat_form_of_the_five_kinds_is_read_with_its_required_flags_and_counts`
`verified-by: bravebot_mcp::elicitation::a_request_that_is_not_a_flat_form_of_the_known_kinds_is_not_a_form`
`verified-by: bravebot_mcp::elicitation::what_a_server_writes_in_words_decides_no_field`
`verified-by: bravebot_mcp::elicitation::a_server_word_is_drawn_without_control_or_hidden_characters`
`verified-by: bravebot_mcp::elicitation::a_server_word_is_cut_at_the_cap`
`verified-by: bravebot_mcp::elicitation::every_word_a_form_holds_is_labelled_untrusted_and_private`
`verified-by: bravebot_mcp::elicitation::typed_values_are_made_into_content_by_the_kind_of_each_field`
`verified-by: bravebot_mcp::elicitation::an_answer_that_does_not_fit_its_field_cannot_be_accepted`
`verified-by: bravebot_mcp::elicitation::a_whole_number_above_the_signed_range_is_sent_exactly`
`verified-by: bravebot_mcp::elicitation::a_whole_number_written_with_a_point_or_an_exponent_is_sent_exactly`
`verified-by: bravebot_mcp::elicitation::a_zero_or_a_cancelling_mantissa_is_sent_exactly_at_a_large_exponent`
`verified-by: bravebot_mcp::elicitation::an_exponent_at_the_end_of_the_signed_range_is_refused_and_does_not_panic`
`verified-by: bravebot_mcp::elicitation::a_decline_and_a_cancel_carry_no_content`
`verified-by: bravebot_mcp::elicitation::a_number_default_the_parse_has_rounded_is_not_offered`

<a id="MCP-5"></a>
### MCP-5: a failure is reported, never treated as an empty result

A server error, a tool-level error, a server that exits early, and a request not answered within
its bound ([SERVERS-15](mcp-servers.md#SERVERS-15)) are all reported as failures. A reply carrying no
JSON is nothing rather than an empty success.

A failure says whether a reply arrived, so that a caller can treat every reply alike whatever it
holds. A tool-level error, a JSON-RPC error and a reply this client cannot use are replies. A reply
cannot be used when it does not parse, holds neither a result nor an error, comes with an HTTP
status that is not a success or a redirect this client cannot follow, is a line past the bound
([MCP-13](#MCP-13)), or is an HTTP body the shared egress cap cut before this process read a byte
of it. The cap's own record of whether it cut the body
([NET-4](network-egress.md#NET-4), set before any UTF-8 conversion or JSON parsing of the body)
decides this on its own, checked before either: a capped reply is unusable whatever bytes happen to
sit before the cut, so a complete JSON-RPC result on an early line of a truncated SSE reply does
not make the call succeed. A server that could not be
started or written to, a connection closed before any reply, and a request not answered within its
bound are not replies. A call to a stdio server that is waiting for its reply ends at once with a
transport error when a write to the server has failed, whether the server is silent or keeps
writing other lines, and not at its bound. A plan run goes on after a reply and ends at a call that
got none ([MANIFEST-15](manifest.md#MANIFEST-15)).

**Why.** An error read as "no results" would have the planner conclude a thing does not exist when
the truth is that nobody asked successfully.

`verified-by: bravebot_mcp::stdio::a_server_error_is_reported`
`verified-by: bravebot_mcp::stdio::a_server_that_exits_early_is_an_error`
`verified-by: bravebot_mcp::stdio::a_failed_write_ends_a_request_while_the_server_keeps_writing_other_lines`
`verified-by: bravebot_mcp::stdio::a_call_to_a_server_that_closed_its_input_fails_when_the_write_fails_and_not_at_its_bound`
`verified-by: bravebot_mcp::stdio::a_tool_level_error_is_reported_as_a_failure`
`verified-by: bravebot_mcp::http::a_tool_level_error_is_reported_as_a_failure`
`verified-by: bravebot_mcp::protocol::a_tool_level_error_is_visible`
`verified-by: bravebot_mcp::protocol::an_error_response_parses`
`verified-by: bravebot_mcp::http::a_reply_with_no_json_is_none`
`verified-by: bravebot_mcp::stdio::a_call_not_answered_within_its_bound_is_a_timeout_naming_the_tool_and_the_bound`
`verified-by: bravebot_mcp::http::a_call_that_was_answered_is_told_from_one_that_was_not`
`verified-by: bravebot_mcp::stdio::a_result_of_the_wrong_shape_is_a_reply_and_not_a_transport_failure`
`verified-by: bravebot_mcp::http::a_reply_exactly_at_the_cap_succeeds`
`verified-by: bravebot_mcp::http::a_reply_one_byte_over_the_cap_is_unusable`
`verified-by: bravebot_mcp::http::a_truncated_reply_is_never_decoded_or_released`
`verified-by: bravebot_mcp::http::a_truncated_sse_reply_is_unusable_even_with_a_complete_result_before_the_cut`

<a id="MCP-6"></a>
### MCP-6: a tool result's text and pictures are taken, and every other part is left out and counted

Several text parts are joined. An `image` part is taken as a picture only where its `mimeType` is
one of `image/png`, `image/jpeg`, `image/gif` and `image/webp`, its `data` is base64 in its
canonical form, and it decodes to between one byte and 8 MiB, the size a picture read from a file
is held to. The picture is held as a `data:` URI this client writes under its own spelling of the
type, so it holds the base64 alphabet and its padding and nothing else the server wrote.

Every other part is left out and counted: an image that fails any of those, audio, an embedded
resource, a link, and a PDF however it arrives. The planner is told how many parts were left out as
a number, and is told nothing of what they were. What a part's `data` and `mimeType` hold is not an
error whatever the type of the value. A part whose `type` or `text` is not a string fails the whole
result. A result that failed carries its text only, and the messages of a prompt are text only
([MCP-11](#MCP-11)).

A picture is held in a slot of its own beside the text's, and takes the label the text takes
([MCP-1](#MCP-1)). It keeps that label where the person's declaration releases the text of the
result ([SERVERS-32](mcp-servers.md#SERVERS-32), [SERVERS-33](mcp-servers.md#SERVERS-33)): the
release covers the text only. It is quarantined whatever that label is, so the planner is given a reference
that names its type and size, which is the byte count of the `data:` URI it is held as. A processor
is given it as a picture, the planner is shown it only after `vet_content`
([VET-4](tools/vet-content.md#VET-4)), and `write_file` writes it as the file it encodes
([WRITE-9](tools/write-file.md#WRITE-9)). The person watching is shown rows saying what it is, how
many bytes it decodes to, the name it is held under and how to look at it, and none of its bytes
([VIEW-3](terminal-transcript.md#VIEW-3)). Which of the four types a server names,
whether it sends a text part, how many pictures it sends and how many parts are left out are the
choices of a server this clause leaves to it, and are recorded as the eighth of the Known costs in
[labels.md](labels.md).

**Why.** A page's screenshot is the result a browser tool exists to return, and it is a tool result
like any other: untrusted, and private because what the server read may be the person's own.
Dropping every part but text meant such a tool could not be offered at all. Taking a picture under
a closed list of types, a size cap and an encoding this client writes itself leaves a server no
string of its own anywhere in what is held, and leaves what a picture is allowed to reach to the
clauses that already say it.

`verified-by: bravebot_mcp::protocol::tool_result_text_is_joined`
`verified-by: bravebot_mcp::protocol::non_text_content_is_ignored`
`verified-by: bravebot_mcp::protocol::a_block_of_another_type_is_ignored_even_when_it_carries_text`
`verified-by: bravebot_mcp::protocol::an_image_part_of_a_listed_type_is_taken_as_a_picture`
`verified-by: bravebot_mcp::protocol::an_image_of_a_type_not_on_the_list_is_left_out_and_counted`
`verified-by: bravebot_mcp::protocol::a_part_that_is_neither_text_nor_a_picture_is_left_out_and_counted`
`verified-by: bravebot_mcp::protocol::data_that_is_not_canonical_base64_is_left_out_and_counted`
`verified-by: bravebot_mcp::protocol::a_picture_past_the_cap_is_left_out_and_one_at_it_is_taken`
`verified-by: bravebot_mcp::protocol::the_size_of_canonical_base64_is_the_size_it_decodes_to`
`verified-by: bravebot_mcp::protocol::what_a_blocks_data_or_media_type_holds_is_never_an_error`
`verified-by: bravebot_mcp::protocol::a_block_whose_type_or_text_is_not_a_string_fails_the_result`
`verified-by: bravebot_agent::mcp::a_picture_a_server_returns_is_never_shown_to_the_planner`
`verified-by: bravebot_agent::mcp::a_part_left_out_of_a_text_only_result_is_told_to_the_planner_as_a_count`
`verified-by: bravebot_agent::mcp::a_servers_picture_is_held_to_the_size_and_types_a_picture_from_a_file_is`
`verified-by: bravebot_agent::mcp::a_picture_a_server_returns_can_be_written_to_a_file_the_person_approves`

<a id="MCP-7"></a>
### MCP-7: the transport is parsed strictly

A request carries the protocol version, a notification has no id, and an HTTP reply framed as
server-sent events is unwrapped with the last payload winning.

`verified-by: bravebot_mcp::protocol::a_request_carries_the_jsonrpc_version`
`verified-by: bravebot_mcp::protocol::a_notification_has_no_id`
`verified-by: bravebot_mcp::protocol::a_successful_response_parses`
`verified-by: bravebot_mcp::protocol::a_tool_list_parses_with_schemas`
`verified-by: bravebot_mcp::http::an_sse_framed_reply_is_unwrapped`
`verified-by: bravebot_mcp::http::the_last_sse_payload_wins`
`verified-by: bravebot_mcp::http::plain_json_is_extracted_as_is`
`verified-by: bravebot_mcp::http::whitespace_around_json_is_tolerated`
`verified-by: bravebot_mcp::http::a_server_records_its_configuration`

<a id="MCP-8"></a>
### MCP-8: a failure's own text is written here, and what a server wrote is shown to a person or not at all

The text of every failure a server can cause is structure this process chose or the protocol
numbered: the tool a call was made to, the method that was put, and the code a rejection carries.
Where a failure is reported outside a call, such as a handshake or a listing, that text is shown
to the person watching. The diagnostic log records only which kind of failure it was. The sentence
a planner is told when a server replied and the reply is not a result is one of two sentences this
process wrote, chosen by which kind of reply it was (a JSON-RPC rejection, or a reply this client
cannot use), and it holds the name of the tool the planner called and nothing else. A code a server
chose, an HTTP status it answered with and a byte count of its reply are numbers the server
picked, so none of them is in it. A reply the shared egress cap cut ([MCP-5](#MCP-5)) is one of the
two sentences for the same reason, and carries no count either: how far past the cap the body went
is this process's own measurement, read only to decide the reply is unusable, not a number put in
anything the planner is sent.

A tool that ran and reported failure also carries the server's account of why, as labelled
content, and reading that account takes the release that puts content on a screen, so it reaches
the person watching and never a message the planner is sent. No other failure holds what a server
wrote at all. The `message` beside a JSON-RPC error is not deserialised, so there is no field
holding it. A reply this client will not parse is reported as what was being read and which of the
parser's four kinds of failure it was, not as the parser's own sentence, which quotes the value it
rejected.

**Why.** An error's text is the part of a failure a caller formats into whatever it is building,
including a message the planner is sent, which is the context a hostile server exists to reach. A
server composes `error.message` freely, with nothing in the protocol constraining it, and a
parser's sentence quotes bytes the server chose, so both are a server's prose wearing this
process's words. A tool's account is kept, under a label, because a tool failure is the one whose
explanation is usually a person's own server and there is a person on the screen to read it.

What a stdio server writes to its standard error is neither a failure nor a reply, and it goes
where the caller launching the server sends it. Every front end sends it nowhere
([SERVERS-25](mcp-servers.md#SERVERS-25)), because a terminal acts on the escape sequences in it. It
is never read by this process, so it reaches no message the planner is sent. The two streams the
protocol runs over are pipes whatever the caller chose.

**A known cost.** A server that fails for a reason only its own sentence gives reports, outside a
call, a code and a method and nothing else, and a reply this client rejects reports which kind of
malformed it was and not where. Carrying either under a label instead would put it behind the
release a tool result's account is behind, where nobody is watching a handshake or a tool listing.
A server's own diagnostics are discarded as well, so a server that fails outside a call says only
what its failure's code and method say. The sentence a call's failure puts in front of the planner
leaves the code out, so a code a server chose is read only where a failure is reported before any
call, such as a handshake or a listing.

`verified-by: bravebot_mcp::lib::a_failing_tools_detail_stays_out_of_the_error_message`
`verified-by: bravebot_mcp::lib::a_server_failure_reports_the_method_and_the_code`
`verified-by: bravebot_mcp::lib::a_rejected_reply_is_reported_as_a_kind_and_not_the_parsers_sentence`
`verified-by: bravebot_mcp::protocol::an_error_response_parses`
`verified-by: bravebot_mcp::stdio::a_tool_level_error_is_reported_as_a_failure`
`verified-by: bravebot_mcp::stdio::a_server_error_is_reported`
`verified-by: bravebot_mcp::http::a_tool_level_error_is_reported_as_a_failure`
`verified-by: bravebot_mcp::http::a_server_failure_names_the_method_and_not_the_servers_words`
`verified-by: bravebot_mcp::http::a_rejected_reply_names_what_was_read_and_not_the_servers_words`
`verified-by: bravebot_agent::mcp::a_reply_that_is_not_a_result_is_told_in_one_of_two_fixed_sentences`
`verified-by: bravebot_agent::mcp::a_code_or_a_status_a_server_chose_never_reaches_the_planner_over_http`
`verified-by: bravebot_agent::mcp::a_code_a_server_chose_never_reaches_the_planner_over_stdio`
`verified-by: bravebot_agent::mcp::a_byte_count_a_server_chose_never_reaches_the_planner_over_http`
`verified-by: bravebot_agent::mcp::a_line_a_local_server_wrote_that_cannot_be_read_is_told_in_the_fixed_sentence`
`verified-by: bravebot_agent::mcp::a_truncated_http_reply_is_told_in_the_fixed_sentence_and_not_as_a_byte_count`
`verified-by: bravebot_mcp::stdio::a_servers_diagnostics_go_where_its_caller_sent_them`
`verified-by: bravebot_cli::running::a_session_in_lines_shows_nothing_a_servers_stderr_writes`
`verified-by: bravebot_cli::running::a_one_shot_run_shows_nothing_a_servers_stderr_writes`
`verified-by: bravebot_cli::terminal_modes::the_interface_that_draws_shows_nothing_a_servers_stderr_writes`
`verified-by: bravebot_tui::mcp_command::reconnect_draws_nothing_a_servers_stderr_writes_and_shows_a_failed_handshake`
`verified-by: bravebot_ui_bridge::servers::the_desktop_bridge_shows_nothing_a_servers_stderr_writes`
`verified-by: bravebot_sandbox::openshell::a_discarded_stderr_is_the_null_device_for_the_program_in_the_sandbox`

<a id="MCP-9"></a>
### MCP-9: a stdio server is started with none of this process's environment

The environment this process holds is emptied before a server starts, on every platform. What the
server receives is the variables its caller hands it and nothing else, which is the variables its
declaration names and a `HOME` naming a directory of the server's own
([SERVERS-10](mcp-servers.md#SERVERS-10)).

**Why.** A server is code we did not write, and a credential this process authenticates with sits
in a variable rather than in a file, so confinement over paths withholds none of it. A program
`run` starts keeps the rest of the environment because a person typed the line and it is meant to
behave as their own terminal does ([tools/run.md](tools/run.md)); nobody types a server, so there
is no such expectation to meet here. The launch asks for an empty environment rather than leaving
the answer to whichever backend confines the process, so both platforms hand a server the same
nothing.

A server that reads a variable to work at all names it in its declaration, and receives that one,
with the value this process holds for it at launch: a command resolved through `PATH` names `PATH`,
and a server wanting a token of a person's own names the variable holding it. That is
[SERVERS-10](mcp-servers.md#SERVERS-10), and it is why handing a server a variable is a caller's
statement of which ones rather than a switch that restores them all.

`verified-by: bravebot_mcp::stdio::a_server_does_not_receive_this_processes_environment`
`verified-by: bravebot_mcp::stdio::a_server_receives_the_variables_it_was_handed_and_no_others`

<a id="MCP-10"></a>
### MCP-10: a server's prompts are asked for only where it declared them, drawn for a person, and never offered to the planner

A server that said in its handshake that it has prompts is asked for them, a page at a time as its
tools are. The list is drawn as a tool list is. Each prompt is its word, its description cleaned of
every control character and every character that reorders or hides text and cut at the length a
tool's is, and its arguments by name with whether each is required, and nothing else the server
sent: what an argument's own description says is dropped. A prompt is refused, and counted without
being named, where its word is not one a tool may be named (letters, digits, `-` and `_`), where
its word is listed twice, and where its arguments cannot be read as a list of names. The list is
labelled untrusted and public.

The list is for a person's screen. Nothing of it is in the tools the planner is offered, in the
list a person is asked to vouch for ([mcp-servers.md](mcp-servers.md)), or in any message the
planner is sent.

A server that did not declare prompts is sent no request for them and offers none. The declaration
is an object, as the protocol writes it. Where one that declared them rejects the request with a
protocol error, it is kept for its tools with no prompts and the person is told, without what the
server wrote beside the error. Any other failure of the request is a failure of its handshake, as
a failure to list its tools is (MCP-5), since a request that ran out of time stopped the process.
A list that held entries the client refused says how many.

**Why.** A prompt's word and description are a server's words, and a menu is where a sentence
composed as an instruction is read as one by whoever is choosing. The word is one a tool may be
named for that reason, and the sentence is cleaned and cut. The declaration is what the protocol
has a server make before a client asks, and it is what keeps a request away from a server that has
no such method: a stdio server may never answer a method it does not have, and a request that is
not answered stops the process and takes the server's tools with it.

`verified-by: bravebot_mcp::stdio::a_server_that_declares_prompts_lists_them`
`verified-by: bravebot_mcp::stdio::a_server_that_declares_no_prompts_is_not_asked_for_any`
`verified-by: bravebot_mcp::http::a_prompt_text_is_labelled_untrusted_and_private`
`verified-by: bravebot_mcp::http::a_remote_server_that_declares_no_prompts_is_not_asked_for_any`
`verified-by: bravebot_mcp::protocol::a_prompt_list_is_content_and_is_not_printed`
`verified-by: bravebot_mcp::protocol::a_prompt_word_that_is_not_a_function_name_is_refused_and_counted`
`verified-by: bravebot_mcp::protocol::a_prompt_word_listed_twice_is_refused_both_times`
`verified-by: bravebot_mcp::protocol::a_prompts_arguments_are_drawn_as_names_and_whether_they_are_required`
`verified-by: bravebot_mcp::protocol::a_prompt_list_in_pages_is_read_whole`
`verified-by: bravebot_mcp::protocol::a_server_declares_prompts_in_its_handshake`
`verified-by: bravebot_agent::servers::a_remote_server_that_declares_prompts_is_started_with_them_and_the_refused_are_counted`
`verified-by: bravebot_agent::servers::a_remote_server_that_rejects_its_prompt_list_is_kept_for_its_tools_and_the_person_is_told`
`verified-by: bravebot_agent::servers::a_local_server_that_declares_prompts_is_started_with_them`
`verified-by: bravebot_agent::mcp::a_prompt_list_reaches_a_screen_and_never_the_planner`

<a id="MCP-11"></a>
### MCP-11: a prompt a person runs is fetched with the arguments they typed, and its text is untrusted and private

A prompt is fetched when a person runs it ([commands.md](commands.md)). The request carries its
name and the arguments the person typed, as strings, and nothing a server listed: the name and the
arguments are the person's words and the list decides neither. The call needs the capability a
tool call needs (MCP-2), and a `deny` rule that covers the server and the word refuses it before
anything is sent, as it refuses a tool call.

The text of the messages is labelled as a tool's result is (MCP-1): untrusted, and private, because
what a server read to compose it may be the person's own. The role a message says it was written
as is not read, so a message a server dresses as the assistant's is the same text. Only text
content is taken, joined in order as a tool result's text is (MCP-6), and a picture in a prompt is
not taken. A result with no text content, one
of pictures and embedded resources alone, is a failure and not an empty prompt (MCP-5). A rejection
is reported as the method and the code, and a reply this client will not parse as what was being
read (MCP-8). The planner is not told that code (MCP-8).

Nobody is asked before the request. The line that runs the prompt is the person's own and holds the
arguments, which are what the server is sent. Choosing to run a prompt does not vouch for what it
says: the planner is given a reference to the text and never the text.

**Why.** A prompt's text is a server's output, and it is the kind of output written to be read as
instructions, so what it is labelled cannot depend on who asked for it. Asking the person again
would put a question in front of a line they had just sent, with nothing to add to what the line
says.

`verified-by: bravebot_mcp::stdio::a_prompt_text_is_labelled_untrusted_and_private`
`verified-by: bravebot_mcp::http::a_prompt_text_is_labelled_untrusted_and_private`
`verified-by: bravebot_mcp::stdio::getting_a_prompt_without_the_capability_is_refused`
`verified-by: bravebot_mcp::http::getting_a_remote_prompt_without_the_capability_is_refused`
`verified-by: bravebot_mcp::stdio::a_prompt_the_server_rejects_is_reported_as_the_method_and_the_code`
`verified-by: bravebot_mcp::protocol::prompt_text_is_joined_from_text_content_only`
`verified-by: bravebot_mcp::protocol::a_prompt_result_with_no_text_says_so`
`verified-by: bravebot_mcp::stdio::a_prompt_with_no_text_is_a_failure_and_not_an_empty_prompt`
`verified-by: bravebot_mcp::http::a_remote_prompt_with_no_text_is_a_failure_and_not_an_empty_prompt`
`verified-by: bravebot_mcp::protocol::get_params_carry_the_name_and_string_arguments`
`verified-by: bravebot_agent::mcp::a_prompt_a_person_ran_reaches_the_server_with_their_arguments_and_the_planner_gets_a_reference`
`verified-by: bravebot_agent::mcp::a_prompt_the_server_rejects_is_said_and_not_guessed_at`
`verified-by: bravebot_agent::mcp::a_rule_that_denies_a_name_refuses_the_prompt_before_anything_is_sent`

<a id="MCP-12"></a>
### MCP-12: a local server that announces a change to its tools has its list read again and put to a person as a first list is

A stdio server that declared `capabilities.tools.listChanged` as `true` in its handshake may write
`notifications/tools/list_changed`, a message with that method and no id, at any time. Where one is
seen, whether while a request was waiting for its reply or between two requests, the next turn the
person asks for reads `tools/list` again, applies the filters the declaration gave, records in the
trail that the server announced a change, and says so to the person. None of the server's tools is
offered until the list it gives now is put to the person and vouched for, whatever was answered
about the list before it ([SERVERS-8](mcp-servers.md#SERVERS-8)). A list that cannot be read offers
none of the server's tools. A server that did not declare it is not read as having announced a
change, whatever it writes.

A server whose declaration releases its results ([SERVERS-32](mcp-servers.md#SERVERS-32),
[SERVERS-33](mcp-servers.md#SERVERS-33)) has none of them released from the time the list is read
again until the person has vouched for the new list, since the release stands only while the list
is the one the person vouched for.

The notice's parameters are not read. The one bit taken from it is that the method was named, which
only ever brings forward a question the person would be asked about a new server anyway. An event
notification ([MCP-17](#MCP-17)) is a different method and is not this notice.

**Why.** What a person vouched for was a list as it stood, and a changed list is a different one. A
tool a server added or redescribed after the vouch must not reach the planner under it. The earlier
answer is not carried over by comparing the two lists, since that comparison would be a decision
taken from the server's bytes ([LABEL-8](labels.md#LABEL-8)).

**A known cost.** A remote server is not read this way. Its requests are one POST each and no
stream is held open between them, so a notice has nowhere to arrive, and for the same reason a remote
server cannot ask the person for input ([SERVERS-28](mcp-servers.md#SERVERS-28)) or leave an event
([SERVERS-29](mcp-servers.md#SERVERS-29)). A prompt a server adds after it
starts is not offered until it starts again, whether or not it announces the change. It is started
holding the declaration's filters as a local one is, so a list read again for it would be held to
them.

`verified-by: bravebot_mcp::stdio::a_tool_list_change_the_server_announced_is_found_once_and_the_list_read_again`
`verified-by: bravebot_agent::mcp::a_trusted_servers_result_is_not_released_once_its_tool_list_changed_after_it_was_read`
`verified-by: bravebot_agent::mcp::a_tool_list_that_cannot_be_read_again_offers_none_of_the_servers_tools`
`verified-by: bravebot_mcp::stdio::a_notice_from_a_server_that_did_not_declare_it_is_ignored`
`verified-by: bravebot_mcp::protocol::a_server_declares_tool_list_changes_in_its_handshake`
`verified-by: bravebot_mcp::protocol::only_a_message_with_the_method_and_no_id_is_the_notice`
`verified-by: bravebot_agent::mcp::a_tool_list_the_server_announced_a_change_to_is_put_to_the_person_again_before_it_is_offered`
`verified-by: bravebot_agent::mcp::a_tool_list_read_again_after_a_change_is_held_to_the_declarations_filters`
`verified-by: bravebot_agent::servers::a_remote_server_is_started_holding_the_filters_its_declaration_gave`

<a id="MCP-13"></a>
### MCP-13: a line a stdio server writes is read up to a bound, and a longer one is a failure

A reply is one line, and the reader holds a line no longer than 16 MiB, newline not counted. A longer
line is a failure in this client's words, which quote nothing of it, and the reader stops there: the
rest of that line and every line after it are not read. A request made after it fails the same way,
since nothing more is read from that server, and both are told as a reply this client could not use
([MCP-5](#MCP-5)).

**Why.** A server chooses how long its line is, and a reader that holds a whole line holds whatever
it is sent. The bound is above the largest reply a tool can return that this client takes: a picture
at the cap ([MCP-6](#MCP-6)) is a little over 11 MB of base64.

`verified-by: bravebot_mcp::stdio::a_line_up_to_the_limit_is_read_whole`
`verified-by: bravebot_mcp::stdio::a_line_past_the_limit_is_a_failure_and_the_reader_stops_there`
`verified-by: bravebot_mcp::stdio::a_reply_line_past_the_bound_is_a_failure_and_is_not_held`
`verified-by: bravebot_mcp::stdio::a_line_that_could_not_be_used_is_remembered_by_a_look_made_between_requests`

<a id="MCP-14"></a>
### MCP-14: an argument a person declared as taking a choice is filled from a choice by one gate, after the person answers the call

A server's declaration may name a tool and one of its arguments as taking a choice
([SERVERS-22](mcp-servers.md#SERVERS-22)). A declaration naming an earlier version's argument for
the same choice is read as naming the current one too, where the live schema already lists it
([SERVERS-22](mcp-servers.md#SERVERS-22)). A turn is offered `<argument>_ref`, a string naming a
reference, beside that argument, and the argument is not required of it. Where the server lists the
tool with an argument of that name itself, the argument is not offered as a choice for that tool, the
server's own argument is offered as it listed it, and a call that gives it is sent as written
([SERVERS-22](mcp-servers.md#SERVERS-22)). A plan is offered the
tool's own arguments and no `<argument>_ref` ([MANIFEST-15](manifest.md#MANIFEST-15)). A call that
names the reference is accepted only from a context that has met nothing untrusted and only for a
choice nobody has spent ([LABEL-5](labels.md#LABEL-5), [PROC-16](processors.md#PROC-16)). It is
refused, with nobody asked, where the argument is also written out and where more than one choice is
named.

The call is put to the person before the number is carried, whatever a rule, a standing answer or a
mode says ([SERVERS-21](mcp-servers.md#SERVERS-21)). The question draws the argument as the number
and which reference it came from. Where the person answers yes, one gate of the policy layer
consumes the endorsement that answer minted for the tool, refuses arguments that were written in a
context that has met untrusted content or that are private, spends the choice, and hands the number
on as a value that one function of the transport crate can open. That function writes it into the
call as a JSON integer at the declared name and removes `<argument>_ref`. A call whose other
arguments are private is asked about and refused after the answer, and sends nothing. Where the
person answers no, or nobody can be asked, nothing is carried and the choice is not spent. A call
refused for any reason before the gate spends the choice leaves it as it was.

**Why.** The arguments of a call are the planner's own words ([SERVERS-7](mcp-servers.md#SERVERS-7)),
and this process reads none of a processor's answer. The number is a labelled byte in the slot
store, an opaque value in the gate that carries it, and digits on the screen of the person asked,
and nothing compares it. The gates that release it are counted in [labels.md](labels.md), and the
function that writes it into a call is in the transport crate, which is not the driver, so a second
place that fills an argument from a choice is a moved count or a line in a diff.

`verified-by: bravebot_core::policy::carry_a_choice_consumes_the_endorsement_spends_the_choice_and_refuses_before_spending`
`verified-by: bravebot_core::policy::the_trail_of_carrying_a_choice_is_the_same_for_every_number_and_holds_no_digit`
`verified-by: bravebot_core::policy::a_choice_is_drawn_as_digits_to_the_person_and_only_while_it_can_fill_a_call`
`verified-by: bravebot_core::slot::a_choice_is_read_without_being_used_and_used_once`
`verified-by: bravebot_mcp::protocol::a_choice_replaces_the_ref_with_the_integer_and_nothing_else`
`verified-by: bravebot_mcp::protocol::a_choice_is_named_by_its_argument_and_ref`
`verified-by: bravebot_agent::browser_group_servers::a_choice_fills_only_the_argument_the_declaration_named`
`verified-by: bravebot_agent::browser_group_servers::an_undeclared_tool_sends_a_ref_argument_as_written`
`verified-by: bravebot_agent::browser_group_servers::a_server_that_lists_the_second_name_of_a_choice_itself_keeps_that_argument`
`verified-by: bravebot_agent::browser_group_servers::an_old_declarations_element_number_choice_still_fills_chosen_number_ref`
`verified-by: bravebot_agent::browser_group_servers::an_old_schemas_chosen_number_ref_is_sent_as_written_and_not_filled`
`verified-by: bravebot_agent::browser_group_servers::a_server_under_another_alias_sends_chosen_number_ref_as_written`
`verified-by: bravebot_agent::browser_group_servers::a_declared_tool_outside_the_legacy_table_sends_chosen_number_ref_as_written`
`verified-by: bravebot_agent::browser_group_servers::a_server_that_lists_chosen_number_ref_itself_keeps_that_argument`
`verified-by: bravebot_agent::browser_group_servers::a_choice_call_is_refused_and_sends_nothing_where_the_argument_is_also_written_out`
`verified-by: bravebot_agent::browser_group_servers::a_choice_call_is_refused_and_sends_nothing_where_another_argument_is_private`
`verified-by: bravebot_agent::browser_group_servers::a_choice_call_is_refused_and_sends_nothing_where_the_context_has_met_untrusted_content`
`verified-by: bravebot_agent::browser_group_servers::a_spent_choice_cannot_fill_a_second_call`
`verified-by: bravebot_agent::browser_group_servers::a_refused_call_does_not_spend_the_choice`
`verified-by: bravebot_agent::browser_group_servers::a_no_to_the_question_does_not_spend_the_choice`
`verified-by: bravebot_agent::browser_group_servers::the_question_draws_the_number_and_where_it_came_from`
`verified-by: bravebot_agent::browser_group_servers::no_denial_or_sentence_to_the_planner_holds_a_digit`
`verified-by: bravebot_agent::browser_group_servers::whatever_the_processor_answered_the_driver_makes_the_same_calls`
`verified-by: bravebot_agent::browser_group_servers::neither_a_rule_nor_bypassing_answers_a_call_with_a_choice`
`verified-by: bravebot_agent::browser_group_servers::a_run_with_nobody_to_ask_refuses_a_call_with_a_choice`
`verified-by: bravebot_agent::browser_group_servers::a_delegate_is_refused_a_call_with_a_choice_with_nobody_asked`
`verified-by: bravebot_agent::manifest_server_calls::a_plan_cannot_name_a_choice`
`verified-by: by-construction (Carried implements no comparison, Hash, Display, conversion to an integer, Deref or AsRef and shows only that a number is there in Debug, so the one thing a caller can do with it is move it into bravebot_mcp::protocol::with_choice; the compile_fail doctests on Carried in crates/core/src/policy.rs pin each of them, and labels.md pins the uses of Carried::into_wire, one of them outside the policy layer, in with_choice)`

<a id="MCP-15"></a>
### MCP-15: a reply the server did not report as failed is described as having reported no failure

The sentence the planner reads beside a quarantined reply to a tool call, and the origin drawn beside
it on the screen and in a plan run, says `what <alias>:<tool> returned with no failure reported` where
the call ended in an answer, and `what <alias>:<tool> said about its failure` where the server marked
the result as an error ([MCP-5](#MCP-5)). It is built from the alias and the tool name the person
read on the list ([SERVERS-7](mcp-servers.md#SERVERS-7)) and from which of the two the transport
settled from the protocol's own error flag. Nothing the server wrote is in it, and the two readings
are the existing split of the call's outcome, so no branch is added on the bytes of a reply.

It says the server reported no failure. It does not say the effect happened, because the flag is the
only fact the driver has about the call. A reply that could not be used, and a call that got no reply,
are described by the driver's own sentences ([MCP-8](#MCP-8)).

**Why.** A planner that makes several writes cannot tell a completed call from a failed one without
reading the reply, and a reply is not read unless a person or a check lets it through.

`verified-by: bravebot_agent::mcp::a_reply_with_no_failure_reported_says_so_and_a_failed_one_does_not`
`verified-by: bravebot_agent::mcp::a_picture_a_server_returns_is_never_shown_to_the_planner`
`verified-by: bravebot_agent::browser_group_servers::what_a_tool_of_input_answers_is_a_reference_and_the_planner_never_holds_it`

<a id="MCP-16"></a>
### MCP-16: a server's tool is offered a boolean `read`, which is the planner's and is never sent to the server

A turn whose tool list holds `vet_content` is offered `read`, a boolean, beside the arguments each
server tool lists, and asks with `read: true` for the reply in the result of the call
([VET-6](tools/vet-content.md#VET-6)). A turn whose list does not hold `vet_content` is not offered
it, as a delegate is not, and a `read` that a call gives there is sent to the server as written.
A plan is offered the tool's own arguments and no `read`
([MANIFEST-15](manifest.md#MANIFEST-15)).

The argument is removed from the call before it reaches the server, so a server never receives a
`read` the planner wrote for the driver. Where the server lists an argument named `read` itself, the
argument is the server's: the tool is offered it as the server listed it, it is not offered as a
request to release the reply, a call that gives it is sent as written, and the reply stays behind its
reference as [MCP-1](#MCP-1) has it. That is the same rule [MCP-14](#MCP-14) applies to a name the
server listed for itself, for the same reason: the name is the server's to define. A `read` that is
neither `true` nor `false` is refused before the call is made, nobody is asked, and nothing is
sent. Absent and null are `false`.

Whether the reply is released in the result, and what the result holds where it is not, are
[VET-6](tools/vet-content.md#VET-6)'s. A reply the server marked as a failure ([MCP-5](#MCP-5)) is
released the same way, and a picture is not ([VET-4](tools/vet-content.md#VET-4)).

A server whose declaration releases the text of its results ([SERVERS-32](mcp-servers.md#SERVERS-32),
[SERVERS-33](mcp-servers.md#SERVERS-33)) is released on the person's declaration and not on `read`.
`read` is neither needed nor looked at for such a result. A delegate has no `vet_content` and no
`read`, so a result of such a server that is not released stays a reference the delegate cannot
read, and one that is released is shown to it as it is to the turn.

**Why.** A name the planner writes for the driver must not be mistaken for an argument of the
server, and an argument the server defined must not be taken from it. The manifest path
(`crates/agent/src/server_calls.rs`) presents no reply to the planner, so it takes no `read`.

`verified-by: bravebot_agent::mcp::a_servers_tool_called_with_read_in_bypass_is_answered_in_the_same_result`
`verified-by: bravebot_agent::mcp::a_servers_tool_called_with_read_in_bypass_hands_the_planner_an_injected_answer_and_nothing_follows`
`verified-by: bravebot_agent::mcp::a_servers_tool_called_without_read_never_shows_the_planner_an_injected_answer_whatever_it_asks_for`
`verified-by: bravebot_agent::mcp::a_servers_tool_called_without_read_in_bypass_still_comes_back_as_a_reference`
`verified-by: bravebot_agent::mcp::a_servers_own_read_argument_is_the_servers_and_asks_for_nothing_to_be_released`
`verified-by: bravebot_agent::mcp::a_servers_tool_called_with_a_read_that_is_not_a_boolean_is_refused_before_the_server_is_called`
`verified-by: bravebot_agent::mcp::a_servers_failed_result_called_with_read_in_bypass_is_answered_in_the_same_result`
`verified-by: bravebot_agent::mcp::a_turn_without_vet_content_is_offered_no_read_on_a_servers_tool`

<a id="MCP-17"></a>
### MCP-17: a local server that a person listed senders for may leave events, which are held as quarantined text and start nothing

A stdio server whose declaration lists senders ([SERVERS-29](mcp-servers.md#SERVERS-29)) may write a
notification with the method `notifications/event` and no id at any time, while a request of this
process waits or between two requests. Its `params` are an object holding a string `sender` and a
string `text`. The handshake advertises nothing for it ([MCP-4](#MCP-4)): the declaration is where
the person said the server may.

The line is classified by its method and its id and by nothing else in it, as every line is
([MCP-4](#MCP-4)). The same method with an id is a request, is answered as an unknown method is, and
is counted dropped. An event is taken only from a stdio server whose declaration lists at least one
sender, only after its handshake, and only while this process has that server running. A server that
lists no sender is not listened to: nothing it writes is held or counted. A remote server is never
listened to, and a server in an OpenShell sandbox is refused a declaration that lists senders, so an
event comes only from a local server this process started itself.

An event is held only where its sender equals a listed sender, whole, byte for byte and with case
kept, and where it is within the bounds. Each of these is an event this process drops and counts as
one integer, and the count names no sender and holds no byte of the event:

- the sender is not on the list;
- the sender and the text together are more than 16 KiB (16384 bytes). The event is refused whole
  and is not cut. One of exactly 16 KiB is held;
- 8 events are already held for that server. The oldest are kept and the new one is dropped;
- the params are not an object holding a string `sender` and a string `text`.

The comparison and the two bounds are made in `StdioServer::note` in the transport crate, which
holds no `declassify` and is not the driver. That is the twelfth entry of the Known costs in
[labels.md](labels.md). What the driver does with an event depends on the server's alias and on the
counts alone.

An event is held as two `Labelled` strings, the sender and the text, both under the label the
capability gives a result ([MCP-1](#MCP-1)): untrusted and private. A declaration that releases the
text of a server's tool results ([SERVERS-32](mcp-servers.md#SERVERS-32),
[SERVERS-33](mcp-servers.md#SERVERS-33)) does not release an event: it covers the text of a tool's
result and nothing else. The sender is the server's word
and is carried beside the text. It is in no label and in no sentence this process writes. The agent
keeps each event's text in a quarantined slot of its own and the sender beside it, in memory only.
Nothing is written to the session's record or to the state directory, and what is held is lost when
the process ends.

No event starts a turn and none is added to a conversation. A person is told one fixed sentence per
look that names the alias the person gave the server and a number, and the hint line says the same
([SERVERS-29](mcp-servers.md#SERVERS-29), [LOOP-13](loop.md#LOOP-13)). Two events of one server with
different words, senders and lengths give the same sentence. An event is read only when a person asks
with `/event <server> <question>`, or where a rule the person wrote names the server and the question
([PERM-1](permissions.md#PERM-1)). The reading is a processor over that event's slot, with a fixed
question from a closed set and no capability ([PROC-17](processors.md#PROC-17)), and the planner is
told only the same sentence whatever the answer was. Replying through the server is an ordinary call
to one of its tools, put to the person under [SERVERS-7](mcp-servers.md#SERVERS-7): its routing field
is the alias and the tool, and no destination is a routing field.

**Why.** A server writes when it likes, and text another party wrote to a server is the kind of
content written to be read as instructions. Holding it in a slot, counting what is refused, and
letting the screen and the planner receive an alias and a number keeps its words from either, as a
tool result's are ([MCP-1](#MCP-1)). Deciding what to hold from a list the person wrote, in the
transport crate and by an exact comparison, takes no decision from the server's words into the
driver. A bound of 8 events and 16 KiB each keeps a server that floods its pipe from growing memory,
and a count of what was dropped tells the person that something was refused without saying what.

**Known costs.** A remote server and a server in an OpenShell sandbox never leave events, for the
reason [MCP-12](#MCP-12) gives for notices. An event is seen only when the pipe is read: while a
call to that server waits, at the start of a turn's reading of its servers, and where the terminal
client looks between turns ([SERVERS-29](mcp-servers.md#SERVERS-29)). The reader holds 16 lines
ahead of this process, so a server that writes faster than that waits on its own pipe.

`verified-by: bravebot_mcp::stdio::an_event_from_a_listed_sender_is_held_untrusted_and_private_while_a_call_waits_and_between_calls`
`verified-by: bravebot_mcp::stdio::a_server_whose_declaration_lists_no_sender_has_no_event_held_or_counted`
`verified-by: bravebot_mcp::stdio::a_request_with_the_event_method_and_a_malformed_notification_are_dropped_and_counted`
`verified-by: bravebot_mcp::stdio::a_request_with_the_event_method_is_answered_method_not_found`
`verified-by: bravebot_mcp::stdio::an_event_from_a_sender_that_is_not_listed_is_dropped_and_counted_and_nothing_else_is_kept`
`verified-by: bravebot_mcp::stdio::an_event_past_the_size_bound_is_refused_whole_and_one_at_it_is_kept_whole`
`verified-by: bravebot_mcp::stdio::events_past_the_depth_are_dropped_and_counted_and_a_flood_does_not_stall_the_call`
`verified-by: bravebot_agent::mcp::an_event_is_held_as_the_capabilitys_label_and_told_in_one_sentence_whatever_it_says`
`verified-by: bravebot_agent::mcp::no_byte_of_an_event_reaches_a_sentence_the_trail_the_log_or_a_file`
`verified-by: bravebot_agent::mcp::events_past_eight_waiting_are_dropped_and_counted_and_the_queue_does_not_grow`
`verified-by: bravebot_agent::mcp::an_event_written_between_calls_is_found_without_a_call`
`verified-by: bravebot_agent::mcp::an_event_a_server_wrote_during_a_call_is_held_as_a_count_and_starts_nothing`
`verified-by: bravebot_agent::mcp::a_reply_to_an_event_is_an_ordinary_call_put_to_the_person`

<a id="MCP-18"></a>
### MCP-18: an unpaired UTF-16 surrogate escape in a server's JSON is read as U+FFFD

Every line and payload a server wrote that this process parses as JSON (a stdio reply, an HTTP
reply or its SSE payload, a classified line, an event, and an `elicitation/create` request) goes
through one lexical pass first. The pass rewrites a `\uXXXX` escape inside a string as the UTF-8
bytes of U+FFFD only where it names a high surrogate (`D800`-`DBFF`) with no low surrogate
(`DC00`-`DFFF`) immediately after it, or a low surrogate reached on its own. A valid pair, every
other escape, and every byte outside a string are unchanged, so a document that would otherwise
parse unchanged still does, and the pass changes nothing about which payload an SSE reply's last
line is ([MCP-7](#MCP-7)). A document malformed for any other reason still fails exactly as it did
([MCP-5](#MCP-5), [MCP-8](#MCP-8)).

**Why.** A server's reply is third-party text, and a string cut mid-character, such as a tool
description truncated inside an emoji, writes an escape `serde_json` refuses outright. A strict
parse fails the whole reply on that one cut character, and a line `classify` cannot read is matched
to no call, so the call waits for a reply it was already sent until its own bound. Reading the one
malformed escape as the character it decodes to elsewhere keeps the rest of the document, and
everything this process already does with it, exactly as it was.

**Known cost.** The decision of which `\uXXXX` escape is a surrogate, and whether the one after it
completes a pair, is taken from the server's own bytes, in `bravebot-mcp`, which is not the driver
([reviewing-for-the-rule.md](../development/reviewing-for-the-rule.md)). It decides nothing but
which three bytes replace six: no comparison downstream, no label and no routing decision reads
whether a replacement was made ([LABEL-5](labels.md#LABEL-5)).

`verified-by: bravebot_mcp::protocol::a_lone_high_surrogate_in_a_string_decodes_as_the_replacement_character`
`verified-by: bravebot_mcp::protocol::a_lone_low_surrogate_in_a_string_decodes_as_the_replacement_character`
`verified-by: bravebot_mcp::protocol::a_lone_high_surrogate_at_the_end_of_a_string_decodes_as_the_replacement_character`
`verified-by: bravebot_mcp::protocol::a_valid_surrogate_pair_decodes_to_its_character_unchanged`
`verified-by: bravebot_mcp::protocol::a_pair_followed_by_an_unrelated_low_surrogate_leaves_the_pair_intact`
`verified-by: bravebot_mcp::protocol::a_high_surrogate_followed_by_an_unrelated_escape_is_unpaired`
`verified-by: bravebot_mcp::protocol::ordinary_escapes_and_non_string_structure_survive_the_tolerant_pass_unchanged`
`verified-by: bravebot_mcp::protocol::a_line_with_a_lone_surrogate_elsewhere_is_still_classified_by_its_method_and_id`
`verified-by: bravebot_mcp::protocol::a_reply_whose_result_holds_a_lone_surrogate_decodes_instead_of_failing`
`verified-by: bravebot_mcp::protocol::malformed_json_other_than_a_lone_surrogate_still_fails_to_decode`
`verified-by: bravebot_mcp::protocol::event_params_reads_a_lone_surrogate_in_the_text_as_the_replacement`
`verified-by: bravebot_mcp::elicitation::a_lone_surrogate_in_the_message_decodes_instead_of_losing_the_request`
`verified-by: bravebot_mcp::stdio::a_reply_whose_text_holds_a_lone_surrogate_completes_instead_of_stalling`
`verified-by: bravebot_mcp::http::a_tool_result_with_a_lone_surrogate_decodes_instead_of_failing`
`verified-by: bravebot_mcp::http::an_sse_framed_reply_with_a_lone_surrogate_decodes_instead_of_failing`