---
id: READ
title: read_file
status: normative
governs:
  - crates/agent/src/workspace.rs
  - crates/agent/src/workspace/results.rs
  - crates/agent/src/notebook.rs
  - crates/agent/src/conversation.rs
  - crates/filetype/src/lib.rs
documented-by: docs/website/docs/reference/tools.md
---

## Scope

Reading one file. `path`, `offset`, `column` and `limit` are routing; the only content argument is
the `why` every tool takes ([TOOL-5](tool-surface.md#TOOL-5)). The result is the lines, or a
reference when the planner may not see them. A session started with quarantine off gives the planner
the lines of every file but a picture ([QUARANTINE-3](../quarantine-off.md#QUARANTINE-3)). A
[plan's `read_file` step](../manifest.md#MANIFEST-8) takes `path`, `offset` and `limit` and no
`column`, so it reads each line from its first character.

## Clauses

<a id="READ-1"></a>
### READ-1: a read the planner may not see does not open the file

Where the result would be quarantined, the path is checked, the file is confirmed present and
text, and the label is fixed from the trust map, all at the moment the planner asks. The bytes are
read only when a processor or a write needs them, and the path is checked **again** then, so a
file that lost its trust in between is read at the lower label.

**Why.** Most of what an agent reads in a directory nobody vouched for is a file it turns out not
to want. Re-checking on the second pass is what stops a reference issued at one label delivering
bytes at another.

`verified-by: bravebot_agent::turn::a_file_the_planner_may_not_see_is_reserved_rather_than_opened`
`verified-by: bravebot_agent::turn::a_page_of_a_file_the_planner_may_not_see_is_reserved_too`
`verified-by: bravebot_core::policy::a_path_that_lost_its_trust_fills_the_slot_untrusted`
`verified-by: bravebot_core::policy::a_read_from_an_unvouched_path_is_untrusted`
`verified-by: bravebot_core::policy::a_read_from_a_trusted_path_is_trusted`
`verified-by: bravebot_core::policy::a_reservation_takes_its_label_from_the_trust_map_when_it_is_made`
`verified-by: bravebot_agent::turn::a_read_the_planner_may_not_see_still_says_when_no_file_is_there`
`verified-by: bravebot_agent::turn::a_read_the_planner_may_not_see_still_says_when_the_file_is_binary`

<a id="READ-2"></a>
### READ-2: a long file is paged, and says where to continue from

Reads cap at 2000 lines, 2000 characters per line and 100,000 characters per page, report the range
returned, and give the offset to continue from. The line cap is where it and the page cap meet for
source code, so the page cap is the one that ends a page, and a file of a few thousand lines is read
in two or three pages. The page cap counts characters, a newline after each
line included, and ends the page at the last whole line that fits, so a few long lines cannot fill
the context. A page always holds at least one line. The offset to continue from is worded as it is
for the line cap, and a read the planner may not see reports only its size
([READ-1](#READ-1)). The change token stays that of the whole file ([READ-7](#READ-7)).

The `limit` argument's description states these caps and that a read without `limit` goes from the
offset up to them, and does not say it reads the whole file. A planner told it reads the whole file
plans its reads on a page size it was not given.

A line over the 2000 characters is cut there and ends with ` … (line truncated)`, and the page says
how many lines were shortened and which `column` reads each of them from where it was cut. `column`
is the 1-based character each line of the page starts at, counted in characters as the cap is,
1 when it is omitted or 0. A line with fewer characters than the column comes back empty, and the
page goes on to the lines after it. The cap applies to what is left of a line, so a line of 4,500
characters is read whole in three reads, at columns 1, 2001 and 4001, and the pieces join back
into the line. A page read from a column other than 1 says which character its lines start at.
`search` cuts a line at 500 bytes and ends the row with the same
marker, and its result sends the planner here for more of the line, up to this cap
([SEARCH-16](search.md#SEARCH-16)).

`verified-by: bravebot_agent::workspace::a_paged_read_is_capped_and_says_where_to_continue`
`verified-by: bravebot_agent::workspace::the_reported_next_offset_returns_the_following_lines`
`verified-by: bravebot_agent::workspace::an_over_long_line_is_shortened_and_counted`
`verified-by: bravebot_agent::turn::a_search_marks_the_lines_it_cut_and_says_how_many`
`verified-by: bravebot_agent::turn::a_line_between_the_two_caps_is_marked_in_the_search_and_whole_in_the_read`
`verified-by: bravebot_agent::turn::a_line_over_the_reads_cap_is_read_to_its_end_by_column`
`verified-by: bravebot_agent::workspace::a_line_over_the_cap_is_read_in_pieces_that_join_back_into_it`
`verified-by: bravebot_agent::workspace::a_column_counts_characters_of_a_multi_byte_line`
`verified-by: bravebot_agent::workspace::a_line_shorter_than_the_column_is_empty_and_the_page_goes_on`
`verified-by: bravebot_agent::tools::tests::run_and_read_file_text::read_file_offers_a_column_for_the_rest_of_a_cut_line`
`verified-by: bravebot_agent::workspace::a_multi_byte_line_inside_the_cap_is_returned_whole`
`verified-by: bravebot_agent::workspace::the_cap_keeps_two_thousand_characters_of_a_multi_byte_line`
`verified-by: bravebot_agent::workspace::a_page_of_long_lines_ends_at_the_size_cap_on_a_whole_line`
`verified-by: bravebot_agent::workspace::paging_by_the_reported_offset_reads_a_file_cut_by_size_whole`
`verified-by: bravebot_agent::workspace::the_size_cap_counts_characters_of_a_multi_byte_page`
`verified-by: bravebot_agent::turn::a_read_cut_by_size_says_where_to_continue`
`verified-by: bravebot_agent::workspace::an_offset_past_the_end_returns_nothing_and_says_the_length`
`verified-by: bravebot_agent::turn::the_model_can_ask_for_a_later_page`
`verified-by: bravebot_agent::tools::tests::run_and_read_file_text::read_file_limit_states_the_page_caps_and_does_not_promise_the_whole_file`

<a id="READ-3"></a>
### READ-3: a file that is not text is reported as binary, and text in another encoding is decoded for the planner

A file that is not text is reported as binary, never as a decoding error, which would read as a
fault rather than as a fact about the file. A picture is the exception and is
[READ-5](#READ-5): there is something to do with one, so saying "binary" would be refusing a read
that can be answered.

**What reads as text.** A page the planner is shown is decoded from the shape of the file's first
bytes, in this order:

1. A UTF-16 or UTF-32 byte order mark, in either byte order, is checked before the null-byte test,
   since every such file holds nulls. The mark is stripped and the rest is decoded as that
   encoding, an unpaired or cut-off unit becoming U+FFFD. UTF-32 is tried before UTF-16, because
   the UTF-32 little-endian mark begins with the UTF-16 one.
2. Without a mark, a file holding a null byte or more than 30 percent control characters in its
   first 8 KiB is binary.
3. Any other file is read as UTF-8, each invalid sequence of bytes becoming one U+FFFD, so a
   Latin-1 file with one accented character reads. Where more than 30 percent of the characters
   come out as U+FFFD the file is binary, the share of control characters step 2 already allows.

A decoded text is held to the test in step 2 as well, so a binary file that happens to begin with a
mark is binary. A UTF-16 file with no mark is binary by step 2, and so is text in an encoding such
as Shift-JIS, which has no mark and is mostly bytes UTF-8 does not allow. A file that is not UTF-16
but begins with the bytes of its mark reads as UTF-16, since the first bytes are all that decides.

**The page says it was decoded.** Where a file was not valid UTF-8, its page ends with a note
naming the decoding (UTF-16 or UTF-32 with the byte order, or that bytes which are not UTF-8 are
shown as U+FFFD) and saying that `edit_file` cannot change the file.

**These are decisions on the shape of the first bytes**, the same class as the null-byte test,
and the seventh entry under Known costs in [labels.md](../labels.md) lists them with it. The label
comes from the path ([READ-1](#READ-1)) and never from how a file decoded.

**A decoding is not the file's bytes.** An edit writes its text back to the file, and the text a
slot holds is written to a file or handed to a program as the file, so neither may be a decoding of
another encoding. The whole read an edit works from and the page a plan reads accept only text that
is UTF-8 as it stands. They refuse a file with a mark or with invalid bytes as text in an encoding
other than UTF-8, a fact about the file and not a decoding error.

A slot read for a path nobody vouched for may hold the decoding, and records that it does. The
survey a deferred read makes honours a byte order mark and tolerates invalid bytes as the page does,
so a UTF-16 or Latin-1 file is text when the planner asks. The slot is filled with the decoded text,
with no note about the decoding in it, and marked as a decoding. A processor's input and a check
read it. Everything else that takes a slot's text refuses it as a file in another encoding:
`write_file` with `contents_ref`, a plan's write, and `run` with `stdin_ref`. A slot that is a
decoding is not recorded as a copy of the file, and a processor's answer about one is for no file,
so it is written nowhere. A `write_file` body is the planner's own text and replaces the file as
[WRITE-1](write-file.md#WRITE-1) says, except that [WRITE-8](write-file.md#WRITE-8) refuses it over
a file the trust map vouches for that is text in another encoding, since the body would land as
UTF-8.

**Why.** A UTF-16 source file from a Windows tool, and a Latin-1 file with one accented character,
are text a person reads in an editor. Reported as binary, they leave the planner with no way to read
them short of a shell command. The decoding stops at what the planner is shown, because anything
written back from it would change bytes the planner never saw: U+FFFD over the byte it replaced, or
UTF-8 over a UTF-16 file.

`verified-by: bravebot_agent::workspace::a_binary_file_is_reported_as_binary`
`verified-by: bravebot_agent::workspace::a_paged_read_of_a_binary_file_is_refused`
`verified-by: bravebot_agent::workspace::a_utf16_file_with_a_mark_pages_as_its_text_in_either_byte_order`
`verified-by: bravebot_agent::workspace::a_file_with_a_stray_invalid_byte_pages_with_a_replacement_character`
`verified-by: bravebot_agent::workspace::a_utf8_file_pages_without_a_decoding`
`verified-by: bravebot_agent::workspace::nulls_without_a_byte_order_mark_are_still_binary`
`verified-by: bravebot_agent::workspace::a_whole_read_of_a_file_that_is_not_utf8_is_refused_as_another_encoding`
`verified-by: bravebot_agent::workspace::a_whole_page_and_a_plans_page_refuse_a_file_in_another_encoding`
`verified-by: bravebot_agent::manifest::a_paged_read_in_a_plan_never_carries_a_decoding_of_another_encoding`
`verified-by: bravebot_agent::workspace::a_deferred_read_of_a_file_in_another_encoding_is_reported_as_text`
`verified-by: bravebot_agent::workspace::a_page_for_a_slot_decodes_a_file_in_another_encoding_without_a_note`
`verified-by: bravebot_agent::tools::tests::reading_files::a_slot_filled_from_a_file_in_another_encoding_is_marked_and_carries_no_note`
`verified-by: bravebot_core::slot::a_slot_holding_a_decoding_is_read_but_never_given_to_an_effect`
`verified-by: bravebot_core::policy::a_decoded_slot_is_read_by_a_processor_and_never_written_back`
`verified-by: bravebot_agent::turn::a_processor_reads_a_file_in_another_encoding_as_its_text`
`verified-by: bravebot_agent::workspace::a_decoded_page_is_labelled_by_its_path_alone`
`verified-by: bravebot_agent::turn::a_utf16_file_is_read_as_text_and_an_edit_of_it_is_refused`
`verified-by: bravebot_agent::turn::a_file_with_a_stray_invalid_byte_is_read_with_a_replacement_character_and_an_edit_is_refused`
`verified-by: bravebot_agent::turn::a_copy_through_a_reference_never_carries_a_decoding_of_another_encoding`
`verified-by: bravebot_agent::tools::tests::reading_files::a_decoded_page_says_how_it_was_decoded`
`verified-by: bravebot_agent::workspace::text_files_are_not_mistaken_for_binary`
`verified-by: bravebot_agent::workspace::an_empty_file_is_not_binary`
`verified-by: bravebot_filetype::lib::a_null_byte_in_the_sniffed_head_is_binary`
`verified-by: bravebot_filetype::lib::only_the_sniffed_head_is_judged`
`verified-by: bravebot_filetype::lib::thirty_percent_control_characters_is_text_and_thirty_one_is_not`
`verified-by: bravebot_filetype::lib::tab_newline_form_feed_and_carriage_return_are_text`
`verified-by: bravebot_filetype::lib::an_empty_file_is_not_binary`
`verified-by: bravebot_filetype::lib::a_utf16_file_with_a_mark_decodes_in_either_byte_order`
`verified-by: bravebot_filetype::lib::a_utf32_file_with_a_mark_decodes_in_either_byte_order`
`verified-by: bravebot_filetype::lib::a_utf32_mark_is_not_taken_for_a_utf16_one`
`verified-by: bravebot_filetype::lib::a_half_a_unit_or_an_unpaired_surrogate_in_a_wide_file_is_a_replacement_character`
`verified-by: bravebot_filetype::lib::nulls_without_a_mark_are_binary_and_a_mark_alone_is_empty`
`verified-by: bravebot_filetype::lib::a_binary_file_that_begins_with_a_mark_is_not_text`
`verified-by: bravebot_filetype::lib::a_stray_invalid_byte_decodes_with_a_replacement_character`
`verified-by: bravebot_filetype::lib::valid_utf8_decodes_as_itself`
`verified-by: bravebot_filetype::lib::thirty_percent_invalid_bytes_is_text_and_thirty_one_is_not`

<a id="READ-4"></a>
### READ-4: the planner may choose which file to read

A read changes nothing and is confined to the working directory, so the choice is promoted rather
than put to a person, and every such choice is recorded as a promotion so an audit can separate
the planner's decisions from the user's.

The promotion grants routing and not reach, so the confinement it rests on holds however the result
comes back. A picture read into a `data:` URI is held to the working directory and the directories
the user added exactly as a page of text is: what the file turns out to contain is not a reason to
resolve its path differently.

A path the planner writes with a leading `~` is the person's home directory, expanded before the
confinement is decided ([TRUST-10](../trust-map.md#TRUST-10)), so a file in an opened home is reached
by it and one in a home nobody opened is refused as outside the workspace.

`verified-by: bravebot_agent::workspace::a_leading_tilde_reaches_a_file_in_an_opened_home`
`verified-by: bravebot_agent::workspace::a_leading_tilde_is_refused_when_the_home_is_not_opened`

`verified-by: bravebot_core::policy::a_model_proposal_can_be_promoted_for_a_confined_read`
`verified-by: bravebot_core::policy::a_read_and_a_write_leave_different_trails`
`verified-by: bravebot_agent::turn::a_model_cannot_escape_the_workspace`
`verified-by: bravebot_agent::turn::a_model_cannot_escape_the_workspace_with_a_picture`
`verified-by: bravebot_agent::workspace::only_a_dropped_attachment_may_come_from_outside_the_workspace`
`verified-by: bravebot_agent::workspace::an_attachment_inside_an_added_directory_is_readable`

<a id="READ-5"></a>
### READ-5: a picture is quarantined unless the trust map vouches for its directory, and otherwise leaves quarantine only through `vet_content`

A file whose extension names a picture or a PDF is read as bytes and encoded into a `data:` URI. What
happens to it depends on the label the trust map gave the read, as it does for text. Where the label
is trusted, a directory a person vouched for or a file they dropped, the planner is given the file:
the slot is attached to the planner's next request as a file part, as a picture a person pasted is,
with nobody asked and no grant issued. The result says it was read from a directory the planner
trusts and is attached, and the person is shown one row saying the same, with the file's type and
size and none of the base64. The file is a binary one and is not read as text: the planner looks at
it, or reads the PDF as the model's backend reads one. Where the label is not trusted, the file is
handed back as a reference, and the planner is shown it only where `vet_content` let it through.
Nothing offers to vouch for a picture either, because a vouch for a file grants the reading of its
text and a picture has none ([TRUST-8](../trust-map.md#TRUST-8)). That holds for a name the planner typed. A `path_ref`
is offered for a vouch whatever extension the name behind it has ([TRUST-8](../trust-map.md#TRUST-8)),
since the name is not the planner's to learn. What the read hands back for a `path_ref` does not
depend on that extension either: where the file may be read it is read as any file is, by what it
holds ([READ-3](#READ-3)), so a `.png` and a `.txt` with the same bytes give the same result, and
the picture handling below is for a name the planner typed.

**The roster still decides what a model is sent.** A session whose model the gateway's roster lists
inputs for, and not the one this file needs, is refused as [VET-4](vet-content.md#VET-4) refuses it:
`image` for a raster picture and `file` for a PDF. A trusted label does not send a file to a model
that is listed as unable to take it, and a model the roster says nothing about is sent it.

The reference of an untrusted read says what kind of thing it is rather than how many lines it has, because a line count
over base64 describes nothing a reader can act on. The person watching is shown rows saying the same
and how to look at it, and not the first lines of the base64
([VIEW-3](../terminal-transcript.md#VIEW-3)). The line under the read gives the picture's size in
bytes: the number counted when the file was read, written as it is, with no unit or wording chosen
from its size. Given to `spawn_processor`, it reaches the processor as a picture in its own part of
the request, so the model looks at it rather than reading base64 as words. The answer is quarantined
like any other processor's, per [PROC-5](../processors.md#PROC-5). Given to `write_file` as
`contents_ref`, it is written as the file it encodes, to a path the planner names and a person
approves ([WRITE-9](write-file.md#WRITE-9)).

**Why the trust map decides this, and why only for a label that is trusted.** A screenshot carries
whatever words are in it, so a picture a planner is not entitled to reach the model without a person
saying so. Two things entitle it. A person put it there, pasted or dropped, which is
[PASTE-2](../pasting.md#PASTE-2)'s, or an endorsement of one read let it through after a check had
looked at it. And a directory a person vouched for is one they said the planner may read: they said
it about every file in it, not about the ones that happen to be text, so refusing a PDF there as "not
vetted" contradicts their vouch. The paste clause still names its own case directly, never an image a
path in model output named, and a read from an untrusted label is that path, so it goes where
untrusted content goes: until an endorsement says otherwise the one component that looks at it is one
that may read untrusted content.

**The way out of quarantine is `vet_content`.** [VET-4](vet-content.md#VET-4) gives the planner one
picture it
read, once: where a check looked at it and a person handed a copy of it said yes, where auto-vetting
took the check's safe verdict as the answer, or where a run bypassing permissions answered for them
as it answers for text. It never passes through the gate a paste does, and the trust map, the vouch
offer and the read are untouched by it.

**The media type is the driver's.** From a closed table of extensions, shared with the one a drop
uses, applied to a name the planner typed and never sniffed from the bytes. It ends up in the
`data:` URI where it is routing, so deciding
it from content would be deciding a destination from content. A file cannot become a picture by
holding something that looks like one, and a picture cannot become text by being called `.txt`:
either way the extension is what was decided from, and it is part of a path a person can read.

**A PDF that needs a password to open is refused where the kernel labelled the read trusted.** The
read of a PDF under a trusted label, a dropped file or a path a person vouched for, asks the bytes
it already holds whether the file has a Standard security handler whose stored user value does not
validate against the empty password. If it does, the read fails with an error that names the file
and holds no byte of it. A PDF with no encryption, one that restricts permissions only, and one the
check cannot parse or does not support is carried. A read under an untrusted label, a `path_ref`, a
deferred slot and a processor input are not inspected and carry the file as it is. The check runs
after the length check, so a file over the cap is refused for its length. The branch is on the bytes
of a file the kernel labelled trusted, as the scaling of a dropped picture is ([DROP-4](../dropping.md#DROP-4)),
and it yields one bit. The cost of the uninspected reads is under [Known costs](#known-costs).

`verified-by: bravebot_agent::turn::a_picture_is_never_shown_to_the_planner`
`verified-by: bravebot_agent::turn::a_picture_or_a_pdf_in_a_trusted_directory_is_attached_without_asking`
`verified-by: bravebot_agent::turn::a_pdf_in_a_directory_nobody_vouched_for_stays_held`
`verified-by: bravebot_agent::turn::a_model_listed_as_not_taking_a_file_is_not_sent_it_from_a_trusted_directory`
`verified-by: bravebot_core::policy::a_picture_the_trust_map_vouches_for_is_attached_without_a_grant`
`verified-by: bravebot_core::policy::a_picture_the_trust_map_does_not_vouch_for_is_never_attached_by_it`
`verified-by: bravebot_agent::turn::a_picture_is_not_offered_for_vouching`
`verified-by: bravebot_agent::turn::a_reference_is_offered_for_vouching_whatever_the_name_behind_it_is`
`verified-by: bravebot_agent::turn::a_processor_is_given_a_picture_as_a_picture`
`verified-by: bravebot_agent::turn::a_picture_a_person_opens_and_lets_through_is_attached_after_the_results`
`verified-by: bravebot_agent::turn::a_picture_read_from_a_file_is_described_to_the_person_and_not_drawn_as_base64`
`verified-by: bravebot_agent::turn::the_line_under_a_read_of_a_picture_gives_the_count_of_bytes_it_was_read_as_at_any_size`
`verified-by: bravebot_agent::workspace::the_media_type_comes_from_the_extension`
`verified-by: bravebot_agent::workspace::a_file_that_names_no_picture_is_not_one`
`verified-by: bravebot_agent::workspace::a_read_file_of_a_pdf_that_needs_a_password_is_refused_and_the_same_file_under_an_untrusted_label_is_carried`
`verified-by: bravebot_agent::workspace::a_dropped_pdf_that_needs_a_password_under_an_untrusted_label_is_carried`
`verified-by: bravebot_agent::turn::a_held_pdf_that_needs_a_password_is_carried_uninspected`

<a id="READ-6"></a>
### READ-6: the tool's own description sends a question about change to the token, and says what the token does not settle

`read_file`'s description must say that every read comes back with a change token, that the same
token on a later read means nobody wrote the file in between and a different one means somebody did,
and that a question about whether something changes is therefore answered by reading the file now,
keeping the token, and comparing it with the token from the next look. It must say to take that
baseline **in this turn**, rather than describing how one would be taken. For a file the planner may
not be shown there is no token, and the description must name the size in the reference as what
there is to compare instead.

**It must say what a comparison does not settle**, in the two ways it does not. A change shows up at
the look after it happened rather than when it happened, so the description must have the answer name
the looks it compared and never a time of day, which the planner has no clock for. And a token that
moved says the file was written, not what changed: an identical rewrite moves it, and a change that
leaves the modification time alone moves nothing. Both are [READ-7](#READ-7)'s limits, and an answer
that reports a moved token as a changed file is claiming more than the token said.

**It must say that the next look is the planner's own to arrange.** The description must name
`schedule_next`, say that calling it at the end of the turn has the planner asked again after the wait
with the person's line sent unchanged, and say that this is how a request to be told when a file
changes is answered: read it now, and schedule the look that would catch a change. It must say to do
that rather than to tell somebody to arrange it themselves. Inside a loop the next tick is already the
next look, and the description must say there is nothing to arrange there. And where the request is
to watch something or to be told when it changes, and a look has been taken and no other scheduled,
the description must have the planner say so, or no change reads as a promise to report the next one.
The sentence opens with that condition, and the description must say that any other request gets no
sentence about a later look. A turn nothing will ask again is told to say plainly that no later look
is coming under the same condition. A line the person typed while the session's own loop, goal or
standing watch is live is not such a turn, and is not told that nothing will ask again. The
description says which of the three starts the next turn and that this turn does not set the wait.
Under the same condition it has the planner say what that next turn looks at, and say plainly that
no later look at what was asked about is coming where that is not what the loop's line or the goal's
condition asks about. The turn is not told which files the session's watches cover, so under a
watch the description says that the watches report only on the files they cover and asks for no
comparison: where the turn is offered `watch_file` it has the planner arm a watch of a file asked
about, and say plainly that no later look is coming only for something that is not a file or a
watch that could not be armed; where it is not, it has the planner say that no later look at
anything but the watched files is coming. Under a loop or a watch it says not to wait in this turn for
the look the loop or the watch takes. Under a goal it does not, because
[GOAL-15](../goal.md#GOAL-15) has a turn under a goal wait inside the turn. The description names
no tool the turn is not offered: not `schedule_next`, and `watch_file` only where the turn is
offered it.

**Why the line is conditional.** An unconditional statement that no later look was scheduled, on a
request that has nothing to do with watching or being told of a change, reads as if a first look had
been taken and a repeat could have been arranged, and it tells the person nothing they asked about.
The condition names a request and not the user, because a delegate holds a task and never sees the
user's line.

**Why the planner arranges it rather than the person.** This clause used to have the description hand
over a `/loop` line for the person to type, on the grounds that only a loop outlives a turn. A session
did everything else right, took the baseline, compared two looks, said plainly that nothing was
watching, and then told the person to type `/loop 10s`, which starts nothing: an interval with no
request after it is not a line, so the command refused it and there was no watch. The line was then
corrected and the shape stayed wrong. Handing the work back to somebody who has already asked for it is
an answer nobody wanted, and the tool that fixes it is [SCHED-6](schedule-next.md#SCHED-6): the turn
that took the first look says when to take the next.

**And it must not offer a comparison the planner cannot make.** Nothing in the description may have
the planner read a modification time or a hash in order to compare it with a later one. Neither of
those programs is among the audited few whose output may be read, so what they print comes back as a
reference the planner never sees, and a description recommending that comparison describes work that
cannot be done. That is the whole reason the token is the driver's to compute rather than a program's
to print: the comparison is one only this side of the boundary can hand over.

**Why a clause about wording.** A tool's description is the only instruction the planner reliably
reads, so wording that decides what a turn does is behaviour and belongs in a spec;
[command-line.md](command-line.md) states that generally. The case here is that a read looks like an
answer. Asked when a file last changed, a session read it, described what it held, and left nothing
watching; asked again, it read again and said nothing had changed. Every step of that is a correct use
of this tool, which is why the correction has to be in the sentence the planner reads before it picks
the tool.

**And why the baseline is taken now.** Wording that only named the two lengths of a watch, without
saying what to do about an open-ended request, was worse than the sample it replaced: asked to say
when a file changed, a session answered that a loop would be needed and made no tool call at all,
leaving the person with neither a watch nor the file's contents. A description that routes a question
to a technique has to say which end of it happens in the turn that read it.

`verified-by: bravebot_agent::tools::tests::run_and_read_file_text::read_file_sends_a_question_about_change_to_a_token_it_can_compare`
`verified-by: bravebot_agent::tools::tests::run_and_read_file_text::read_file_says_what_a_change_token_does_and_does_not_settle`
`verified-by: bravebot_agent::tools::tests::run_and_read_file_text::inside_a_loop_read_file_says_there_is_nothing_to_arrange`
`verified-by: bravebot_agent::tools::tests::run_and_read_file_text::no_further_look_is_reported_only_for_a_request_to_watch_or_be_told_of_a_change`
`verified-by: bravebot_agent::tools::tests::run_and_read_file_text::a_turn_nothing_asks_again_announces_no_later_look_only_for_a_watch_request`
`verified-by: bravebot_agent::tools::tests::run_and_read_file_text::what_a_watch_request_is_told_about_the_next_look_matches_what_this_turn_can_arrange`

<a id="READ-7"></a>
### READ-7: a read carries a token that differs once the file has been written

Every read the planner is shown comes back with a change token: the file's size and modification time
hashed together into fixed-width hex. Of the **whole file** rather than of the window returned, so a
page and a whole read of the same file carry the same token and asking for less of a file is not
mistaken for the file changing.

**Opaque, because the planner has no clock.** It is told today's date and told not to ask a program
for the time, which [run.md](run.md#RUN-18) states. The minutes a delegate's notice gives are
durations the driver measured ([DELEGATE-9](../delegation.md#DELEGATE-9)) and no time of day, so
they do not give the planner a clock. A token an hour could be read out of would
invite exactly the invented time that rule exists to prevent. Two tokens can be compared and neither
can be read.

**Shape rather than content.** Nothing derived from the bytes goes into it, which keeps it in the
class of fact a byte count already belongs to: something the driver may hand over about a file whether
or not the planner may see inside it. A digest of the contents would be content, and handing a planner
content-derived bits about a file the trust map quarantines is the thing that arrangement exists to
prevent. It is also why no dependency was added for this: a cryptographic digest is the wrong tool
rather than an unavailable one.

**Taken before the bytes are read.** A file written during the read hands back the new content, and a
token taken afterwards would describe that same new state: the next look would match it and report
that nothing had happened, with the planner holding content it had never seen a token for. Taken
first, the token describes a state at or before the content, so the next look differs and reports a
change that did happen.

**Not an integrity claim, and it must not be described as one.** A write restoring the same bytes
moves the token, and a filesystem that leaves a modification time alone hides a change from it. What
it answers is whether the file looks written-to since the last look, which is the question a planner
asked to say when something changes actually has. [READ-6](#READ-6) requires the description to say
both limits.

**A slot fill does not carry it.** What a slot holds is the file's text, for a processor to work on or
a write to put back, so a note about the file is not part of it. The token is for the planner, which
is the one component that has to compare one look with another.

`verified-by: bravebot_agent::workspace::two_reads_of_an_untouched_file_carry_the_same_change_token`
`verified-by: bravebot_agent::workspace::a_written_file_carries_a_different_change_token`
`verified-by: bravebot_agent::workspace::a_change_token_moves_with_the_modification_time_when_the_size_does_not`
`verified-by: bravebot_agent::workspace::a_change_token_is_the_same_for_different_bytes_of_the_same_size_and_time`
`verified-by: bravebot_agent::workspace::the_change_token_carries_no_time_the_planner_could_read`
`verified-by: bravebot_agent::turn::a_read_hands_the_planner_a_token_that_moves_when_the_file_does`
`verified-by: bravebot_agent::turn::a_read_of_an_empty_file_still_carries_a_token`
`verified-by: bravebot_agent::tools::tests::reading_files::a_slot_is_filled_with_the_file_and_a_read_also_carries_its_token`

<a id="READ-8"></a>
### READ-8: a repeat of a read the planner still holds is answered with a notice, not the lines again

Where the planner asks for a window of a file that an earlier `read_file` in this conversation
**showed** it, and the file's change token ([READ-7](#READ-7)) is still the one that read carried, the
result is a short notice instead of the lines. It names the window the planner asked for and repeats
the token, so a comparison of looks still has something to compare. Every gate a read passes runs
first, exactly as for a read that returns lines: the capability, the path and the trust label are
checked and observed, and only what comes back differs.

**The same window.** The record is of the file as the trust map keys it, the first line and the line
count the read applied. A different offset or limit is lines the planner has not been shown, whatever
the token says about the file as a whole, and so is a request that comes to the same lines spelled
differently, which is the same window. A read from a `column` after the first is neither answered with
the notice nor recorded: its lines are pieces of lines the planner may hold whole, and the notice
would tell it that it has them.

**Only a window that was shown.** The record is made by the turn, once the result was presented to the
planner as text. A read that was quarantined, deferred, refused for holding a credential, or that failed
records nothing (so a repeat of it is never a notice about lines the planner never had), and neither
does a read whose result carried no call id to attach the record to.

**It goes with the round that showed it.** An entry stands for lines in a message the planner still
has, and names that message by its position in the conversation, not by the id of the call it answered,
since providers number ids per response and two rounds can carry one. Compaction removes messages from
the request ([COMPACT-6](../compaction.md#COMPACT-6)), and removes the entry with each one. A result
replaced by a stub ([COMPACT-18](../compaction.md#COMPACT-18)) loses its entry the same way. A read
after either sends the lines again. A resumed conversation starts with no record, which errs toward
sending them.

**The comparison is of metadata.** The token is taken from the file's size and modification time
before any byte is read, so what is compared is a fact about the file's shape and no part of its
text, and the notice is built from that token and the planner's own `offset` and `limit` and nothing
else. A write moves the token and ends the notice. The limits [READ-7](#READ-7) states apply to it
unchanged: a rewrite of the same bytes is a read with lines, and a write that leaves the
modification time and size alone is a notice.

**Why.** A planner that checks a file after each step re-reads it on every round, and every line comes
back each time. A conversation is re-sent whole on every round, so each copy is paid for again on all
the rounds after it, to tell the planner what it already had.

`verified-by: bravebot_agent::turn::a_repeat_read_of_an_untouched_file_is_answered_with_a_notice`
`verified-by: bravebot_agent::turn::a_repeat_read_notice_names_the_window_that_was_asked_for`
`verified-by: bravebot_agent::turn::a_repeat_read_of_a_path_a_gate_now_refuses_is_refused_and_not_noticed`
`verified-by: bravebot_agent::turn::a_read_refused_for_a_credential_is_not_a_window_the_planner_holds`
`verified-by: bravebot_agent::turn::a_read_whose_result_carried_no_call_id_is_not_a_window_the_planner_holds`
`verified-by: bravebot_agent::turn::a_read_that_failed_is_not_a_window_the_planner_holds`
`verified-by: bravebot_agent::turn::a_file_written_since_it_was_shown_is_sent_again`
`verified-by: bravebot_agent::turn::a_same_size_rewrite_that_leaves_the_modification_time_alone_is_answered_with_a_notice`
`verified-by: bravebot_agent::turn::a_rewrite_of_the_same_bytes_is_answered_with_the_lines_again`
`verified-by: bravebot_agent::turn::a_different_window_of_the_same_file_is_not_answered_with_a_notice`
`verified-by: bravebot_agent::turn::a_repeat_read_spelled_differently_is_the_same_window`
`verified-by: bravebot_agent::turn::a_repeat_read_through_another_spelling_of_a_symlinked_root_is_the_same_window`
`verified-by: bravebot_agent::turn::a_window_that_differs_in_only_its_offset_or_only_its_limit_is_sent`
`verified-by: bravebot_agent::turn::a_read_from_a_column_is_not_taken_for_a_repeat_of_the_whole_line`
`verified-by: bravebot_agent::turn::a_repeat_read_of_a_file_the_planner_may_not_see_is_not_a_notice`
`verified-by: bravebot_agent::turn::a_window_that_was_quarantined_is_sent_once_the_file_is_vouched_for`
`verified-by: bravebot_agent::turn::a_window_held_back_behind_a_link_is_sent_once_the_tree_is_vouched_for`
`verified-by: bravebot_agent::turn::a_repeat_read_of_a_file_that_can_no_longer_be_opened_is_a_notice_and_not_a_permission_error`
`verified-by: bravebot_agent::conversation::compaction_forgets_the_reads_whose_rounds_it_removed_and_keeps_the_others`
`verified-by: bravebot_agent::conversation::a_kept_read_follows_its_message_to_its_new_position`
`verified-by: bravebot_agent::conversation::a_window_shown_again_is_recorded_under_its_latest_token`
`verified-by: bravebot_agent::conversation::a_read_whose_result_was_dropped_is_forgotten`
`verified-by: bravebot_agent::conversation::an_excerpt_stored_in_front_of_a_read_moves_the_read_with_its_message`
`verified-by: bravebot_agent::turn::a_read_repeated_after_its_result_was_dropped_sends_the_lines_again`
`verified-by: bravebot_agent::turn::a_read_of_a_file_shown_before_a_resume_sends_the_lines_again`
`verified-by: bravebot_agent::workspace::requests_that_come_to_the_same_lines_are_one_window`
`verified-by: bravebot_agent::workspace::two_names_the_volume_holds_apart_have_two_window_keys_and_a_leading_dot_slash_changes_none`

<a id="READ-9"></a>
### READ-9: a notebook the planner may read is shown as its cells, without their outputs

A `.ipynb` file, named so by its extension alone, that the planner may be shown and that is a
version 4 notebook, reads as its cells in the order the file holds them: a `[N] kind` line, N
counting from 1, and then the cell's source. The result closes with the number of cells that hold
saved outputs, and shows none of them. Paging, the change token and the caps of
[READ-2](#READ-2) apply to that view as they do to a file's lines, so `offset` and `limit` count
lines of the view. A file that is not valid JSON, or not a version 4 notebook, reads as the
lines it is.

A notebook the planner may not see is [READ-1](#READ-1) and is not opened, so none of its cells
reach a context. The view is made only of a file whose label is trusted, and a slot filled from
a notebook holds the file's own bytes, so a processor reads the JSON, outputs included, under
the label the path gave it.

**Why.** The JSON of a notebook is mostly pictures encoded as text and strings with escapes, which
spends a page on a few cells and gives the planner nothing it can edit by. A saved output is text
that a program, a web page or a dataset produced, so it is not shown to a planner even from a notebook
somebody vouched for: the vouch covers what a person wrote into the cells. The way to them is
[READ-10](#READ-10), or a processor reading the notebook.

`verified-by: bravebot_agent::turn::a_trusted_notebook_reads_as_cells_without_its_outputs`
`verified-by: bravebot_agent::turn::an_untrusted_notebook_is_not_shown_as_cells`
`verified-by: bravebot_agent::notebook::the_view_numbers_cells_from_one_and_leaves_outputs_out`
`verified-by: bravebot_agent::notebook::a_file_that_is_not_a_version_4_notebook_has_no_view`
`verified-by: bravebot_agent::notebook::an_empty_notebook_says_so`
`verified-by: bravebot_agent::notebook::only_a_path_ending_in_ipynb_names_a_notebook`

<a id="READ-10"></a>
### READ-10: a cell's saved outputs are read on request and come back as a reference

`output_of`, a cell number counting from 1 as the view of [READ-9](#READ-9) shows them, asks for the
saved outputs of that cell instead of the notebook's cells. It is accepted only for a path named a
notebook by its extension and for a code cell that holds outputs; a number that is not a whole number
from 1, a cell the notebook does not have, a cell that is not a code cell, a cell with no outputs and
a file that is not a version 4 notebook are each refused in words naming which. A notebook the planner
may not see is [READ-1](#READ-1), and the read of it is the reference to the whole file, outputs
included. `offset` and `limit` are ignored.

Where the driver may not examine the outputs, which happens only if the trust map changes between
the check of [READ-1](#READ-1) and the read, the refusal is worded by the driver from the tools the
turn is offered ([TOOL-6](tool-surface.md#TOOL-6)). It says the outputs of the notebook are closed
to `read_file` and prints the label the driver assigned. It names a plain read of the file for a
reference to give to `spawn_processor` only where the turn is offered `spawn_processor` and holds
no private content, names `run` only where the turn is offered it, and names the person vouching
for the path on every turn. A turn offered neither is told that only the person can open it. It
does not say to use a reference, and it holds no byte of the file.

The result is text shaped for a processor and is labelled untrusted whatever the notebook's path is
trusted as, so `Policy::present` holds it back and the planner is handed a reference: the labelled
text is made in the kernel from the file's bytes, and the driver neither shows nor branches on it. A
stream and an error are kept as text, a result's `text/plain` is kept, and every other form of data,
a picture included, is replaced by a line giving its type and its size in characters as the file stores it. The result is cut at
20,000 characters and says so.

**Why.** A saved output is what a program, a web page or a dataset printed, so it can hold text
written to steer a model, and a vouch for the notebook covers only what a person wrote into its
cells. Asking for one cell's outputs by number spends a page on what the planner asked about and not
on every picture in the file. A picture's base64 is a cap spent on nothing a reader can use.

`verified-by: bravebot_agent::turn::a_cells_saved_outputs_come_back_as_a_reference_not_as_text`
`verified-by: bravebot_agent::tools::tests::untrusted_refusals::the_notebook_refusal_names_only_the_routes_the_turn_holds`
`verified-by: bravebot_agent::tools::tests::untrusted_refusals::a_notebook_nobody_vouched_for_is_refused_in_the_helpers_words`
`verified-by: bravebot_agent::turn::an_output_request_that_names_no_outputs_is_refused`
`verified-by: bravebot_agent::notebook::an_output_view_keeps_text_and_replaces_a_picture_with_its_size`
`verified-by: bravebot_agent::notebook::an_output_view_is_cut_at_the_cap`
`verified-by: bravebot_agent::notebook::an_output_view_of_unreadable_input_is_empty`
`verified-by: bravebot_agent::notebook::outputs_are_asked_of_a_code_cell_that_holds_some`

<a id="READ-11"></a>
### READ-11: a name that matches no file is read as the file that differs from it in the kind of space

Where `path` names no file, the last component is tried with its spaces replaced by U+202F, by
U+00A0 and by U+0020: all of them together, then each one alone (a name with more than 16 spaces
is tried only with all of them replaced). The first candidate that is a file is read. U+202F is
what macOS puts before `AM` and `PM` in a screenshot's name, and it looks like the space a person
types. Other Unicode spaces are not tried. The directory part is kept as written, and a name that
is there is read as it is. It applies to an absolute path as well as a relative one, and not to
`path_ref`, which names the file exactly.

The candidates are made from the name the planner typed and each is probed by path with `stat`.
No directory is listed and no filename or content decides anything. The spelling that is read goes
through every gate as if the planner had typed it: deny rules, confinement, the trust key and
label, the reference a planner may not see, the vouch offer, the credential scan and the change
token. The result says that no file is named exactly as given and that the file read differs only
in the kind of space. That sentence is fixed words: it does not name either spelling.

Where no candidate is a file either, and the last component of the name holds a space, the
not-found error adds that a space can be U+0020, U+00A0 or U+202F and the file may be named with
another kind than the one given. It names neither spelling, and it is added for an absolute path
as well as a relative one. `read_file` adds it, and only for a `path` the planner typed: a read by
`path_ref` does not get it, because that name is not the planner's to respell. A name with no
space in its last component gets the error it got before. The touched-file list records the
spelling that was opened.

`edit_file` respells too ([EDIT-9](edit-file.md#EDIT-9)): it always reads a file that is already
there before it writes one, so a miss is never read as the start of a new file the way it is for
`write_file`. `list_files` and `search` respell the directory they are given
([LIST-8](list-files.md#LIST-8), [SEARCH-15](search.md#SEARCH-15)). `write_file` does not: a name
that matches no file there may be a new file, so a respelling would write somewhere other than the
planner asked. `repo_map` takes a directory and is not respelled.

**Why.** A model types the space it sees, and the file holds another. The failure was a bare "No
such file or directory" for two names that look identical, followed by a search and a clarifying
turn. The filename on disk is content ([LIST-1](list-files.md#LIST-1)), so the planner is told
only that a respelling was read, never what the file is called.

`verified-by: bravebot_agent::turn::a_text_read_finds_the_file_whose_space_is_another_kind`
`verified-by: bravebot_agent::turn::a_respelling_goes_both_ways_and_covers_the_no_break_space`
`verified-by: bravebot_agent::turn::a_name_that_is_there_or_matches_nothing_is_not_respelled`
`verified-by: bravebot_agent::turn::a_picture_and_an_absolute_path_are_respelled`
`verified-by: bravebot_agent::turn::a_deny_rule_on_the_spelling_opened_refuses_the_read`
`verified-by: bravebot_agent::turn::a_respelled_name_cannot_leave_the_workspace`
`verified-by: bravebot_agent::turn::a_respelled_file_nobody_vouched_for_is_a_reference_and_is_offered_for_a_vouch`
`verified-by: bravebot_agent::workspace::space_variants_change_only_the_kind_of_space_in_the_last_component`
`verified-by: bravebot_agent::workspace::a_missing_name_is_respelled_to_the_file_that_differs_in_its_spaces`
`verified-by: bravebot_agent::workspace::a_missing_typed_name_with_a_space_says_the_kind_of_space_may_differ`
`verified-by: bravebot_agent::turn::a_respelled_read_records_the_spelling_opened_as_touched`
`verified-by: bravebot_agent::tools::tests::editing::a_read_by_reference_to_a_removed_file_with_a_space_carries_no_space_hint`

<a id="READ-12"></a>
### READ-12: a read held back for what a `run` redirection wrote says so

Where `read_file` answers a `path` with a reference, and a `>` or `>>` of output nobody vouched for
is what made the file untrusted ([TRUST-4](../trust-map.md#TRUST-4)), the result says the file is
quarantined because a `run` redirection wrote to it, and that it stays so until the file is vouched
for or a whole write of trusted content replaces it. Where the turn is offered `edit_file` it adds
that `edit_file` rather than `>>` appends and keeps the file readable, and that `edit_file` is
refused while the file is quarantined. Where the turn is offered `write_file` it adds that
`write_file` replaces the whole file. A tool the turn cannot call is not named
([TOOL-6](tool-surface.md#TOOL-6)).

The sentences are fixed words and name no file. The reason is recorded by the driver when a
redirection leaves a file untrusted that was not untrusted before the line, including a line that
failed or was cancelled. Every rule written at the name afterwards replaces it: a vouch, a write, a
distrust or a withdrawal. Delegates share the record, so one that did not run the line is told too.

A file that was already untrusted for another reason gets no sentence, and a later redirection into
a file an earlier one left untrusted keeps the record. A read by `path_ref` gets no sentence either,
since the planner is not told that file's name. The record is held for the running session only, so
after a resume the file is still quarantined and the sentence may be absent. `search` results carry
no sentence.

**Why.** A file the planner has read and appended to stops being readable after the append, and a
reference alone does not say what changed. The planner repeats the append, and a delegate that did
not run the line cannot find out at all.

`verified-by: bravebot_agent::turn::a_read_held_back_for_a_redirection_says_why_and_how_to_append`
`verified-by: bravebot_agent::turn::a_read_of_a_file_already_distrusted_does_not_blame_a_redirection`
`verified-by: bravebot_agent::turn::a_delegate_that_did_not_run_the_line_is_told_a_redirection_is_why`
`verified-by: bravebot_core::file_authority::a_redirection_records_why_the_file_it_left_untrusted_is_untrusted`
`verified-by: bravebot_core::file_authority::a_redirection_is_not_the_reason_for_a_distrust_it_found_in_force`
`verified-by: bravebot_core::file_authority::a_later_rule_at_the_name_drops_the_redirection_as_the_reason`
`verified-by: bravebot_core::file_authority::a_redirection_that_never_completed_is_still_the_reason`
`verified-by: bravebot_core::file_authority::an_effect_that_is_not_a_redirection_records_no_reason`
`verified-by: bravebot_core::file_authority::the_reason_is_found_under_every_spelling_the_distrust_is`

## Known costs

[READ-9](#READ-9) omits saved outputs from the cells view, and [READ-10](#READ-10) returns them by
reference. These safeguards are specific to notebook-aware reads. Other routes can include saved
outputs under their ordinary trust and release rules:

- [`search`](search.md) matches the notebook's JSON lines. Both matching lines and requested context
  can contain saved outputs. The result still takes its label from the paths the search reaches.
- A program started through [`run`](run.md#RUN-4) can print saved outputs. The ordinary output rules
  apply; approval to execute a command does not by itself release its output to the planner.
- [`read_git`](read-git.md) reads committed notebook content as ordinary Git content. Its results
  can include saved outputs, subject to the same release rules as other committed files.
- A [plan's `read_file` step](../manifest.md#MANIFEST-8) fills its slot with the file's contents,
  including saved outputs, under the path's label. Later steps still have to honor that label.
- A read under a name the tool does not recognize as a notebook can return its JSON as ordinary
  text. Notebook recognition uses the supplied name's extension. This applies to alternate names
  and copies, including where the filesystem accepts a spelling the notebook check does not
  recognize. The ordinary path and trust checks still apply.

Use the cells view to inspect source without displaying saved outputs. Keep notebooks with
unreviewed saved outputs outside trusted directories unless those outputs have been removed.

- **A PDF that needs a password reaches the provider where the read was not inspected.** Only a read
  under a trusted label asks a PDF whether it needs a password ([READ-5](#READ-5)). The same file
  read under an untrusted label, through a `path_ref`, into a deferred slot or as a processor input
  is carried, and the provider's refusal answers it. The retry of
  [COMPACT-20](../compaction.md#COMPACT-20) runs for a refusal of this kind (a 400, 422 or 413, or the
  context-full failure) when the request carries more than one picture or PDF. It does not cure a
  password refusal, because the file is still sent.
- **A picture attached by [`vet_content`](vet-content.md) has no typed name, so a later read does
  not supersede it.** The request keeps every such picture whole
  ([COMPACT-20](../compaction.md#COMPACT-20)).
