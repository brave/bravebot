---
id: EDIT
title: edit_file
status: normative
governs:
  - crates/agent/src/replace.rs
  - crates/agent/src/diff.rs
  - crates/agent/src/notebook.rs
documented-by: docs/website/docs/reference/tools.md
---

## Scope

Replacing an exact passage in a file, or several in one call. `path`, `replace_all`, `cell`,
`cell_action` and `cell_type` are routing; `old_text`, `new_text` and `edits` are content. The result is a confirmation.

## Why this exists rather than a whole-file write

Reviewing a whole file body on a terminal is not review. An edit names the exact passage, so a
person approves a diff of a few lines.

## Clauses

<a id="EDIT-1"></a>
### EDIT-1: an edit refuses rather than guesses

It refuses when the passage is missing, when it occurs more than once without `replace_all`, and
when the file changed since it was read. The file has changed when its bytes differ from the ones
read, and also when its stamp (revision and number of `run` lines started) is no longer the one
taken with that read, so an edit a person answered after a `run` line started while the person was
asked writes nothing, even where the line left the bytes as they were
([TRUST-4](../trust-map.md#TRUST-4)). An edit nobody was asked about, because the permission mode or
a rule answered it, compares the revision of the stamp and not the count of `run` lines, since no
person read a diff that a program could have made untrue. The refusal comes before the endorsement
is used.

**When the passage is missing, the refusal adds one of two things about the file it was compared
against, for a trusted file only.** Either a bounded, line-numbered excerpt of the lines of the
file closest to `old_text`, or a statement that `new_text` already matches the file, never both.
The comparison that ranks lines by similarity runs only on text `Policy::read_trusted_content` has
already returned, exactly as [EDIT-4](#EDIT-4)'s own comparison does
([EDIT-2](#EDIT-2), [LABEL-5](../labels.md#LABEL-5)): an untrusted file is refused before it, with
no byte of the file shown. The excerpt is held to the limit [EDIT-4](#EDIT-4) holds its own
excerpt to, and its lines are scanned for a credential and asked about before the planner sees
them, exactly as [EDIT-4](#EDIT-4) states for a landed edit's own lines
([CRED-15](../credential-protection.md#CRED-15)): on a finding the person is asked, as for a read
of that file, and a refusal withholds the lines and says only that they are not shown. The
already-present statement is given instead of the excerpt, and only where `new_text` holds more
than one line and matches the file: a short or empty `new_text`, such as a deletion, matches
almost anywhere in an ordinary file, and saying so there would mislead rather than help. For
several passages, [EDIT-6](#EDIT-6) says which text the failing pair's comparison is made against.
Neither addition changes how a passage is matched or applies one: matching stays exact, and
nothing here is selected from.

**Why.** A guess would change bytes nobody reviewed, and a stale diff would not describe what
actually happens. The lines closest to a missing passage, or the fact that the replacement is
already there, let a stale edit be corrected without a round spent reading the file again.

**An exact passage that starts or ends inside an identifier is refused.** Identifier characters
are alphanumeric characters and underscores. A passage whose first character and the character
before it are both identifier characters, or whose last character and the character after it are,
splits an identifier, and the edit is refused before anything is changed. With `replace_all`
every occurrence is checked, and one that splits an identifier refuses the call. A passage that
begins or ends with punctuation or whitespace, a whole identifier, and a passage at either end of
the file are replaced, but each end of the passage is judged on its own: an end at punctuation,
whitespace or the edge of the file does not split an identifier, and the other end is still
checked. The check runs on the text the passage is matched against, after the missing and
ambiguous refusals, so a missing or ambiguous passage is reported as such and not as splitting an
identifier. It reads only the trusted running
text ([EDIT-2](#EDIT-2), [LABEL-5](../labels.md#LABEL-5)). The rule is language-independent and
applies to code, comments, strings, prose and non-code files alike; a partial-word edit is made by
widening the passage to the whole word.

**Why.** A unique exact substring can be the middle of a name, and an ordinary edit of it changes
only part of a symbol. This is an exception to "any exact unique passage" above.

**How an edit that is not refused lands.** An approved edit is written as an approved write is
([WRITE-10](write-file.md#WRITE-10)), and holds its crash durability and its limits. On Unix the
edited file is synced before it is renamed over the file, and its directory after, so a crash
leaves the complete old file or the complete edited one. That holds for an edit through a symbolic
link as well, which replaces the file the link leads to and leaves the link. A file with more than
one hard link whose names the lookup of [TRUST-4](../trust-map.md#TRUST-4) could not all find is
written in place: it is synced after the copy and can be left holding part of the edit by a
failure during it, and it is refused before it is truncated where it has more links than the
lookup found names. A file whose hard links were all found is staged and renamed as above. On
other hosts every existing file is written in place, so every
edit has that in-place limit: it is synced after the copy, and a failure during the copy can leave
part of the edit.

`verified-by: bravebot_agent::workspace::durability_tests::an_approved_edit_through_a_link_is_synced_and_a_crash_before_the_rename_keeps_the_file`

`verified-by: bravebot_agent::workspace::an_approved_edit_that_fails_part_way_leaves_the_file_as_it_was`
`verified-by: bravebot_agent::workspace::an_approved_edit_that_lands_records_the_edit_and_the_trust_of_its_body`
`verified-by: bravebot_agent::workspace::a_write_through_a_link_stages_beside_the_target_and_keeps_the_link`
`verified-by: bravebot_agent::workspace::replacing_a_file_through_a_symlink_inside_the_workspace_keeps_the_link`
`verified-by: bravebot_agent::workspace::a_link_put_at_the_resolved_name_after_resolving_is_replaced_and_not_followed`
`verified-by: bravebot_agent::workspace::a_staged_write_records_its_backup_and_every_name_whether_it_lands_or_fails`

`verified-by: bravebot_agent::replace::a_passage_that_starts_inside_an_identifier_is_refused`
`verified-by: bravebot_agent::replace::a_passage_that_ends_inside_an_identifier_is_refused`
`verified-by: bravebot_agent::replace::whole_identifiers_and_punctuation_delimited_text_are_replaced`
`verified-by: bravebot_agent::replace::replace_all_checks_every_occurrence`
`verified-by: bravebot_agent::replace::a_missing_or_ambiguous_passage_is_not_reported_as_splitting`
`verified-by: bravebot_agent::turn::an_edit_inside_an_identifier_is_refused_without_asking`
`verified-by: bravebot_agent::turn::a_later_pair_inside_an_identifier_changes_nothing_and_names_the_pair`

`verified-by: bravebot_agent::turn::an_ambiguous_edit_is_refused_without_asking`
`verified-by: bravebot_agent::turn::an_edit_of_a_missing_passage_is_refused`
`verified-by: bravebot_agent::turn::a_stale_edit_is_refused`
`verified-by: bravebot_agent::turn::a_run_that_started_while_an_edit_was_being_asked_voids_the_yes`
`verified-by: bravebot_agent::turn::an_edit_is_made_when_no_run_started_while_it_was_being_asked`
`verified-by: bravebot_agent::turn::a_run_that_started_while_the_mode_answered_an_edit_does_not_void_it`
`verified-by: bravebot_agent::workspace::a_stale_write_does_not_consume_the_endorsement`
`verified-by: bravebot_agent::turn::an_approved_edit_changes_only_the_matched_passage`
`verified-by: bravebot_agent::turn::a_missing_passage_shows_the_closest_lines_with_their_numbers`
`verified-by: bravebot_agent::turn::an_already_applied_edit_says_the_replacement_is_already_there`
`verified-by: bravebot_agent::turn::a_missing_passage_excerpt_does_not_show_the_planner_a_credential_unless_the_person_agrees`
`verified-by: bravebot_agent::replace::closest_lines_finds_the_nearest_lines_to_a_missing_passage`
`verified-by: bravebot_agent::replace::closest_lines_excerpt_is_held_to_its_limit`
`verified-by: bravebot_agent::replace::closest_lines_of_an_empty_file_has_nothing_to_show`
`verified-by: bravebot_agent::replace::a_short_or_empty_new_text_is_never_already_present`
`verified-by: bravebot_agent::replace::a_multi_line_new_text_already_in_the_file_is_already_present`
`verified-by: bravebot_agent::replace::already_present_is_read_through_the_files_own_terminator`
`verified-by: bravebot_agent::replace::not_found_hint_of_an_already_applied_edit_says_so`
`verified-by: bravebot_agent::replace::not_found_hint_of_a_short_new_text_shows_the_closest_lines_instead`
`verified-by: bravebot_agent::replace::not_found_hint_of_an_empty_file_has_nothing_to_add`

<a id="EDIT-2"></a>
### EDIT-2: an edit requires a trusted file

Locating a passage means comparing text, and a comparison is a decision. On a file nobody vouched
for that decision would be taken from bytes an attacker may have written, so it is refused rather
than performed. A file a program wrote is in the same state where the `run` line redirected into it
with `>` or `>>`: the harness opened that file, so it is labelled as written by a program. A file a
program opens on its own, such as the destination of `cp` or `tee`, or a file written by a command
run through `sh -c`, is not labelled, and `edit_file` accepts it where the directory is vouched for
([trust-map.md](../trust-map.md), Known costs: "A file another process drops into a trusted
directory is trusted").

The refusal says the file is closed to `edit_file`, prints the label the driver assigned, and says
that the file is not vouched for or untrusted content was written to it. It then names the routes
the same turn is offered ([TOOL-6](tool-surface.md#TOOL-6)): a whole-file write with `write_file`,
where nothing is located and the body is shown to a person in full; an edit through `run`; and
asking the person to vouch for the path. `write_file` and `run` are named only where the turn is
offered them. Where the file is named by `path` and a `read_file` of the path would put the vouch question this turn
([TRUST-8](../trust-map.md#TRUST-8): the turn is offered `read_file`, the path is a file and not a
picture, it was not already asked about this turn, no other name for it is distrusted, and somebody
answers the question), the vouch route is named as that read: outside bypass, a `read_file` that
asks the person to vouch, then `edit_file` once they have; under bypass, a `read_file` that the mode
vouches for without asking anybody, then `edit_file`, with no person named. This holds for an
unread file and for one a program wrote alike, since the read offers the vouch for both. Where no
read would put the question, a turn offered neither `write_file` nor `run` is told that only the
person can open the file, by vouching for the path, and any other turn is told to ask the person to
vouch for it. The vouch route is named on every turn, a delegate's included, because nothing on the
turn says it cannot ask a person. A file named by `path_ref` is always in the second case, because
whether a read would put the question depends on the extension of the name and on what the file
system says of it, and the name behind a reference came out of a directory nobody vouched for. The
sentence is fixed text about the path's state, the mode, the
trust map and the turn's list, and holds no byte of the file and no name. It names no reference, and
a file named by `path_ref` is never sent to a `read_file` by it.

The refusal of an empty `old_text` says what the text to replace must be and, only where the turn
is offered `write_file`, that `write_file` creates or replaces a whole file.

The edit lands on the file whose text was compared, and the file holds either all of the bytes
that were compared or all of the edit, except that a file written in place whose final copy fails
part way holds part of the edit ([WRITE-10](write-file.md#WRITE-10)). An edit that fails
before the rename leaves the old bytes in place, but the file is no longer vouched for
([TRUST-4](../trust-map.md#TRUST-4): a write that fails after it starts leaves the path untrusted),
so a later edit of it is refused here until the person vouches for it again. The other hard links
of the file are recorded as written too: none is vouched for after a failed edit, and after one
that lands each keeps the trust of the old bytes it still holds and does not take the body's
([WRITE-10](write-file.md#WRITE-10)).

`verified-by: bravebot_agent::workspace::a_staged_write_that_fails_leaves_the_path_untrusted_and_a_complete_one_publishes_trust`
`verified-by: bravebot_agent::workspace::a_staged_write_records_its_backup_and_every_name_whether_it_lands_or_fails`
`verified-by: bravebot_agent::workspace::an_approved_edit_that_fails_part_way_leaves_the_file_as_it_was`
`verified-by: bravebot_agent::workspace::an_approved_edit_that_lands_records_the_edit_and_the_trust_of_its_body`

`verified-by: bravebot_agent::turn::editing_an_untrusted_file_is_refused`
`verified-by: bravebot_agent::turn::editing_a_file_a_program_wrote_is_refused`
`verified-by: bravebot_agent::turn::a_file_a_program_opened_by_itself_is_not_closed_to_edit_file`
`verified-by: bravebot_agent::turn::the_refusal_to_edit_an_untrusted_file_names_only_the_tools_the_turn_is_offered`
`verified-by: bravebot_agent::turn::under_bypass_the_refusal_to_edit_an_unread_file_names_the_read_that_vouches_for_it`
`verified-by: bravebot_agent::turn::under_bypass_one_read_makes_an_unread_file_editable_without_asking`
`verified-by: bravebot_agent::turn::the_refusal_to_edit_a_file_already_asked_about_does_not_name_the_read`
`verified-by: bravebot_core::policy::whether_a_read_would_offer_the_vouch_is_asked_without_marking_the_path`
`verified-by: bravebot_agent::tools::tests::editing::an_empty_old_text_names_write_file_only_where_the_list_holds_it`
`verified-by: bravebot_agent::replace::the_empty_pattern_refusal_names_write_file_only_where_the_list_holds_it`
`verified-by: bravebot_agent::tools::tests::editing::an_edit_by_reference_of_an_untrusted_file_gives_the_same_hint_whatever_its_extension`

<a id="EDIT-3"></a>
### EDIT-3: an edit is approved as a diff, and cannot leave the workspace

The diff compares the whole file, so passages a long way apart are shown as separate changes. A
file whose two sides cannot be matched line by line within the bound [`read_git`](read-git.md)
states for `diff` is shown as a notice that the change is too large to show, with no changes
listed.

A run that holds no writing, such as a reader or a checker delegate, is refused before the path is
read and before anybody is asked, whatever form the edit takes
([DELEGATE-31](../delegation.md#DELEGATE-31)).

**What the planner is told.** The description says an edit inside a directory the user vouched for
is applied without a prompt ([TRUST-4](../trust-map.md#TRUST-4)), and that elsewhere the user
approves each edit as a diff unless a permission rule or mode answers for them. It does not say
every edit is put to the user.

`verified-by: bravebot_agent::tools::tests::tool_descriptions::the_writing_tools_describe_when_the_user_is_asked_and_what_a_write_replaces`
`verified-by: bravebot_agent::turn::an_edit_is_reviewed_as_a_diff`
`verified-by: bravebot_agent::turn::a_reviewed_edit_carries_both_sides_of_the_diff`
`verified-by: bravebot_agent::turn::edits_far_apart_in_a_long_file_are_approved_as_two_changes`
`verified-by: bravebot_agent::turn::an_approved_edit_is_recorded_as_endorsed`
`verified-by: bravebot_agent::turn::a_refused_edit_does_not_happen`
`verified-by: bravebot_agent::turn::an_edit_cannot_escape_the_workspace`

<a id="EDIT-4"></a>
### EDIT-4: an edit comes back with the lines it produced

The result carries each changed region of the file, with a few lines either side and their line
numbers, in front of the count of replacements. The regions are found by comparing the file before
and after rather than by locating the new text, so a deletion, an insertion and a `replace_all`
are all shown. Passages a long way apart are separate regions, with a note between them of how many
unchanged lines it stands for, and regions that touch or lie a line apart are one. The regions
together are held to a limit of lines: where they would pass it, the lines either side of each
narrow, down to one, before any change is left out, and where they still pass it the middle is cut
and a note says how many lines it dropped. Two versions too large and too different for the diff to
line up are one region from the first difference to the last. An edit that changes only a line
terminator, or adds or removes the final newline, is compared with the terminators included and
shows the lines it touched.

**Why.** A count of replacements is not a result anybody can check. A session edited eighteen
files on nothing but those counts, never looked at one of them again, and compiled none of it. The
lines around a change answer, in the result the planner already has, the question it would
otherwise spend a round asking, or worse not ask at all. A call with several passages is the same
case once for each, and one span from the first change to the last, cut in the middle, would leave
a passage inside the cut known to have landed only from the count.

**Nothing is declassified for it.** The excerpt is shaped inside the kernel and handed over
labelled, exactly as a read is, so `Policy::present` decides whether the planner sees it. Where the
label is untrusted the result is the count alone, because a quarantined excerpt would take the
confirmation down with it and a planner that cannot be told its edit landed is worse off than one
told only that. The label is the integrity of the context the edit was worked out in. The file is
trusted by this point because [EDIT-2](#EDIT-2) refuses to locate a passage in anything else, and a
context that has met something untrusted is refused before the edit is worked out, so no turn
reaches the count-alone result today. It is kept as a second refusal of the same kind, and the
choice between the two results is made from a label and nothing else.

**The lines are a read of the file, and are scanned as one is.** The excerpt is text from the file
handed to the planner, so before the result is returned the lines it shows are scanned for
credentials under [CRED-15](../credential-protection.md#CRED-15), and only those lines, those of every
region shown: a credential in the unchanged lines between two regions, in the part the excerpt cuts,
or beyond its context, is not in the planner's context.
On a finding the person is asked, as for a read of that file, and one answer covers the file for
this tool and for `read_file` alike. A value the edit's own words wrote is not asked about, since
the planner wrote it and the write was put to the person with it. The edit has landed when the
question is put, so a no does not undo it. The planner is told that the edit landed and that the
lines around it are not shown because the file holds what looks like a credential, and is told
nothing of the finding ([CRED-19](../credential-protection.md#CRED-19)).

`verified-by: bravebot_agent::turn::an_edit_shows_the_lines_it_changed`
`verified-by: bravebot_agent::tools::tests::editing::an_edit_result_shows_its_lines_only_for_a_trusted_body`
`verified-by: bravebot_agent::tools::tests::editing::an_edit_result_is_the_headline_alone_and_untrusted_where_the_choice_was_the_count`
`verified-by: bravebot_agent::turn::an_edit_does_not_show_the_planner_a_credential_beside_the_change_unless_the_person_agrees`
`verified-by: bravebot_agent::turn::an_edit_shows_the_lines_around_the_change_once_the_person_agrees_and_asks_once`
`verified-by: bravebot_agent::turn::an_agreement_to_show_a_file_covers_the_lines_an_edit_shows`
`verified-by: bravebot_agent::turn::a_credential_outside_the_lines_an_edit_shows_is_not_asked_about`
`verified-by: bravebot_agent::turn::an_edit_is_not_put_to_the_person_twice_over_a_value_the_planner_wrote`
`verified-by: bravebot_agent::replace::the_runs_an_excerpt_hands_back_carry_the_line_numbers_of_the_file`
`verified-by: bravebot_agent::replace::a_cut_excerpt_hands_back_only_the_lines_it_shows`
`verified-by: bravebot_agent::replace::a_cut_excerpt_says_how_many_lines_it_dropped`
`verified-by: bravebot_agent::replace::an_excerpt_shows_the_changed_line_with_its_neighbours`
`verified-by: bravebot_agent::replace::a_long_span_is_cut_in_the_middle_and_says_so`
`verified-by: bravebot_agent::replace::a_change_of_line_terminator_still_shows_the_line`
`verified-by: bravebot_agent::replace::removing_the_final_newline_still_shows_the_last_line`
`verified-by: bravebot_agent::replace::adding_the_final_newline_still_shows_the_last_line`
`verified-by: bravebot_agent::replace::passages_far_apart_are_each_shown_with_their_own_lines`
`verified-by: bravebot_agent::replace::the_lines_between_two_regions_are_counted_as_unchanged`
`verified-by: bravebot_agent::replace::regions_a_line_or_less_apart_are_one_and_a_wider_gap_is_counted`
`verified-by: bravebot_agent::replace::many_regions_show_less_context_before_any_is_cut`
`verified-by: bravebot_agent::replace::the_context_narrows_to_one_line_when_two_would_still_run_over`
`verified-by: bravebot_agent::replace::a_region_of_exactly_the_limit_keeps_its_three_lines_of_context`
`verified-by: bravebot_agent::replace::regions_that_cannot_all_fit_are_cut_in_the_middle_and_the_cut_is_named`
`verified-by: bravebot_agent::replace::each_region_is_handed_back_with_its_own_first_line_and_the_gaps_are_not`
`verified-by: bravebot_agent::replace::a_deletion_far_from_another_change_is_its_own_region`
`verified-by: bravebot_agent::replace::a_deletion_at_either_end_shows_the_lines_beside_it_and_emptying_a_file_shows_none`
`verified-by: bravebot_agent::replace::a_pair_too_different_to_line_up_still_shows_one_cut_span`
`verified-by: bravebot_agent::turn::every_passage_of_a_several_passage_edit_is_in_the_result`
`verified-by: bravebot_agent::turn::a_credential_beside_a_middle_passage_of_several_is_asked_about`
`verified-by: bravebot_agent::turn::an_agreed_result_shows_every_passage_and_the_credential_beside_the_middle_one`
`verified-by: bravebot_agent::turn::a_credential_between_two_passages_is_not_asked_about`

<a id="EDIT-5"></a>
### EDIT-5: an edit takes the terminator the file already has

When every line terminator in the file is `\r\n`, `old_text` and `new_text` are converted from
`\n` to `\r\n` before the passage is located and before the replacement is written, and text that
already has `\r\n` is left alone. An edit never changes a file's existing terminator. A file that
has no terminator, or only `\n`, is matched as given, and so is a file that mixes the two, since
there is no single terminator to take. An edit that differs from the passage only in its terminators
is refused as unchanged after the conversion, not before it.

The approval states the terminators in words (`line endings: CRLF kept`), because the diff
compares lines without them and a change of terminator alone would otherwise show nothing. It says
nothing when both sides end their lines in `\n`.

**Why.** A planner writes `\n`. Without the conversion, a multi-line `old_text` does not match in a
CRLF file, and a replacement that does match leaves bare `\n` among the `\r\n`: a file that is
inconsistent and a diff that looks right.

`verified-by: bravebot_agent::replace::an_lf_passage_is_found_in_a_crlf_file_and_replaced_with_crlf`
`verified-by: bravebot_agent::replace::a_multi_line_replacement_of_one_line_takes_the_files_terminator`
`verified-by: bravebot_agent::replace::text_that_already_has_crlf_is_not_doubled`
`verified-by: bravebot_agent::replace::every_occurrence_in_a_crlf_file_is_matched_and_converted`
`verified-by: bravebot_agent::replace::an_edit_that_differs_only_in_terminators_changes_nothing_in_a_crlf_file`
`verified-by: bravebot_agent::replace::an_lf_file_is_not_converted`
`verified-by: bravebot_agent::replace::a_file_that_mixes_terminators_is_matched_exactly`
`verified-by: bravebot_agent::diff::a_diff_remembers_the_terminators_of_both_sides`
`verified-by: bravebot_agent::turn::an_edit_to_a_crlf_file_keeps_its_line_endings`
`verified-by: bravebot_agent::confirm::an_edit_that_keeps_crlf_says_so`
`verified-by: bravebot_agent::confirm::a_write_that_swaps_the_terminators_says_which_way`

<a id="EDIT-6"></a>
### EDIT-6: several passages in one file are one call, one diff and all or nothing

`edits` is a non-empty array of `old_text` and `new_text` pairs for the one file `path` names, given
instead of a top-level `old_text` and `new_text` and never beside them. The pairs apply in order to
the text read once, each to the text the pair before it left, so a later pair may match text an
earlier one wrote. `replace_all` applies to every pair. [EDIT-1](#EDIT-1) holds for each pair, and a
call whose pairs together leave the file as it was is refused as unchanged. A refusal names the
pair, as `edit 2 of 3`, and no pair is applied: the file is edited in full or not at all. A pair
that is not an object, or that lacks a string `old_text` or `new_text`, is refused the same way,
and the refusal says which key is missing and which is not a string. It is made of the pair's
number and the key names, and repeats none of the text given. Where the
named pair's refusal is a missing passage, [EDIT-1](#EDIT-1)'s excerpt is drawn from the text the
pairs before it left, which is what the named pair was actually compared against, and not the file
as `path` first read it. The already-present statement is drawn from the file as `path` first read
it, not the text the pairs before it left: nothing from this call reaches the file until every pair
matches, so text an earlier pair left only in that running text has not landed, and the statement
would say otherwise.

The person is asked once, about one diff of the combined result, and [EDIT-4](#EDIT-4) shows each
changed region of it. [EDIT-2](#EDIT-2) and the planner-argument gate apply to every pair.

**Why.** Five changes to a file were five calls, five prompts and five diffs, and no point at which
the person saw the whole change. Editing several files in one call is not offered: each path is a
routing value a person approves alone ([TOOL-2](tool-surface.md)).

`verified-by: bravebot_agent::turn::several_edits_to_one_file_are_approved_once_as_one_diff`
`verified-by: bravebot_agent::turn::a_missing_passage_among_several_changes_nothing_and_names_the_pair`
`verified-by: bravebot_agent::turn::a_missing_passage_among_several_shows_the_lines_the_failing_pair_was_compared_against`
`verified-by: bravebot_agent::turn::a_later_edit_matches_the_text_an_earlier_one_wrote`
`verified-by: bravebot_agent::turn::edits_beside_a_single_pair_or_cancelling_out_are_refused`
`verified-by: bravebot_agent::turn::a_malformed_edits_argument_is_refused_without_asking_or_writing`
`verified-by: bravebot_agent::turn::a_missing_passage_among_several_is_not_told_an_earlier_pairs_text_already_landed`
`verified-by: bravebot_agent::replace::not_found_hint_does_not_call_a_still_failing_pair_already_present`
`verified-by: bravebot_agent::turn::a_malformed_edits_entry_is_named_by_number_and_field`
`verified-by: bravebot_agent::turn::a_malformed_edits_entry_refusal_repeats_none_of_the_text_given`

<a id="EDIT-7"></a>
### EDIT-7: the result says what a running language server found wrong

Where a language server for the file's language is already running, the result of an edit adds the
line numbers of the errors it reports, as [LSP-12](lsp.md#LSP-12) specifies: counts and lines in
this repository's words, never the server's, never started by the edit, and given only for a file the
trust map vouches for after the edit.

**Why.** A planner that finds a type error an edit introduced only by running a build spends a round
and a second approval on something the server already knew.

`verified-by: bravebot_agent::lsp::an_edit_reports_the_error_lines_a_running_server_found`
`verified-by: bravebot_agent::lsp::an_edit_starts_no_language_server`

<a id="EDIT-8"></a>
### EDIT-8: a notebook cell is changed by its number, and everything else in the file is kept

On a `.ipynb` file, `cell` replaces passage matching: the number a read showed ([READ-9](read-file.md#READ-9)),
from 1, with `new_text` as the cell's whole source. `cell_action` is `replace` (the default),
`insert_after`, where `cell` is the cell the new one follows and 0 puts it first and `cell_type`
(`code` by default, or `markdown`) says what it is, or `delete`, which takes no `new_text`. `cell` is
refused beside `old_text`, `edits` or `replace_all`, on a file that is not a `.ipynb`, and for a
number the notebook has no cell for. [EDIT-2](#EDIT-2) holds: a notebook nobody vouched for is not
edited, and the planner-argument gate applies to `new_text`. The edit is approved as a diff
([EDIT-3](#EDIT-3)).

**The refusal of `cell` on a file that is not a `.ipynb` depends only on a name the planner typed.**
Where the file is named by `path_ref`, the name behind the reference came out of a directory nobody
vouched for, so no answer may depend on it before the file is known to be trusted. A `cell` edit
of a file nobody vouched for gets the refusal [EDIT-2](#EDIT-2) gives, whatever the name behind
the reference ends in. Only for a file a person vouched for is the extension tested, and a `cell`
edit of a vouched `.ipynb` by `path_ref` is made.

The notebook is written back in the layout Jupyter writes, one space of indent, keys in sorted
order and a final newline, so a notebook Jupyter wrote changes only where the edit is, and one laid
out differently is rewritten into that layout and the diff shows it. The other cells, their ids,
their metadata, the notebook's own metadata and its format version are kept. Replacing a code cell
drops that cell's saved outputs and its execution count, which describe source that is no longer
there, and the diff the person approves shows them going. A new cell gets an id no cell has where the
format version gives cells ids.

**Why.** A passage inside a JSON string means escapes, array-of-lines punctuation and a unique match
in a file that repeats itself, and a planner that gets one wrong breaks the notebook. A cell number is
what a read of the notebook shows.

`verified-by: bravebot_agent::turn::an_approved_cell_edit_changes_only_that_cell`
`verified-by: bravebot_agent::turn::a_cell_edit_of_an_untrusted_notebook_is_refused`
`verified-by: bravebot_agent::turn::a_cell_argument_is_refused_beside_a_passage_and_on_a_plain_file`
`verified-by: bravebot_agent::turn::a_cell_edit_by_reference_of_an_unvouched_file_is_refused_whatever_its_name`
`verified-by: bravebot_agent::tools::tests::editing::a_cell_edit_by_reference_of_an_untrusted_file_is_refused_the_same_whatever_its_name`
`verified-by: bravebot_agent::tools::tests::editing::a_cell_edit_by_reference_of_a_vouched_file_is_made_only_on_a_notebook`
`verified-by: bravebot_agent::turn::an_insert_at_zero_puts_a_markdown_cell_first`
`verified-by: bravebot_agent::turn::an_insert_after_a_cell_defaults_to_a_code_cell_placed_after_it`
`verified-by: bravebot_agent::turn::a_delete_removes_only_the_numbered_cell`
`verified-by: bravebot_agent::tools::tests::editing::a_malformed_cell_argument_is_refused`
`verified-by: bravebot_agent::tools::tests::editing::a_well_formed_cell_argument_is_accepted_as_what_it_names`
`verified-by: bravebot_agent::notebook::a_replace_changes_one_cell_and_keeps_every_other_byte`
`verified-by: bravebot_agent::notebook::a_replaced_code_cell_loses_its_outputs_and_keeps_its_metadata_and_id`
`verified-by: bravebot_agent::notebook::a_replace_with_the_same_source_changes_nothing`
`verified-by: bravebot_agent::notebook::a_cell_that_does_not_exist_is_refused`
`verified-by: bravebot_agent::notebook::an_insert_goes_after_the_named_cell_with_an_id_nothing_else_has`
`verified-by: bravebot_agent::notebook::an_insert_at_zero_goes_first_and_past_the_end_is_refused`
`verified-by: bravebot_agent::notebook::an_insert_into_a_format_without_cell_ids_adds_none`
`verified-by: bravebot_agent::notebook::a_delete_removes_exactly_the_named_cell`

<a id="EDIT-9"></a>
### EDIT-9: a name that matches no file is edited as the file that differs from it in the kind of space

`edit_file` respells a typed `path` the same way `read_file` does
([READ-11](read-file.md#READ-11)): the same three kinds of space, the same strategy for choosing the
candidates, and the same fixed sentence, which names neither spelling. Once a file is read under
another spelling, every result the call comes back with after that carries the sentence, including
one `edit_file` refuses for a reason unrelated to the respelling itself: a missing or ambiguous
passage, a stale file, or an edit a person declines. `read_file`'s own respelling leaves a result
it refuses for such a reason without the sentence; `edit_file`'s does not. `edit_file` always reads
a file that is already there before it writes one, so a miss is never the start of a new file the
way it is for `write_file`, which does not respell ([READ-11](read-file.md#READ-11)). The spelling
opened is gated as itself: a deny rule, confinement, the trust key and label, the vouch offer and
the change token all apply to it, exactly as they do for a respelled read. Where no candidate is a
file either, and the last component of the typed name holds a space, the not-found error gets the
same hint `read_file` gives.

**Why.** A model that typed a space another kind of space replaces on disk cannot edit the file by
name any more than it can read it, for the reason [read-file.md](read-file.md) gives: the model
types the space it sees, and the file holds another.

`verified-by: bravebot_agent::turn::an_edit_finds_the_file_whose_space_is_another_kind`
`verified-by: bravebot_agent::turn::a_respelled_edit_records_the_spelling_opened_as_touched`
`verified-by: bravebot_agent::turn::an_edit_of_a_name_that_is_there_or_matches_nothing_is_not_respelled`
`verified-by: bravebot_agent::turn::a_deny_rule_on_the_spelling_opened_refuses_the_edit`
`verified-by: bravebot_agent::turn::no_trust_store_refuses_the_edit_of_the_spelling_opened_as_closed_to_editing`
`verified-by: bravebot_agent::turn::an_edit_refused_after_a_respelling_keeps_the_respelling_note`

## Known costs

- **Passage edits of trusted notebooks can report matches in saved outputs.** An edit without
  `cell` matches against the notebook's JSON, including saved outputs. The ordinary passage-edit
  rules apply: a missing passage is refused, an ambiguous match reports the occurrence count,
  and a successful edit reports the number of replacements. When [EDIT-4](#EDIT-4) releases an
  excerpt, it contains changed JSON lines and their surrounding lines, which can include saved
  outputs. If the excerpt's label is untrusted, only the replacement count is returned.
  [EDIT-2](#EDIT-2) still requires a trusted file. Use the
  numbered cell edit in [EDIT-8](#EDIT-8) to change a cell's source.
