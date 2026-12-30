---
id: LIST
title: list_files
status: normative
governs:
  - crates/agent/src/glob.rs
  - crates/agent/src/workspace.rs
  - crates/agent/src/workspace/error.rs
  - crates/agent/src/workspace/results.rs
documented-by: docs/website/docs/reference/tools.md
---

## Scope

Listing what is in a directory. `directory`, `pattern` and `depth` are routing; there are no
content arguments. `read` is the planner's request, as `fetch_url`'s is, for a quarantined listing
to be released in the result that returned it ([VET-6](vet-content.md#VET-6)); it names no path and
decides no label. The result is the paths, or one reference per entry when the planner may not see
them, or one reference for the listing when the call asked to read and the release was not made.

## Clauses

<a id="LIST-1"></a>
### LIST-1: a filename is content, so an untrusted listing is quarantined

A listing is trusted only if every file it touched is, each asked about under every name it has, as
a read of it is ([TRUST-2](../trust-map.md#TRUST-2)). A file can be named to read like an
instruction, so the names are treated as content and not shown to the planner.

A call with `read: true` has an untrusted listing released in the same result where the mode or a
check answers `vet_content`, with the label and trail entry a `vet_content` call on it would give
([VET-6](vet-content.md#VET-6)). The names then reach the planner as a trusted listing's do, with
the same sentences about a cap, a pattern, a directory that could not be opened and links. A run not
offered `vet_content`, which a delegate is, is offered no `read`
([VET-6](vet-content.md#VET-6)); [LIST-2](#LIST-2) says how it reads a file an untrusted listing
found.

**The same bytes come back from a language server, and [LSP-3](lsp.md#LSP-3) treats them the same
way.** An answer naming a file nobody vouched for is quarantined whole, because a location is a name
*and* a position and the remedy [LIST-2](#LIST-2) uses here, a reference the planner passes where it
would have typed a path, carries no position.

`verified-by: bravebot_agent::workspace::list_enumerates_files_recursively`
`verified-by: bravebot_agent::turn::untrusted_listings_never_reach_the_model`
`verified-by: bravebot_agent::workspace::files_vouched_under_a_link_spelling_outside_every_opened_directory_keep_that_trust_in_a_walk`
`verified-by: bravebot_agent::workspace::a_search_or_listing_through_a_link_in_an_untrusted_subtree_stays_untrusted`
`verified-by: bravebot_agent::workspace::a_listing_of_a_hard_link_to_a_distrusted_file_is_untrusted`
`verified-by: bravebot_agent::turn::an_unscreened_unattended_search_or_listing_that_asks_to_read_is_handed_it_in_the_same_result`

<a id="LIST-2"></a>
### LIST-2: a quarantined listing returns one reference per entry, not one for the listing

The planner passes the reference where it would have typed a path, and is never told a filename.

One case returns a single reference instead. A call with `read: true`, where the mode or a check
answers `vet_content`, has the listing held as one slot, as the planner would read it, so that one
release covers it ([VET-6](vet-content.md#VET-6)). Where that release is not made (a check that does
not say `safe`, a slot past the output cap) the planner is given that one reference, with the cap,
link and pattern sentences beside it. Where a person answers `vet_content`, `read` changes nothing
and the listing comes back one reference per entry. Which shape a listing takes is decided by the
planner's argument, the mode, the auto-vetting setting and whether `vet_content` is offered, never by
what the listing holds.

That covers what a call says about itself as well as what it returns. A tool asked to act on a
reference reports its result, its refusal and its failure about the reference, never about the file
behind it: a sentence a tool produces is trusted text the planner reads as the driver's own
([LABEL-3](../labels.md#LABEL-3)), so a filename formatted into one is the disclosure this clause
withholds, arriving in the strongest position the design has.

A symbolic link is not named either. The walk counts the links it meets and does not enter, and the
result carries that count ([LIST-6](#LIST-6)).

The result says once what its references are: where the entries are from, what a reference to a file
is for, and what a reference to a directory is for. Files that sit next to each other and share a
label are given as a run, a count with the first and last reference and the label they share, and a
file on its own has a line with its reference and label. The directories a bounded walk stopped at
([LIST-5](#LIST-5)) are given as runs the same way. A run is cut where the label changes and where
files end and directories start, so a run never mixes the two. Where some line is a range, the
header says once that every reference in a range is what its line says, and each is still a
reference the planner can name.
Which entries are files and which are directories comes from where the entry sits in the listing,
never from its name. The header names only the tools the run is offered, as the description of a
single reference does.

What a reference to a file is for depends on the entry's label, which comes from the trust map when
the entry is reserved and which the entry's line already shows. The header has one sentence for each
label class among the listing's files, never one per entry. For files labelled untrusted it says
that the reference already is the file, and, where the run is offered read_file, that read_file has
nothing to add; a run not offered read_file is not told its name
([TOOL-6](tool-surface.md#TOOL-6)). A run offered
read_file and not `vet_content`, which a delegate is ([VET-2](vet-content.md#VET-2)), is told
instead that it reads such a file by naming the entry's reference as read_file's `path_ref` or by
giving read_file a path it types, and that read_file offers to vouch for a file nobody vouched for
and shows what it holds where the offer is accepted, a picture or a PDF still coming back as a
reference. A `path_ref` is offered for a vouch whatever the name behind it
([TRUST-8](../trust-map.md#TRUST-8)), and a delegate's offer is answered against the mode it was
lent ([MODE-9](../permission-modes.md#MODE-9)). Where nobody can be asked and the mode does not
answer the offer ([CLI-1](../cli.md#CLI-1)) the offer is refused, so that run is told read_file has
nothing to add. An unattended run in bypass has nobody to ask, and its mode answers the offer, so
it is told that read_file offers to vouch.
The sentence names read_file and never `vet_content` ([TOOL-6](tool-surface.md#TOOL-6)), and names
no mode, since a person and the bypass mode both answer the offer. For files labelled
trusted it says that the label lets the planner read them, which is not always a person's vouch,
and that read_file shows the file when the entry's reference is named as `path_ref`,
and that a picture or a PDF is attached to the next message ([READ-5](read-file.md#READ-5)), while
a file that is no longer trusted when it is read comes back as a reference ([READ-1](read-file.md#READ-1)). That
sentence names read_file only where the run is offered it. The driver does not work out which
entries are pictures, because that would mean reading the names. Where no file is labelled
trusted, one sentence covers every file and names no label.

**Why.** One reference for the whole listing would leave the planner holding an address it cannot
use, and it would guess globs to see which came back empty. Describing every entry in full repeats
the same sentence for each one, and the result is sent again every round: at 110 entries that is
about 32 KB (~8k tokens) a round, and one invitation per directory to list the same directory again.
A line per file costs the same way: 2000 files nobody vouched for were about 40k characters a
round. A file's line carries no name, so files that share a label differ only in their references,
and a range keeps every one of those.

**Why the label.** A single sentence telling the planner read_file has nothing to add for every file
leaves it unable to read a trusted file, since it holds a reference and no name, so it guesses names
until a read works.

**Why a run without `vet_content` is told of read_file.** It is offered no `read` and cannot call
`vet_content`, so the vouch read_file offers is the one way it has to read a file the listing found.
A delegate told that read_file has nothing to add holds a reference with no move that reads it,
so it guesses what the file holds.

`verified-by: bravebot_agent::turn::a_large_quarantined_listing_says_what_its_references_are_once`
`verified-by: bravebot_core::reference::a_listing_is_described_once_with_a_line_per_run_of_files_and_one_per_run_of_directories`
`verified-by: bravebot_core::reference::a_run_of_files_that_share_a_label_is_one_line_with_a_count`
`verified-by: bravebot_core::reference::a_listing_of_one_file_is_one_line_and_mentions_no_range`
`verified-by: bravebot_core::reference::files_with_different_labels_are_not_counted_together`
`verified-by: bravebot_core::reference::a_listing_that_mixes_files_and_directories_cuts_a_run_at_each_change_of_kind`
`verified-by: bravebot_core::reference::a_run_of_references_that_skips_a_slot_id_is_caught`
`verified-by: bravebot_agent::turn::a_quarantined_listing_of_many_files_gives_them_as_one_run`
`verified-by: bravebot_core::reference::directories_with_different_labels_are_not_counted_together`
`verified-by: bravebot_core::reference::the_header_of_a_listing_names_only_the_moves_the_run_is_offered`
`verified-by: bravebot_core::reference::a_listing_of_one_directory_is_one_line_and_names_no_file_move`
`verified-by: bravebot_core::reference::a_mixed_listing_says_once_per_label_what_a_file_reference_is_for`
`verified-by: bravebot_core::reference::a_listing_of_one_label_says_only_that_labels_sentence`
`verified-by: bravebot_core::reference::a_trusted_entry_names_read_file_only_where_the_run_is_offered_it`
`verified-by: bravebot_agent::turn::a_trusted_entry_of_a_mixed_listing_is_read_through_its_reference`
`verified-by: bravebot_core::reference::an_untrusted_entry_names_read_file_where_it_is_the_one_route_and_can_be_answered`
`verified-by: bravebot_agent::turn::a_delegate_is_told_read_file_offers_to_vouch_for_a_file_its_walk_found`
`verified-by: bravebot_agent::turn::a_delegate_whose_offer_to_vouch_nobody_answers_is_not_told_read_file_offers_one`
`verified-by: bravebot_agent::turn::a_delegate_of_an_attended_run_that_asks_is_told_read_file_offers_to_vouch`
`verified-by: bravebot_agent::turn::a_delegate_of_an_unattended_run_in_bypass_is_told_read_file_offers_to_vouch`
`verified-by: bravebot_core::policy::an_entry_reference_names_its_directory_and_never_its_file`
`verified-by: bravebot_core::policy::reserving_the_wrong_number_of_names_is_refused`
`verified-by: bravebot_agent::tools::tests::editing::an_edit_by_reference_that_cannot_be_read_does_not_name_the_file`
`verified-by: bravebot_agent::workspace::a_failure_is_worded_about_the_name_the_caller_may_say`
`verified-by: bravebot_agent::tools::tests::editing::a_deferred_read_that_fails_does_not_name_the_file`
`verified-by: bravebot_agent::tools::tests::editing::a_deferred_read_a_rule_denies_does_not_name_the_file`
`verified-by: bravebot_agent::tools::tests::editing::a_deferred_read_of_a_removed_file_does_not_name_the_file`
`verified-by: bravebot_agent::tools::tests::editing::an_edit_by_reference_to_a_removed_file_does_not_name_the_file`
`verified-by: bravebot_agent::tools::tests::editing::a_read_by_reference_to_a_removed_file_does_not_name_the_file`
`verified-by: bravebot_agent::workspace::a_listing_leaves_out_a_directory_it_cannot_open_and_says_so`
`verified-by: bravebot_agent::tools::tests::editing::a_listing_that_cannot_open_a_directory_does_not_name_it`
`verified-by: bravebot_agent::turn::asking_to_read_a_search_or_listing_changes_nothing_where_a_person_answers_for_it`
`verified-by: bravebot_agent::turn::a_search_or_listing_kept_back_after_asking_to_read_says_so_and_keeps_its_notes`

<a id="LIST-3"></a>
### LIST-3: the glob is literal and the matcher does not backtrack

The matcher is hand written. `*` and `?` do not cross `/`, `**` does, and a brace group is
expanded into the plain patterns it stands for before the walk rather than matched during it.
An expansion past the cap on how many patterns it may produce in all falls back to matching the
pattern literally, which finds nothing and is reported as finding nothing. Version-control and
build directories are skipped, and the tool description names every skipped directory, since the
result does not and a skipped `vendor` or `build` would otherwise read as absent. The description
also says that a symbolic link is not entered ([LIST-6](#LIST-6)).

A pattern with no `/` is matched against the file name alone. One with a `/` is matched against
the path from the directory the call named and against the path from the workspace root, and a
file either reading matches is kept. `search`'s `include` is read the same way.

A listing does not open a subdirectory that no file beneath it can be selected from. The test is
made on the expanded patterns and the subdirectory's relative name alone, for each reading and each
brace expansion: a subdirectory is skipped only where no reading of any expansion can reach it. A
pattern whose first segment is a literal name (`.somefolder/**`, `crates/agent-*/src/**`) reaches only
the directories that name leads to, and a segment with `*` or `?` after that first one matches the
names it can match and no others. Pruning does nothing, and every directory is opened, for each of
these patterns: one with no `/`; one whose first segment contains `*` or `?` (`*/profile.json`,
`?/x/y.rs`, `agent-*/src`, and `**/*.rs`, whose first segment is `**`); one that still holds a `{`
or `}` because an oversized expansion or an unbalanced brace left it as its literal; and no pattern
at all. Each brace alternative is tested on its own, so a directory is kept when any alternative can
reach it, and an alternative with no `/` keeps every directory. A pattern segment that is empty
(`src/`, `a//b`) can never be satisfied, since a path segment is never empty, so such a pattern
reaches nothing beneath any directory. The test runs
after the permission rules and after the directory bounds of [LIST-5](#LIST-5), so what a rule
withholds, which subdirectories a bounded walk takes and which it stops at or leaves out do not
change: only the descent is skipped. A skipped directory is not opened, so it cannot set the
unreadable-directory flag, and the links in it are not counted ([LIST-6](#LIST-6)). Only a listing
skips directories; the walk of a search or a repository map opens each.

**Why.** A backtracking pattern arriving through a turn is a denial-of-service vector. Expanding a
group before the walk is what keeps that bound: each alternative is an ordinary pattern applied
once per path, so a group costs a multiple of the work and never a power of it.

**Why both readings.** A caller naming a directory writes the rest of the path from there, and one
naming none writes it from the root, and planners write both. Read from the root alone,
`*/profile.json` under `projects` selects nothing, which [SEARCH-5](search.md#SEARCH-5) then
reports as a glob to rewrite, and the planner rewrites a glob that was right. Kept to either
reading, every glob that selected a file before still does. A pattern only narrows a walk the
directory and the permission rules have already bounded, so the wider reading reaches no file the
call could not have listed.

`verified-by: bravebot_agent::glob::a_path_pattern_anchors_at_the_root`
`verified-by: bravebot_agent::glob::a_question_mark_matches_one_character`
`verified-by: bravebot_agent::glob::a_double_star_crosses_directories`
`verified-by: bravebot_agent::glob::a_brace_group_matches_each_alternative`
`verified-by: bravebot_agent::glob::an_oversized_expansion_falls_back_to_the_literal`
`verified-by: bravebot_agent::glob::a_pathological_pattern_does_not_blow_up`
`verified-by: bravebot_agent::workspace::the_original_noise_directories_are_still_skipped`
`verified-by: bravebot_agent::workspace::noise_directories_from_other_ecosystems_are_skipped`
`verified-by: bravebot_agent::tools::tests::glob_arguments::both_glob_arguments_describe_the_matcher_the_same_way`
`verified-by: bravebot_agent::tools::tests::glob_arguments::list_files_names_every_directory_its_walk_skips`
`verified-by: bravebot_agent::workspace::a_listing_glob_may_be_written_from_the_directory_it_names`
`verified-by: bravebot_agent::workspace::a_search_include_may_be_written_from_the_directory_it_names`
`verified-by: bravebot_agent::glob::a_literal_prefix_rules_out_a_sibling_directory`
`verified-by: bravebot_agent::glob::a_wildcard_segment_is_followed_exactly`
`verified-by: bravebot_agent::glob::a_double_star_keeps_every_depth_below_its_prefix`
`verified-by: bravebot_agent::glob::a_pattern_with_no_literal_directory_prefix_prunes_nothing`
`verified-by: bravebot_agent::glob::every_brace_alternative_may_keep_a_directory`
`verified-by: bravebot_agent::glob::a_pattern_whose_last_segment_is_a_directory_name_has_no_file_beneath_it`
`verified-by: bravebot_agent::glob::pruning_never_hides_a_matching_file`
`verified-by: bravebot_agent::glob::an_empty_pattern_segment_can_never_be_satisfied`
`verified-by: bravebot_agent::glob::a_pattern_with_many_double_stars_is_answered`
`verified-by: bravebot_agent::workspace::a_pattern_naming_one_directory_opens_only_that_directory`
`verified-by: bravebot_agent::workspace::a_wildcard_segment_and_a_brace_group_in_the_prefix_prune_exactly`
`verified-by: bravebot_agent::workspace::a_pattern_prunes_by_either_reading_of_it`
`verified-by: bravebot_agent::workspace::a_pattern_with_no_slash_skips_no_directory`
`verified-by: bravebot_agent::workspace::a_pattern_with_a_literal_prefix_does_not_change_which_directories_a_bounded_walk_takes`
`verified-by: bravebot_agent::workspace::a_rule_still_keeps_a_directory_a_pattern_names_out_of_a_listing`

<a id="LIST-4"></a>
### LIST-4: a truncated listing says it was truncated

Output is capped, and the cap is reported. Reported to the planner whether or not it may read the
names, since a listing handed over as one reference per entry is exactly the case where a notice
inside the body reaches nobody.

A listing given a depth shares the cap across directories: it takes at most 200 files and at most
200 subdirectories from any one directory ([LIST-5](#LIST-5)), and a listing that left files or
subdirectories out that way is reported as truncated too.

**Why.** Silence would let the planner conclude a file does not exist when the answer was cut off.

A listing's walk also runs under the time budget of a search, `search.maxSeconds`
([SEARCH-3](search.md#SEARCH-3), [SEARCH-9](search.md#SEARCH-9)), 10 seconds where the settings name
none. A listing opens no file, so the budget bounds the walk and nothing else. The tool description tells the
planner that a listing stops at a time limit and says so, and that a directory, a depth or a
pattern that starts with a literal directory narrows it. The clock is asked before
each file and each subdirectory the walk takes, so the walk stops at the next entry. What it had
collected is the listing, in the walk's sorted order, and the result says that the listing ran out
of time, that it is incomplete, and that a directory, a pattern or a depth narrows it. The clock is
a fact of its own, apart from the caps: a listing both cut by a cap and stopped by the clock says
both, whether the planner reads the names or a quarantined listing was kept back after `read: true`
as one reference. A `list_files` step of a manifest says on its line that the list ran out of time
and is incomplete, since the line is what the person reads of the step. A time cut is
not deterministic, as the time cap of a search is not ([SEARCH-3](search.md#SEARCH-3)): the entries
collected are the head of the same order on every run, and how many there are depends on how fast the
disk was. A listing that ran out of time before it took any file is not worded `(no files)` and does
not say the pattern matched no file, since the walk did not look at the whole tree. The sentence is
fixed words with no name in it, and it travels beside the references when the listing is
quarantined, as the cap does. Whether the clock ran out is a fact about the walk, released with the
cap and the unreadable-directory flag by the release that already exists, so it adds no use of
`declassify`. A search's walk and a repository map's have no clock ([SEARCH-9](search.md#SEARCH-9)).

`verified-by: bravebot_agent::workspace::a_listing_past_the_cap_reports_truncation`
`verified-by: bravebot_agent::workspace::a_bounded_listing_shares_its_cap_across_directories`
`verified-by: bravebot_agent::workspace::a_bounded_listing_takes_at_most_the_cap_of_subdirectories_from_one_directory_and_goes_on`
`verified-by: bravebot_agent::workspace::a_directory_of_exactly_the_subdirectory_cap_leaves_none_out_and_one_more_leaves_one_out`
`verified-by: bravebot_agent::workspace::a_directory_cut_for_subdirectories_counts_as_one_entry_against_the_whole_walk_cap`
`verified-by: bravebot_agent::workspace::the_whole_walk_cap_is_reported_where_several_directories_each_exceed_the_subdirectory_cap`
`verified-by: bravebot_agent::workspace::a_listing_within_the_cap_reports_no_truncation`
`verified-by: bravebot_agent::turn::a_quarantined_listing_tells_the_model_it_was_capped`
`verified-by: bravebot_agent::turn::a_quarantined_listing_says_how_many_files_each_cut_directory_left_out`
`verified-by: bravebot_agent::turn::a_quarantined_listing_says_how_many_subdirectories_a_cut_directory_left_out`
`verified-by: bravebot_agent::turn::a_released_search_or_listing_keeps_its_cap_and_paging_notes`
`verified-by: bravebot_agent::turn::a_search_or_listing_kept_back_after_asking_to_read_keeps_its_cap_and_paging_notes`
`verified-by: bravebot_agent::workspace::a_listing_that_ran_out_of_time_says_so`
`verified-by: bravebot_agent::workspace::a_search_walks_the_whole_tree_whatever_its_clock_says`
`verified-by: bravebot_agent::tools::tests::editing::a_listing_that_ran_out_of_time_says_so_and_how_to_narrow_it`
`verified-by: bravebot_agent::tools::tests::editing::a_listing_that_ran_out_of_time_before_finding_a_file_is_not_an_empty_directory`
`verified-by: bravebot_agent::tools::tests::editing::a_quarantined_listing_carries_the_time_out_beside_its_references`
`verified-by: bravebot_agent::turn::a_quarantined_listing_that_ran_out_of_time_says_so_beside_its_references`
`verified-by: bravebot_agent::turn::sentences::a_timed_out_listing_is_told_beside_the_reference_and_not_as_a_cap`
`verified-by: bravebot_agent::turn::a_kept_back_listing_that_ran_out_of_time_says_so`
`verified-by: bravebot_agent::turn::a_kept_back_listing_says_both_that_it_ran_out_of_time_and_that_it_met_a_link`
`verified-by: bravebot_agent::turn::a_kept_back_listing_cut_by_a_cap_and_by_the_clock_says_both`
`verified-by: bravebot_agent::manifest::a_listing_step_that_ran_out_of_time_says_the_list_is_incomplete`

<a id="LIST-5"></a>
### LIST-5: a listing walks the whole tree unless it is given a depth, and says where it stopped

`depth` is how many directory levels below `directory` are walked. One is that directory and no
further. Absent, the walk reaches every file under it that a permission rule does not cover, which
is what a caller that names no depth gets. A rule keeps a path out of the listing and a directory
out of the walk; see [permissions.md](../permissions.md).

A directory a bounded walk did not descend into is named in the result alongside the files, so
what comes back describes the shape of the tree and not only the part of it that was read. The
pattern does not apply to those: it says which files are wanted, and a directory is where the
answer might be rather than an answer.

A quarantined listing names them the only way it names anything, as one of the references
[LIST-2](#LIST-2) hands over per entry, and the result says which of them stand for a directory the
walk stopped at, in runs given as [LIST-2](#LIST-2) gives them. A reference standing for a
directory is refused where a path is expected, so the difference is enforced and not only stated.

A bounded walk takes at most 200 files from any one directory, counted after the pattern and the
permission rules. A directory with more is named in the result with how many of its files were left
out, the way a directory the walk stopped at is named, and listing it with no depth shows the rest.

A bounded walk also takes at most 200 subdirectories from any one directory, whether it goes into
them or stops at them. They are taken in the walk's sorted-name order, from a budget of their own
that the directory's files do not spend, so a directory of 200 files and 200 subdirectories is
listed whole. They are counted after the permission rules, so a subdirectory a rule covers is
neither listed nor counted as left out. The pattern does not apply to directories, so it does not
change which are taken or how many are left out. A directory with more is named in the result with
how many of its subdirectories were left out, and a directory cut for both files and subdirectories
is named once, with both counts. A listing with no depth names files only, so listing the directory
that way shows the files under the subdirectories left out and names none of them.

The counts come from directory entries and no file's bytes. A walk with no depth is not held to
either bound, since it asked for every file, and keeps only the cap of [LIST-4](#LIST-4). In a
quarantined listing the directory is a directory reference after the ones the walk stopped at, and
the counts travel beside the references paired with that reference, as the link count of
[LIST-6](#LIST-6) does. They are released with the entry count and add no use of `declassify`, and
the reference they are paired with is chosen by position, never by a name.

**Why.** Without a bound the only listing on offer is every path at every depth, which in a real
repository is thousands of them. That is paid for in the planner's context, again on every round
that resends it, and again in each delegate handed the same question. The common question is what
a project holds rather than every file it contains, and a listing bounded to one level answers it
in the space of a screen.

**Why the directories.** A bounded listing of files alone describes a tree with no branches. A
planner reading one concludes there is no source directory and looks no further, which is worse
than the listing it was trying to avoid. Whether the names may be read decides who is told them
and not which entries there are, so a quarantined listing of the same directory stops in the same
places. A reference standing for a directory while reading like a file is the other half of that:
it sends the planner to open bytes that are not there, and a write aimed at one asks a person to
endorse a file over a directory they own.

**Why the per-directory cap.** Without one, a walk in name order spends the whole cap on the first
directory that holds thousands of files and lists no directory after it. Those entries are paid for
in the planner's context on every round that resends them.

**Why subdirectories are bounded too.** Without a bound, one directory holding thousands of
subdirectories at the depth limit fills the cap of 2000 entries, and the directories after it in
name order are never listed, so a bound on files alone leaves the rest of the tree hidden. A
directory the walk goes into adds its own entries to the listing, so one holding thousands of those
fills the cap the same way, which is why the bound counts a subdirectory whether the walk goes into
it or stops at it. The budget is separate from the one for files so that the count of files left out
of a directory does not depend on how many subdirectories it holds.

`verified-by: bravebot_agent::workspace::a_listing_given_a_depth_descends_no_further_than_that`
`verified-by: bravebot_agent::workspace::a_depth_limited_listing_names_the_directories_it_stopped_at`
`verified-by: bravebot_agent::workspace::a_pattern_does_not_hide_the_directories_a_bounded_walk_stopped_at`
`verified-by: bravebot_agent::workspace::a_listing_with_no_depth_walks_the_whole_tree`
`verified-by: bravebot_agent::workspace::a_depth_of_two_or_more_walks_that_many_levels_and_names_where_it_stopped`
`verified-by: bravebot_agent::workspace::a_bounded_listing_shares_its_cap_across_directories`
`verified-by: bravebot_agent::workspace::an_unbounded_listing_takes_every_file_of_a_large_directory`
`verified-by: bravebot_agent::workspace::a_cut_walk_root_is_named_dot_and_a_cut_subdirectory_by_its_name`
`verified-by: bravebot_agent::workspace::a_bounded_listing_takes_at_most_the_cap_of_subdirectories_from_one_directory_and_goes_on`
`verified-by: bravebot_agent::workspace::a_bounded_listing_goes_into_at_most_the_cap_of_subdirectories_of_one_directory`
`verified-by: bravebot_agent::workspace::a_bounded_listing_cut_only_for_subdirectories_names_the_directory_once_with_the_count`
`verified-by: bravebot_agent::workspace::a_bounded_listing_cut_for_files_and_subdirectories_names_the_directory_once_with_both_counts`
`verified-by: bravebot_agent::workspace::a_directory_cut_for_subdirectories_keeps_its_own_count_when_an_entered_child_is_cut_too`
`verified-by: bravebot_agent::workspace::a_subdirectory_a_rule_covers_is_neither_listed_nor_counted_as_left_out`
`verified-by: bravebot_agent::workspace::a_pattern_does_not_change_how_many_subdirectories_a_bounded_listing_takes`
`verified-by: bravebot_agent::workspace::an_unbounded_listing_goes_into_every_subdirectory_of_a_directory`
`verified-by: bravebot_agent::workspace::a_directory_of_exactly_the_subdirectory_cap_leaves_none_out_and_one_more_leaves_one_out`
`verified-by: bravebot_agent::workspace::a_directory_cut_for_subdirectories_counts_as_one_entry_against_the_whole_walk_cap`
`verified-by: bravebot_agent::workspace::the_whole_walk_cap_is_reported_where_several_directories_each_exceed_the_subdirectory_cap`
`verified-by: bravebot_agent::tools::tests::editing::a_bounded_listing_names_a_directory_it_cut_with_how_many_files_it_left_out`
`verified-by: bravebot_agent::tools::tests::editing::a_bounded_listing_names_a_directory_it_cut_for_subdirectories_with_how_many_it_left_out`
`verified-by: bravebot_agent::tools::tests::editing::a_bounded_listing_cut_for_files_and_subdirectories_names_the_directory_once_with_both_counts`
`verified-by: bravebot_agent::tools::tests::editing::a_bounded_listing_cut_for_files_only_says_nothing_about_subdirectories`
`verified-by: bravebot_agent::turn::a_quarantined_listing_says_how_many_files_each_cut_directory_left_out`
`verified-by: bravebot_agent::turn::a_quarantined_listing_says_how_many_subdirectories_a_cut_directory_left_out`
`verified-by: bravebot_agent::turn::a_quarantined_listing_pairs_each_cut_directorys_counts_with_its_own_reference`
`verified-by: bravebot_agent::turn::sentences::a_listing_cut_per_directory_names_each_reference_with_what_it_left_out`
`verified-by: bravebot_agent::turn::sentences::a_listing_cut_for_subdirectories_names_each_reference_with_what_it_left_out`
`verified-by: bravebot_agent::turn::sentences::a_listing_cut_for_files_and_subdirectories_names_each_reference_with_both_counts`
`verified-by: bravebot_agent::turn::a_bounded_quarantined_listing_hands_over_the_directories_it_stopped_at`
`verified-by: bravebot_core::policy::an_entry_that_is_a_directory_is_not_offered_as_a_file`
`verified-by: bravebot_core::policy::a_directory_reference_is_refused_where_a_path_is_expected`

<a id="LIST-6"></a>
### LIST-6: a listing says how many symbolic links it did not enter, as a number

A walk does not enter a symbolic link, to a file or to a directory, at any depth, and does not list
it ([permissions.md](../permissions.md)). It counts the links it meets, and the result says how many
were not entered. The count is a number and never a name, because a link's name is a filename
([LIST-2](#LIST-2)) and where it points is not read. A listing that holds no files and met links
says so and does not say the directory is empty. A listing that met none words its empty result as
before.

The count is taken from the file type of each directory entry, which is metadata and not file
bytes, so nothing the planner may not read decides it. It is released the way the cap and the
unreadable-directory flag of [LIST-4](#LIST-4) are, and it travels beside the references when the
listing is quarantined, since a sentence inside that body reaches nobody. The tool description tells
the planner that a link is not entered and that the directory a link points to is listed by its own
name to see what is behind it.

On Unix the walk lists each directory from a descriptor held on it. The listed directory is opened
with no link at any component, and each subdirectory is opened from its parent's descriptor without
following a link. This holds for the main walk and for the walk that checks whether a covered
directory holds a file the pattern selects. A directory replaced by a link after the walk listed
it as a directory is not entered and is counted as a directory that could not be read
([LIST-4](#LIST-4)), and no name beneath the link is listed. Elsewhere each directory is read by
path, and such a link is followed ([TRUST-10](../trust-map.md#TRUST-10), Known costs). A listing
read that way says so as a fact apart from the unreadable-directory flag: its body says that a
directory replaced by a link while it ran may have been followed and that the listing is unchecked,
and the sentence travels beside the references when the listing is quarantined and is written on
the line of a `list_files` step in a manifest. The fact is the platform's and holds no name, so it
is released as the link count is. A listing on a system that anchors the walk says nothing of it.

**Why.** A project's `.bravebot/skills` holds links to skills kept elsewhere, and a listing of it
read `(no files)`. The planner took that for an empty directory and looked elsewhere for files that
were one listing away. Following the link instead would put a walk's reach in the hands of whoever
placed the link, and this clause adds no reach. `repo_map` has the same walk and does not report the
count: [repo-map.md](repo-map.md).

`verified-by: bravebot_agent::workspace::a_listing_counts_every_symbolic_link_it_did_not_enter`
`verified-by: bravebot_agent::workspace::a_directory_skipped_for_the_pattern_does_not_add_its_links_to_the_count`
`verified-by: bravebot_agent::tools::tests::editing::a_listing_counts_the_links_it_did_not_enter_and_does_not_name_them`
`verified-by: bravebot_agent::tools::tests::editing::a_directory_swapped_for_a_link_while_a_listing_walks_is_not_entered`
`verified-by: bravebot_agent::tools::tests::editing::a_quarantined_listing_carries_the_link_count_beside_its_references`
`verified-by: bravebot_agent::turn::a_quarantined_listing_tells_the_model_how_many_links_it_did_not_enter`
`verified-by: bravebot_agent::turn::sentences::links_not_entered_are_counted_beside_the_reference_and_no_note_means_none`
`verified-by: bravebot_agent::tools::tests::glob_arguments::list_files_names_every_directory_its_walk_skips`
`verified-by: bravebot_agent::workspace::a_listing_does_not_follow_its_root_swapped_for_a_link_after_the_resolve`
`verified-by: bravebot_agent::workspace::the_check_beneath_a_fenced_directory_does_not_follow_a_directory_swapped_for_a_link`
`verified-by: bravebot_agent::workspace::a_listing_says_when_its_walk_is_not_anchored_and_only_then`
`verified-by: bravebot_agent::tools::tests::editing::a_listing_read_by_path_says_so_in_its_body_and_is_not_a_cap`
`verified-by: bravebot_agent::tools::tests::editing::a_quarantined_listing_carries_the_read_by_path_fact_beside_its_references`
`verified-by: bravebot_agent::turn::a_quarantined_listing_read_by_path_says_so_beside_its_references`
`verified-by: bravebot_agent::turn::sentences::a_listing_read_by_path_is_told_beside_the_reference`
`verified-by: bravebot_agent::manifest::a_listing_step_read_by_path_says_the_list_is_unchecked`

<a id="LIST-7"></a>
### LIST-7: a listing whose pattern selected no file says so, and names syntax the matcher lacks

A call with a `pattern` whose result holds no file says that no file matched the pattern and that
this says nothing about whether such a file exists. The sentence also says that matching is
case-sensitive and that a brace group such as `{r,R}eadme*` covers both cases. It is written when
the result is empty and when it holds only the directories a bounded walk stopped at
([LIST-5](#LIST-5)), which the pattern does not apply to and which would otherwise read as a listing
in which the pattern worked. A call with no pattern words its empty result as before. A listing
that ran out of time ([LIST-4](#LIST-4)) does not say it: the walk did not look at the whole tree,
so the pattern selecting nothing is not what the empty answer is about, and the sentence about the
clock is said in its place.

When the pattern holds a character class, an extended glob or a leading `!`, the sentence adds the
advice `search` gives for an `include` ([SEARCH-5](search.md#SEARCH-5)), from the same function. The
advice is decided from the pattern the planner typed and reads nothing in the tree. Whether a file
was selected is the count of files in the result, which is released with the entry count and the
directory count of [LIST-5](#LIST-5) and adds no use of `declassify`. Like the link count of
[LIST-6](#LIST-6) the sentence travels beside the references when the listing is quarantined, since
a sentence inside that body reaches nobody.

The tool description says that matching is case-sensitive and that `{r,R}eadme*` matches both
cases, in the same words as the `include` of `search`. `list_files` has no switch for case. The
`case_sensitive` argument of `search` applies to its pattern and not to its `include`, so the
description of `include` carries the same statement.

**Why.** `readme*` does not list `README.md`, and the answer was empty or only subdirectories. The
planner took that for a directory with no readme, or retried with a character class that fails the
same way. An unreadable pattern must not come back looking like a fact about the tree.

`verified-by: bravebot_agent::tools::tests::editing::a_pattern_that_selects_no_file_says_so_and_says_matching_is_case_sensitive`
`verified-by: bravebot_agent::tools::tests::editing::a_pattern_leaning_on_missing_syntax_is_named_even_when_directories_are_listed`
`verified-by: bravebot_agent::tools::tests::editing::the_glob_arguments_say_matching_is_case_sensitive`
`verified-by: bravebot_agent::turn::a_quarantined_listing_says_when_its_pattern_selected_no_file`

<a id="LIST-8"></a>
### LIST-8: a directory that matches nothing is listed as the one that differs from it in the kind of space

`list_files` respells a typed `directory` the same way `read_file` respells a `path`
([READ-11](read-file.md#READ-11)): the same three kinds of space, the same strategy for choosing
the candidates, and the same fixed sentence, naming neither spelling. Once a directory is listed
under another spelling, every result the call comes back with after that carries the sentence,
including a refusal for a reason unrelated to the respelling itself, the same way `edit_file`'s
does ([EDIT-9](edit-file.md#EDIT-9)). Listing is read-only, so a directory never has `write_file`'s
reason not to respell. The directory opened is gated as itself: a deny rule and confinement apply to it,
exactly as they do for the directory as typed. Where no candidate is a directory either, and the
last component of the typed name holds a space, the not-found error gets the hint `read_file` gives,
worded for a directory in place of a file. The sentence a quarantined listing's references are
described by ([LIST-2](#LIST-2)) is built from the name the planner typed, never the spelling
opened: that name is not the planner's to be told any more than a file's is.

**Why.** A directory named with a macOS screenshot's kind of space, or copied from a listing that
holds one, fails the same way a file does, for the same reason [read-file.md](read-file.md) gives.

`verified-by: bravebot_agent::turn::a_listing_finds_the_directory_whose_space_is_another_kind`
`verified-by: bravebot_agent::turn::a_listing_of_a_directory_that_is_there_or_matches_nothing_is_not_respelled`
`verified-by: bravebot_agent::turn::a_quarantined_listing_of_a_respelled_directory_does_not_name_the_disk_spelling`
`verified-by: bravebot_agent::turn::a_deny_rule_on_the_spelling_opened_refuses_the_listing`
`verified-by: bravebot_agent::turn::a_listing_refused_after_a_respelling_keeps_the_respelling_note`
