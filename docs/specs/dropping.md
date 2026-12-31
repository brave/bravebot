---
id: DROP
title: Dropping a file on the window
status: normative
governs:
  - crates/filetype/src/by_name.rs
  - crates/tui/src/dropped.rs
  - crates/tui/src/app.rs
  - crates/tui/src/app/turns.rs
  - crates/tui/src/app/side_requests.rs
  - crates/agent/src/attached.rs
  - crates/agent/src/picture.rs
  - crates/ui-bridge/src/bridge.rs
  - crates/ui-bridge/src/attached.rs
  - ui/src/main/drops.ts
  - ui/src/preload/index.ts
  - ui/src/renderer/staging.ts
  - ui/src/shared/drops.ts
  - ui/scripts/sanitise.test.mjs
  - ui/scripts/drops.test.mjs
documented-by: docs/website/docs/using/context.md
---

## Scope

What happens when a person drags a file onto a window, and on what footing it enters the turn.
What the box does with the marker afterwards is [terminal-input.md](terminal-input.md). The
terminal is where the gesture is handled and most of this describes it; a front end reaching the
same grant over the protocol is [DROP-10](#DROP-10), and the desktop window, which is such a front
end, is [DROP-12](#DROP-12).

Three gestures put content into a turn on the user's own footing, and each has its own spec:
[naming-files.md](naming-files.md) for `@` in a prompt, [pasting.md](pasting.md) for Ctrl-V, and
[dropping.md](dropping.md) for a file dragged onto the window.

## Why a dropped file is trusted

Because a person picked that one file and let the line go. It enters the turn on the footing of the
words typed beside it: the path came from a gesture rather than from anything a model said, and
sending the line is the grant. Nothing inspects the contents and nothing could.

What makes reaching outside the workspace sound is not where the file sits but where its path came
from. A dropped file's path is fixed before the turn starts, and nothing a model says or a file
contains can put one there.

## Clauses

<a id="DROP-1"></a>
### DROP-1: only a file a person dropped

Never a path a model proposed, never one read out of a file, never one a processor produced. The
justification cannot be checked from the bytes, so it lives at the call site. Two call sites mint
the grant: the terminal's drop handling, which a pasted path reaches and which a Ctrl-V that finds
files on the clipboard reaches by the same route ([PASTE-12](pasting.md#PASTE-12)), and the
`dropped` and `attachments` lists a front end sends with `turn.send`, and the `attachments` it
sends with `manifest.run`, checked the same way, whose caller owes what [DROP-10](#DROP-10) states.
Nothing else mints it.

`verified-by: bravebot_tui::drop::dropping_an_image_puts_a_marker_in_the_line`
`verified-by: bravebot_tui::app::tests::pasting::a_file_the_clipboard_names_is_staged_as_dropping_it_stages_it`
`verified-by: bravebot_agent::workspace::an_untrusted_path_is_not_read_as_a_drop`
`verified-by: bravebot_agent::workspace::an_untrusted_path_is_not_attached_as_a_drop`
`verified-by: bravebot_agent::workspace::a_path_under_any_label_but_trusted_public_is_not_read_as_a_drop`
`verified-by: bravebot_agent::workspace::a_path_a_processor_produced_is_not_read_as_a_drop`
`verified-by: bravebot_tui::app::tests::dropping::a_task_carries_the_files_dropped_on_its_line_and_no_path_the_line_only_names`
`verified-by: bravebot_ui_bridge::attaching::a_path_the_prompt_only_names_is_not_read_as_a_drop_and_one_in_the_dropped_list_is`
`verified-by: bravebot_ui_bridge::dispatch::a_dropped_path_that_names_no_file_is_refused`
`verified-by: bravebot_ui_bridge::dispatch::a_relative_dropped_path_is_refused`
`verified-by: bravebot_cli::layering::a_dropped_file_reaches_a_turn_from_the_terminal_and_the_bridge_and_nothing_else`
`verified-by: bravebot_cli::layering::the_scan_for_the_drop_grant_finds_each_way_to_name_it_and_not_a_comment_or_a_test_module`

<a id="DROP-2"></a>
### DROP-2: a drop makes that file trusted

The rule recorded is for the file itself, so its contents can be read and it can be edited for the
rest of the session. A rule on a file is more specific than any rule on the tree around it, so a
dropped file is trusted even inside a directory marked untrusted.

`verified-by: bravebot_agent::turn::attaching_a_file_vouches_for_it_the_way_naming_one_does`
`verified-by: bravebot_agent::attached::a_dropped_picture_is_shown_even_from_a_directory_nobody_vouched_for`
`verified-by: bravebot_agent::attached::a_drop_records_its_rule_in_the_callers_map`
`verified-by: bravebot_agent::attached::a_drop_before_one_that_could_not_be_read_keeps_its_rule`
`verified-by: bravebot_agent::manifest::a_dropped_picture_is_still_trusted_when_a_step_of_the_plan_reads_it`
`verified-by: bravebot_agent::manifest::a_dropped_picture_stays_trusted_when_the_run_is_declined`

<a id="DROP-3"></a>
### DROP-3: a drop makes that file reachable, wherever on the disk it is

A dropped file, and only a dropped file, may name a path outside the working directory. Whether it
is carried as bytes or read as text makes no difference, since the same gesture produced both.

Both grants are for the one file. Nothing else in the directory it came from becomes trusted or
reachable, and reading, writing, editing, listing and searching stay confined exactly as they
were.

**Why.** A drop can come from anywhere on the disk and usually does, because the place someone
drags a file from is rarely inside the project they are working on. Confining a drop to the
workspace would refuse the ordinary case. What makes reaching out sound is not where the file sits
but that a person's gesture put its path there.

`verified-by: bravebot_tui::drop::a_drop_from_outside_the_workspace_is_attached_all_the_same`
`verified-by: bravebot_tui::drop::a_text_file_from_outside_the_workspace_is_dropped_all_the_same`
`verified-by: bravebot_tui::drop::the_name_handed_to_the_task_is_relative_to_the_workspace`
`verified-by: bravebot_agent::workspace::a_dropped_text_file_may_come_from_outside_the_workspace`
`verified-by: bravebot_agent::workspace::a_dropped_attachment_may_come_from_outside_the_workspace`
`verified-by: bravebot_agent::workspace::only_a_dropped_attachment_may_come_from_outside_the_workspace`
`verified-by: bravebot_agent::attached::a_picture_dropped_from_outside_the_workspace_is_read_all_the_same`
`verified-by: bravebot_agent::turn::a_dropped_text_file_from_outside_the_workspace_becomes_context`
`verified-by: bravebot_agent::turn::dropping_a_text_file_does_not_reach_anything_beside_it`
`verified-by: bravebot_agent::turn::dropping_a_picture_does_not_reach_anything_beside_it`
`verified-by: bravebot_agent::turn::dropping_a_file_vouches_for_that_file_and_not_the_ones_beside_it`
`verified-by: bravebot_agent::turn::a_dropped_file_in_another_encoding_becomes_context`

<a id="DROP-4"></a>
### DROP-4: a recognised type is carried, and an unrecognised one is only a path

Images and PDFs are carried as bytes, so the model looks at them. A text file becomes context, its
contents entering the turn as trusted input, decoded the same way `read_file` decodes a page
([READ-3](tools/read-file.md#READ-3)): a file in UTF-16, UTF-32 or Latin-1 is text rather than
binary, with no note of the decoding since the window shows no page markers over context. A type
nothing here takes has its path written into the line instead, which is
what dropping a file did before any of this existed. Extensions are recognised whatever their case.

A slash command whose argument reaches a model carries what such a request can hold. `/btw` sends a
question and `/manifest` plans from a task, and a picture or a PDF dropped onto either goes with the
words in the one message. Neither planner reads it: the bytes are read before the planner's policy
exists, under a policy holding only the read and only the paths the gesture fixed, so a planner that
cannot reach a file is handed bytes rather than given a way to reach one. A text file on one of those
lines becomes its name instead, because its contents would be a context message and both of those
planners are precommitted to a context holding the task and the driver's own words. `/loop` carries
both, since its first tick is an ordinary turn; every tick after it sends each marker as the file's
name, because the file went with the tick that took it. A slash command the driver carries out
itself has no request for anything to travel in, so every marker in one becomes the file's name.
`/workflow` is one of those and keeps both all the same, so that it can refuse the line
([RECIPE-14](recipes.md#RECIPE-14)).
Waiting changes none of this, so a command the queue reaches when a turn ends carries what one
dispatched at rest carries.

A dropped PNG or JPEG that is over the attachment cap (8 MiB), or whose longest side is over 2048
pixels, is decoded, scaled so its longest side is at most 2048 pixels, re-encoded as PNG and carried
in that form, with the same scaling a pasted picture gets ([PASTE-6](pasting.md#PASTE-6)). The
trail records the path and both lengths. A picture inside both limits is carried as the bytes it
has. One that is over the cap and will not decode, or is still over the cap once scaled, is
refused for its length as it was before, and the over-cap bytes are not sent in its place. One
within the cap that will not decode, or whose scaled copy is over the cap, is carried as the bytes
it has, since the cap is what a request holds. A PNG or JPEG is read for this only up to 64 MiB: the
length the file system reports is checked before any byte is read, and a longer file is refused
unread. A GIF, a WebP and a PDF are never scaled, whatever decoder is built in, and keep the
8 MiB cap. Only the read of a dropped file scales, and only where the kernel labelled the file
trusted, which the drop's own grant does ([DROP-2](#DROP-2)): the same picture read by a tool call,
or read under an untrusted label, is carried as it is or refused. The branches are on the file's
length, the canvas its header declares and the type its extension names, never on what the picture
shows.

A dropped PDF that needs a password to open is refused, naming the file, where the kernel labelled
the read trusted, which the drop's own grant does ([DROP-2](#DROP-2)). A PDF needs one when it has a
Standard security handler whose stored user value does not validate against the empty password. A
PDF with no encryption, one that restricts permissions only, and one the check cannot parse or does
not support are carried, and the endpoint decides. The check runs after the length check, on the
bytes the read already holds, so a file over the cap is refused for its length. The branch is on the
bytes of a file whose path a person fixed, it yields one bit, and the refusal holds no byte of the
file. A read under an untrusted label, a `path_ref`, a deferred slot and a processor input are not
inspected, so such a PDF is carried as it is ([Known costs in
read-file.md](tools/read-file.md#known-costs)). The refusal happens at the turn that reads the file
([DROP-10](#DROP-10)).

`verified-by: bravebot_agent::workspace::a_dropped_picture_read_under_an_untrusted_label_is_not_scaled`
`verified-by: bravebot_agent::attached::a_dropped_picture_over_the_cap_comes_back_shown_and_smaller`
`verified-by: bravebot_agent::attached::a_dropped_picture_over_the_cap_that_will_not_decode_still_fails`
`verified-by: bravebot_tui::drop::a_dropped_text_file_is_context_rather_than_an_attachment`
`verified-by: bravebot_tui::sessions::cancelled_attachments_return_to_the_editor_and_the_next_request`
`verified-by: bravebot_tui::drop::dropping_an_unsupported_type_writes_out_the_path`
`verified-by: bravebot_tui::dropped::an_unsupported_type_is_a_drop_that_attaches_nothing`
`verified-by: bravebot_tui::dropped::an_unsupported_file_beside_a_supported_one_leaves_it_attachable`
`verified-by: bravebot_filetype::by_name::an_extension_is_recognised_whatever_its_case`
`verified-by: bravebot_filetype::by_name::the_recognised_types_are_the_ones_claude_code_takes`
`verified-by: bravebot_filetype::by_name::the_noun_names_what_was_dropped`
`verified-by: bravebot_tui::app::tests::dropping::a_picture_dropped_onto_a_question_goes_with_it`
`verified-by: bravebot_tui::app::tests::dropping::a_picture_dropped_onto_a_task_goes_with_the_plan`
`verified-by: bravebot_tui::app::tests::dropping::a_picture_dropped_onto_a_loop_goes_with_its_first_tick`
`verified-by: bravebot_tui::app::tests::dropping::a_picture_dropped_onto_a_question_that_waited_still_goes_with_it`
`verified-by: bravebot_tui::app::tests::dropping::a_text_file_dropped_onto_a_question_is_sent_as_its_name`
`verified-by: bravebot_tui::app::tests::dropping::a_file_dropped_onto_a_command_line_is_carried_out_as_its_name`
`verified-by: bravebot_ui_bridge::dispatch::a_file_dropped_onto_a_schedule_line_is_carried_out_as_its_name`
`verified-by: bravebot_ui_bridge::attached::a_command_line_names_each_dropped_file`
`verified-by: bravebot_ui_bridge::attached::a_picture_pasted_onto_a_command_line_is_said_not_to_join_it`
`verified-by: bravebot_ui_bridge::attached::an_interjected_picture_keeps_its_own_sentence`
`verified-by: bravebot_ui_bridge::attached::malformed_markers_refuse_a_command_line`
`verified-by: bravebot_tui::state::tests::a_later_tick_of_a_loop_names_the_file_the_first_one_carried`
`verified-by: bravebot_tui::loops::a_dropped_file_goes_to_one_tick_and_its_name_to_every_other`
`verified-by: bravebot_agent::attached::a_dropped_picture_comes_back_as_the_bytes_a_request_can_hold`
`verified-by: bravebot_agent::workspace::a_dropped_pdf_that_needs_a_password_is_refused_and_named`
`verified-by: bravebot_agent::workspace::a_dropped_pdf_with_an_empty_user_password_is_carried`
`verified-by: bravebot_agent::workspace::a_dropped_pdf_that_does_not_parse_is_carried`
`verified-by: bravebot_agent::workspace::a_dropped_pdf_that_needs_a_password_under_an_untrusted_label_is_carried`
`verified-by: bravebot_agent::workspace::a_password_pdf_named_as_a_picture_is_not_inspected`
`verified-by: bravebot_agent::workspace::the_refusal_of_a_pdf_that_needs_a_password_holds_no_byte_of_the_file`
`verified-by: bravebot_agent::workspace::a_pdf_over_the_cap_is_refused_for_its_length_before_the_password_check`
`verified-by: bravebot_agent::attached::a_dropped_pdf_that_needs_a_password_is_refused_before_any_request_on_a_side_question`
`verified-by: bravebot_agent::turn::a_held_pdf_that_needs_a_password_is_carried_uninspected`
`verified-by: bravebot_agent::pdf_password::tests::revision_2_is_refused_for_a_password_and_carried_for_the_empty_one`
`verified-by: bravebot_agent::pdf_password::tests::revision_3_with_a_128_bit_key_is_refused_for_a_password_and_carried_for_the_empty_one`
`verified-by: bravebot_agent::pdf_password::tests::revision_4_is_refused_for_a_password_and_carried_for_the_empty_one`
`verified-by: bravebot_agent::pdf_password::tests::revision_5_is_refused_for_a_password_and_carried_for_the_empty_one`
`verified-by: bravebot_agent::pdf_password::tests::revision_6_is_refused_for_a_password_and_carried_for_the_empty_one`
`verified-by: bravebot_agent::pdf_password::tests::restrictions_on_permissions_alone_are_carried`
`verified-by: bravebot_agent::pdf_password::tests::a_locked_file_cut_short_is_carried_wherever_it_is_cut`
`verified-by: bravebot_agent::pdf_password::tests::numbers_and_nesting_the_file_supplies_cannot_overrun_or_panic`
`verified-by: bravebot_agent::workspace::a_dropped_picture_over_the_cap_is_scaled_down_and_carried`
`verified-by: bravebot_agent::workspace::a_dropped_picture_with_a_long_side_is_scaled_though_it_is_small`
`verified-by: bravebot_agent::workspace::a_dropped_picture_inside_both_limits_keeps_its_own_bytes`
`verified-by: bravebot_agent::workspace::a_picture_a_tool_attaches_is_not_scaled`
`verified-by: bravebot_agent::workspace::a_dropped_picture_that_will_not_decode_is_refused_for_its_length`
`verified-by: bravebot_agent::workspace::a_dropped_picture_within_the_cap_that_will_not_decode_keeps_its_own_bytes`
`verified-by: bravebot_agent::workspace::a_dropped_picture_still_over_the_cap_once_scaled_is_refused`
`verified-by: bravebot_agent::workspace::a_dropped_picture_over_the_scalable_ceiling_is_refused_unread`
`verified-by: bravebot_agent::workspace::a_dropped_pdf_or_gif_over_the_cap_is_still_refused`
`verified-by: bravebot_agent::attached::reading_a_dropped_picture_is_gated_and_named_in_the_trail`
`verified-by: bravebot_agent::attached::a_picture_that_is_not_there_fails_rather_than_being_carried_as_nothing`
`verified-by: bravebot_agent::attached::two_dropped_pictures_come_back_in_the_order_their_markers_number_them`
`verified-by: bravebot_agent::turn::a_picture_dropped_onto_a_question_reaches_the_model_with_it`
`verified-by: bravebot_agent::manifest::a_picture_dropped_onto_the_task_reaches_the_planner`

<a id="DROP-5"></a>
### DROP-5: dropping a directory attaches nothing

A directory is somewhere to type through rather than a file to read, so naming one includes nothing.

`verified-by: bravebot_tui::drop::dropping_a_directory_attaches_nothing`

<a id="DROP-6"></a>
### DROP-6: each dropped file gets its own marker, and deleting one takes it off

`[Image #1]`, numbered so a second drop is distinguishable from the first, each keeping its place in
a mixed drop. Deleting the marker is the only way to change your mind, and sending the line clears
what was attached to it. Dispatching a slash command counts as sending it: the line comes off the
box with what it named, so nothing is left staged behind a box that no longer names it.

A line armed for the shell (`!`) has no markers. A file dropped onto it is written as its path and
nothing is staged, because the shell is handed the line as it stands. Each path is one word of the
line: a path made only of ASCII letters, digits and `_@+:,./-` is written as it is, and any other
is put in single quotes, with each `'` and `\` in it written outside them as `\'` and `\\`. A drop
any of whose names holds a control character, or a character [PASTE-10](pasting.md#PASTE-10)
removes from a paste, writes none of its paths, and the person is told why.

**Why.** A file's name is chosen by whoever made the file, which can be a repository, an archive or
a download, and recognising the drop undoes the terminal's own escaping ([DROP-7](#DROP-7)). Written
bare, a space splits the name into several words and a `;`, `|`, `$(...)` or backtick in it runs a
command nobody typed. A backslash is kept out of the quotes because fish reads `\'` and `\\` inside
single quotes as escapes where a POSIX shell does not. `=` and `%` are quoted too: a word holding
`=` can be an assignment, zsh expands one starting with `=` to a program's path, and fish expands
`%self`. Taking an invisible or control character out of a name would name another file, and leaving
it in would let the line run something the box does not show, which for a carriage return is a
newline. The whole drop is refused rather than the one name, because a command missing a file it was
dropped with is not the command the person made.

`verified-by: bravebot_tui::drop::several_files_dropped_together_each_get_a_marker`
`verified-by: bravebot_tui::drop::a_second_drop_gets_its_own_number`
`verified-by: bravebot_tui::drop::a_mixed_drop_keeps_each_in_its_place`
`verified-by: bravebot_tui::drop::deleting_the_marker_takes_the_attachment_off`
`verified-by: bravebot_tui::drop::sending_a_line_clears_what_was_attached_to_it`
`verified-by: bravebot_tui::app::tests::dropping::dispatching_a_command_clears_what_was_dropped_on_its_line`
`verified-by: bravebot_tui::app::tests::dropping::a_command_line_whose_dropped_marker_was_deleted_carries_no_file`
`verified-by: bravebot_tui::app::tests::dropping::a_file_dropped_onto_a_shell_line_is_run_as_its_path`
`verified-by: bravebot_tui::app::tests::dropping::a_dropped_name_with_a_space_reaches_the_shell_as_one_word`
`verified-by: bravebot_tui::app::tests::dropping::a_dropped_name_holding_shell_syntax_runs_none_of_it`
`verified-by: bravebot_tui::app::tests::dropping::a_quote_in_a_dropped_name_does_not_end_its_quoting`
`verified-by: bravebot_tui::app::tests::dropping::a_dropped_name_holding_an_invisible_character_writes_nothing_and_says_why`
`verified-by: bravebot_tui::app::tests::dropping::a_drop_with_a_control_character_in_a_name_writes_none_of_its_paths`
`verified-by: bravebot_tui::dropped::a_path_is_quoted_for_the_shell_only_when_it_needs_to_be`
`verified-by: bravebot_tui::drop::a_drop_leaves_room_after_itself`

<a id="DROP-7"></a>
### DROP-7: a line is a drop only when every word of it is a path that exists

Terminals deliver a drop as text, so it has to be told from typing. A plain, quoted, backslash
escaped or `file://` path counts, several at once count, and a percent sign in a name survives. One
word of prose, a path naming nothing, an unterminated quote, an empty paste, or more than one line
makes it a paste instead.

A word that spells a network path is not a path that exists, whatever is at the other end. A word
that starts with two separators, each `\` or `/`, after the terminal's quoting and a `file://` URI
are undone, is one on Windows (`\\host\share\x.png`, `//host/share/x.png`, `file:////host/share/x.png`,
`\\?\UNC\host\share\x.png`, `\\.\pipe\x`), and asking the file system about it connects to the host the
word names. The paste's text is whatever its author wrote, so the word is refused from its text, on
every host and before `is_file` or `canonicalize` is called, and the line is a paste. A path whose
way goes through a link whose target is one is refused the same way, the links read one at a time
and none followed. The agent's read of a dropped file ([DROP-3](#DROP-3)) refuses such an absolute
name before `canonicalize` as well, so a name that reaches it by another road is not asked about
either, and the check of a `deny` rule against a dropped name does not canonicalize one. The names a
Ctrl-V takes from the clipboard ([PASTE-12](pasting.md#PASTE-12)) are held to the same refusal before
the file system is asked whether each is a file. The verbatim form of a drive (`\\?\C:\work`) is a
drive path and is not refused for that.

**Why.** Guessing wrong in the permissive direction would attach a file because somebody mentioned
its name, which is a path nobody's gesture put there.

`verified-by: bravebot_tui::dropped::a_plain_path_is_a_drop`
`verified-by: bravebot_tui::dropped::a_quoted_path_is_unquoted`
`verified-by: bravebot_tui::dropped::a_backslash_escaped_path_is_unescaped`
`verified-by: bravebot_tui::dropped::a_file_uri_becomes_a_path`
`verified-by: bravebot_tui::dropped::a_literal_percent_in_a_name_survives`
`verified-by: bravebot_tui::dropped::several_files_dropped_at_once_are_all_taken`
`verified-by: bravebot_tui::dropped::prose_mentioning_a_real_file_is_not_a_drop`
`verified-by: bravebot_tui::dropped::a_path_that_names_nothing_is_not_a_drop`
`verified-by: bravebot_tui::dropped::one_word_of_prose_is_enough_to_make_it_a_paste`
`verified-by: bravebot_tui::dropped::a_multi_line_paste_is_never_a_drop`
`verified-by: bravebot_tui::dropped::an_unterminated_quote_is_not_a_drop`
`verified-by: bravebot_tui::dropped::an_empty_paste_is_not_a_drop`
`verified-by: bravebot_tui::drop::pasting_prose_about_a_real_file_is_still_prose`
`verified-by: bravebot_tui::dropped::a_paste_naming_a_network_path_is_not_a_drop_and_the_file_system_is_not_asked`
`verified-by: bravebot_tui::dropped::a_local_name_is_asked_about_by_the_same_recorder`
`verified-by: bravebot_tui::dropped::a_network_word_beside_a_local_one_is_never_asked_about`
`verified-by: bravebot_tui::dropped::a_name_with_two_leading_separators_is_refused_where_the_host_would_read_it_as_local`
`verified-by: bravebot_tui::dropped::a_path_through_a_link_to_a_network_path_is_not_followed`
`verified-by: bravebot_tui::drop::a_pasted_network_path_is_text_even_where_the_host_would_find_a_file_under_it`
`verified-by: bravebot_agent::workspace::a_dropped_name_that_spells_a_network_path_is_refused_before_the_file_system_is_asked`
`verified-by: bravebot_agent::workspace::a_dropped_name_that_spells_a_network_path_is_not_landed_when_a_deny_rule_is_in_force`
`verified-by: bravebot_tui::clipboard::a_network_path_on_the_clipboard_is_not_asked_about`

<a id="DROP-8"></a>
### DROP-8: a file dropped onto a line queued mid-turn is named, not carried

A prompt sent while a turn is running goes into that running turn rather than waiting for the next
one ([terminal-input.md](terminal-input.md)), and a turn already running cannot be handed a file: it
precommitted its routing and fixed the shape of its context before it read anything, so there is no
trusted slot for one to arrive in. What the planner is given instead is the file's
**name**, in place of the marker, settled at the moment the line was sent. A pasted picture has no
such recourse and resolves to a sentence saying a picture was pasted and cannot be shown.

Only what talks to the model sees this. The box and the transcript keep the marker, because that
is what was on the person's screen.

**Why.** Dropping a file mid-turn is telling the agent which file to look at, and a name is enough
for that: the planner reads it and goes to the file through the same gate it reads any other file
through, with the trust map deciding as it always does. The two alternatives are worse. Leaving the
marker in place sends `[Image #1]`, which stands for nothing the planner can use. Admitting the file
would mean minting a trusted path in the middle of a turn from a string that crossed a thread
boundary after untrusted content had already been observed, which is the property
[routing.md](routing.md) exists to hold.

A prompt that is still waiting when the turn ends is not affected: it becomes a turn of its own, and
as its own turn it carries its files and pictures the way any prompt does.

`verified-by: bravebot_tui::drop::a_file_dropped_into_a_queued_line_is_named_to_the_planner`
`verified-by: bravebot_tui::drop::resolving_a_queued_line_does_not_rewrite_what_the_person_sees`
`verified-by: bravebot_tui::state::tests::a_picture_pasted_into_a_line_sent_mid_turn_reaches_the_planner_as_a_sentence`

<a id="DROP-9"></a>
### DROP-9: a recalled prompt names the file rather than the marker

What the history remembers is the line with each dropped file's name in place of the marker it
was sent behind, so a prompt recalled in a later session says which file it was about.

**Why.** A marker stands for a file staged beside the line, and nothing staged outlives the
session that staged it. Remembered as it stands, `[Image #1]` comes back naming nothing: the
person reads a prompt that claims to carry a file, and the planner is sent a placeholder standing
for one. A name is what is left when the staging is gone, and it is enough: the planner reads it
and goes to the file through the same gate it reads any other file through, which is what a file
dropped onto a line queued mid-turn already relies on.

`verified-by: bravebot_tui::drop::a_dropped_file_is_recalled_by_name_rather_than_by_its_marker`

<a id="DROP-10"></a>
### DROP-10: a front end sending a drop over the protocol accounts for the path

`turn.send` carries two lists of dropped paths. Every path in `dropped` is read the way a text
file dropped onto the terminal is: an unconfined read, and a rule in the session's trust map. Every
path in `attachments` is carried the way a picture or a PDF dropped onto the terminal is: an
unconfined read of its bytes, the same rule, and the bytes in the message beside the prompt, after
the prompt and before any pasted picture. The bridge takes the media type from the agent's table of
extensions ([DROP-4](#DROP-4)) and never from the caller. A picture named in `dropped` fails the turn
rather than reaching the model as bytes, because that list is text.

The caller is a separate process, so the gesture is not visible to the bridge and what the caller
sends is the whole of the justification. A front end putting a path in either list is saying that a
person's gesture produced it, or that the file is one the front end composed itself out of what it
already speaks for.

What the bridge decides is the half a string can be held to: each entry is an absolute path naming
a file that is there. A directory is refused, on [DROP-5](#DROP-5)'s reasoning. A path naming
nothing is refused, on [DROP-7](#DROP-7)'s: guessing in the permissive direction admits a path
nobody's gesture put there. A relative path is refused because `files` is the list for a path
inside the project, and the lists differ in nothing else a caller can see, so admitting one would
mint the unconfined grant for a file its caller meant as an ordinary one. An operating system
reports a drop as an absolute path, so a front end loses nothing by it. An entry in `attachments`
is also refused when its extension is not one the agent carries as bytes, and when the file is
larger than the agent will carry, so the send fails rather than the turn. That refusal's message is
the note a front end shows for the file, the one `drops.classify` gives ([DROP-12](#DROP-12)). `attachments` that is not
a list of strings is refused too. A PDF that needs a password to open is not refused at the send,
because no file is opened there. It is refused at the turn that reads the file, with the file named
([DROP-4](#DROP-4)).

A path that starts with two separators, each `\` or `/`, is a network path on Windows (`\\host\share`,
`//host/share`, `\\?\UNC\host\share`, `\\.\pipe\x`, `\??\UNC\host\share`), and asking the file
system about it connects to the host the path names. It is refused from its text, on every host and
before `is_dir`, `is_file` or `metadata` is called, in `dropped` and in `attachments`, by the one
function every refusal of a network path shares
([`is_network_path`](../../crates/filetype/src/network_path.rs), [TRUST-18](trust-map.md#TRUST-18)). The verbatim
form of a drive (`\\?\C:\work`) is a drive path like `C:\work` and is not refused for that; the text
does not say whether the letter is a local disk or a mapped share. An ACP `resource_link` whose
decoded path is one (`file:////host/share/x`, `file:///%2F%2Fhost/share/x`)
names no path, as a link to another host does, so the prompt is refused before it reaches either list.

**Why a refusal rather than an entry left out.** A turn that lost the file it was sent with is not
a smaller turn: it answers without what it was asked about, and reports success. The caller knows
what the path was for and can say so; the turn cannot.

`verified-by: bravebot_ui_bridge::dispatch::a_dropped_path_that_names_no_file_is_refused`
`verified-by: bravebot_ui_bridge::dispatch::a_relative_dropped_path_is_refused`
`verified-by: bravebot_ui_bridge::bridge::a_dropped_network_path_is_refused_without_asking_the_file_system`
`verified-by: bravebot_ui_bridge::attached::a_dropped_picture_on_a_network_path_is_refused_without_asking_the_file_system`
`verified-by: bravebot_filetype::network_path::a_name_starting_with_two_separators_is_a_network_path`
`verified-by: bravebot_filetype::network_path::a_name_on_this_machine_is_not_a_network_path`
`verified-by: bravebot_sandbox::rules::a_request_naming_a_network_path_is_refused_before_the_file_system_is_asked`
`verified-by: bravebot_ui_bridge::acp::a_file_link_spelling_a_network_path_names_no_path`
`verified-by: bravebot_ui_bridge::dispatch::a_turn_may_name_files_or_none_and_none_is_the_default`
`verified-by: bravebot_ui_bridge::attaching::a_dropped_picture_and_pdf_reach_the_model_before_a_pasted_picture`
`verified-by: bravebot_ui_bridge::attaching::a_picture_the_bridge_cannot_carry_refuses_the_send`
`verified-by: bravebot_ui_bridge::attaching::a_picture_named_in_the_text_list_fails_the_turn_and_is_not_sent`
`verified-by: bravebot_ui_bridge::attaching::a_path_the_prompt_only_names_is_not_read_as_a_drop_and_one_in_the_dropped_list_is`
`verified-by: by-construction (the desktop's main process is not a crate this workspace compiles, so ui/scripts/sanitise.test.mjs and ui/scripts/drops.test.mjs pin its half: a window's turn.send reaches the agent with no dropped, attachments or images list of its own, its dropped and attachments are composed only from grants the main process minted, a path where an attachment id or a drop id goes sends nothing, and a manifest run forwards a task, a model, marker files and attachments composed from its grants, and no list the window named; make check-ui runs both)`

<a id="DROP-11"></a>
### DROP-11: a dropped picture is sent with its path beside it

Every request carrying a dropped picture or PDF sends the path first, as `Dropped file: <path>` in
a text part, and the bytes in the part after it. A withheld file is the sentence naming it, which
already carries the path. The three requests a drop can travel in send it the same way: a turn's
prompt, a question asked beside the work, and the task a plan is made from.

**Why.** The marker in the line is `[Image #2]`, and the path it stands for is on the person's
screen and nowhere in the request. Bytes alone say that a picture arrived and not which file it
came from, so a planner told to look at a dropped file could neither name it nor read it, and a
turn that can read had no path to read.

**Why it settles the numbering.** One counter numbers the markers in the order the gestures
happened, while every request puts the dropped files before the pasted pictures, so on a line that
both pastes and drops the numbers and the parts disagree. A path beside each dropped picture
answers what the number was for: `[Image #2]` is matched by the file this part names rather than by
counting parts. A pasted picture has no path and is still only its position, so the mismatch is
narrowed to pastes rather than removed.

`verified-by: bravebot_agent::attached::a_dropped_picture_is_carried_with_its_path_named_before_the_bytes`
`verified-by: bravebot_agent::attached::a_withheld_drop_is_the_sentence_naming_it_and_no_bytes`
`verified-by: bravebot_agent::turn::a_dropped_picture_reaches_the_model_with_its_path`
`verified-by: bravebot_agent::turn::a_picture_dropped_onto_a_question_reaches_the_model_with_it`
`verified-by: bravebot_agent::manifest::a_picture_dropped_onto_the_task_reaches_the_planner`

<a id="DROP-12"></a>
### DROP-12: the desktop window takes a drop only from a trusted drop event

The window keeps [DROP-1](#DROP-1) by never letting the page name the path. The preload, in its
isolated world, listens for the drop itself, takes only an event the browser marks trusted, asks
Electron for each file's path, and sends the paths straight to the main process. A page cannot make
an event the browser trusts, so the paths came from a person's drag: a page that dispatches its own
drop event, even one carrying the very files an earlier drop handed it, has nothing taken. The main
process refuses a path holding U+FFFD before resolving it, because that is what a name that is not
UTF-8 arrives as, and it may stand for other bytes and resolve to a file whose name really holds it.
It resolves each other path, refuses anything but a regular file, and mints an opaque grant bound
to the session it was dropped on. The page is told the grant, the file's name, its kind and its
marker's noun, and for a picture a thumbnail the preload drew. It is never told the path.

What kind of file each is, the noun its marker uses, and whether it is larger than the agent
will carry come from the bridge's `drops.classify`, which answers from the rules the terminal
stages a drop by ([DROP-4](#DROP-4)) and the agent's attachment cap, which for a PNG or JPEG is the
64 MiB the agent reads to scale one down. The main process asks it about
the resolved paths and the sizes it found, and holds no table, cap or wording of its own, so the
window and the terminal cannot disagree about a file. A picture or PDF over its cap is left out,
and the window shows the note the bridge built for it, which names the file and says its size and
the cap in the terminal's words, in `en-US` because the window is in English only.

At send the page names grants, never paths. The main process takes away every list the page sent
under the bridge's names and then composes `dropped` from the text files and `attachments` from
the pictures and PDFs, each grant checked again: still there, and still a regular file and not a
link put in its place. A grant that fails refuses the send with the file's name. A picture or PDF
that grew past the cap since is refused by `turn.send` ([DROP-10](#DROP-10)) with the same note. A bot's turn does not put a briefing on `dropped`.

The rest follows the terminal where a window can. Each file gets a marker at the caret, numbered
from one counter per conversation, with a chip beside the box; the draft is what decides, so
deleting the marker takes the file off and removing the chip deletes the marker
([DROP-6](#DROP-6)). A type nothing takes has its path written into the box as text and is granted
nothing ([DROP-4](#DROP-4)). A folder is left out with a note ([DROP-5](#DROP-5)). The driver
carries out a `/schedule` line itself, so the window sends the markers the line names with it, and
the bridge writes each dropped file's name in place of its marker, and for a pasted picture the
terminal's sentence that a picture cannot join that command ([DROP-4](#DROP-4)). Sending the line
takes what it named off the box ([DROP-6](#DROP-6)), and a line that waits in the queue sends the
same names when the queue reaches it. A `/manifest` line sends its pictures and PDFs as grants,
which the main process composes into `manifest.run`'s `attachments`, and a text file as its marker,
which the bridge writes as the file's name, so the planner gets what the terminal gives it
([DROP-4](#DROP-4), [DROP-11](#DROP-11)). A `/manifest` line that waits in the queue keeps its
grants and sends them when the queue reaches it.

A file dropped on a `/watch` line is the file to watch, and its name alone would say another one. The
window sends the grant behind each marker, and the main process checks the grant and sends the bridge
the path it holds. The bridge writes the path into the line with the functions the terminal uses:
relative to the project for a file inside it, and absolute otherwise. A grant that fails refuses the
line with the file's name. The page still names no path, and learns this one only from the answer,
which says what is watched ([FSWATCH-13](file-watches.md#FSWATCH-13)).

One part does not follow. A message queued while a turn runs keeps its grants and sends them as
its own turn when the running one ends, where [DROP-8](#DROP-8) names the file instead. The
window's queue never joins a running turn: each queued message starts a turn of its own, which is
the case DROP-8 already says carries its files.

`verified-by: bravebot_ui_bridge::attaching::a_dropped_file_is_classified_by_the_terminals_rules`
`verified-by: bravebot_ui_bridge::attaching::a_picture_the_bridge_cannot_carry_refuses_the_send`
`verified-by: bravebot_ui_bridge::english_notes::a_note_for_the_window_is_in_english_whatever_the_machine_says`
`verified-by: bravebot_ui_bridge::manifest::a_picture_dropped_onto_the_task_reaches_the_planner`
`verified-by: bravebot_ui_bridge::manifest::a_picture_dropped_onto_the_task_stays_trusted_for_the_next_turn`
`verified-by: bravebot_ui_bridge::manifest::a_text_file_dropped_onto_the_task_is_its_name`
`verified-by: bravebot_ui_bridge::manifest::a_run_that_cannot_be_what_was_asked_for_is_refused`
`verified-by: by-construction (the main process and the renderer are not crates this workspace compiles, so ui/scripts/drops.test.mjs pins that a manifest run carries its granted drops as attachments and refuses a path where a grant id goes or another session's grant, ui/scripts/manifest-command.test.mjs pins that the composer sends a /manifest line's dropped pictures and PDFs as grant ids and its text files as markers, and keeps them while the line waits in the queue, and ui/scripts/drive-manifest-drop.mjs drives a dropped picture on a /manifest line through the real app and bridge to a stub planner; make check-ui runs the tests)`
`verified-by: by-construction (the main process and the renderer are not crates this workspace compiles, so ui/scripts/watch-command.test.mjs pins that a /watch line's dropped file is forwarded as the path its grant holds and never as a name the page sent, and that a file that is gone or another session's grant refuses the line; make check-ui runs the test)`
`verified-by: by-construction (the preload and the renderer are not crates this workspace compiles, so ui/scripts/drops.test.mjs pins the markers and the main process's grants against a stub bridge whose nouns, cap and notes the agent does not use, so a rule, a number or a wording of the window's own would fail it; ui/scripts/drive-drop.mjs drives a trusted drag into the real app and bridge against a stub model, asserting the markers, the path written for a type nothing takes, the bridge's note for a picture over the cap at the drop and at the send, and that a page-dispatched drop stages nothing; make check-ui runs the test)`

## Known costs

- **A scaled picture is not the picture the person dropped.** A PNG or JPEG over 8 MiB or over 2048
  pixels reaches the model as a PNG of at most 2048 pixels on its longest side, so its format and
  its fine detail change, and a JPEG source can become a larger file. A GIF or WebP over 8 MiB is
  refused regardless of whether the build can decode it: DROP-4 only scales a PNG or a JPEG. A
  person is told nothing at the drop: the terminal checks the size when the turn reads the file
  ([DROP-10](#DROP-10)), and the thumbnail is drawn only for a file under 8 MiB, so a larger
  picture shows a marker and no drawing.
- **A front end's word is the whole of a protocol drop's justification.** The checks
  [DROP-10](#DROP-10) puts on a `dropped` or `attachments` entry establish that a file is there,
  not that anybody dragged it: a path the caller invented and a path a person dropped are the same
  string on the wire, and no check over a pipe tells them apart. A front end that mints one
  carelessly grants its session a trusted, unconfined read of that file, which is the grant the
  terminal's gesture buys and the only thing the bridge cannot ask for evidence of.
- **A path on a shell line is quoted the way a POSIX shell and fish read quotes.** `$SHELL` is
  whatever the person runs, and a shell with other quoting rules, such as nushell or PowerShell, can
  read a dropped name holding a `'` or a `\` as something other than one word naming the file. csh
  and tcsh expand `!` inside single quotes, so there a line naming a file with `!` in it fails to
  run.
- **The word is written for the place a word starts.** A drop is written at the caret whatever the
  line before it holds, so a file dropped inside a quote the person opened lands in that quote, where
  its own quoting does not hold.
- **A screenshot somebody sent you is content you have not read and are vouching for.** It goes
  into the turn as trusted input, on the strength of the gesture alone. Be as careful about a drop
  as about answering yes to a directory.
- **A name is only as useful as the reach the request has.** A file the planner is given the name of
  rather than the contents of is one it has to read for itself, and a request with no read in it
  cannot, so a text file dropped onto `/btw` or `/manifest` reaches the planner as a path it can
  only talk about. The same holds for a name that points outside the workspace, which is where a
  drop usually comes from: a later tick of a loop, a prompt recalled in a new session and a line
  queued mid-turn all hand over such a path, and confinement refuses the read when something acts
  on it. What the alternative costs is the reason: admitting the contents means a context message,
  and the requests that would need one fixed the shape of their context before the line was sent.
- **The desktop trusts the browser's word that a drop was a person's.** The trusted bit on a drop
  event is what separates a drag from the page's own script, and a renderer compromised below the
  page, in the browser itself, could forge one. That is the same process boundary every other
  protection in the window rests on.
- **A desktop grant is checked at send, and read later.** The main process checks the file between
  the press and the request, and the agent reads it after. A file swapped in that gap is read as
  whatever it then is, as a picker's file would be.
- **A line that both pastes and drops numbers its pasted pictures in one order and sends them in
  another.** Every request puts the dropped files first and the pasted pictures after them, while
  one counter numbers the markers in the order the gestures happened, so `[Image #1]` from a paste
  and `[Image #2]` from a later drop arrive the other way round. The dropped one is still
  identifiable, because [DROP-11](#DROP-11) sends its path beside its bytes. The pasted one is not:
  it travels as bytes with nothing beside it to say which marker it answers, so for a paste the
  planner has the order and nothing else. Doing better means a part per marker, which is a shape
  the model API does not offer for a picture.
