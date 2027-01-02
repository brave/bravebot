---
id: SESSION
title: Sessions and history
status: normative
governs:
  - crates/session/src/sessions.rs
  - crates/session/src/import.rs
  - crates/cli/src/session_import.rs
  - crates/session/src/search.rs
  - crates/cli/src/session_search.rs
  - crates/tui/src/resume.rs
  - crates/tui/src/hunks_command.rs
  - crates/tui/src/app/records.rs
  - crates/tui/src/app/side_requests.rs
  - crates/agent/src/hunks.rs
  - crates/tui/src/state.rs
  - crates/tui/src/state/attachments.rs
  - crates/tui/src/state/queue.rs
  - crates/tui/src/state/accounts.rs
  - crates/tui/src/state/completion.rs
  - crates/tui/src/state/watching.rs
  - crates/tui/src/history.rs
  - crates/session/src/store.rs
  - crates/cli/src/main.rs
  - crates/cli/src/invocation.rs
  - crates/cli/src/flags.rs
  - crates/cli/src/resume_flags.rs
  - crates/cli/src/workspace.rs
  - crates/cli/src/background.rs
  - crates/agent/src/aside.rs
  - crates/ui-bridge/src/store.rs
  - crates/ui-bridge/src/bridge.rs
  - crates/ui-bridge/src/wire.rs
  - crates/ui-bridge/src/allowlist.rs
  - crates/tui/src/app/opening.rs
documented-by:
  - docs/website/docs/using/sessions.md
  - docs/website/docs/using/manifest-mode.md
  - docs/website/docs/using/rewind.md
  - docs/website/docs/customize/theme.md
---

## Scope

What is kept between runs: the record of a session so it can be picked up again, the questions a
person asked beside it, the prompts they typed so they can be recalled, and what a session says on
its way out about being picked up. What a resume does to standing permissions is
[prompting.md](prompting.md); what the trail contains
is [trace.md](trace.md). Everything else the command line does is [cli.md](cli.md), which governs
the same file for its own topic.

Everything here describes a session whose process a terminal owns and ends. A session whose process
outlives the terminal is [background-sessions.md](background-sessions.md). Either way the process
running a session holds its record ([SESSION-38](#SESSION-38)).

Everything here describes an ordinary session. A session started with `--incognito` keeps none of
it, and reads all of it: [incognito.md](incognito.md) governs which half is which. A one-shot run
is recorded as a session of one turn, and carrying one on with a task is
[CLI-25](cli.md#CLI-25).

## Clauses

<a id="SESSION-1"></a>
### SESSION-1: a session belongs to the directory it ran in

Records live under one directory per working directory, so the list worth seeing when resuming in
one project is not the list from another. Each session is two files: the record, holding what the
Sessions screen shows and what a resume needs, and the trail, appended a turn at a time.

A session is named by a version 4 UUID, and the two files are named after it. Random rather than
counted or clocked, so two sessions cannot collide however many are running, and opaque because the
name is printed on a screen and pasted into a command, and a name built from the time and the
process id would put two facts about the machine somewhere they are nobody's business. Nothing
orders sessions by it; the list is sorted on what each record says it was last written.

The directory is named by [`bravebot_agent::home::key_for`](trust-map.md#TRUST-23), which every
per-directory record under the state directory shares. A name of up to 200 bytes is unchanged. A
longer one is cut to 200 bytes and ends in a digest of the path, so the session directory of a
deeply nested checkout can be created.

On Windows the file system resolves a directory to `\\?\C:\work`, and the current directory and a
typed path are `C:\work`. The `\\?\` prefix of a drive path is dropped before the key is made, so
the two spellings have one key and a session is found from the directory it ran in. A network path
keeps its prefix.

A session or a per-directory record filed under the key of the `\\?\` spelling of a drive path is
moved to the key in use the first time its directory is looked up, so it is listed and resumed from
either spelling. Where both names hold a directory, the items the new one lacks are moved across and
none is replaced. Where both names hold a file, neither is changed. Nothing is moved in an incognito
session.

`verified-by: bravebot_agent::home::the_verbatim_and_the_ordinary_spelling_of_a_drive_path_have_one_key`
`verified-by: bravebot_agent::home::an_entry_filed_under_the_prefixed_key_is_found_under_the_plain_one`
`verified-by: bravebot_agent::home::two_files_for_one_project_are_each_left_as_they_were`
`verified-by: bravebot_agent::incognito::no_entry_filed_under_the_prefixed_key_is_moved`
`verified-by: bravebot_session::sessions::a_session_filed_under_the_prefixed_key_is_found_from_the_plain_spelling`
`verified-by: bravebot_tui::sessions::sessions_are_written_read_back_and_kept_per_directory`
`verified-by: bravebot_session::sessions::a_session_is_named_by_a_uuid`
`verified-by: bravebot_session::sessions::no_two_sessions_are_given_the_same_name`
`verified-by: bravebot_session::sessions::a_list_puts_the_most_recently_written_session_first`
`verified-by: bravebot_session::sessions::a_working_directory_becomes_one_readable_segment`
`verified-by: bravebot_session::sessions::a_path_with_nothing_in_it_still_names_a_directory`
`verified-by: bravebot_session::sessions::a_working_directory_too_deep_for_a_file_name_still_has_a_session_directory`

<a id="SESSION-2"></a>
### SESSION-2: nothing untrusted is ever written down

Every message in the record has already been past the gate that decides what the planner may see,
so what lands on disk is what the planner was allowed to hold: no untrusted bytes, by construction
rather than by filtering. Quarantined content is not written at all, and the trail is labels and
gate names with no content in it.

The record keeps the next reference number and whether any text or choice slot was ever occupied.
A resume or fork keeps both. Reserving a name for an answer the planner could see advances the
number without occupying a slot. Only a session that occupied a slot gets a note on each resume
that the old references no longer work. The note covers the whole reserved range and is not saved.
For older records without the flag, a nonzero counter still triggers the note. The note is put
after the saved messages on each resume and left out when the session is saved again, so a session
that gets no note, and is saved and resumed after every turn, sends requests that each begin with
every message of the one before, apart from the cache marks, which move to the newest message. In
a session that gets the note, the first request after a resume holds the saved messages and then
the new note, so it differs from the last request before the resume from where that request's note
stood.

A rewind point is the one part of a record built from bytes no message carried: it keeps what the
files a turn wrote over held, read off the disk rather than out of the conversation, so a later
session can put them back. Those bytes are written down only where the map that stood before the
turn vouched for the path and the backup records trusted capture provenance. A stale pre-turn
grant alone cannot authorize bytes captured after another writer changed them. What a file nobody
vouched for held is written down as contents this session did not keep, and a resumed session says that path did not
go back rather than putting it back.

The one record that holds words this session's planner did not hold is a copy of another program's
session, which [SESSION-32](#SESSION-32) keeps out of every request.

The one other text in a record that the planner did not hold is a voice session's lines, which are
the person's speech as the provider transcribed it and the words the voice model said
([SESSION-44](#SESSION-44)). They are kept in a field of their own, apart from the conversation.
No path leads from that field into a request, and a resume shows them as display-only transcript
entries, so this text is stored and never read into the planner's context.

**Why.** A record is read back into a later turn's context. Anything written that the planner could
not have held would enter that context on the next resume, which is the laundering route the whole
design exists to close. The voice lines are not read back into a context, so they do not open that
route; [SESSION-44](#SESSION-44) pins that no path leads from the field into a request.

`verified-by: bravebot_tui::sessions::what_a_file_nobody_vouched_for_held_is_not_written_down`
`verified-by: bravebot_tui::sessions::a_path_vouched_for_inside_the_turn_keeps_what_it_held_out_of_the_record`
`verified-by: bravebot_tui::sessions::an_answer_the_planner_could_not_have_held_is_not_written_down`
`verified-by: bravebot_session::sessions::a_file_in_a_distrusted_directory_on_a_drive_letter_is_not_vouched_for`
`verified-by: bravebot_agent::turn::the_trail_records_the_slot_and_the_path_rather_than_the_content`
`verified-by: bravebot_agent::conversation::reservations_alone_add_no_note_on_repeated_resume`
`verified-by: bravebot_agent::turn::each_request_after_a_resume_begins_with_every_message_of_the_one_before`
`verified-by: bravebot_agent::conversation::a_resumed_conversation_is_told_its_references_are_dead`
`verified-by: bravebot_agent::conversation::a_single_dead_reference_is_named_on_its_own`
`verified-by: bravebot_agent::conversation::resuming_a_resumed_session_does_not_repeat_the_note`
`verified-by: bravebot_agent::conversation::mixed_reservations_keep_the_warning_across_resumes`
`verified-by: bravebot_agent::conversation::older_records_warn_only_for_a_nonzero_counter`
`verified-by: bravebot_core::slot::a_choice_is_kept_apart_from_text_and_no_text_accessor_returns_it`
`verified-by: bravebot_ui_bridge::fork::a_cut_keeps_quarantine_history_apart_from_reservations`

<a id="SESSION-3"></a>
### SESSION-3: the record carries what a resume needs and nothing more

The conversation, the plan each turn worked to, what the session has spent, the branch it ran on,
the questions asked beside the work, and the standing permissions a resume restores. A session can
be named, renaming rewrites the record immediately, a chosen name survives the next turn, and an
empty name is refused. The issue and the pull request the person said the session is for
([PANEL-12](info-panel.md#PANEL-12)) are in it too, written as soon as either changes. A resume
restores both, `bravebot --fork` copies both, `/clear` begins a session with neither, and a record
written before they were kept reads as having neither.

The branch is read out of the checkout's own files when the session begins, resumes or moves to
another directory. A `gitdir:` value in a `.git` file that is a network path (`\\host\share`,
`//host/share`, `\\?\UNC\host\share`, a `\\.\` device path, in any case, with `\` or `/`) is refused
from its text before it is joined or any file-system call is made on it, because on Windows such a
call connects to the host the checkout named before the person has been asked about the directory
([TRUST-7](trust-map.md#TRUST-7)). The session then records no branch, and the walk up from the
directory ends at that file. An absolute path on a local drive or root is followed, since
`git worktree add` writes one ([VIEW-32](terminal-transcript.md#VIEW-32) holds the same for the remote).

The list carries the branch and both links beside the title, as optional fields, so a record
without them is listed as before and the desktop list ([SESSION-28](#SESSION-28)) is unaffected. The
Sessions screen narrows on what is typed against the title, the branch and either link, without
regard to case. Typing the whole of a session's link stops other links matching by containing it,
so a pasted pull request address finds the session that was given it and not also the one whose
pull request number starts with the same digits. A title or a branch still matches by what it
contains. The links are addresses the person typed to
`/issue` and `/pr`, so matching them reads no untrusted content.

`bravebot --from-pr <number or address>` opens the same screen already narrowed to the sessions whose
pull request is the one named: its address, or its number, which is whole rather than a prefix, so
`127` does not find the session linked to `1270`. An issue link is never taken for a pull request.
What is typed then narrows the opened list further. A missing or blank value is refused by name
rather than read as a plain `--resume`, and where no session is linked to the pull request the
screen says nothing matches rather than starting a session.

What the record says about each individual turn is SESSION-23.

The record also holds the checkouts a session's delegates were given and it keeps
([CHECKOUT-15](checkouts.md#CHECKOUT-15)): each one's path, its commit, its number, the number of
the delegate given it, the paths the driver recorded a file effect on in it and what it took on
disk. A record written before they were kept reads as having none.

The record also holds the names of the files the file tools reached and of the rules the session was
told, which a resume restores so the nested instructions and path-scoped rules the earlier turns
loaded are in force from the first turn ([INSTR-14](instructions.md#INSTR-14),
[INSTR-16](instructions.md#INSTR-16)). They are names only, as the paths in the trust map are. A
record written before they were kept reads as having none.

The record also holds the issues and pull requests the session has named, which `/issues` and `/prs`
print ([CMD-31](commands.md#CMD-31)) and the info panel lists ([PANEL-16](info-panel.md#PANEL-16)):
for each its owner, its repository, its number, its kind, and whether the text it came from named
the kind or the kind is a guess. They are written with each turn's save, whatever way the turn
ended. A line typed between two turns reaches the record at the next save, so a session that is
killed before one loses what it named since the last. A resume restores the list in the order
written, `bravebot --fork` copies it, `/clear` begins a session with none, and a record written
before it was kept reads as having none. Each entry is read back through the one constructor of a
reference, which allows an owner and a repository only the characters GitHub allows in them and a
number of one to nine digits with no leading zero, so an entry that fails it, or whose kind is not
`issue` or `pull_request`, is dropped and an edited record cannot put an escape sequence in the
panel. An entry whose fields do not read at all, such as a negative number, a number written as a
string or a missing owner, is dropped as well, and the other entries and the record are kept. A kind the record does not say was named reads as a guess, which a later sighting that
names the kind settles.

`verified-by: bravebot_tui::sessions::renaming_a_session_rewrites_the_record_immediately`
`verified-by: bravebot_tui::sessions::a_chosen_name_survives_the_next_turn`
`verified-by: bravebot_tui::sessions::a_session_can_be_named_before_it_has_a_record`
`verified-by: bravebot_tui::sessions::an_empty_name_is_refused`
`verified-by: bravebot_session::sessions::a_link_is_written_at_once_and_a_resume_and_a_fork_keep_it`
`verified-by: bravebot_session::sessions::a_record_from_before_the_links_reads_as_having_none`
`verified-by: bravebot_session::sessions::a_gitdir_that_is_a_network_path_is_not_followed`
`verified-by: bravebot_session::sessions::a_refused_gitdir_does_not_leave_the_checkout_above_to_answer`
`verified-by: bravebot_session::sessions::a_commondir_that_is_a_network_path_is_not_followed`
`verified-by: bravebot_session::sessions::setting_a_link_neither_makes_nor_gives_up_a_rewind_point`
`verified-by: bravebot_tui::app::tests::sessions_records::a_cleared_session_has_neither_link`
`verified-by: bravebot_session::sessions::the_list_carries_the_links_and_lists_a_record_without_them`
`verified-by: bravebot_tui::sessions_screen::typing_part_of_a_branch_finds_the_session_that_ran_on_it`
`verified-by: bravebot_tui::sessions_screen::typing_part_of_an_issue_link_finds_the_session_given_it`
`verified-by: bravebot_tui::sessions_screen::a_pasted_pull_request_link_leaves_only_the_session_that_holds_it`
`verified-by: bravebot_tui::sessions_screen::a_pasted_link_keeps_a_session_whose_title_holds_it`
`verified-by: bravebot_tui::sessions_screen::part_of_a_pull_request_link_keeps_every_session_it_is_part_of`
`verified-by: bravebot_tui::sessions_screen::a_pull_request_narrows_the_list_by_number_or_address_and_not_by_a_prefix`
`verified-by: bravebot_tui::sessions_screen::typing_narrows_a_pull_requests_list_and_an_unlinked_one_lists_nothing`
`verified-by: bravebot_tui::render::sessions_screen::an_empty_list_says_whether_nothing_exists_or_nothing_matches`
`verified-by: bravebot_cli::running::from_pr_without_a_pull_request_is_refused_rather_than_listing_every_session`
`verified-by: bravebot_tui::sessions::a_record_from_before_checkouts_were_kept_reads_as_having_none`
`verified-by: bravebot_session::sessions::a_record_from_before_the_references_reads_as_having_none`
`verified-by: bravebot_session::sessions::the_references_are_written_with_the_save_and_a_resume_and_a_fork_keep_them`
`verified-by: bravebot_session::sessions::an_entry_that_does_not_read_is_dropped_and_the_record_and_the_other_entries_are_kept`
`verified-by: bravebot_session::sessions::a_reference_the_record_holds_that_is_not_valid_is_dropped_on_reading`
`verified-by: bravebot_tui::app::tests::sessions_records::a_cleared_session_has_met_nothing`
`verified-by: bravebot_tui::app::tests::sessions_records::a_resumed_or_forked_session_has_met_what_its_record_says`
`verified-by: bravebot_session::sessions::the_names_the_file_tools_reached_are_written_and_read_back`
`verified-by: bravebot_session::sessions::a_record_from_before_touched_names_were_kept_reads_as_having_none`

<a id="SESSION-4"></a>
### SESSION-4: a title comes from the prompt, and is cut rather than mangled

The first line of what was asked. A long one is cut and says it was, and a prompt with nothing in
it still has a title.

`verified-by: bravebot_session::sessions::a_title_is_the_first_line_of_the_prompt`
`verified-by: bravebot_session::sessions::a_long_title_is_cut_and_says_it_was`
`verified-by: bravebot_session::sessions::a_title_is_cut_after_sixty_characters_rather_than_bytes`
`verified-by: bravebot_session::sessions::a_prompt_with_nothing_in_it_still_has_a_title`
`verified-by: bravebot_session::sessions::a_save_with_nothing_asked_titles_the_record_and_leaves_the_name_to_the_first_prompt`
`verified-by: bravebot_tui::app::tests::sessions_records::compacting_before_the_first_prompt_writes_nothing_and_the_first_prompt_names_the_session`

<a id="SESSION-5"></a>
### SESSION-5: everything here degrades to doing nothing

A missing home directory, a full disk, a corrupt record, a stored time in the future: a session
that cannot be written down still runs, one that cannot be read is left out of the list, and a
corrupt history reads as no history rather than as an error.

**Why.** None of this is load bearing for correctness. Failing a turn because a convenience could
not be saved would trade something that matters for something that does not.

`verified-by: bravebot_session::sessions::a_session_from_the_future_is_not_a_crash`
`verified-by: bravebot_session::sessions::a_stored_time_becomes_an_age`
`verified-by: bravebot_tui::persist::a_corrupt_file_reads_as_no_history`
`verified-by: bravebot_tui::persist::no_home_directory_is_not_an_error`
`verified-by: bravebot_tui::persist::the_directory_is_created_on_first_write`

<a id="SESSION-6"></a>
### SESSION-6: a submitted prompt is remembered, and a cancelled one is not

Prompts persist across runs and are capped, consecutive duplicates collapse into one, and a prompt
that was cancelled is removed again. This is input recall, separate from the transcript: cancelled
work already shown stays in the transcript even though its prompt leaves input recall.
Cancellation removes the running submission's claim on its recall entry, including when quitting.
Queued submissions keep their entries. Where consecutive duplicates share an entry, it remains
while any submission it represents has not been cancelled. Cancelling a generated turn removes no
input-recall entry, since that turn did not submit one. A cancellation that removes no entry leaves
the stored history as it stands, because another session may have added to it since this one read it
and writing this session's list back would take those prompts away. One that does remove an entry
takes that one stored line and no other: the stored history is read again and rewritten without it,
never replaced by this session's own list, so prompts other sessions saved since this one started
stay. A line cleared with Escape or Ctrl-C is not a sent prompt and is not in this history: it is a
draft held for the session alone ([INPUT-39](terminal-input.md#INPUT-39)).

`verified-by: bravebot_tui::sessions::cancelling_removes_only_the_running_prompt_from_recall`
`verified-by: bravebot_tui::sessions::quitting_removes_only_the_running_prompt_from_recall`
`verified-by: bravebot_tui::sessions::cancelling_a_duplicate_keeps_the_earlier_submission_in_recall`
`verified-by: bravebot_tui::sessions::cancelling_queued_duplicates_keeps_recall_until_the_last_submission`
`verified-by: bravebot_tui::sessions::cancelling_a_generated_tick_leaves_input_recall_unchanged`
`verified-by: bravebot_tui::sessions::cancelling_a_generated_tick_keeps_what_another_session_recorded`
`verified-by: bravebot_tui::sessions::cancelling_a_submitted_prompt_keeps_what_another_session_recorded`
`verified-by: bravebot_tui::sessions::cancelled_work_survives_resume_but_leaves_input_recall`

Each is stored with when it was sent and which workspace it was sent from, both of which the search
over the history reads ([terminal-input.md](terminal-input.md#INPUT-20)). A line written before
either was kept is read as a prompt with neither, rather than being dropped or given an invented
time, and is written back out the way it came in.

**Why.** Neither fact can be worked out afterwards: a file's own timestamp says when the newest
prompt was added and nothing about the rest, and a prompt's workspace is gone the moment the session
that sent it ends. Somebody's history is also the one file here whose loss they would notice, so a
format that could not read the previous one would be paid for in exactly the thing this is for.

`verified-by: bravebot_tui::persist::a_prompt_sent_now_is_stored_for_next_time`
`verified-by: bravebot_tui::persist::when_and_where_a_prompt_was_sent_outlive_the_session`
`verified-by: bravebot_tui::persist::a_history_from_an_older_version_is_still_read`
`verified-by: bravebot_tui::state::tests::a_sent_prompt_records_when_and_where_it_was_sent`
`verified-by: bravebot_session::store::when_and_where_a_prompt_was_sent_survive_a_round_trip`
`verified-by: bravebot_session::store::a_line_from_an_older_history_is_still_a_prompt`
`verified-by: bravebot_session::store::a_prompt_with_no_stamp_is_not_given_one_on_the_way_out`
`verified-by: bravebot_session::store::a_prompt_holding_tabs_is_still_one_prompt`
`verified-by: bravebot_tui::persist::a_session_recalls_a_prompt_stored_by_an_earlier_session`
`verified-by: bravebot_tui::persist::an_appended_prompt_is_read_back_next_session`
`verified-by: bravebot_tui::persist::a_cancelled_prompt_is_removed_from_the_stored_history`
`verified-by: bravebot_tui::persist::the_stored_history_is_capped`
`verified-by: bravebot_tui::persist::a_history_grown_by_appending_is_capped_when_read`
`verified-by: bravebot_session::store::the_entry_count_is_capped_on_read`
`verified-by: bravebot_tui::persist::a_multiline_prompt_survives_a_round_trip_on_disk`
`verified-by: bravebot_tui::persist::saving_replaces_what_was_stored`
`verified-by: bravebot_tui::history::consecutive_duplicates_are_collapsed`

<a id="SESSION-7"></a>
### SESSION-7: recalling a prompt is a mode, and leaving it restores what was being typed

Up walks backwards from the most recent and stops at the oldest, Down walks forwards again, and
leaving the newest entry puts back the half-written line. Submitting leaves the mode, and a prompt
arriving while browsing does not shift the view.

**Why.** Pressing Up out of curiosity must not destroy a line somebody was part way through
writing.

`verified-by: bravebot_tui::history::up_recalls_the_most_recent_prompt_first`
`verified-by: bravebot_tui::history::up_keeps_walking_backwards`
`verified-by: bravebot_tui::history::up_stops_at_the_oldest_entry`
`verified-by: bravebot_tui::history::down_walks_forwards_again`
`verified-by: bravebot_tui::history::down_does_nothing_when_not_browsing`
`verified-by: bravebot_tui::history::leaving_the_newest_entry_restores_the_typed_line`
`verified-by: bravebot_tui::history::submitting_leaves_browsing`
`verified-by: bravebot_tui::history::appending_while_browsing_does_not_shift_the_view`
`verified-by: bravebot_tui::history::a_new_history_is_empty_and_not_browsing`
`verified-by: bravebot_tui::history::an_empty_history_has_nothing_to_recall`
`verified-by: bravebot_tui::history::the_position_counts_from_the_oldest`
`verified-by: bravebot_tui::history::withdrawing_removes_the_cancelled_entry`

<a id="SESSION-8"></a>
### SESSION-8: a session says how to pick it up again as it ends

Leaving prints the command that resumes this session, and the id is the one that fetches it. It is
printed after the terminal is handed back, so it stays on the screen the person is left looking at
rather than going with the interface. A session that never wrote a record prints nothing.
[CHECKOUT-15](checkouts.md#CHECKOUT-15), which nothing yet builds, also names each checkout the
session keeps.

A session that changed its working directory says where it went, because an id is looked up under
the directory the command is run in and the shell reading this line never moved. Where the session
ended where it started, the directory goes unsaid: naming the one somebody is standing in reads as
though something had happened to it.

The command carries the process-wide flags the session was started with, after the id, in the form
`bravebot --resume <id> <flags>`: `--dangerously-skip-permissions` or
`--dangerously-bypass-approvals-and-sandbox`, whichever was typed, `--auto`, `--sandbox <mode>`,
`--run-network <word>`, each `--sandbox-allow-read`, `--sandbox-deny-read`,
`--sandbox-allow-write` and `--sandbox-deny-write` path, `--settings <path>`, `--agents <json|path>`,
`--safe`, `--locked`,
`--vet`, `--incognito`, `--tools <list>`, `--no-shell`, `--log-level <level>`,
`--system-prompt <text>` and `--append-system-prompt <text>`. A record keeps none of them, and keeps
no system prompt ([INSTR-5](instructions.md#INSTR-5)), so a resume without one runs under what the
settings and defaults give, and a resume without the bypass flag asks again. A resumed session takes
each of them on `--resume <id>` ([CLI-19](cli.md#CLI-19), [CLI-26](cli.md#CLI-26)), so the line is
accepted when it is pasted. A flag typed twice is carried once, with the value the scan of the
command line resolved it to (the last of two `--sandbox`, `--run-network`, `--settings`, `--agents`, `--tools`,
`--log-level`, `--system-prompt` or `--append-system-prompt` values), and a path flag typed twice is
carried once per path, in the order typed, an identical path twice included. Each value is printed
in the spelling its flag parses and without the white space the scan drops, so it is the value the
session ran with and not always the bytes typed (see Known costs). A session started with none of
them prints the id and nothing after it. The flags are the process's own, as it started: a mode left
with the mode key and a `/sandbox` change after the start are not in the line (see Known costs). They
are the person's own arguments, recorded by `settle_flags` as each is taken from the command line,
so what is printed is never decided from a record, a checkout or a setting: the paths of the four
lists are the ones typed, and none that a settings file or the managed file holds. `--incognito` is
carried because a session started with it prints a line where it resumed a record an ordinary
session wrote, and prints none where it wrote no record. `-i` and its prompt, `--resume <old id>`,
`--fork` and `--from-pr` start the session and are not repeated, since the id is the session's own.
`--agent`, `--issue` and `--pr` are not carried because the record keeps them. `--accept-edits` is
not carried because it is refused for an interactive session and is never one this line is printed
for. Both places that print the line carry the flags, the one printed when the interface is left and
the one printed to stderr when handing the session to the background fails.

A relative value is read from a directory, and the line of a session that moved is run from
another. Where the session stayed, each value is printed as scanned. Where it moved, each relative
value of the four path flags is printed as the absolute entry the sandbox reads it as from the
directory the session started in ([SANDBOX-25](sandboxing.md#SANDBOX-25)): the directory joined to
the value with `.` and `..` resolved by name, nothing read from the filesystem. The sandbox reads a
relative entry that way and refuses an absolute entry that holds `..`, so `sub/../x` is printed as
`<directory>/x`. An entry that climbs out of the directory (`..`, `../x`, `sub/../../x`) is refused
when typed and so was never in force. It is joined with its `..` in place and is refused again. An
entry whose `..` removes the only name that holds a wildcard (`a/*/../x`) is judged by the sandbox as
a pattern with no wildcard left, which a write list refuses and a read list matches nothing with
whichever directory it is read from, and is printed as typed. An absolute value and one that starts
with `~` names the same place from every directory and is printed as typed. One that starts with a
variable is refused when typed, is printed as typed and is refused again. The reading is
`bravebot_sandbox::rules::read_entry`, the function the sandbox judges an entry with, so the line
holds no second copy of it.

A relative entry is not carried where a name of the session's directory holds `*` or `?`. The
sandbox reads the names of the directory a relative entry is read from as names, so the entry means
what it said only from there. Written out in full the same character is a wildcard, which a write
list refuses and a read list widens to sibling names, and the matcher has no spelling for a wildcard
character as a plain one, so no absolute entry names the same place from another directory
(`bravebot_sandbox::rules::can_anchor_an_absolute_entry`, [SANDBOX-25](sandboxing.md#SANDBOX-25)).
The line of a session that moved from such a directory leaves each such entry off and is followed by
one note line for each, naming the flag and the value typed and saying why. The decision is made
from the directory, so a typed pattern (`g/*/x`) is left off as well as a plain name. An entry that
reads the same from every directory is carried as before: an absolute one, one that starts with `~`
or a variable, one whose `..` removes the only wildcard name, and one that climbs, which is refused
when typed and refused again. `--settings` is carried, since the operating system opens it as a
file and a `*` or `?` in a directory name does not change which file the joined path names. A
session that stayed prints each entry as typed and no note. Both places that print the line print
the notes.

A relative `--settings` value is read from the directory the process was in when the flags were
read. Where the session moved it is joined to that directory with any `..` in place, which names the
same file. A `~` that a shell did not expand is joined the same way: settings loading expands no
`~`, so `~/x` names a file called `~` in that directory, and it is not printed as typed. An
`--agents` value naming a file is joined the same way, and one that is the entries themselves is
printed as typed. Where the joined path of that file is not text, the line leaves the flag off and
says so, for `--settings` ([PATH-001](../best-practices/paths.md#PATH-001)) as for `--agents`
([CLI-50](cli.md#CLI-50)).

The line is read and run by the person who typed the flags, so it carries the ones that loosen the
session as well as the ones that narrow it. [HERDR-10](herdr.md#HERDR-10) differs because herdr
types its command with nobody asking.

Each value is one word of a shell: left as it is where it holds only letters, digits and `_@+:,./-`,
and otherwise in single quotes with a quote written `'\''`. A control character, a bidirectional
control and a character that draws as nothing in a value are drawn as pictures or `‹U+XXXX›`
([LAYER-3](layering.md#LAYER-3)), so the line never moves the cursor. The value pasted back is
therefore not the value typed (see Known costs).

**Why.** A session is worth resuming far more often than anybody thinks to write its name down
beforehand, and the Sessions screen is no use to someone who has already closed the window. Naming a
session with no record behind it would be worse than saying nothing: the command would answer "no
session by that name". Naming one in the wrong directory is worse again, because it does not fail:
the same id in the directory left behind is the same session as it was before the move, so the line
would quietly resume work that stops partway. A resume under other flags than the session ran under
is a different session to the person who typed `--dangerously-skip-permissions`, because the record
keeps no mode ([MODE-10](permission-modes.md#MODE-10)), so the line says the flags too.

`verified-by: bravebot_tui::sessions::a_session_is_named_once_there_is_a_record_to_name`
`verified-by: bravebot_cli::main::a_session_that_stayed_put_is_named_by_its_id_alone`
`verified-by: bravebot_cli::main::a_session_that_moved_says_where_to_resume_it`
`verified-by: bravebot_cli::main::the_line_names_the_flags_the_session_was_started_with_where_it_stayed_and_where_it_moved`
`verified-by: bravebot_cli::main::a_moved_session_names_relative_paths_as_they_were_read_and_one_that_stayed_as_typed`
`verified-by: bravebot_cli::main::the_two_places_that_print_the_line_say_it_with_the_flags_the_process_recorded`
`verified-by: bravebot_cli::main::a_moved_session_from_a_directory_with_a_wildcard_leaves_off_the_entry_and_says_so`
`verified-by: bravebot_cli::main::the_line_is_written_to_the_stream_it_is_given_with_the_flags_it_is_given`
`verified-by: bravebot_cli::resume_flags::the_bypass_flag_as_typed_and_the_sandbox_mode_are_repeated`
`verified-by: bravebot_cli::resume_flags::every_flag_a_resume_does_not_take_back_is_repeated_with_its_value`
`verified-by: bravebot_cli::resume_flags::the_log_level_is_repeated_in_the_spelling_the_flag_parses`
`verified-by: bravebot_cli::resume_flags::a_relative_sandbox_entry_is_written_as_the_absolute_entry_the_sandbox_reads_it_as`
`verified-by: bravebot_cli::resume_flags::a_moved_sandbox_entry_means_to_the_sandbox_what_the_typed_entry_meant`
`verified-by: bravebot_cli::resume_flags::a_relative_sandbox_entry_is_left_off_where_a_name_of_the_directory_holds_a_wildcard`
`verified-by: bravebot_cli::resume_flags::a_moved_session_names_each_entry_it_leaves_off_with_the_flag_it_was_typed_after`
`verified-by: bravebot_cli::resume_flags::a_settings_path_is_joined_to_the_directory_it_was_read_from`
`verified-by: bravebot_cli::resume_flags::a_settings_file_in_a_directory_that_is_not_text_is_left_off`
`verified-by: bravebot_cli::resume_flags::a_moved_session_names_each_relative_path_as_it_was_read_when_it_started`
`verified-by: bravebot_cli::resume_flags::a_session_started_with_no_flag_repeats_none`
`verified-by: bravebot_cli::resume_flags::a_hostile_value_is_one_shell_word_and_is_drawn_without_a_control_character`
`verified-by: bravebot_cli::resume_line::a_session_started_with_no_flag_prints_the_id_and_nothing_after_it`
`verified-by: bravebot_cli::resume_line::the_bypass_flag_and_the_sandbox_mode_typed_on_the_command_line_reach_the_line`
`verified-by: bravebot_cli::resume_line::every_flag_that_shapes_the_session_reaches_the_line_as_the_scan_resolved_it`
`verified-by: bravebot_cli::resume_line::a_resumed_session_prints_its_own_id_once_with_the_flags_it_was_resumed_with`
`verified-by: bravebot_cli::resume_line::the_bypass_flag_that_unconfines_is_carried_as_typed_beside_the_flags_that_go_with_it`
`verified-by: bravebot_cli::resume_line::a_settings_file_typed_is_carried_and_the_sandbox_paths_a_settings_file_holds_are_not`
`verified-by: bravebot_cli::resume_line::auto_locked_and_no_shell_are_carried_and_a_path_typed_twice_is_carried_twice`
`verified-by: bravebot_cli::resume_line::a_session_moved_with_cd_names_the_relative_paths_it_was_started_with_as_they_were_read`
`verified-by: bravebot_cli::resume_line::a_session_moved_with_cd_from_a_directory_with_a_wildcard_leaves_off_the_relative_entry_and_says_so`
`verified-by: bravebot_cli::resume_line::a_continued_or_forked_session_prints_its_own_id_once_and_not_the_way_it_was_started`
`verified-by: bravebot_cli::resume_line::an_incognito_session_prints_no_line_unless_it_resumed_a_record_and_then_carries_the_flag`
`verified-by: bravebot_cli::resume_line::a_hand_over_to_the_background_that_fails_says_the_line_with_the_flags_on_standard_error`

<a id="SESSION-9"></a>
### SESSION-9: the theme name is stored globally, like the model

Which theme paints the interface is written under `~/.bravebot` and read back at the next start.
It is not a property of a checkout: the same choice applies in every directory, and an empty or
corrupt file is no choice at all, falling back to `brave`. Custom theme files live beside it, under
`~/.bravebot/themes`, which [terminal-transcript.md](terminal-transcript.md) governs.

**Why.** Asking again in every project for the same preference is answering it repeatedly, and
nothing about a theme depends on which files are open.

`verified-by: bravebot_tui::persist::a_chosen_theme_is_read_back_next_session`
`verified-by: bravebot_session::store::a_stored_theme_is_read_back_without_its_newline`
`verified-by: bravebot_session::store::an_empty_theme_file_is_not_a_choice`
`verified-by: bravebot_session::store::only_the_first_theme_line_is_read`
`verified-by: bravebot_session::store::an_over_long_theme_name_is_not_a_choice`

<a id="SESSION-10"></a>
### SESSION-10: a manifest run is recorded, and cannot be continued

The goal, the proposed plan, the frozen steps, and what each one did are written into the record,
finished or not. The conversation is empty: a session is turns over one conversation, and a
manifest run has none. The Sessions screen marks the row and refuses Enter rather than loading an empty
session and asking the model to carry on from nothing. Naming one on the command line prints
what it produced, and still does not continue it.

That print is a report and not a refusal: it goes to stdout and exits successfully, because reading
a run back is what naming one is for, and a session that started a run tells the person this is the
command to read it with. Non-zero is for the failures [cli.md](cli.md) describes, and spending it
here would make the session's own advice look broken to the person who followed it. Forking one is
still refused, since a fork continues a conversation and there is none to continue.

`verified-by: bravebot_tui::sessions::a_manifest_run_is_recorded_and_cannot_be_resumed`
`verified-by: bravebot_cli::running::naming_a_manifest_run_prints_its_report_and_succeeds`
`verified-by: bravebot_tui::sessions_screen_tests::a_manifest_run_is_not_opened_and_says_why`
`verified-by: bravebot_tui::render::sessions_screen::a_manifest_run_is_marked_on_its_row`

<a id="SESSION-11"></a>
### SESSION-11: the record says what answered, and what each turn cost

The model the server reported answering with is written down, along with what each turn spent as
well as the total. The breakdown adds up to the total, and a turn that compacted part way through
is charged for that too, since it was asked for in the middle of that turn's work. Something asked
for before the first turn, an aside or a run as the first thing a session does, is charged to a
leading entry ahead of that turn rather than to no turn at all, so the breakdown still adds up to
the total there as well.

Failed and stopped turns charge their latest cumulative progress, including completed delegate
work. Repeated reports replace the previous total. Successful turns charge the outcome alone,
without adding progress again. Progress resets for each turn, so a turn with no completed requests
cannot inherit the previous turn's usage. These totals use the existing session storage. Every sum of
them, in the record, in its breakdown and in the totals the terminal and the desktop window keep,
stops at the largest number a count holds, since the figures come from a gateway. A sum that passes it
neither wraps nor stops the program.

The name recorded is the one that answered, not the one asked for: an endpoint may serve something
other than the name it was given, and the record is an account of what happened. A record written
before either was kept reads as no model and an empty breakdown, which is not the same as a
session that cost nothing: the total is still there.

Beside the model the record keeps, under `service`, which backend answered the last turn that
reached one, as one of the fixed words `aichat`, `bedrock`, `gateway`, `chatgpt` and `xai`. The
program chooses the word from the backend it sent the request to, and nothing the service wrote
decides it. A reader takes the word through the same fixed set, so a word that names none of them
reads as no service. A record written before it was kept, and one whose turns never reached a
server, has none. A resume keeps the word until a turn that reaches a backend replaces it, and a
fork, in the terminal or the desktop app, starts with the word of the session it was cut from.

The record also keeps how many of its tokens the model read and how many it wrote, as two running
totals beside the total. Read is the total less what the model wrote, so a prompt the service
answered out of its own cache is counted as read. A turn, a failed or stopped turn, a manifest run
and a request made beside the work (`/compact`, a commit message, a handoff, a question, a goal
check, a suggestion) each add the split of what they spent. Undoing a turn restores the split with
the total, and clearing the conversation resets it. A record written before the split was kept has
neither figure, and a session continued from one holds the split of its later turns only, so the two
can total less than the tokens. `bravebot stats` reports the difference ([CLI-37](cli.md#CLI-37)).

The split also holds what each purpose spent and what the replies stated they cost, under
`purposes` and `cost` ([SESSION-43](sessions.md#SESSION-43)). Each charge adds to them with the rest
of its split, and undoing, clearing, restoring and a resume carry them with it. A record written
before they were kept has neither, and reads as having no purpose split.

The split also holds, under `cache`, how many of the tokens read the service answered out of its own
cache (`read_tokens`) and how many it wrote into the cache (`written_tokens`). They are two more
running totals that each charge adds to with the rest of its split, and they are undone, cleared,
restored and carried by a resume with it. The session's cache hit rate is `read_tokens` over the
tokens read. They are totals for the session and not for each turn. The record keeps them, zeros
included, whenever a reply of the session stated a cache figure, so a session whose every request
missed on a service that states the figures has a block of zeros, and they are left out of the
record where no reply stated one. Whether a reply stated one is decided where its usage is parsed,
from whether the numeric field is present, and a figure stated as `null` is not stated
([BACKEND-31](backends.md#BACKEND-31)). A record without them is therefore a session whose service
states no cache figure, one whose turns never reached a server, or a record written before they
were kept. One of those that names a service ran on a service that states no cache figure, since
the service is kept by the same builds that keep a block of zeros. A block read back is a block
stated, so a resume writes it again. The status panel does not read them back. It reports the last
turn run in this process, so a resumed session shows no cache until a turn has run in it
([PANEL-8](info-panel.md#PANEL-8)).

The record also keeps the reasoning effort in force when the last turn it ran finished, as the word
of [SESSION-15](#SESSION-15), under `effort`. It is left out where no level was in force, as with a
model that reads none, and a record written before it was kept has none. The list reads the word through
the fixed set of levels, so a word that names none of them is listed as no effort and the record is
still listed. The list also reads the record's counts of the calls that changed a file and that ran a
program and whether the last program ended badly, and the cache figures of the split, so that the
Sessions screen can say them ([SCREEN-3](sessions-screen.md#SCREEN-3)). A resume keeps the word until
its next turn replaces it.

The word is the level in force when the last turn finished, however that level came to be in force:
`/effort`, `/effort session`, `--effort` or a settings file. That is the level the turn was sent with
unless `/effort` or `/effort session` was carried out while the turn ran. A turn that finished while
a level chosen with `/effort session` was in force therefore leaves that level in the record and in
the copy `/branch` writes from it, as it does for a level recorded with `/effort`, except on a
ChatGPT account, where the level in force is the one the account's session began with
([CHATGPT-10](chatgpt-sign-in.md#CHATGPT-10)). A level chosen with `/effort session` after the last
turn finished is in neither. Nothing reads the word back into a running session, so a resumed
session takes no level from the record and opens on the level a new session opens on, the recorded
one or the settings file's ([BACKEND-43](backends.md#BACKEND-43)). `/effort session` never writes
the effort file.

A run that `bravebot schedule` started ([CLI-42](cli.md#CLI-42)) writes an ordinary session record
like any other one-shot run. The entry's `<id>.history` file holds one line for it, naming that
session, and `schedule history` reads the tokens it spent from the record.

A `/btw` question asked while a turn runs ([CMD-8](commands.md#CMD-8)) is charged to that turn, in
the total, the breakdown and the split, including one whose answer arrives after the turn has
ended. The status line and the turn's clock are the turn's own and the question adds nothing to them.

**Why.** A transcript is read after the fact to find out why a session went the way it did, and
both questions are unanswerable from a total alone. Twenty even turns and one turn that ran away
come to the same figure and want different fixes. Two sessions cannot be compared at all without
knowing which model produced each, and a global setting read afterwards is today's answer rather
than the one in force at the time.

`verified-by: bravebot_tui::sessions::sessions_are_written_read_back_and_kept_per_directory`
`verified-by: bravebot_tui::state::tests::each_turn_records_what_it_cost_on_its_own`
`verified-by: bravebot_agent::breakdown::figures_at_the_largest_number_saturate_in_the_total_and_the_running_row`
`verified-by: bravebot_session::sessions::charging_a_failed_turn_at_the_largest_figure_saturates_the_totals`
`verified-by: bravebot_tui::state::tests::charging_beside_a_turn_at_the_largest_figure_saturates_the_total_and_the_row`
`verified-by: bravebot_ui_bridge::bridge::an_aside_charged_at_the_largest_count_leaves_the_count_there`
`verified-by: bravebot_session::sessions::the_service_is_kept_as_a_fixed_word_and_an_unknown_word_reads_as_none`
`verified-by: bravebot_tui::app::tests::sessions_records::the_service_a_turn_was_answered_by_is_what_the_record_is_given`
`verified-by: bravebot_ui_bridge::history::a_desktop_turn_records_the_service_that_answered_it`
`verified-by: bravebot_ui_bridge::bridge::a_desktop_fork_keeps_the_service_that_answered_its_parent`
`verified-by: bravebot_session::sessions::a_fork_keeps_the_service_that_answered_its_source`
`verified-by: bravebot_ui_bridge::manifest::a_run_records_the_service_its_plan_was_asked_of`
`verified-by: bravebot_cli::running::a_one_shot_run_records_its_service_and_a_continued_one_writes_its_own`
`verified-by: bravebot_cli::running::a_session_in_lines_records_the_service_that_answered_its_turn`
`verified-by: bravebot_cli::running::a_stated_cache_miss_is_kept_and_counted_and_a_silent_service_is_counted_apart`
`verified-by: bravebot_tui::state::tests::an_aside_is_charged_to_the_turn_it_interrupted`
`verified-by: bravebot_tui::state::tests::an_aside_before_the_first_turn_is_charged_to_a_leading_entry`
`verified-by: bravebot_tui::app::tests::commands_mid_turn::a_btw_answered_after_the_turn_ended_is_a_row_and_a_line_and_leaves_the_view`
`verified-by: bravebot_tui::state::tests::a_run_before_the_first_turn_is_charged_to_a_leading_entry`
`verified-by: bravebot_tui::state::tests::clearing_forgets_what_each_turn_cost`
`verified-by: bravebot_tui::sessions::completed_failed_and_stopped_usage_survives_session_storage`
`verified-by: bravebot_tui::app::tests::sessions_records::a_failed_outcome_charges_only_the_latest_progress`
`verified-by: bravebot_tui::app::tests::sessions_records::the_cancellation_path_charges_progress_before_restoring_or_quitting`
`verified-by: bravebot_tui::app::tests::sessions_records::successful_outcomes_replace_progress_and_empty_following_turns_cost_nothing`
`verified-by: bravebot_tui::remote_confirm::cumulative_usage_reaches_the_main_thread_unchanged`
`verified-by: bravebot_tui::state::tests::a_resumed_session_keeps_the_recorded_model_until_a_turn_replaces_it`
`verified-by: bravebot_session::sessions::a_failed_turn_is_charged_once_and_a_turn_with_no_request_not_at_all`
`verified-by: bravebot_session::sessions::a_record_from_before_the_split_reads_it_as_none_recorded`
`verified-by: bravebot_session::sessions::a_rewind_point_from_before_the_split_reads_it_as_none_recorded`
`verified-by: bravebot_session::sessions::a_continued_turn_adds_its_split_to_the_record`
`verified-by: bravebot_session::sessions::a_stored_rewind_point_keeps_the_split_of_the_tokens_before_its_turn`
`verified-by: bravebot_session::sessions::a_failed_manifest_record_keeps_the_split_of_what_it_spent`
`verified-by: bravebot_tui::state::tests::a_charge_with_a_split_adds_what_was_read_and_written_beside_the_total`
`verified-by: bravebot_session::sessions::a_session_records_the_effort_of_its_last_turn_and_a_resume_and_a_fork_keep_it`
`verified-by: bravebot_tui::app::tests::sessions_records::the_effort_a_turn_was_sent_with_is_what_the_record_is_given`
`verified-by: bravebot_tui::app::tests::backends_effort::a_resume_after_a_session_only_level_opens_on_the_recorded_level`
`verified-by: bravebot_tui::app::tests::sessions_records::the_record_and_a_branch_hold_the_level_in_force_when_the_last_turn_finished`
`verified-by: bravebot_tui::app::tests::sessions_records::a_branch_keeps_a_session_only_level_chosen_after_the_last_turn_and_records_it_nowhere`
`verified-by: bravebot_session::listing::a_record_lists_its_effort_its_work_and_its_cache_and_an_older_one_lists_none`
`verified-by: bravebot_tui::state::tests::an_aside_that_reports_its_usage_is_charged_with_its_split`
`verified-by: bravebot_tui::state::tests::a_question_answered_beside_a_turn_is_charged_to_that_turn_with_its_split`
`verified-by: bravebot_tui::state::tests::clearing_forgets_the_split`
`verified-by: bravebot_tui::state::tests::restoring_the_spend_leaves_no_split_from_before_it`
`verified-by: bravebot_tui::state::tests::a_resumed_session_carries_on_counting_the_split_it_was_written_with`
`verified-by: bravebot_tui::app::tests::sessions_records::a_finished_turn_is_charged_with_what_it_read_and_wrote`
`verified-by: bravebot_tui::app::tests::sessions_records::every_request_beside_the_work_is_charged_with_what_it_read_and_wrote`
`verified-by: bravebot_tui::app::tests::sessions_records::a_record_built_from_the_session_holds_the_split_it_has_counted`
`verified-by: bravebot_tui::undo_tests::undoing_a_turn_takes_its_split_back_with_its_tokens`
`verified-by: bravebot_tui::manifest_run::a_stopped_run_is_charged_with_the_split_of_its_latest_report`
`verified-by: bravebot_ui_bridge::history::a_turn_records_its_split_and_a_resumed_one_adds_to_it`
`verified-by: bravebot_ui_bridge::history::undoing_a_desktop_turn_takes_its_split_back_with_its_tokens`
`verified-by: bravebot_cli::plain::a_failed_turn_is_charged_what_its_completed_requests_cost`
`verified-by: bravebot_session::sessions::a_split_writes_its_cache_figures_whenever_the_service_stated_them`
`verified-by: bravebot_session::sessions::a_record_from_before_the_cache_figures_reads_them_as_none_recorded`
`verified-by: bravebot_session::sessions::a_cache_figure_stating_one_half_reads_the_other_as_zero`
`verified-by: bravebot_session::sessions::adding_a_split_sums_its_cache_figures_and_saturates`
`verified-by: bravebot_session::sessions::cutting_a_split_to_its_total_keeps_the_cache_figures`
`verified-by: bravebot_tui::state::tests::a_resumed_session_counts_the_cache_totals_of_its_record_and_leaves_the_panel_empty`
`verified-by: bravebot_ui_bridge::history::a_turn_records_its_cache_figures_inside_the_split_and_a_resumed_one_adds_to_them`
`verified-by: bravebot_cli::running::a_one_shot_run_records_its_cache_figures_and_a_continued_one_adds_to_them`
`verified-by: bravebot_cli::running::a_background_session_adds_the_cache_figures_of_its_turn_to_the_record_it_resumed`

<a id="SESSION-12"></a>
### SESSION-12: the record says where each turn's time went, not only how long it took

Every turn's wall clock is written down split five ways: what was spent waiting on the model, what
was spent running tools, what was spent waiting for the person to answer a prompt, what was spent
blocked entering the file-authority boundary, and what is left over. The five are a partition rather
than five independent measures, so the parts account for the whole and the remainder is meaningful.
An approval prompt is drawn from inside a tool call, so what was spent waiting for a person is taken
off the tool figure rather than counted in both. The same holds for the time a call spent blocked
behind another holder of the boundary: it is taken off the tool figure and reported as
`file_wait_ms`. Only a capture that had to wait is timed, as two instants, so the figure holds
durations and no path, label or byte. Blocked spans inside one call's window are counted once and
capped at the time the call took. The question about a server's tool list
([SERVERS-8](mcp-servers.md#SERVERS-8)) is put before any tool runs, and the time it waits is
charged to the same figure and reported as soon as the question is settled, so a turn stopped at it
keeps that time.

Delegate inference and delegate file waits contribute only where they overlap the parent's actual
collection waits, with overlapping spans counted once (see [delegation.md](delegation.md)). The
resulting breakdown reaches the same outcome, cumulative progress and session record as the parent's
own measurements; collection does not add a second session charge.

A turn that failed or stopped records its elapsed wall time and the timing breakdown retained from
its progress on the same footing as one that succeeded. A `/compact` asked for mid-turn is charged
to the turn it interrupted, as its tokens are; one asked for before the first turn is charged to
the leading entry its tokens go to. `/status` reports the session total and each part that actually
happened; a part that did not happen is left out rather than shown as zero. The remainder row also
says what share of the session's total it is, as a whole percentage rounded down, so a turn whose
delegates ran for a long time without a model request reads as mostly unaccounted for without the
reader dividing. `/status` shows no figure per delegate: how long each delegate ran is in the
trail ([TRACE-8](trace.md#TRACE-8)) and in the notice the planner is given. A record written before
this was kept reads as an empty breakdown, which is not the same as a session that took no time, and
one written before the file-wait figure existed reads that figure as zero.

`file_wait_ms` is further split by tool, into the four a reader needs apart to tell a session
stuck behind a slow `run` line from one re-reading a large tree with `search`: `read_file`,
`search`, `run` and `write_file`. A capture made during a turn's own call to one of the four is
named for it, for exactly the span that call's own figure already counts; `file_wait_ms` is never
derived from or capped by this breakdown. `search` names a read taken ahead of
the round it answers the same way it would be named inside its own call, and `list_files`, which
shares a read-ahead batch with `search`, is named too though it is not one of the four, so a
batch that mixes the two still tells them apart rather than crediting a listing's wait to a
search. A capture inside a delegate keeps the name its own call gave it as it crosses back to the
parent at the delegate's end, and the parent's four figures are a union with the delegate's own,
the way [DELEGATE-18](delegation.md#DELEGATE-18) already builds the combined figure, never a
plain sum, so they stay no more than it. Where two of the four were both blocked at once (two
delegates, or a delegate and the parent, each inside a different one at the same instant) the
instant is credited to the first of the four in a fixed order, `read_file`, `search`, `run`,
`write_file`, and a later one only for what an earlier one does not already cover. A capture that
named no tool, or named one other than these four, moves `file_wait_ms` and none of the four.
`/status` draws a row for each of the four beneath the file-wait row, and only where that row is
drawn and the tool's own figure has itself reached a second.

**Why.** A duration alone is unactionable, and the three things it conflates want three different
fixes. A turn that took four minutes on the model, one that took four minutes running a test suite,
and one that took four minutes with a diff on the screen while its user was at lunch are the same
number. Only the last is not the machine's fault, and it is the one a total can never reveal:
without a figure of its own, stalled time is indistinguishable from inference, and so is the
harness's own overhead. The same reasoning splits `file_wait_ms` itself by tool: a session stuck
behind a slow `run` line and one re-reading a large tree with `search` are the same number until
the total is split by which tool it went to.

`verified-by: bravebot_tui::state::tests::each_turn_records_where_its_time_went`
`verified-by: bravebot_tui::state::tests::an_aside_charges_its_wait_to_the_turn_it_interrupted`
`verified-by: bravebot_tui::state::tests::an_aside_before_the_first_turn_records_its_wait_ahead_of_that_turn`
`verified-by: bravebot_tui::state::tests::a_failed_turn_still_accounts_for_its_wall_clock`
`verified-by: bravebot_tui::state::tests::unanswered_turns_keep_the_session_clock_and_the_completed_breakdown`
`verified-by: bravebot_tui::state::tests::a_resumed_session_carries_on_from_the_time_it_had_spent`
`verified-by: bravebot_tui::sessions::sessions_are_written_read_back_and_kept_per_directory`
`verified-by: bravebot_session::sessions::a_record_written_before_timing_was_kept_still_loads`
`verified-by: bravebot_tui::status::the_panel_says_where_the_session_spent_its_time`
`verified-by: bravebot_tui::status::a_part_that_never_happened_is_not_reported_as_zero`
`verified-by: bravebot_tui::status::the_panel_says_how_long_the_session_waited_for_file_access`
`verified-by: bravebot_tui::status::the_unaccounted_row_says_its_share_of_the_wall_time`
`verified-by: bravebot_core::file_authority::a_blocked_capture_records_its_wait_and_a_free_one_does_not`
`verified-by: bravebot_core::file_authority::a_handle_with_its_own_log_keeps_its_waits_apart`
`verified-by: bravebot_agent::turn::time_blocked_at_the_file_boundary_is_charged_to_file_wait_and_not_to_the_tool`
`verified-by: bravebot_agent::timing::a_record_without_a_file_wait_figure_reads_it_as_zero`
`verified-by: bravebot_agent::timing::the_file_wait_is_taken_out_of_the_remainder`
`verified-by: bravebot_agent::timing::blocked_since_counts_overlapping_waits_once`
`verified-by: bravebot_tui::status::a_session_with_no_turn_yet_reports_no_time`
`verified-by: bravebot_agent::confirm::the_time_a_person_takes_to_answer_is_counted`
`verified-by: bravebot_agent::confirm::every_kind_of_question_is_timed`
`verified-by: bravebot_agent::confirm::a_refusal_is_a_wait_like_any_other`
`verified-by: bravebot_agent::confirm::the_answer_passes_through_untouched`
`verified-by: bravebot_agent::timing::the_remainder_is_what_nothing_else_accounts_for`
`verified-by: bravebot_agent::timing::parts_exceeding_the_whole_do_not_wrap`
`verified-by: bravebot_agent::turn::time_spent_waiting_for_an_approval_is_not_charged_to_the_tool`
`verified-by: bravebot_agent::mcp::the_time_taken_to_answer_the_list_is_charged_to_the_person`
`verified-by: bravebot_agent::mcp::a_turn_stopped_at_the_list_keeps_the_time_it_waited`
`verified-by: bravebot_agent::mcp::a_turn_with_no_server_charges_nothing_to_the_person`
`verified-by: bravebot_agent::manifest_server_calls::the_time_taken_to_answer_a_list_before_a_plan_is_charged_to_the_person`
`verified-by: bravebot_agent::timing::collected_credits_file_wait_to_the_tool_a_blocked_span_names`
`verified-by: bravebot_agent::timing::collected_splits_file_wait_between_two_tools_blocked_in_disjoint_spans`
`verified-by: bravebot_agent::timing::collected_credits_an_overlapping_instant_to_one_tool_in_the_fixed_order`
`verified-by: bravebot_agent::timing::collected_excludes_a_requests_coverage_from_the_tool_it_covers_before_dividing`
`verified-by: bravebot_agent::timing::file_wait_by_tool_capped_to_shrinks_in_the_fixed_order`
`verified-by: bravebot_agent::timing::file_wait_by_tool_is_left_out_while_empty_and_survives_a_round_trip`
`verified-by: bravebot_tui::status::the_panel_breaks_the_file_wait_down_by_tool`
`verified-by: bravebot_agent::turn::a_multi_delegate_runs_file_wait_is_broken_down_by_which_tool_each_delegate_blocked_in`
`verified-by: bravebot_agent::turn::a_read_ahead_batch_credits_each_reads_wait_to_its_own_tool`

<a id="SESSION-13"></a>
### SESSION-13: a session that changes directory is recorded where it moved to

`/cd` moves the record with the working directory, and the session is written there straight away
rather than at the end of the next turn. What was already written stays where it was written: those
turns happened in that directory and are still worth resuming there. A session with nothing written
yet writes nothing, as it does anywhere else, and its destination moves all the same: whatever it
writes later is written where it is working by then.

The trail stays with the turns rather than following the session, since it is appended a turn at a
time beside whichever record was current. A move therefore splits it, and a resume replays the
whole conversation but shows only the gate decisions made in the directory being resumed from. The
conversation does not split: every save writes the whole of it.

**Why.** SESSION-1 keeps one list per working directory, and the record carries the trust map, which
is written in that directory's terms: a relative rule means a path under it. A record left behind
after a move would offer the new directory's answers to somebody resuming in the old one, which is
a yes for a directory nobody was ever asked about. Writing it immediately is what makes the session
resumable in its new home at all: until it is saved there, there is nothing there to find.

`verified-by: bravebot_tui::sessions::a_session_that_changes_directory_is_recorded_where_it_moved_to`
`verified-by: bravebot_tui::sessions::a_session_that_moves_before_anything_is_written_is_recorded_where_it_moved_to`
`verified-by: bravebot_tui::sessions::a_record_written_before_the_first_turn_follows_the_session_when_it_moves`
`verified-by: bravebot_tui::sessions::a_move_splits_the_trail_and_a_resume_shows_only_the_directory_resumed_from`

<a id="SESSION-14"></a>
### SESSION-14: the session someone was just in can be picked up without naming it

`--continue` takes the most recently written session under the working directory, the one the
Sessions screen offers first, and picks it up exactly as naming its id would. A manifest run is passed over
rather than refused, since there is no conversation inside one to carry on from. Where the
directory holds no session that can be continued, it says so and fails rather than starting a fresh
one. Given with a task it carries that session on as a one-shot run ([CLI-25](cli.md#CLI-25)),
and finds none by the same rule.

**Why.** An id is the answer to "resume that one", and the question people actually have most of
the time is "carry on with what I was just doing". Answering it with an id means finding the line
that printed one, in a terminal that is often the thing that went away. Starting fresh instead
would be answering a different question by discarding the one asked: an empty transcript is
indistinguishable from a session that was lost, and the way to reach an older one is the Sessions screen.

`verified-by: bravebot_session::sessions::continuing_takes_the_most_recent_session`
`verified-by: bravebot_session::sessions::continuing_passes_over_a_manifest_run`
`verified-by: bravebot_session::sessions::a_list_with_nothing_continuable_in_it_offers_nothing`
`verified-by: bravebot_tui::sessions::the_session_continued_is_the_one_written_here`

<a id="SESSION-15"></a>
### SESSION-15: the effort level is stored globally, like the model

How hard the model is asked to think is written under `~/.bravebot` and read back at the next start.
It is not a property of a checkout: the same choice applies in every directory whose settings do not
name a level of their own, and a blank file, or one naming a level this program does not define, is
no choice at all, leaving the request to carry none. Asking for no level removes the record rather
than writing an empty one, so somebody who unsets it is back where they were before they ever chose.

This is not the only route to a level ([BACKEND-43](backends.md#BACKEND-43)). A checkout's settings
file may name one, which outranks whatever is recorded here, and the person's own file may name one,
which answers only where nothing is recorded. With either written, somebody back where they were
before they ever chose is somebody a file answers for.

`/effort session` records no choice. The level it puts in force belongs to the running session, so
it does not write, rewrite or remove this record, including where it asks for no level, and the next
session opens on the level it would have had ([commands.md](commands.md#CMD-35)).

**Why.** Asking again in every project for the same preference is answering it repeatedly, and a
project whose work does call for a level of its own says so in its settings rather than in a record
that cannot tell one checkout from another. Refusing to store a word this program does not define is
what keeps an edited file from putting an unrecognised level into a request field.

`verified-by: bravebot_tui::persist::a_chosen_effort_is_read_back_next_session`
`verified-by: bravebot_tui::persist::asking_for_no_effort_is_read_back_as_no_choice`
`verified-by: bravebot_tui::persist::a_level_chosen_for_this_session_is_recorded_nowhere_and_the_next_session_ignores_it`
`verified-by: bravebot_tui::app::tests::commands_effort::a_level_named_with_effort_session_is_in_force_and_recorded_nowhere`
`verified-by: bravebot_tui::app::tests::commands_effort::a_level_picked_in_the_this_session_scope_is_not_recorded`
`verified-by: bravebot_session::store::a_stored_effort_is_read_back_without_its_newline`
`verified-by: bravebot_session::store::a_file_naming_no_level_is_not_a_choice`
`verified-by: bravebot_session::store::only_the_first_effort_line_is_read`

<a id="SESSION-16"></a>
### SESSION-16: session records and directories are private to the user

On Unix platforms, session directories are created with mode 0700, and session files (records,
temporary files, and audit trails) are written with mode 0600. Existing files and directories
are tightened on write. A record's temporary file is created exclusively, as `<id>.<32 hexadecimal
digits>.tmp`, so a link planted at a name another process could guess is not written through
([STATE-1](state-directory.md#STATE-1)).

**Why.** Per SESSION-3, session records hold the full conversation history, prompts, model
responses, file snippets shown to the planner, and accumulated standing permissions. Without
restricted modes, records land at the default process umask (typically 0644 for files and 0755
for directories), leaving private code, potential secrets, and granted permissions readable by
any local account on multi-user machines and shared hosts.

`verified-by: bravebot_tui::sessions::session_records_and_audit_trails_are_written_mode_0600`
`verified-by: bravebot_tui::sessions::pre_existing_session_files_and_directories_are_tightened_on_write`
`verified-by: bravebot_tui::sessions::forking_narrows_the_session_directory_it_writes_into`
`verified-by: bravebot_session::sessions::a_save_is_not_written_through_a_link_at_the_old_temporary_name`
`verified-by: bravebot_session::sessions::an_amendment_is_not_written_through_a_link_at_the_old_temporary_name`
`verified-by: bravebot_session::sessions::a_stored_rename_is_not_written_through_a_link_at_the_old_temporary_name`

<a id="SESSION-17"></a>
### SESSION-17: a transcript can be written out as markdown, inside the working directory

`/export` writes the recounted transcript to a markdown file, at the path named on the line or at
`bravebot-export-<id>.md`. The path is confined to the working directory the way a workspace write
is: `..`, a root and a drive prefix are refused, and containment is then tested against the
canonical path of the deepest directory that exists, so a path leading through a symlink out of
the tree is refused as well. Anything already at the path is refused rather than replaced, a
symlink whose target is missing included, and the name is created exclusively as well, so one that
appears after the check, as a turn writing in the directory can make it, is refused the same way.
Missing parent directories are created. The file is
written mode 0600, as SESSION-16 writes the record it came from.

`/export` is carried out as it is typed while a turn runs ([CMD-8](commands.md#CMD-8)). The file holds
the transcript as it stands then, and the prompt the turn is working on carries `**Outcome:** still
running when exported` where a finished prompt carries its ending. Only the turn in flight is marked:
a prompt whose record kept no ending is left without one, as below.

The file is read by later turns like any file in the directory, and nothing records that it holds
content a screen was shown. It therefore carries what the planner was given and nothing released
for a screen alone. A call is written with its target as the planner named it, so a reference
stays a reference and the file it stands for is not named. A `Hunk` call is written with its number
and no file, because the file can be one the planner was given only as a reference. Two kinds of
call are written as they are drawn: a step of a manifest, which names the planner's own words, and
a call read back from a stored session, which was made from the planner's own arguments. A
quarantined block is headed with its origin as the planner was given it, and keeps its label. A task
in a turn's task list is written as the model wrote it, with a reference left as a reference. An
answer a manifest run released to the person is written, for a trusted reply, as one sentence saying
an answer was shown and how many lines it had, never its words. An answer whose label is untrusted
is written as the note of a quarantined block, with the run's result as its origin and the label,
with no line count and none of its words. What a `!!` command printed and the rows of a command
that was stopped ([SHELL-6](shell-mode.md#SHELL-6), [SHELL-7](shell-mode.md#SHELL-7)) were kept for
the screen alone, so they are written the same way, as one sentence with the number of lines. The
line the person typed is written, because the person typed it. A file the person chose to preview
([MOUSE-42](mouse.md#MOUSE-42)) is written as the call `Preview` with no name and a block headed "a
file the person chose to preview", because the click can name a file the planner was never given,
and the lines are not written. A line of a voice call, which is what the person said as it was
transcribed, what the voice model said, and the error of a voice connection,
is written under `## Voice` as one sentence with the number of lines and none of its words: nobody
typed them and no model of this session wrote them. Such an error is not kept as the reason a turn
failed either, because that reason is written here. The prompt of a task a voice model handed over
([CMD-36](commands.md#CMD-36)) is written as a prompt, because the person confirmed it and the
planner was given it. Which entries are written this way is decided by the entry's own
fields, set where the entry is made, and never by reading its text.

The export records no write in the trust map, as a redirection does
([CMDLINE-5](tools/command-line.md#CMDLINE-5)), because a recorded rule is lost when a session ends
and the file outlives it. Leaving the content out holds in every later session
([TRUST-4](trust-map.md#TRUST-4), [VIEW-3](terminal-transcript.md#VIEW-3)).

Exporting after a resume retains each recorded prompt and safe failure reason, with failed and
cancelled endings distinct and attached to the turn that produced them. Under each prompt, the
export includes its recorded outcome, usage, timing, and task list with each item's saved status.
Missing older measurements and unknown outcomes are omitted rather than printed as measured zero
or success. All of it sits under the prompt's own heading, beside the headings that say who spoke
and how the turn ended rather than in place of any of them.

`verified-by: bravebot_tui::sessions::reopening_keeps_failure_and_cancellation_in_export`
`verified-by: bravebot_tui::link_clicks::a_previewed_file_is_exported_without_its_name_or_its_lines`
`verified-by: bravebot_tui::sessions::accepted_corrections_survive_cancellation_storage_export_and_the_next_turn`
`verified-by: bravebot_tui::sessions::exporting_while_a_turn_runs_marks_the_running_prompt_and_no_other`
`verified-by: bravebot_tui::sessions::exporting_a_turn_with_no_recorded_ending_does_not_call_it_running`
`verified-by: bravebot_tui::app::tests::sessions_records::export_at_rest_says_where_it_wrote_and_refuses_a_name_that_is_taken`
`verified-by: bravebot_tui::app::tests::sessions_records::export_at_rest_leaves_out_what_was_released_for_the_screen_alone`
`verified-by: bravebot_tui::app::tests::sessions_records::a_manifest_runs_reply_is_exported_as_its_length_and_not_its_words`
`verified-by: bravebot_tui::manifest_answer_tests::an_untrusted_answer_is_not_written_to_an_export`
`verified-by: bravebot_tui::sessions::a_resumed_task_list_is_exported_as_the_model_wrote_it`
`verified-by: bravebot_tui::render::export::an_answer_released_for_the_screen_is_exported_as_its_length_and_a_reply_whole`
`verified-by: bravebot_tui::render::export::a_line_of_a_voice_call_is_not_written_into_the_export`
`verified-by: bravebot_tui::app::voice::a_voice_error_is_neither_exported_nor_the_reason_a_turn_failed`
`verified-by: bravebot_tui::render::export::a_call_and_a_block_are_exported_as_the_planner_had_them_and_not_as_the_person_read_them`
`verified-by: bravebot_tui::render::export::a_call_and_a_block_with_nothing_to_substitute_are_exported_as_drawn`
`verified-by: bravebot_tui::render::export::a_task_is_exported_as_the_model_wrote_it_and_not_as_the_person_read_it`
`verified-by: bravebot_tui::render::export::a_waiting_task_is_exported_unticked_with_its_status_word`
`verified-by: bravebot_tui::app::tests::sessions_records::an_export_leaves_out_what_a_private_or_stopped_command_printed`
`verified-by: bravebot_tui::undo_tests::an_export_writes_a_hunk_by_its_number_and_not_by_its_file`
`verified-by: bravebot_agent::tools::tests::todos::a_task_list_is_named_inside_the_reshape_that_builds_it`

**Why.** The transcript belongs to the person who had the conversation, which
[compaction.md](compaction.md) says in as many words, and without this the only way to exercise
that is to read the record's JSON out of the state directory. The path is typed on the same line
as the command, so it gets the confinement any other path from that line would get; a transcript
carries whatever the session read, and an export that could be steered to an arbitrary path would
be a way to write it anywhere.

`verified-by: bravebot_session::sessions::exporting_a_transcript_is_confined_to_the_project_root`
`verified-by: bravebot_session::sessions::exporting_refuses_traversal_components`
`verified-by: bravebot_session::sessions::exporting_refuses_a_path_through_a_symlinked_directory`
`verified-by: bravebot_session::sessions::exporting_refuses_to_overwrite_an_existing_file`
`verified-by: bravebot_session::sessions::exporting_refuses_a_path_that_is_a_dangling_symlink`
`verified-by: bravebot_session::sessions::a_name_taken_after_the_check_is_refused_and_left_as_it_was`
`verified-by: bravebot_session::sessions::an_exported_transcript_is_readable_only_by_its_owner`
`verified-by: bravebot_session::sessions::exporting_creates_intermediate_directories`

<a id="SESSION-18"></a>
### SESSION-18: an interactive session can be forked to explore an alternative path

The `--fork` flag, and [`/branch`](#SESSION-31) from inside a session, duplicate an existing session into a new session record with its own identifier,
preserving the conversation transcript, spend history, and audit trail while resetting the start
time and marking the title. Manifest runs plan their entire sequence and cannot be forked, matching
the continuation rule in SESSION-10.

Both full-record and mid-history forks keep the source's current file decisions and inherit no
rewind points. A fork an editor asks for keeps no trust beneath a folder it does not open
([acp.md](acp.md)). Forking does not rewind disk. The source record stays unchanged.
[CHECKOUT-16](checkouts.md#CHECKOUT-16) keeps a fork from carrying the source's checkouts or the
rules copied for them. A fork keeps the names of the files touched and the rules told
([INSTR-14](instructions.md#INSTR-14), [INSTR-16](instructions.md#INSTR-16)), since it keeps the
conversation those rules were told in. A fork made from an earlier point keeps them as well, because
the record holds one set for the session and not one per turn.

**Why.** Exploring an alternative technical path from a shared prefix preserves the expensive
context already built up without polluting the original session. Refusing manifest runs maintains
the invariant that finished autonomous runs have a definite end.

`verified-by: bravebot_session::sessions::forking_a_manifest_session_is_refused`
`verified-by: bravebot_session::sessions::a_fork_is_a_new_record_with_the_conversation_the_spend_and_the_trail`
`verified-by: bravebot_session::sessions::a_fork_carries_the_names_the_file_tools_reached`
`verified-by: bravebot_ui_bridge::bridge::a_desktop_fork_keeps_the_names_the_parents_file_tools_reached`
`verified-by: bravebot_tui::undo_tests::terminal_bridge_terminal_handoff_and_both_forks_keep_current_file_decisions`

<a id="SESSION-19"></a>
### SESSION-19: turns can be rewound, on disk and in the conversation together

`/undo` puts the session back where it stood before the most recent turn, and saying it again
goes back another. Every path in the project that a rewound turn wrote through a file tool goes
back to what it held first, and one such a turn created is removed; where two of the rewound
turns wrote the same path, it goes back to what it held before the first of them. The
conversation returns to the snapshot taken before the earliest rewound turn, and with it the turn
count, the spend, the timing, the trusted programs, and the transcript. The answers to the planner's
questions are forgotten, all of them, so a question put again is asked ([ASK-8](tools/ask-user.md#ASK-8)). File trust is reconciled per path as described below. Those turns' audit lines are dropped, since they decided about turns that are no longer in the
conversation. Their display prompts, outcomes, and task lists are removed with them. Saving and
reopening after rewind must not restore them, and a new turn that reuses a removed turn number
inherits none of its metadata.

The prompt the session now stands before goes back into the composer, so it can be edited and sent
again rather than retyped. It is the prompt of the earliest turn gone back past, read off the
rewind point rather than off the display, since the display prompts of those turns are removed with
them. It arrives as a prompt and not as a shell-mode command, and it arrives only into an empty
composer: a line typed since the turn was sent is what the person is looking at, and the returning
prompt written over it would cost them that line.

`verified-by: bravebot_tui::sessions::reopened_history_stays_rewound_after_another_save_and_new_turn`
`verified-by: bravebot_tui::app::tests::sessions_rewinding::rewinding_reopened_history_removes_outcomes_plans_and_audit_before_reuse`
`verified-by: bravebot_tui::app::tests::sessions_rewinding::undoing_a_turn_puts_its_prompt_back_in_the_box`
`verified-by: bravebot_tui::state::tests::a_returned_prompt_lands_in_the_box_as_a_prompt`
`verified-by: bravebot_tui::state::tests::a_returned_prompt_does_not_overwrite_a_line_being_typed`
`verified-by: bravebot_tui::state::tests::a_returned_prompt_is_refused_while_a_turn_is_running`
`verified-by: bravebot_cli::running::a_continued_task_adds_a_rewind_point_behind_the_ones_its_record_held`

A complete rewind that goes back past the session's first turn removes its record rather than
leaving one with nothing in it, unless the record holds voice lines ([SESSION-44](#SESSION-44)): a call made after that turn wrote them, so the rewind saves the record and keeps them. A rewind with incomplete coverage, failed restorations or changed file decisions saves its state even there, and a name the user gave the session before that turn stays with
it: the name was not the turn's to give, so it is not the rewind's to take. The directory the
session was given of its own is not in the project: what a turn wrote there is neither put back nor
counted against the budget below, for the reasons [trust-map.md](trust-map.md) gives.
[CHECKOUT-17](checkouts.md#CHECKOUT-17) leaves a delegate's checkout out
of a rewind on the same terms.

Program approvals return to the selected snapshot. File decisions use the lower effective trust
at each path, including inherited prefix rules and nested exceptions:

- A file successfully restored gets the lower of its backup's capture trust and the selected
  snapshot's trust for that path. Unknown capture provenance is untrusted.
- Every untouched path, including a file whose original was not kept, gets the lower of its
  authoritative current decision and the snapshot's decision.
- Before attempting a restoration, mark its destination untrusted. Publish restored trust only
  after success. A failed attempt may have partly written the file and stays untrusted.
- Removing a file that did not exist before the turn leaves explicit distrust at that path, so
  the removal does not grant trust to future contents.
- A restored file is distrusted under the name its path lands on, not under a spelling with a
  `..` in it ([TRUST-2](trust-map.md#TRUST-2)). A record read on resume does not carry a backup
  whose path has a `..` as bytes to put back: what it held is not kept.

Explicit distrust in either input survives the meet for untouched paths. An absent rule stays
absent unless the other input explicitly distrusts the path; it never supplies a grant. This
preserves the distinction used for write prompts, including an undecided child beneath a
retained ancestor refusal. Restoring one file grants nothing to siblings
and preserves descendant refusals. Current file decisions must be retained after child cleanup
on failure and cancellation too; a pre-turn fallback is not current state.

`verified-by: bravebot_core::trust::meeting_maps_preserves_effective_refusals_and_absent_decisions`
`verified-by: bravebot_agent::rewind::restored_trusted_bytes_keep_an_undecided_target_decision`
`verified-by: bravebot_agent::rewind::failed_restore_leaves_distrust_and_attempts_other_files`
`verified-by: bravebot_agent::rewind::restore_distrusts_before_entering_the_effect`
`verified-by: bravebot_agent::rewind::a_backup_path_with_a_dotdot_distrusts_the_file_it_lands_on`
`verified-by: bravebot_session::sessions::a_backup_path_with_a_dotdot_read_from_a_record_is_not_put_back`

What is kept is bounded twice over. A session remembers its last five turns, and what those turns
wrote over is held to one budget between them rather than to one each: past it the turns furthest
back are dropped whole, and the most recent is kept whatever it cost. Inside a turn the same
budget decides a path: past it the path is still remembered, but what it held is not, and a
rewind treats it as a path that will not go back rather than as a file that was never there. A
path that will not go back is named on the line that reports the rewind, and the rest of the
rewind still happens. One failed restoration does not withdraw unrelated grants or discard older
checkpoints. Save the resulting file decisions. Do not compare file contents to recover trust.

Every attempted tracked mutation records coverage, including same-label writes, partial failures
and files whose original bytes were not kept. Programs, matching hooks, scratch writes, language
servers, desktop plan runs and backup-lock failures record coverage gaps without discarding points.
The persistent server warning is also saved outside the checkpoint list, so consuming the final
point and reopening again cannot erase it. Forks discard checkpoints but retain this warning,
since forking cannot stop those processes. These reasons survive save/resume, rebinding to a workspace and repeated undo, including undo
before the first resumed turn. Transfer persistent server warnings before consuming loaded points. Report failed paths
separately from the coverage warning, which names each recorded cause once. Unknown coverage must
be identified as unknown rather than guessed from the available backups.

`verified-by: bravebot_tui::undo_tests::undo_warnings_name_recorded_causes`
`verified-by: bravebot_cli::running::a_program_a_continued_task_runs_is_a_gap_on_every_point_an_undo_could_reach`
`verified-by: bravebot_session::sessions::continuing_a_record_keeps_a_server_warning_only_its_replaced_points_carried`
`verified-by: bravebot_cli::running::a_continued_task_after_a_language_server_warns_on_the_point_it_opens`

Undo runs only after the turn's delegates and background jobs have finished cleanup. It stops and
reaps the session's tracked language servers before restoring files; later questions may start
fresh servers. Arbitrary descendants and external writers are not tracked or coordinated. Server
children may outlive shutdown, so later points in that workspace still carry a language-server
coverage warning. This uses the existing trust-map boundary for files written by other processes,
not a promise to reverse or serialize every external write. A declined server launch changes no
coverage.

`verified-by: bravebot_agent::rewind::coverage_survives_rebinding_and_repeated_effects`
`verified-by: bravebot_agent::lsp::a_server_approved_in_one_turn_answers_the_next`

A path a rewind or `/hunks` would put back that is a protected name, or lands on one, is put to the
person as a write to it is ([PERM-9](permissions.md#PERM-9)) before any byte goes back, and is
reported as not put back where it is not approved. The terminal asks at the keyboard. The desktop
client's rewind asks nobody, so it refuses such a path. That is a known cost
([Known costs](#known-costs)): undoing a write into
`.bravebot` or another protected landing needs the terminal. The desktop's questions are put and
answered only while a turn runs, and its rewind is refused while one does, so it has no way to put
this question to a person without a new kind of question and a new card in the window.

`verified-by: bravebot_agent::workspace::a_rewind_onto_a_protected_name_is_put_to_the_person`
`verified-by: bravebot_agent::workspace::a_rewind_with_one_protected_landing_still_puts_the_others_back`
`verified-by: bravebot_agent::workspace::a_rewind_does_not_write_into_a_hook_through_a_hard_link`
`verified-by: bravebot_agent::hunks::a_hunk_through_a_link_to_a_hook_is_put_to_the_confirmer_and_refused_where_nobody_can_answer`
`verified-by: bravebot_tui::undo_tests::undo_and_hunks_ask_the_confirmer_before_restoring_a_protected_name`
`verified-by: bravebot_ui_bridge::bridge::the_desktop_rewind_does_not_put_back_a_protected_name`

Anything that changes the session outside a turn gives up every point at once: `/clear`,
`/compact`, `/btw`, `/rename`, `/add-dir`, and `/cd`. Shell-mode commands retain the points and
record incomplete command coverage. For changes that give up points, `/undo` then says there is
nothing left to undo rather than reaching a different session. Every point goes rather than the most recent alone,
since such a change lands after the most recent point and so before none of them. `/rename` typed
while a turn runs is carried out then ([CMD-8](commands.md#CMD-8)), and the point that turn opened
goes with the rest: it holds the old name too.

**Why.** A turn that went wrong is the case with no clean recovery: `git checkout` takes the
user's own uncommitted work with it, and `/clear` throws away the context that was worth keeping.
Disk and conversation move together because either one alone leaves the transcript describing a
tree that is not there, which is worse than neither. A file that would not go back is that same
disagreement, so it is said out loud rather than swallowed: a person told a turn was undone will
not go looking. The budget exists because the cost is paid by every turn that writes anything,
not by the rare one that is rewound; unbounded, one write of a large file would hold it in memory
for as long as the turn is one a rewind can reach.

**Why more than one turn back.** The turn that just ended is the one least likely to need
rewinding, because it is the one still on the screen. What a person notices late is a mistake
made two or three prompts ago, after approving several diffs in a row, and a session that
remembers only the last turn is no help at exactly that moment. Depth stops at five because every
point holds a copy of the conversation as well as the bytes, and is written after every turn
whether or not it is ever read.

`verified-by: bravebot_agent::workspace::a_rewind_puts_back_what_a_turn_overwrote`
`verified-by: bravebot_agent::workspace::a_rewind_removes_a_file_the_turn_created`
`verified-by: bravebot_agent::workspace::a_path_written_twice_in_a_turn_rewinds_to_before_the_first_write`
`verified-by: bravebot_agent::workspace::taking_the_backups_leaves_the_next_turn_with_none`
`verified-by: bravebot_agent::workspace::a_rewind_names_the_paths_it_could_not_put_back`
`verified-by: bravebot_agent::workspace::a_created_file_already_gone_is_not_reported_as_refused`
`verified-by: bravebot_agent::workspace::a_file_past_the_rewind_budget_is_remembered_but_not_kept`
`verified-by: bravebot_session::sessions::truncating_an_audit_log_removes_events_from_undone_turns`
`verified-by: bravebot_session::sessions::discarding_a_record_leaves_nothing_to_resume`
`verified-by: bravebot_session::sessions::discarding_keeps_a_name_chosen_before_the_turn`
`verified-by: bravebot_tui::app::tests::sessions_rewinding::a_rewind_point_excludes_the_turn_it_undoes`
`verified-by: bravebot_tui::state::tests::clearing_drops_the_transcript_and_what_it_spent`
`verified-by: bravebot_session::rewind::closing_the_rewind_window_leaves_nothing_to_rewind_to`
`verified-by: bravebot_session::rewind::a_rewind_reaches_past_the_turn_that_just_ended`
`verified-by: bravebot_session::rewind::going_back_further_than_the_session_remembers_rewinds_nothing`
`verified-by: bravebot_session::rewind::a_path_written_in_two_undone_turns_goes_back_to_before_the_first`
`verified-by: bravebot_session::rewind::a_session_keeps_no_more_points_than_it_may`
`verified-by: bravebot_session::rewind::one_turns_writes_can_cost_the_session_the_turns_behind_it`
`verified-by: bravebot_session::rewind::backups_with_no_point_to_hang_them_on_are_dropped`
`verified-by: bravebot_tui::app::tests::sessions_rewinding::a_session_renamed_mid_turn_gives_up_the_running_turns_rewind_point`
`verified-by: bravebot_ui_bridge::renaming::a_chat_renamed_mid_turn_is_renamed_when_the_turn_saves`
`verified-by: bravebot_ui_bridge::renaming::an_open_chat_is_renamed_at_once`
`verified-by: bravebot_ui_bridge::renaming::an_empty_name_renames_nothing_and_keeps_the_rewind_points`

`verified-by: bravebot_tui::undo_tests::oversized_original_preserves_unrelated_grants_after_live_and_resumed_successful_undo`
`verified-by: bravebot_tui::undo_tests::oversized_original_preserves_unrelated_grants_after_failed_undo`
`verified-by: bravebot_tui::undo_tests::oversized_original_preserves_unrelated_grants_after_cancelled_undo`
`verified-by: bravebot_tui::undo_tests::immediate_undo_after_resume_keeps_server_warnings_for_later_turns`
`verified-by: bravebot_ui_bridge::bridge::a_resumed_server_warning_survives_a_desktop_save_without_checkpoints`
`verified-by: bravebot_ui_bridge::bridge::a_desktop_fork_keeps_the_server_warning_without_checkpoints`
`verified-by: bravebot_ui_bridge::bridge::a_desktop_turn_after_the_last_point_keeps_the_server_warning`
`verified-by: bravebot_tui::undo_tests::complete_and_failed_restores_keep_files_trust_programs_and_history_aligned`
`verified-by: bravebot_tui::undo_tests::editing_then_running_a_program_keeps_undo_and_warns`
`verified-by: bravebot_tui::undo_tests::matching_hooks_keep_undo_with_saved_coverage_warnings`
`verified-by: bravebot_agent::workspace::a_failed_backup_lock_marks_every_checkpoint_incomplete`
`verified-by: bravebot_agent::lsp::a_server_approved_in_one_turn_answers_the_next`
`verified-by: bravebot_agent::lsp::a_turn_that_is_handed_no_set_starts_a_server_of_its_own`
`verified-by: bravebot_agent::lsp::a_declined_language_server_preserves_rewind_coverage`

<a id="SESSION-20"></a>
### SESSION-20: a question asked beside the work is recorded, and comes back into the view alone

`/btw` asks something over a copy of the conversation and puts neither half into it, and so does
`/recap`, with a fixed question that [commands.md](commands.md) gives. Both halves
are written into the record, and a resume puts them back into the mode Ctrl-L opens, which
[watching.md](watching.md) governs. Nothing reads them into a conversation, so a resumed session
carries on from the exchange it had and not from the questions asked beside it.

The answer is written only where the gate that decides what the planner may hold returned it
visible. Where that gate quarantined it, which is a conversation that has met something untrusted,
the question is recorded and the answer is not. A record written before this was kept reads as a
session with no questions beside it, which is what such a session was.

A session that has had no turn yet writes nothing, as it does anywhere else that writes outside a
turn.

**Why.** The reason for keeping them is that the answer exists nowhere else: it is drawn on one
screen, in one mode, and losing it on a resume would mean a person could only read their own
question once. The reason for keeping only what the planner could have held is SESSION-2: a record
holding more than that is a route into a later turn's context, and an aside is written into the
same file as the conversation.

**Why not into the conversation.** Putting it back would undo the whole of what asking it there
achieved. A person asks beside the work precisely so the digression is not in front of the planner
for the rest of the session, and a resume that folded it in would make `/btw` a turn that took one
run to arrive.

`verified-by: bravebot_tui::sessions::a_question_asked_beside_the_work_survives_a_resume`
`verified-by: bravebot_tui::sessions::an_answer_the_planner_could_not_have_held_is_not_written_down`
`verified-by: bravebot_tui::state::tests::a_resumed_session_brings_its_asides_back`
`verified-by: bravebot_agent::turn::an_answer_over_a_trusted_exchange_may_be_written_down`
`verified-by: bravebot_agent::turn::an_answer_over_an_untrusted_exchange_is_shown_and_not_written_down`
`verified-by: bravebot_tui::app::tests::sessions_records::a_btw_over_an_untrusted_exchange_reaches_the_record_as_a_question_alone`
`verified-by: bravebot_tui::app::tests::sessions_records::a_btw_asked_beside_a_turn_over_an_untrusted_exchange_reaches_the_record_as_a_question_alone`
`verified-by: bravebot_tui::sessions::a_record_from_before_asides_were_kept_reads_as_a_session_with_no_questions`
`verified-by: bravebot_tui::state::tests::a_resume_puts_the_asides_in_the_view_and_neither_half_in_the_transcript`
`verified-by: bravebot_tui::app::tests::sessions_records::an_aside_answered_before_any_turn_writes_no_record_and_one_after_a_turn_does`
`verified-by: bravebot_ui_bridge::asking_aside::an_aside_answered_before_any_turn_writes_no_record_and_one_after_a_turn_does`


<a id="SESSION-21"></a>
### SESSION-21: what a rewind would put back can be read before it happens

`/rewind` with nothing after it lists the points the session can go back to, most recent first
and numbered from one. Each row says how many turns back it is, which turn it would land before,
what that turn was asked, and every path that turn wrote over, or that it wrote over none.
`/rewind <n>` then goes back that many turns, which is what `/undo` said n times does, so what it
puts back is every row from the first down to the one chosen: the list is read in the order it is
printed, and the heading above it says so.

`/rewind` given something that is not a number says what it takes. A number past what the session
remembers rewinds nothing and says how far back it does go, rather than going as far as it can:
somebody who asked for four turns and got two would be reading a tree two turns younger than they
believe it is.

**Why.** A rewind acts the moment it is typed, and it overwrites files, including edits a person
made themselves since the turn. Deciding to run one is deciding about those files, so they have to
be readable first, for the reason a write is shown as a diff before it is approved rather than
reported after. Naming the paths rather than counting them is that same reason carried through: a
count decides nothing.

**Why a word of its own rather than an argument to `/undo`.** A command that takes no argument is
only ever the bare word, which is what keeps `/undo the last thing I asked for` a prompt instead
of a command with a six word argument; [commands.md](commands.md) owns that rule. A surface that
takes a number cannot also have it, so the number is on a word that has one.

`verified-by: bravebot_tui::app::tests::sessions_rewinding::the_bare_rewind_command_asks_for_the_list`
`verified-by: bravebot_tui::app::tests::sessions_rewinding::the_rewind_command_carries_how_far_back_to_go`
`verified-by: bravebot_tui::app::tests::commands_words::a_longer_word_starting_with_rewind_is_a_prompt`
`verified-by: bravebot_tui::app::tests::sessions_rewinding::undo_with_something_after_it_is_still_a_prompt`
`verified-by: bravebot_tui::app::tests::sessions_rewinding::the_list_names_what_each_point_would_put_back`
`verified-by: bravebot_tui::app::tests::sessions_rewinding::the_list_of_a_session_with_no_points_says_there_is_nothing`
`verified-by: bravebot_session::rewind::going_back_further_than_the_session_remembers_rewinds_nothing`
`verified-by: bravebot_tui::app::tests::sessions_rewinding::the_rewind_command_goes_back_the_number_it_was_given_and_nowhere_for_anything_else`


<a id="SESSION-22"></a>
### SESSION-22: the turns a rewind can reach are kept with the record

A session's rewind points are written into its record along with the conversation, and a resume
brings them back: the exchange each one goes back to, the counts, the trust map and the programs
that stood before its turn, what that turn was asked, and what its writes overwrote. `/undo` and
`/rewind` after a resume keep points even when coverage is missing or unknown, with a warning
that restoration coverage is unknown. Version 1 records required paths independently of backup
payloads, but cannot establish complete coverage. Version 2 also records coverage gaps and must
include an explicit `gaps` list, even when empty. Version 1 and version 2 without that list warn
that coverage is unknown while retaining their recorded paths. Unknown or malformed gap values
also mean unknown coverage, without losing valid paths or known gap causes. Missing payloads become
unavailable restorations; an empty backup list alone proves nothing. Capture provenance is a separate
field on each backup.
A missing or unknown capture label never establishes trusted bytes, even with known coverage.
A round trip through an older binary may lose either field; each then takes its conservative
meaning independently. These markers use the existing local-record trust model and do not protect
against deliberate record tampering.

Current and checkpoint trust maps preserve undecided boundaries as `undecided` rules. Unknown
rule words remain explicit distrust. Older binaries read `undecided` as distrust, so reopening a
new record in an older build does not preserve its write-prompt behavior.

`verified-by: bravebot_session::sessions::undecided_children_survive_session_and_checkpoint_storage`

What a path held is written base64 in the record, so the record carries the rewind budget as well
as the conversation. Only where the map that stood before the turn vouches for the path and the
backup's capture provenance says its bytes were trusted. The pre-turn map limits what the record may
retain, but cannot label bytes captured after a sibling replaced the file, which is why capture
provenance is checked as well. What neither vouches for is
written down as a path whose contents this session did not keep, which the session itself still
holds and can still put back. Paths inside the project are recorded relative to it and come back
under the directory the resumed session works in, as trust rules do.

`verified-by: bravebot_tui::sessions::backup_capture_trust_overrides_a_stale_pre_turn_grant`
`verified-by: bravebot_tui::sessions::a_path_vouched_for_inside_the_turn_keeps_what_it_held_out_of_the_record`

Only the points a rewind can still reach are written. A record holds what the session holds, so a
point that ages out of the session's depth or budget, and every point given up when something
changes the session outside a turn, is gone from the record at the next write. What a turn
overwrote therefore leaves the record a few turns after that turn rather than accumulating for the
life of the session. SESSION-16's 0600 covers it while it is there, as it covers the conversation
beside it.

Anything read back that this build cannot make sense of means the path will not go back: a word
for what was there that it does not know, and contents that will not decode, both land there
rather than on the path having been absent. A resumed point's place in the transcript is worked
out from explicit turn boundaries rather than a stored display index, since the transcript a
resume draws is not the one the point was taken against. Older records without those boundaries
use the conversation captured by the point; no missing outcome is inferred from that content.

**Why.** A mistake is often noticed after closing the program and opening it again, which is the
same case SESSION-19 exists for a few minutes later. A resume that brought back the transcript
describing what those turns wrote, and nothing to put any of it back, made the record a
description of a tree it could no longer restore.

**Why in the record rather than beside it.** The record already holds the conversation, which is
the bulk of a point, and it is written atomically and read privately (SESSION-16). A file of its
own would need both of those again, and would let a session exist whose record and whose rewind
points disagree about how many turns it has had.

**Why the safe direction is "will not go back".** The two states a rewind can be wrong about are
not symmetrical. Treating a path it cannot restore as one that was never there would delete a
file somebody was working on; treating it as one that will not go back leaves the file alone and
names it on the line that reports the rewind.

`verified-by: bravebot_tui::sessions::a_rewind_point_survives_being_written_and_read_back`
`verified-by: bravebot_tui::sessions::a_rename_takes_the_points_it_gave_up_out_of_the_record`
`verified-by: bravebot_tui::app::tests::sessions_rewinding::a_resumed_session_whose_record_was_renamed_has_nothing_to_undo`
`verified-by: bravebot_session::sessions::a_kept_file_this_build_cannot_read_will_not_go_back_rather_than_being_deleted`
`verified-by: bravebot_tui::state::tests::a_restored_point_finds_its_place_in_the_transcript_it_comes_back_into`

`verified-by: bravebot_session::sessions::unknown_coverage_keeps_undo_and_warns_after_a_marker_losing_round_trip`
`verified-by: bravebot_session::sessions::complete_coverage_requires_explicit_version_two_gaps`
`verified-by: bravebot_tui::undo_tests::resumed_undo_keeps_the_record_when_gap_evidence_is_missing`
`verified-by: bravebot_session::sessions::required_paths_missing_from_backup_entries_are_unavailable_restorations`
`verified-by: bravebot_session::sessions::backup_provenance_is_independent_of_coverage`

<a id="SESSION-37"></a>
### SESSION-37: one hunk of what the last turn wrote can be put back, and the rest of the file left as it is

`/hunks` with nothing after it lists the hunks the last turn wrote, numbered from one across the
paths in the order the turn first wrote them. A hunk is a run of changed lines between what the path
held before the turn, as the rewind point kept it ([SESSION-19](#SESSION-19)), and what it holds
now. A row gives the number, the path, the line the hunk starts at in the file now and how many
lines it added and removed, and draws the hunk with up to three unchanged lines either side, as a
write's changes are drawn. A hunk that only removes lines is placed by the line before it. A removed
line that reads the same as an added line draws the carriage return it ends in, and says so when it
has no terminator, so a change to how a line ends does not draw as a removal and an addition of the
same text. No other line draws either, so a CRLF file is not marked on every row. The list holds at
most 100 hunks and says how many more there were.

A path the turn wrote that has no hunk to list is named with the reason: the turn created it, what
it held was not kept, it holds what it held before, it is not text, so much of it changed that the
hunks cannot be lined up, it is gone or is not a file within what a rewind keeps, it does not
resolve inside the project now, or its contents are not vouched for. Where the way back is `/undo`,
the line says that it puts back the rest of the turn too. Where the turn changed files in ways a
rewind does not account for ([SESSION-19](#SESSION-19)), the list names the causes and says it may
be missing changes.

`/hunks <number>` puts the hunk listed under that number back as it stood before the turn, leaves
every other line of the file as it is now, and lists what is left. A list is forgotten when another
turn begins, when turns are undone, when the session is cleared and before the next list is drawn,
so a number is always read beside a list of the turn it names. Nothing is written, and a line says
why, when there is no list, when the number is not one of the last list, when the file no longer
holds that hunk as listed, or when the path now resolves where a rewind may not write. A hunk is
found again by comparing the file now with what the turn kept, and is the same hunk only when its
line ranges and its lines, terminators included, are the same, so a hunk that has moved, grown,
shrunk or gone is not the one that was listed.

The text is written through the confined path `/undo` writes through, after the session's language
servers have been stopped as before a restoration. A path that is a protected name, or lands on one
once links are followed, is put to the person as a write to it is ([PERM-9](permissions.md#PERM-9))
before the write, and the hunk is not put back unless the answer is yes; the line says it was not
put back because the path is protected. The file is opened without waiting for a writer
and read only if it is a file within what a rewind keeps. It is read once more just before the
write, through the same gate, and written only if it still holds the bytes the text was worked out
from; a file that cannot be read then is not that file, and nothing has been written when that is
found. The file is not held between that read and the write, so a program that writes it in that
interval is overwritten.

Lines are compared with their terminators. A file turned from LF to CRLF is a change to every line,
and a final line that had no terminator comes back without one.

Listing a hunk and finding it again are decisions taken from file content, so both are taken only
where the map vouches for the file now, for the path as the session stood before the turn, and for
what the rewind point captured ([LABEL-5](labels.md#LABEL-5)). The map is asked under every name the
file has ([TRUST-4](trust-map.md#TRUST-4)) and the weakest answer decides: a file distrusted under
another name only, or whose other names could not all be found, is not vouched for, and that holds for
the read just before the write as well. A file the map does not vouch for is
named as one hunks are not taken from, none of its lines is drawn, and `/undo` is the only way
back.

The path is distrusted before it is written, as a restoration of it is, under every name the file has,
and holds the decision it held before once the write has succeeded: the file is then made of lines the
map vouched for on both sides, and no other path's decision moves. The names are looked up again after
the question about a protected name, so a link made while the person answers is covered. A write that
fails part way leaves every name distrusted and the line says why, and a memory the file is under any
name is recorded as one the next session does not trust, as a rewind that failed on it records it
([MEMORY-5](definition-memory.md#MEMORY-5)). A
refusal before anything is written leaves the map as it was, and a map a failed write changed is
written to the session's record at once, so a resume does not trust the file again. The put back takes
no writer reservation ([TRUST-4](trust-map.md#TRUST-4)), since the command waits for the turn to end
([CMD-8](commands.md#CMD-8)). The rewind
point is not changed, so `/undo` after a hunk went back still puts the whole file back as it stood
before the turn.

**Why.** `/undo` and `/rewind` act on whole turns, and a person who wants most of a turn's edits
and not one of them has no other way to say which. The list comes first for the reason a rewind's
does ([SESSION-21](#SESSION-21)): putting a hunk back writes over a file the person may have
edited since, so the lines are read before they are chosen. A number names a hunk of the list it
was read beside and the list is drawn again after a hunk goes back, since the numbers below it move.
Comparing two texts is a decision, which is why a file nobody vouched for is left to `/undo`, which
compares nothing.

`verified-by: bravebot_agent::diff::hunks_name_the_lines_each_run_replaces_on_both_sides`
`verified-by: bravebot_agent::diff::putting_a_hunk_back_leaves_the_other_hunks_as_they_are`
`verified-by: bravebot_agent::diff::a_final_line_without_a_terminator_is_put_back_without_one`
`verified-by: bravebot_agent::diff::a_hunk_of_changed_terminators_is_put_back_byte_for_byte`
`verified-by: bravebot_agent::diff::a_hunk_that_changes_only_how_lines_end_is_drawn_with_the_difference_visible`
`verified-by: bravebot_agent::diff::a_hunk_of_a_crlf_file_is_drawn_without_a_mark_on_any_row`
`verified-by: bravebot_agent::diff::only_the_lines_whose_ending_is_the_change_show_it`
`verified-by: bravebot_agent::hunks::every_hunk_of_a_written_file_is_listed_in_file_order`
`verified-by: bravebot_agent::hunks::hunks_are_numbered_from_one_across_every_path`
`verified-by: bravebot_agent::hunks::putting_back_one_hunk_leaves_the_other_as_the_turn_wrote_it`
`verified-by: bravebot_agent::hunks::putting_a_hunk_back_leaves_the_trust_map_as_it_was`
`verified-by: bravebot_agent::hunks::a_hunk_the_file_has_since_moved_or_changed_is_refused_and_the_file_left_alone`
`verified-by: bravebot_agent::hunks::a_file_written_between_the_comparison_and_the_write_is_refused`
`verified-by: bravebot_agent::hunks::a_write_that_fails_leaves_the_path_distrusted_and_says_why`
`verified-by: bravebot_agent::hunks::the_path_is_distrusted_before_the_write_is_entered`
`verified-by: bravebot_agent::hunks::content_the_map_does_not_vouch_for_is_not_compared_and_not_written`
`verified-by: bravebot_agent::hunks::whether_untrusted_bytes_are_text_is_not_told_apart`
`verified-by: bravebot_agent::hunks::a_path_with_nothing_to_take_a_hunk_from_is_named_with_the_reason`
`verified-by: bravebot_agent::hunks::a_path_that_now_leads_out_of_the_project_is_not_read`
`verified-by: bravebot_agent::hunks::a_file_past_the_rewind_budget_is_not_read`
`verified-by: bravebot_agent::hunks::a_file_gone_at_the_write_is_refused_and_the_map_left_as_it_was`
`verified-by: bravebot_agent::hunks::a_failed_write_into_a_memory_is_recorded_and_a_successful_one_is_not`
`verified-by: bravebot_agent::hunks::a_file_too_different_to_line_up_is_named_and_refused`
`verified-by: bravebot_agent::hunks::a_path_that_leads_out_of_the_project_at_the_write_is_refused_with_the_map_as_it_was`
`verified-by: bravebot_agent::hunks::a_write_that_fails_in_a_way_nothing_here_names_leaves_the_path_distrusted`
`verified-by: bravebot_agent::hunks::a_file_distrusted_only_under_another_name_is_not_compared_and_not_written`
`verified-by: bravebot_agent::hunks::a_file_whose_other_names_were_not_all_found_is_not_compared`
`verified-by: bravebot_agent::hunks::a_hunk_put_back_into_a_file_that_is_also_a_memory_distrusts_and_settles_the_memory`
`verified-by: bravebot_agent::hunks::every_name_of_the_file_is_distrusted_before_the_write_is_entered`
`verified-by: bravebot_agent::hunks::bytes_are_handed_over_only_for_a_path_the_map_vouches_for`
`verified-by: bravebot_agent::hunks::a_list_stops_at_its_limit_and_counts_the_rest`
`verified-by: bravebot_agent::hunks::a_pipe_where_the_file_was_is_refused_and_not_waited_on`
`verified-by: bravebot_tui::hunks_command::the_bare_word_lists_and_a_number_names_a_hunk`
`verified-by: bravebot_tui::hunks_command::anything_but_one_number_is_unreadable`
`verified-by: bravebot_tui::app::tests::sessions_rewinding::the_hunks_command_carries_the_number_it_was_given`
`verified-by: bravebot_tui::app::tests::commands_words::a_longer_word_starting_with_hunks_is_a_prompt`
`verified-by: bravebot_tui::undo_tests::the_hunks_of_the_last_turn_are_listed_with_their_lines`
`verified-by: bravebot_tui::undo_tests::a_hunk_is_put_back_by_its_number_and_the_turn_can_still_be_undone`
`verified-by: bravebot_tui::undo_tests::a_number_from_before_the_list_was_redrawn_names_no_other_hunk`
`verified-by: bravebot_tui::undo_tests::a_number_with_no_list_to_read_it_beside_writes_nothing`
`verified-by: bravebot_tui::undo_tests::a_list_from_before_another_turn_is_not_applied_to_it`
`verified-by: bravebot_tui::undo_tests::a_list_does_not_outlive_the_undo_or_the_clearing_of_its_turn`
`verified-by: bravebot_tui::undo_tests::a_list_does_not_outlive_the_prompt_that_follows_it`
`verified-by: bravebot_tui::undo_tests::a_list_says_when_the_turn_changed_more_than_it_can_list`
`verified-by: bravebot_tui::undo_tests::a_list_longer_than_its_limit_says_how_many_hunks_it_left_out`
`verified-by: bravebot_tui::undo_tests::a_crlf_file_is_listed_without_a_mark_on_every_row`
`verified-by: bravebot_tui::undo_tests::a_distrust_left_by_a_failed_write_reaches_the_saved_record`
`verified-by: bravebot_tui::undo_tests::a_hunks_command_that_passes_no_gate_leaves_no_audit_file`
`verified-by: bravebot_tui::undo_tests::a_hunk_put_back_stops_the_language_servers_and_a_refused_one_does_not`
`verified-by: bravebot_tui::undo_tests::a_hunk_that_only_removes_lines_is_placed_by_the_line_before_it`
`verified-by: bravebot_tui::hunks_command::a_file_name_with_an_escape_in_it_is_drawn_with_the_escape_made_visible`
`verified-by: bravebot_tui::undo_tests::a_file_edited_since_the_list_is_not_written_over`
`verified-by: bravebot_tui::undo_tests::a_file_the_map_does_not_vouch_for_is_named_and_its_lines_are_not_drawn`
`verified-by: bravebot_tui::undo_tests::a_session_with_no_turn_has_no_hunks`
`verified-by: bravebot_tui::undo_tests::undo_and_hunks_ask_the_confirmer_before_restoring_a_protected_name`

<a id="SESSION-23"></a>
### SESSION-23: the record says where each turn began and ended, and what came of it

A record keeps, for every turn, its number, the prompt as it was shown, what came of it, and which
messages of the conversation belong to it. A turn that failed or was cancelled keeps its own task
list, spend, timing and audit lines through saving and reopening, with no final answer and no
planner message of its own needed to hold them. A recorded failure carries only the reason the
interface composed, never a message from the backend. For a turn that ended on the read of a file
the person named with `@`, the reason the interface composed holds that name, which the person
wrote ([NAME-13](naming-files.md#NAME-13)). A prompt handed back to the editor on
cancellation stays out of the transcript on resume while that turn's spend and timing stay with its
number; whether those words remain available to recall is SESSION-6, and the two are independent of
each other. None of this is sent to the planner. What the planner is told of a failure is the note
of [TURN-13](turns.md#TURN-13), which holds the category and the request count, for a transport
failure the cause, the gap, the settings and that a new message continues the turn, and for an
incomplete reply that went quiet past the gap the same cause, gap and settings.
A recorded unauthorized failure ends with the commands [BACKEND-37](backends.md#BACKEND-37) names,
since the reason is the line the interface showed. A recorded refused failure holds the backend
that sent the requests, the model the turn ran on, the request fields the retries left out and the
next step [BACKEND-37](backends.md#BACKEND-37) names, for the same reason. A recorded rate-limited
failure ends with the next step [BACKEND-37](backends.md#BACKEND-37) names, which is `maxRetries` and `fallbackModel` for a
request to a `provider` entry and `fallbackModel` alone for any other backend and for a wait past
the two minutes the client sits through. A recorded billing failure ends with the next step
[BACKEND-37](backends.md#BACKEND-37) names, which is to add credit or raise the spending limit on
the billing or credit page of the account at the provider and to run `bravebot auth status`. A recorded transport failure says which part of the
request it ended, the gap in force where the reply went quiet past it, the settings that change it
where the backend has a place for them, and that a new message continues from what was already
done, as [BACKEND-37](backends.md#BACKEND-37) names them. The model is the name
the person configured or chose, written with control characters made visible; the rest are words of
this program's, chosen from closed sets. Nothing the service sent is among them.
Accepted corrections remain within the cancelled turn through reload, export and later turns.

**Why.** Turn boundaries cannot be recovered from the conversation afterwards, because a
user-role message is as likely to be loaded context, a correction or a shell line as a prompt.
Guessing them charges one turn's spend to another and shows one turn's plan under the next, which
is worse than a resumed session that says nothing about either. The reason is composed rather than
copied because a record is read back into a later turn's context, which is the route SESSION-2
closes.

`verified-by: bravebot_tui::sessions::reopening_keeps_exact_prompts_and_turn_count`
`verified-by: bravebot_tui::sessions::reopening_keeps_task_ownership_and_recorded_measurements`
`verified-by: bravebot_tui::sessions::failure_after_work_keeps_its_prompt_and_safe_reason_without_changing_context`
`verified-by: bravebot_tui::sessions::hidden_cancellation_then_corrections_keeps_plan_ownership`
`verified-by: bravebot_session::sessions::a_refused_request_names_its_backend_and_the_fields_the_retries_left_out`
`verified-by: bravebot_session::sessions::a_refused_request_names_the_model_the_turn_ran_on`
`verified-by: bravebot_ui_bridge::history::a_rejected_turn_is_recorded_with_the_configured_model_and_none_of_the_services_words`
`verified-by: bravebot_session::refused_in_french::a_refused_request_is_said_in_the_chosen_catalog_and_names_the_same_commands`
`verified-by: bravebot_tui::sessions::accepted_corrections_survive_cancellation_storage_export_and_the_next_turn`
`verified-by: bravebot_tui::sessions::processor_cancellation_preserves_its_plan_and_measurements_on_resume`
`verified-by: bravebot_tui::sessions::reopening_does_not_restore_an_unsent_prompt`
`verified-by: bravebot_tui::sessions::a_request_after_resume_excludes_the_display_failure`
`verified-by: bravebot_ui_bridge::history::a_turn_after_a_resume_extends_the_history_the_record_held`
`verified-by: bravebot_ui_bridge::history::a_failed_turn_is_recorded_with_the_reason_the_interface_composed`
`verified-by: bravebot_ui_bridge::history::a_stopped_turn_is_recorded_as_cancelled_under_its_own_number`
`verified-by: bravebot_session::sessions::an_unauthorized_failure_names_the_commands_that_show_the_credential_and_the_endpoint`
`verified-by: bravebot_session::sessions::a_transport_failure_says_its_cause_the_gap_in_force_and_the_setting_that_changes_it`
`verified-by: bravebot_session::sessions::a_transport_failure_says_last_that_a_new_message_continues_the_turn`
`verified-by: bravebot_ui_bridge::failure_tests::a_transport_failure_is_stored_with_the_terminals_line_naming_its_cause`

<a id="SESSION-24"></a>
### SESSION-24: a resumed transcript puts the prompt back where it was sent

The turn records where the submitted prompt entered the conversation, and a resume replaces that
one message with the prompt as it was shown. Context read for the turn, corrections sent while it
ran, and what a delegate reported keep their own order within the turn. A context read that fails
before the prompt is appended keeps both the prompt and whatever context was recorded before it. A
delegate's prompt position belongs to its own conversation and never stands for the parent turn's.

**Why.** The prompt is not always the turn's first message, since context named on the line is read
into the conversation ahead of it. A resume that assumed it was first would show that context as
the words the person typed and lose the words they did type, and a transcript that misreports the
question is worse than one that omits it.

`verified-by: bravebot_tui::sessions::context_before_prompt_keeps_each_message_once`
`verified-by: bravebot_tui::sessions::context_loading_reports_the_submitted_prompt_position`
`verified-by: bravebot_tui::sessions::partial_context_failure_preserves_the_context`
`verified-by: bravebot_tui::sessions::context_loading_failure_preserves_partial_context_and_prompt`
`verified-by: bravebot_tui::sessions::reopening_keeps_answers_after_prompts_with_internal_prefixes`
`verified-by: bravebot_agent::shared::only_the_parent_reports_its_prompt_position`

<a id="SESSION-25"></a>
### SESSION-25: a record that never said where its turns began is not given boundaries now

Such a record keeps the turn count it states, and its user-role messages establish nothing: loaded
context, a correction and a shell line carry the same role as a prompt. A resume leaves those
messages belonging to no turn, keeps the measurements and task lists the record does hold, and
attaches no turn's metadata to a message it guessed was a prompt. An outcome the record does not
state stays unknown and a measurement it does not hold stays absent, rather than being shown as
success or as a measured zero. Saving preserves all of this: only turns taken after the resume gain
boundaries.

**Why.** Somebody's own sessions are the ones this is read back for, so a format that could not
read what is already on their disk would be paid for in exactly the thing it is for. A boundary
guessed from a role is wrong on precisely the long sessions worth resuming, the ones that loaded
context and were corrected, so leaving the older half of a session unattributed costs a heading
where guessing costs the numbers.

`verified-by: bravebot_tui::sessions::legacy_context_keeps_measurements_without_guessing_turn_ownership`
`verified-by: bravebot_tui::sessions::old_history_keeps_unknown_outcomes_and_missing_measurements`

<a id="SESSION-26"></a>
### SESSION-26: a worker that loses its conversation keeps the turns taken before it

The turns before the loss keep their prompts, outcomes and measurements, and the messages they
claimed are no longer claimed: those places belong to a conversation that is gone, and the one the
session holds now starts again from nothing. A rewind across the loss brings back the earlier
conversation and the places in it together.

**Why.** A turn number is what the person saw and what their spend is filed under, so losing the
conversation must not renumber the session. Letting the old places stand instead would hand the
first turn's boundaries to whatever the new conversation puts in the same positions, which reads as
a transcript of work nobody did.

`verified-by: bravebot_tui::sessions::a_lost_conversation_keeps_turn_identity_and_can_be_rewound`

<a id="SESSION-27"></a>
### SESSION-27: what each turn spent can be asked for while the session is running

A word asks what the session has cost and is answered with the total, and under it one figure per
turn with that turn's share of the total beside it. What was spent before the first turn is
reported too and is not given a turn's number, since no turn did it. A record that holds a total
and no breakdown says the breakdown is missing, which is not the answer a session that has spent
nothing gives. A turn is charged when it ends, so asked while one runs
([commands.md](commands.md#CMD-8)), the answer adds what that turn has spent so far under its number.
When the session's requests include cache misses, one more line follows the rows with the
unexplained-share sentence of [SESSION-41](sessions.md#SESSION-41), and a session with no misses
has no such line, whatever the session's total is: a request that completed with no tokens still
counted its miss. The counts are of the turns that have ended, as the rows' totals are. After the
turn rows, one row for each service and model the planner's requests were sent to follows
([SESSION-42](sessions.md#SESSION-42)), and it changes no figure above it. One row for each purpose
that holds tokens follows ([SESSION-43](sessions.md#SESSION-43)), and the rows of the purposes and
the row for the tokens no purpose accounts for add up to the session's total. A record written
before purposes were kept has no such rows and says nothing about them.

The figures are tokens. The one figure in money is what a reply itself stated it cost, which
[SESSION-43](sessions.md#SESSION-43) keeps beside the tokens and states in a sentence that says it
covers only the replies that stated one. No price is composed here: no model listing carries one,
and a prompt a service answered out of its own cache is billed at a fraction of a fresh one while
the breakdown keeps no cache split per turn, so a figure worked out from tokens would be composed
rather than measured. The stated cost is not a limit and no limit reads it
([TURN-8](turns.md#TURN-8)). That the figures are not a bill is under Known costs.

**Why.** The breakdown exists to answer "where did it go", and a figure only a file on disk holds
answers nobody. A total cannot tell twenty even turns from one that ran away, and the share is
what makes the second one visible without the reader dividing each row by the total themselves.

`verified-by: bravebot_tui::state::tests::what_each_turn_spent_is_reported_turn_by_turn`
`verified-by: bravebot_tui::state::tests::each_turn_is_reported_as_a_share_of_the_session`
`verified-by: bravebot_tui::state::tests::what_was_spent_before_the_first_turn_is_not_reported_as_a_turn`
`verified-by: bravebot_tui::state::tests::a_total_with_no_breakdown_does_not_read_as_a_session_that_spent_nothing`
`verified-by: bravebot_tui::state::tests::a_session_that_has_spent_nothing_says_so`
`verified-by: bravebot_tui::app::tests::commands_words::typing_the_cost_command_reports_rather_than_prompting`
`verified-by: bravebot_tui::app::tests::sessions_records::cost_asked_mid_turn_counts_what_the_running_turn_has_spent`
`verified-by: bravebot_tui::state::tests::cost_adds_the_cache_miss_sentence_only_when_the_session_has_misses`
`verified-by: bravebot_tui::state::tests::cost_lists_the_requests_by_service_and_model_beside_the_unchanged_turn_rows`
`verified-by: bravebot_ui_bridge::reports_tests::the_cost_answer_carries_the_cache_miss_sentence_or_null`
`verified-by: by-construction (the desktop window is not a crate this workspace compiles, so ui/scripts/reports.test.mjs asserts that the cost notice lists the cache-miss sentence the bridge sent, keeps it where the session has misses and no spend rows, and has no such line where the bridge sent none; make check-ui runs it)`

<a id="SESSION-28"></a>
### SESSION-28: a second front end reads and writes the same store, and adds only the question of which projects exist

The store holds one kind of record whoever wrote it, so a session written by one surface is listed,
resumed and continued by the other. Everything above decides what a record holds and how it is
found, whichever surface is asking: one directory per working directory, the naming, the ordering,
the modes, and degrading to nothing where there is no directory to write into.

The desktop opens a rewind point before each turn and keeps that turn's byte backups, under the
same depth and budget as the terminal, so a terminal resuming the record can undo a desktop turn
as it would one of its own. A desktop plan run keeps no backups, so before one begins every point
the session holds records a desktop coverage gap. Each turn ending retains current file
decisions, and a later undo applies the per-path trust rule, so an uncovered write cannot gain
trust from an older snapshot.

The desktop rewinds as the terminal does, with what it puts back and what it reports the same.
One difference follows from what the desktop can do that the terminal cannot: a command approval
can be revoked between turns, so a desktop rewind returns to the snapshot's approvals that are
still held rather than to all of them. A rewind never hands back an approval the person withdrew.
A second difference is the other way: the terminal asks about a path that is a protected name or
lands on one, and the desktop rewind asks nobody and so does not put such a path back
([SESSION-19](#SESSION-19)).

A surface showing one list across every project asks a question a terminal never asks, and that
question is the whole of what it adds. Which projects have sessions is read from the store rather
than reconstructed from a directory name, because the name a working directory reduces to is lossy
and un-mangling it would be a guess that is wrong for every path legitimately holding a separator. A
directory holding no readable record names no project, and each project's sessions are then listed
by the same reader the terminal uses, so the ordering, the byte counts and the handling of a corrupt
record cannot differ between the two. The list is then ordered once across the whole of it rather
than within each project, since which checkout a session happened in is not a reason to put a
month-old one above this morning's.

**Why.** A second surface inventing a store would be the same records in two formats, and the first
thing to diverge would be what a corrupt one does. A window is not a terminal in one respect only:
it opens on the machine rather than in a checkout, so it needs a list a terminal has no question to
ask about. Adding the discovery and borrowing the listing is what keeps that difference to the one
place it genuinely is.

`verified-by: bravebot_tui::undo_tests::terminal_bridge_terminal_handoff_and_both_forks_keep_current_file_decisions`
`verified-by: bravebot_ui_bridge::rewind::undoing_a_desktop_turn_puts_back_its_file_and_its_conversation`
`verified-by: bravebot_ui_bridge::rewind::undoing_two_desktop_turns_puts_a_file_back_to_before_the_first`
`verified-by: bravebot_ui_bridge::rewind::a_session_with_no_turns_has_nothing_to_undo`
`verified-by: bravebot_ui_bridge::manifest::a_plan_run_marks_every_rewind_point_the_session_holds_as_uncovered_by_the_desktop`
`verified-by: bravebot_ui_bridge::bridge::undoing_a_turn_does_not_hand_back_a_revoked_command`
`verified-by: bravebot_ui_bridge::interop::a_record_written_here_is_read_back_by_the_agents_own_reader`
`verified-by: bravebot_ui_bridge::interop::resuming_a_session_writes_back_to_it_rather_than_forking`
`verified-by: bravebot_ui_bridge::interop::every_project_is_listed_in_one_order_rather_than_project_by_project`
`verified-by: bravebot_ui_bridge::dispatch::listing_sessions_never_fails_however_little_is_on_disk`
`verified-by: bravebot_ui_bridge::no_state_directory::a_desktop_session_with_no_state_directory_runs_its_turn_and_writes_nothing`

<a id="SESSION-29"></a>
### SESSION-29: a record says which surface wrote it, and resuming in the other says so

Beside the build that produced a record, the record names which of the two front ends wrote it.
The surface is the one doing the writing rather than the one the record arrived with, so a
resumed session's word describes the turns being added to it and not the turns already there,
exactly as the build stamp does. Every caller states it, since a surface that could leave it out
would be recorded as the other one.

Resuming a session the other surface wrote says so, beside the caveats about a different build
and a different branch. A record with no surface written down says nothing, because it is one
from before this was kept and has nothing to compare. A word this build does not recognise is
said as it was written rather than passed over: a front end added later is still not this one.

**Why.** SESSION-28 has both surfaces reading and writing one store, and nothing in what a session
holds says which of them produced it. A transcript is read after the fact, usually because
something in it looks wrong, and a detail being read as the agent's behaviour may be the other
surface's rendering of the same record. Without the word, that has to be inferred from the
transcript's own symptoms, which is the inference the build stamp exists to remove and the same
inference in a second dimension. Folding it into the build string instead would tie two facts that
go stale independently: one build ships both surfaces, and every build ships the same two.

`verified-by: bravebot_session::sessions::a_record_says_which_front_end_wrote_it`
`verified-by: bravebot_session::sessions::a_session_written_in_the_other_front_end_says_so`
`verified-by: bravebot_ui_bridge::interop::opening_a_session_the_terminal_wrote_says_which_surface_drew_it`

<a id="SESSION-30"></a>
### SESSION-30: a stored session can be deleted, and nothing else goes with it

The desktop app can delete a session from disk with `session.delete`, which takes the `directory`
and `id` that `session.list` gave. It removes the record, the trail beside it, the index of what the session said
([SESSION-33](#SESSION-33)) and the lock beside it where no process holds it ([SESSION-38](#SESSION-38)),
and nothing else: not another session in the same project, not a
session in another project, and not anything a bot keeps in its memory. Deleting is keyed on those two strings alone. Nothing read out of a record
decides whether or what to delete.

The id has to be shaped like a session's name, letters, digits, `-` and `_` in one path segment,
or the request is refused as a bad request before any path is built from it. An id that names no
record is refused with `no_such_session`, never answered as a success. A session the bridge has
open is refused: with `turn_in_flight` while a turn is running in it, and with `bad_request`
otherwise, which asks the caller to close it first. The id of a session is not readable while its
turn runs, so while a turn runs in any session the bridge has open in the same project, a delete in
that project is refused with `turn_in_flight`, and the message names the project's running turn
rather than the session being deleted. The refusal covers the sessions this bridge has open and
nothing else: a session another process has open is not seen, and that process's next save writes
its record back. A link standing where the record or the trail should be is removed as a link and
never followed, so the file it points at is untouched.

The command line removes the same files with `bravebot sessions delete <id>` and `sessions purge`
([CLI-33](cli.md#CLI-33)).

The bridge deletes any session it is given, whether or not it is archived. The desktop app offers
the delete on archived conversations only, and its main process forwards `session.delete` only for
a `directory` it offered, as it does for `session.new` and `session.open`. It also offers
`session.purge`, the bridge's `sessions purge`, from a project's heading, under the same rule; the
purge names the ids it deletes, and a conversation the window has open is closed first.

A fork is a complete copy made when it was forked and shares no file with the session it came from,
so deleting either leaves the other openable with its own history and trail. The trail goes before
the record, so a failure part way leaves a session that still opens.

**Why.** A person who archives a conversation has not thereby asked for it to be gone, and until
now nothing could remove a record: every prompt and answer ever held in a session stayed in
`~/.bravebot` for as long as the directory did, with no way to take out one that should not have
been written. Deleting is irreversible, so it is scoped to exactly what was named. A bridge that
deleted an open session would have the next save write the record back.

`verified-by: bravebot_session::sessions::deleting_a_session_removes_its_record_and_trail_and_only_those`
`verified-by: bravebot_session::sessions::deleting_in_one_project_leaves_another_projects_session_alone`
`verified-by: bravebot_session::sessions::deleting_a_session_takes_what_the_search_index_kept_of_it`
`verified-by: bravebot_session::sessions::a_manifest_run_can_be_deleted`
`verified-by: bravebot_session::sessions::deleting_refuses_a_name_that_could_leave_the_directory_and_one_that_names_nothing`
`verified-by: bravebot_session::sessions::deleting_does_not_follow_a_link_out_of_the_state_directory`
`verified-by: bravebot_session::sessions::deleting_a_session_leaves_its_fork_openable_with_its_trail`
`verified-by: bravebot_ui_bridge::deleting::a_deleted_session_is_gone_with_its_trail_and_its_neighbour_is_not`
`verified-by: bravebot_ui_bridge::deleting::a_name_that_could_leave_the_store_is_a_bad_request`
`verified-by: bravebot_ui_bridge::deleting::a_session_a_window_has_open_is_not_deleted_from_under_it`
`verified-by: bravebot_ui_bridge::deleting::a_session_with_a_turn_running_is_refused_as_such`
`verified-by: bravebot_ui_bridge::deleting::a_turn_in_another_session_is_named_as_such_and_deletes_nothing`

<a id="SESSION-31"></a>
### SESSION-31: `/branch` forks the running session and moves onto the copy

`/branch [name]` writes the copy `--fork` writes ([SESSION-18](#SESSION-18)): its own id, and the
transcript, spend history and audit trail of the session. The start time is reset and the title is
marked, or is the name where one is given. It moves the running session onto the copy, so the next
turn is written to the copy, and it says in the transcript where the original is: its id, the
directory it is in, and `bravebot --resume` as [SESSION-8](#SESSION-8) prints it. The original's
record and audit trail are left byte for byte as the last turn wrote them, except that a voice call
running is stopped first and its remaining lines and stop line are written to the original
([SESSION-44](#SESSION-44)), so the copy begins with no call. The copy is written
again from what the session holds, so it is not older than the session it was made from.

A loop, a goal and the live watches are not written down ([LOOP-11](loop.md#LOOP-11),
[GOAL-12](goal.md#GOAL-12)), so none carries over: each ends and says so. Nor do the rewind
points, which a fork inherits none of, so `/undo` in the copy has nothing to go back to. Nothing is rewound on disk. The command is
refused, with a line saying why and nothing copied, where there is no record to copy because no turn
has ended, where records are not written (an incognito session), for a manifest run, which
[SESSION-18](#SESSION-18) refuses to fork, and while the session keeps a checkout. A fork carries
none ([CHECKOUT-16](checkouts.md#CHECKOUT-16)), so a session carrying on in the copy would go on
working in a checkout its record does not list; the refusal names each by its id and says to remove
it with `/checkouts remove`. Typed during a turn it waits for the turn to end
([CMD-8](commands.md#CMD-8)), since the copy is made from the record the turn is still to write.

The copy holds what `--resume` of it would. The trust map, the programs vouched for and the rules
are in the record, so they stay. What no record keeps goes with the original: the language servers
shut down and are asked about again ([LSP-8](tools/lsp.md#LSP-8)), the run prompts already drawn
are forgotten, a file agreed to be shown or to hold a secret is asked about again
([CRED-13](credential-protection.md#CRED-13), [CRED-15](credential-protection.md#CRED-15)), and the
session's own directory is replaced ([TRUST-15](trust-map.md#TRUST-15)).

**Why.** Trying a second approach from the middle of a session otherwise means leaving it, finding
its id and starting `--fork`, and losing the screen the person was looking at. Keeping the original
unchanged is what lets the person return to it, and saying its id is what makes that possible
without having written it down. A goal or loop that continued into the copy would send its next turn
into a conversation it was not started in.

`verified-by: bravebot_session::sessions::branching_moves_onto_a_marked_copy_and_leaves_the_original_untouched`
`verified-by: bravebot_session::sessions::a_named_branch_takes_the_name_as_its_title`
`verified-by: bravebot_session::sessions::branching_before_anything_is_written_refuses_and_stays_put`
`verified-by: bravebot_session::sessions::branching_where_records_cannot_be_written_refuses_and_writes_no_copy`
`verified-by: bravebot_session::sessions::branching_a_manifest_run_is_refused`
`verified-by: bravebot_tui::app::tests::sessions_records::branching_with_a_call_running_and_no_turn_is_refused_and_leaves_the_call_running`
`verified-by: bravebot_tui::app::tests::sessions_rewinding::branching_a_session_moves_onto_the_copy_and_leaves_the_original`
`verified-by: bravebot_tui::app::tests::sessions_rewinding::branching_a_session_with_no_turn_says_so_and_stays_put`
`verified-by: bravebot_tui::app::tests::commands_behind_a_waiting_line::the_branch_command_waits_for_the_turn_in_flight`
`verified-by: bravebot_tui::app::tests::sessions_rewinding::branching_a_session_with_a_goal_takes_the_goal_off`
`verified-by: bravebot_tui::app::tests::sessions_rewinding::branching_a_session_with_a_watch_ends_it_and_says_so`
`verified-by: bravebot_tui::app::tests::sessions_rewinding::a_branch_keeps_what_the_record_holds_and_forgets_the_rest`
`verified-by: bravebot_tui::app::tests::sessions_rewinding::branching_is_refused_while_the_session_keeps_a_checkout`
`verified-by: bravebot_tui::app::tests::commands_words::the_branch_command_carries_its_name`
`verified-by: bravebot_tui::app::tests::commands_words::a_prompt_containing_the_branch_command_is_still_a_prompt`

<a id="SESSION-32"></a>
### SESSION-32: another program's session is copied as words to read, and never as a request

`bravebot sessions import <claude-code|opencode> [--project <dir>]` lists the sessions that program
kept for the workspace (the current directory, or `--project`), newest first, and copies none. Naming
sessions by the start of their ids, or `--all`, copies them. A listing shows the first eight
characters of a Claude Code id and the whole of an opencode one, whose ids open with a time that
sessions share. Nothing is copied unless a person ran the command, and a session never runs it.

A session is the workspace's when the directory the program recorded inside it is that workspace,
resolved as paths are everywhere else. The name of the directory it sits in is not consulted, since
it is lossy ([Known costs](#known-costs)). A recorded directory that spells a network path
(`\\host\share\x`, `//host/share/x`, `\\?\UNC\host\share`, `\\.\pipe\x`) is not resolved, since
Windows connects to the host a network path names when it is resolved: it is the workspace's only
where its text is the workspace's own, and is judged from the text on every host. A session that
records no directory is skipped, as is one in which nobody said anything in words.

What is taken is what a person typed and what the model answered in prose. Tool calls and their
results, the model's reasoning, pictures, summaries and the other program's own notes to itself are
not, nor is a prompt it composed rather than a person typing it, nor is a side conversation.
Control characters and the characters that reorder text are stripped from what is taken.

opencode keeps its sessions as rows of a SQLite database ([IMPORT-11](import.md#IMPORT-11)), in
either or both of two layouts: `session`, `message` and `part`, and the `session_v2`,
`session_message` and `session_part` of opencode 2. A session in both is taken from the second. A
session with a parent is a sub-agent's and is skipped. Of the second layout what is taken is a `user`
message's text and the `text` blocks of an `assistant` message, from the message or, where it holds
none, from `session_part`; its other message types (what the program composes, compaction summaries,
shell escapes) are not taken. Of the first layout the `text` parts are taken, less those marked
`synthetic` (an attached file's contents among them) or `ignored`, and less an assistant message
marked `summary`. A database that holds neither layout, or that SQLite cannot read, is an error that
names the file, and nothing is copied.

The copy is one record under the workspace, named `claude-code-` or `opencode-` and the other
program's session id, and naming that program as the front end that wrote it.
It holds the words in the archive, which a resume draws and no request is built from
([SESSION-25](#SESSION-25)), tagged as imported; the messages a request is built from are empty. It
is written `untrusted` and `private`, as the least that may be claimed of words from a context this
program never saw. It holds no trust map, so a resume asks about the directory as a new session
does ([TRUST-6](trust-map.md#TRUST-6)), and no vouched program, extra directory, rewind point or
checkout. Nothing in it grants anything, and nothing it contains changes a permission or a route.
It is written as every record is ([SESSION-16](#SESSION-16)).

Where the record already exists the copy is a no-op that says so, whatever has changed in the other
program's files since, and the file is not rewritten. The other program's files are read when the
command runs and not again.

Imported words are never moved into a request. A desktop fork cut inside the archive would put the
archived words back into the child's messages, so the desktop app refuses to fork a session whose
archive holds imported words, and says why. `/branch` copies the record whole and keeps them as the
archive they are, as a fork an editor asks for does ([acp.md](acp.md)).

**Why.** A person arriving from another tool has history there they want to refer to. Reading it
back into a later turn is the route [SESSION-2](#SESSION-2) closes, so it is shown and never sent;
what they would otherwise do is paste it, a prompt at a time. The deterministic name makes the
second copy a no-op without a field in the record that every earlier build would have to carry.

`verified-by: bravebot_session::import::only_what_was_said_in_words_is_taken`
`verified-by: bravebot_session::import::the_programs_own_bookkeeping_is_not_a_prompt`
`verified-by: bravebot_session::import::a_session_without_a_workspace_or_from_another_one_is_skipped`
`verified-by: bravebot_session::import::a_session_recorded_in_a_network_path_is_skipped_without_resolving_it`
`verified-by: bravebot_filetype::network_path::a_name_starting_with_two_separators_is_a_network_path`
`verified-by: bravebot_session::import::a_session_nobody_spoke_in_is_skipped`
`verified-by: bravebot_session::import::nothing_that_draws_or_reorders_survives`
`verified-by: bravebot_session::import::a_line_that_is_not_text_does_not_end_the_reading`
`verified-by: bravebot_session::import::times_are_read_as_utc`
`verified-by: bravebot_session::import::a_typed_name_picks_one_session_or_says_why_not`
`verified-by: bravebot_session::import::claude_names_a_workspace_by_dashing_everything_that_is_not_alphanumeric`
`verified-by: bravebot_session::import::a_copy_holds_the_words_beside_the_conversation_and_grants_nothing`
`verified-by: bravebot_session::import::a_second_copy_changes_nothing`
`verified-by: bravebot_session::import::a_session_whose_name_cannot_be_a_record_name_is_skipped`
`verified-by: bravebot_session::import::opencode::the_newer_layout_gives_only_what_was_said_in_words`
`verified-by: bravebot_session::import::opencode::the_older_layout_leaves_out_what_the_program_wrote`
`verified-by: bravebot_session::import::opencode::only_this_workspaces_own_sessions_are_found_and_once_each`
`verified-by: bravebot_session::import::opencode::an_older_copy_does_not_stand_in_for_a_newer_one_that_is_left_out`
`verified-by: bravebot_session::import::opencode::a_copy_shows_the_words_sends_none_and_grants_nothing`
`verified-by: bravebot_session::import::opencode::a_database_that_cannot_be_read_is_not_an_empty_one`
`verified-by: bravebot_session::import::opencode::nothing_that_draws_or_reorders_is_taken_from_either_layout`
`verified-by: bravebot_cli::session_import::a_refused_database_and_what_sqlite_said_of_it_are_drawn_as_pictures`
`verified-by: bravebot_cli::session_import::the_words_after_the_tool_say_what_to_copy`
`verified-by: bravebot_cli::session_import::a_muddled_request_is_refused_rather_than_guessed_at`
`verified-by: bravebot_cli::running::a_claude_code_session_is_copied_once_and_only_when_asked`
`verified-by: bravebot_cli::running::a_resumed_opencode_copy_sends_none_of_its_words_and_carries_no_trust`
`verified-by: bravebot_ui_bridge::fork::a_fork_never_moves_copied_words_into_the_request`

<a id="SESSION-33"></a>
### SESSION-33: past sessions are searched by what was said in them

The Sessions screen narrows its list by what a session's record says as well as by its title, branch
and links ([SESSION-3](#SESSION-3)). The words searched are the ones a resumed transcript draws: the
prompts a person typed, the planner's replies, and the line announcing each call the planner made,
which names the path, command, address or pattern it was about. A note a person typed on the
session ([SESSION-36](#SESSION-36)) is searched too, and is shown on a row the same way, and so are
the words of a voice call, the person's and the voice model's ([SESSION-44](#SESSION-44)); a call's
start and stop have no words. A tool
result, a file a prompt attached, a note the agent composed and a reference the quarantine holds are
not drawn, so they are not searched ([SESSION-2](#SESSION-2)). A line announcing a call is the one
the transcript draws, so a command the transcript hides is not searchable either. The trail holds no
words and is not read.

A record is searched only when it was written by this program's terminal or desktop front end, or
by a build that did not yet record one. An imported session ([SESSION-32](#SESSION-32)) holds
another program's words, also after it was resumed here, and a record naming a front end this
build does not know could hold anything, so neither is searched, and neither is shown.

A match ignores case and runs of white space. The row of a session found by what was said shows,
under its title and age, the first line that holds the text, cut around the match to the width of a
row. Control characters and the characters that reorder or hide text are removed from that line, as
they are from every line before it is compared. Enter resumes the session as it does for any row.
The records are read the first time a character is typed, not when the screen opens.

What a record says is kept in an index entry beside it, `<id>.search`, built from the lines above the
first time the session is searched, so a session saved before the entry existed is found too. An
entry holds only those lines, so it holds nothing a search does not cover. It is current when the
record's size and modification time are the ones it was built from, and a current entry answers the
search without the record being opened or parsed. Any other entry is rebuilt from the record, and so
is one written by a build whose rules for the lines differed. An entry whose record is gone is
removed. Nothing is kept where nothing may be written, as in an incognito session, and then the
record is read as it was. A search with a `since:` word, or whose phrase a session's title already
holds, does not look at the words of a session that settles it without them.

`since:<n>h`, `since:<n>d` and `since:<n>w` are fixed words the driver parses, not text the model or
a record can supply. They keep the sessions last written within that many hours, days or weeks, and
the rest of what was typed is the text to find. Until the word is complete it is typed text.

`bravebot sessions search [workspace:<dir>] [since:<n>h|d|w] <text>` runs the same search for a
script. It prints one line per session, newest first: the full id, two spaces, and the title with
control characters removed, and nothing else. `workspace:` names the directory whose sessions are
searched and defaults to the current one; the Sessions screen lists every workspace and has no such word. A
session matches when its title or its words hold the text; with only a `since:` word, every session
inside it matches. No match prints nothing on stdout and exits 1; arguments it cannot read exit 2.

**Why.** A session is remembered by something said in the middle of it far more often than by the
first thing asked, which is all its title holds. Searching only what the transcript already shows
means the search can never surface a byte the person was not shown, which is the property that
keeps a record from becoming a way to read quarantined content. The filters are fixed words for the
same reason: the driver may carry text it did not write but does not decide from it.

`verified-by: bravebot_session::search::a_typed_prompt_and_the_planners_reply_are_found`
`verified-by: bravebot_session::search::a_match_ignores_case_and_runs_of_white_space`
`verified-by: bravebot_session::search::the_path_a_call_named_is_found`
`verified-by: bravebot_session::search::a_tool_result_is_not_searched`
`verified-by: bravebot_session::search::a_file_attached_to_a_prompt_is_not_searched`
`verified-by: bravebot_session::search::an_imported_session_is_not_searched`
`verified-by: bravebot_session::search::a_line_is_cleaned_of_what_a_terminal_would_act_on`
`verified-by: bravebot_session::search::a_shown_match_is_cut_around_the_words_and_no_wider_than_a_row`
`verified-by: bravebot_session::search::a_since_word_is_a_window_and_leaves_the_rest_as_the_phrase`
`verified-by: bravebot_session::search::a_malformed_since_word_is_refused_rather_than_ignored`
`verified-by: bravebot_session::search::a_note_a_person_typed_is_found_and_a_record_without_notes_is_unchanged`
`verified-by: bravebot_session::search::a_session_found_by_a_note_and_by_a_prompt_shows_the_prompt_line`
`verified-by: bravebot_session::search::a_note_is_cleaned_like_any_other_line_before_it_is_compared_or_shown`
`verified-by: bravebot_session::search::a_note_in_an_imported_session_is_not_searched`
`verified-by: bravebot_session::search::an_entry_built_before_notes_were_searched_is_rebuilt_to_include_them`
`verified-by: bravebot_session::search::what_was_said_on_a_voice_call_is_searched`
`verified-by: bravebot_session::search::an_entry_built_before_voice_was_searched_is_rebuilt_to_include_it`
`verified-by: bravebot_session::search::a_plain_query_keeps_a_since_word_as_text`
`verified-by: bravebot_session::search::the_corpus_reads_a_projects_records_and_nothing_else_in_its_directory`
`verified-by: bravebot_session::search::a_session_saved_before_the_index_is_found_and_indexed`
`verified-by: bravebot_session::search::a_current_entry_answers_without_the_record_being_read`
`verified-by: bravebot_session::search::a_record_written_since_is_read_again`
`verified-by: bravebot_session::search::an_entry_built_by_another_rule_is_not_trusted`
`verified-by: bravebot_session::search::a_session_nobody_asked_for_is_neither_read_nor_indexed`
`verified-by: bravebot_session::search::the_index_holds_only_what_a_search_covers_and_goes_with_its_record`
`verified-by: bravebot_tui::sessions_screen::typing_words_said_in_a_session_finds_it_and_shows_the_line_that_did`
`verified-by: bravebot_tui::sessions_screen::a_session_whose_words_do_not_hold_the_phrase_is_left_out_until_it_is_cleared`
`verified-by: bravebot_tui::sessions_screen::a_since_word_keeps_the_sessions_written_within_it_and_is_text_until_finished`
`verified-by: bravebot_tui::sessions_screen::what_the_sessions_say_is_read_on_the_worker_after_the_first_character_and_the_keys_do_not_wait`
`verified-by: bravebot_tui::render::sessions_screen::a_found_session_shows_the_line_that_matched_under_its_row`
`verified-by: bravebot_cli::session_search::the_words_say_where_to_look_how_far_back_and_for_what`
`verified-by: bravebot_cli::session_search::a_muddled_request_is_refused_rather_than_guessed_at`
`verified-by: bravebot_cli::session_search::a_title_or_a_line_said_matches_and_a_session_with_neither_does_not`
`verified-by: bravebot_cli::session_search::a_row_is_the_id_and_a_title_with_nothing_a_terminal_would_act_on`
`verified-by: bravebot_cli::running::sessions_search_prints_the_ids_and_titles_of_the_sessions_that_said_it`

<a id="SESSION-34"></a>
### SESSION-34: `/handoff` starts a new session from a brief the person has read

`/handoff <next goal>` has one request made from the planner's own context, with the goal on the end
and no tools, as `/recap` is ([CMD-16](commands.md#CMD-16)). The conversation is not changed by it.
The brief that comes back is cut to 4000 characters and put in the input box with a sentence the
driver adds saying that the file decisions and permissions of this session did not come with it,
and the goal. A line already in the box is kept as the draft Up brings back. The person reads and
edits it. Enter then starts a new session, as `/clear` does, whose first prompt is what the box held
then; Escape, or emptying the box, drops it, and a prompt typed afterwards is an ordinary prompt.
The prompt is sent as a line the person typed, because they read and approved it.

Where the session has a goal ([GOAL-7](goal.md#GOAL-7)) that the judge has given a reason for, the
driver adds a snapshot of it between that sentence and the goal: a sentence saying the goal was
copied and is not set in the new session, the condition exactly as typed and the latest reason
exactly as kept. Both are copied before the request is made, and the goal's state (paused, stalled,
rounds, idle count) is not changed. The snapshot is added whenever a reason exists, including an
empty one, and is omitted with no goal and before the judge's first reason. A paused or stalled
goal keeps both values and is snapshotted. A goal that spent its rounds is no longer set, so there
is nothing to snapshot. The snapshot is prompt text the person reads and edits. It arms no goal in
the new session, and the driver does not read the brief or the reason to decide whether to add it.

The new record holds the id of the session it came from, which the Sessions screen shows in the
details; the source's record is not touched and is still resumable. Only the brief, and the goal
snapshot above where there is one, cross. File
decisions, standing permissions, the trust map, the directories opened and the quarantine are not
carried, so the new session asks again as after `/clear`. The command is refused, with a line
saying why and nothing requested, with no goal, and before a turn has ended, because there is no
record to link back to. A brief is not offered where the exchange has met something untrusted
([SESSION-20](#SESSION-20)): the planner could not have held it.

The desktop window's Chat › Hand Off to New Chat… ([CMD-34](commands.md#CMD-34)) asks for the goal
and makes the same request through the bridge's `session.handoff`, with the same refusals. The brief
is put in the message box in the same way, the draft that was there is kept to bring back, and the
window says that sending starts a new chat. Send then opens a new chat with `session.new` given the
open chat's handle as `handedOffFrom`, and sends what the box holds as a message the person typed.
Escape, or emptying the box, drops the handoff. The bridge takes the id of the source record from
the chat it holds open under that handle, never from text the window sends, and refuses a handle it
does not hold, a chat with no record, and a chat with a turn or a compaction running, before it
creates anything. The new chat is given nothing
else from the source.

**Why.** A long session is worth leaving for the next piece of work without carrying all of it
([COMPACT](compaction.md)). Writing the brief from the planner's own context adds nothing the
planner had not been shown, and the person's reading of it is what makes it a prompt. The permissions
stay behind because they were given for work that the brief describes only in words.

`verified-by: bravebot_agent::aside::a_handoff_asks_for_a_brief_for_the_goal_over_the_exchange`
`verified-by: bravebot_agent::aside::the_handed_off_prompt_holds_the_brief_the_notice_and_the_goal_in_that_order`
`verified-by: bravebot_agent::aside::the_condition_and_latest_reason_cross_exactly_and_before_the_next_goal`
`verified-by: bravebot_agent::aside::no_snapshot_is_made_without_a_goal_or_without_a_reason_and_the_prompt_is_unchanged`
`verified-by: bravebot_agent::aside::an_empty_reason_is_carried_as_the_reason`
`verified-by: bravebot_agent::aside::a_paused_or_stalled_goal_is_snapshotted_and_left_as_it_was`
`verified-by: bravebot_tui::app::tests::sessions_rewinding::a_brief_offered_with_a_goal_snapshot_carries_its_condition_and_reason`
`verified-by: bravebot_ui_bridge::handoff::the_window_gets_the_snapshot_only_with_a_brief_that_is_offered`
`verified-by: bravebot_tui::app::tests::sessions_rewinding::the_handoff_command_carries_its_goal_and_is_not_sent_as_a_prompt`
`verified-by: bravebot_tui::app::tests::sessions_rewinding::enter_on_a_proposed_brief_starts_a_session_from_the_edited_text`
`verified-by: bravebot_tui::app::tests::sessions_rewinding::a_prompt_typed_after_the_brief_was_wiped_out_is_sent_as_a_prompt`
`verified-by: bravebot_tui::app::tests::remainder::a_brief_over_a_typed_line_keeps_the_line_and_the_new_session_sends_the_brief`
`verified-by: bravebot_tui::app::tests::sessions_rewinding::a_handoff_with_no_goal_or_no_ended_turn_is_refused_with_a_line_saying_why`
`verified-by: bravebot_tui::app::tests::sessions_rewinding::a_brief_from_an_exchange_that_met_something_untrusted_is_not_offered`
`verified-by: bravebot_tui::app::tests::sessions_rewinding::a_brief_the_planner_could_have_held_is_offered_and_a_failed_request_offers_nothing`
`verified-by: bravebot_tui::app::tests::sessions_rewinding::a_handoff_links_the_new_record_to_the_session_it_came_from_and_a_clear_does_not`
`verified-by: bravebot_session::sessions::the_list_carries_the_session_a_handoff_came_from_and_only_where_it_is_an_id`
`verified-by: bravebot_session::sessions::a_handed_off_session_keeps_its_source_across_a_resume`
`verified-by: bravebot_tui::render::sessions_screen::the_details_give_the_id_size_agent_links_and_where_it_was_handed_off_from`
`verified-by: bravebot_ui_bridge::handing_off::a_handoff_with_no_goal_or_before_a_turn_ended_is_refused_and_asks_nothing`
`verified-by: bravebot_ui_bridge::handing_off::a_ready_brief_holds_the_brief_and_ends_with_the_goal`
`verified-by: bravebot_ui_bridge::handing_off::a_brief_from_an_exchange_that_met_something_untrusted_is_withheld`
`verified-by: bravebot_ui_bridge::handing_off::a_chat_started_from_a_handoff_records_where_it_was_handed_off_from`
`verified-by: bravebot_ui_bridge::handing_off::a_handoff_from_a_chat_the_bridge_does_not_hold_is_refused_and_starts_nothing`
`verified-by: bravebot_ui_bridge::handing_off::a_handoff_from_a_chat_with_a_turn_running_is_refused_and_the_bridge_goes_on_answering`
`verified-by: bravebot_agent::aside::a_handoff_is_refused_without_a_goal_an_ended_turn_or_a_record`
`verified-by: bravebot_ui_bridge::handoff::a_brief_is_offered_only_where_the_exchange_kept_it`
`verified-by: bravebot_agent::turn::a_handoff_brief_past_four_thousand_characters_is_cut_to_four_thousand`
`verified-by: bravebot_tui::app::tests::sessions_rewinding::the_brief_is_sent_as_a_line_the_person_typed_and_is_recalled_as_one`
`verified-by: bravebot_tui::app::tests::sessions_rewinding::the_record_a_handoff_came_from_is_untouched_by_the_new_one_and_still_resumes`
`verified-by: bravebot_tui::app::tests::sessions_rewinding::a_handoff_through_held_clear_carries_only_the_brief`
`verified-by: bravebot_tui::app::tests::sessions_rewinding::a_handoff_through_held_clear_leaves_the_source_record_as_it_was`
`verified-by: bravebot_tui::app::tests::sessions_rewinding::a_handoff_through_held_clear_carries_no_standing_rule`
`verified-by: bravebot_ui_bridge::permission_mode::a_chat_opened_from_a_handoff_holds_none_of_the_source_chats_vouched_commands_or_trust`
`verified-by: bravebot_ui_bridge::bridge::a_chat_opened_from_a_handoff_starts_with_an_empty_quarantine`
`verified-by: bravebot_ui_bridge::handing_off::a_chat_started_from_a_handoff_carries_only_the_brief_and_leaves_the_source_record_alone`
`verified-by: by-construction (the desktop renderer is not a crate this workspace compiles, so ui/scripts/handoff.test.mjs asserts that a handoff is armed with the brief, keeps the draft it replaced, is dropped by Escape or an emptied box and is taken on send, and reads the Composer, Transcript, App and use-handoff sources to assert that Escape in the box reaches the rule that drops the brief and puts the draft back; make check-ui runs it)`

## Known costs

- **A session keeps the latest 1000 attributed requests.** An entry is about a hundred bytes, so a
  full list adds about a hundred kilobytes to the record, and a session that made more requests
  than that loses the service and model of the oldest, while its totals still hold their tokens
  ([SESSION-42](#SESSION-42)). The entries cover the planner's rounds only, so the rows of
  `/cost` can come to less than the total.

- **A local absolute `gitdir:` is followed wherever it leads.** A `.git` file whose `gitdir:` value
  is a network path is refused from its text ([SESSION-3](#SESSION-3)), so no call reaches the host
  it names. Any other absolute path, on this machine's drives, is followed when the session opens,
  before the startup question is answered, because `git worktree add` writes one and the text
  cannot tell a worktree's directory from another. A checkout can therefore choose which local
  directory's `HEAD` supplies the branch shown, and which `config` supplies the remote a link in a
  reply opens ([VIEW-32](terminal-transcript.md#VIEW-32)). A drive-relative (`C:x`) or rooted
  (`\x`) value is followed as well. The same is recorded for the project id in
  [RECALL-1](recall.md#RECALL-1).

- **The desktop rewind does not put back a protected name, and the terminal's question does not
  show the bytes.** A path a rewind or `/hunks` would put back that is a protected name, or lands on
  one, is put to the person in the terminal ([SESSION-19](#SESSION-19)). The desktop rewind passes
  no one to ask and refuses it, since its questions are put and answered only while a turn runs and
  its rewind is refused then, so undoing a write into `.bravebot` or another protected landing
  needs the terminal. The question the terminal puts is the write question: it reads
  `Overwrite <path> +0 -0` and is not marked as a restore, so a person approves a write to a
  protected path without seeing the bytes that go back. A path refused for being protected is
  recorded as the "unavailable backups" gap, the same as any path a rewind could not put back.

- **A record holding a plan-mode notice is not read by an earlier build.** The driver tags the
  notice that says plan mode is on or has ended with `{"kind":"mode_notice","plan":true}`, or
  `"plan":false` when it says plan mode ended ([MODE-8](permission-modes.md#MODE-8)).
  A build that has not heard of the tag refuses the record, so a session that went into or out of
  plan mode with this build cannot be resumed by an earlier one.
- **A fork of a record written before plan-mode notices were tagged is not told that plan mode
  ended when it is cut between an untagged plan-on notice and a later tagged one.** Once a tagged
  notice follows the untagged one, the record's flag holds the answer of the tagged notice and the
  untagged notice's answer is no longer stored. The child keeps the untagged plan-on notice and no
  tagged notice, and has nothing that retracts it ([MODE-8](permission-modes.md#MODE-8)).
- **Listing the turns addressed to a definition reads every record.** `session.addressed` with no
  directory, and a terminal session opened under a definition, read each record whole
  ([SESSION-39](#SESSION-39)), so a directory with many long sessions is slow to list.
- **A fork made in the second a turn was asked lists that turn as its own.** Times are kept in
  seconds, so a line said in the second the fork's record started is not told apart from one the
  fork said ([SESSION-39](#SESSION-39)).
- **A record is held until its session ends.** A terminal that is suspended or left open holds its
  record, so resuming it from another terminal is refused until the first ends, with `--fork` as the
  way to carry on from a copy ([SESSION-38](#SESSION-38)).
- **Where no lock can be had, a refused save is not reported.** On a filesystem that keeps no locks
  two processes can open one record, and the one whose save finds it changed goes on without
  saving, as it does for a record it cannot write ([SESSION-5](#SESSION-5)). The record keeps what
  the other process wrote. A resume is told when its record changed while it was opened.
- **The first character typed reads every record.** Each record in the directory is parsed in full
  and its lines are held in memory for as long as the screen is open, so the first keystroke pauses
  for a long list of long sessions. Indexing would avoid it, at the cost of a second file that has
  to agree with the record.
- **Search is a substring match over the lines the transcript draws.** A word in a tool's result, a
  file's body or the second line of a multi-line command is not found, and neither is anything in
  an imported session. A phrase is not matched across two lines.
- **Two working directories can share a session store.** The directory name is derived by mapping
  every character outside a small set to `-`, which is lossy, so `/a/b`, `/a-b` and `/a b` all
  reduce to the same name. A name longer than 200 bytes is cut and ends in a digest of the path's
  own bytes, so two long directories do not share a store ([TRUST-23](trust-map.md#TRUST-23)). The
  Sessions screen does not re-check afterwards: it reads every record in
  that directory without comparing the path recorded inside it. Since a resume restores standing
  permissions, permissions granted in one of those directories would be offered in another.

  The record does hold the true path, and `bravebot sessions list`
  ([CLI-32](cli.md#CLI-32)) filters on it, so that listing shows only the sessions of the directory
  it was run in. The Sessions screen still does not. `two_directories_do_not_share_a_key`
  does not cover this: it compares `/a/one` with `/a/two`, which differ before the mapping is
  applied.

- **A working directory whose key is longer than 200 bytes loses its listed sessions.** Its
  session directory is now named with a digest, so the sessions written under the earlier name are
  not listed or resumed from that directory, and nothing migrates them
  ([TRUST-23](trust-map.md#TRUST-23) records the same cost for the other per-directory records).

- **A resume trusts whatever checkout stands at the recorded path.** A record holds the directory
  it was written in as a path and nothing that identifies the checkout there, and a resume restores
  the trust map and the vouched commands under whatever stands at that path now. A person who
  removes a checkout, puts a different one at the same path and resumes an old session there is not
  asked the startup trust question, and a command vouched for in that session runs without asking,
  its output labelled trusted ([RUN-7](tools/run.md#RUN-7)). The same goes for the yes that lets a
  confined line run without asking ([RUN-5](tools/run.md#RUN-5)): it is kept as the root's path, so
  it comes back for the checkout at that path now, and such a line there runs unasked with the
  network closed for it. A fresh session at that path asks both
  ([TRUST-6](trust-map.md#TRUST-6), [RUN-9](tools/run.md#RUN-9)). A resume continues the session as
  it was left, and the permissions it holds were given for the path, so this is accepted. A bot's row
  records the folders its turns ran in, as paths ([BOT-9](bots.md#BOT-9)). A directory put at a
  recorded path is a folder the bot may run in without a `/cd`, and a continued conversation there
  takes its map from its record, as any resume does.

  A resume or fork also restores the session's stored quarantine setting (`quarantine_off`,
  [QUARANTINE-3](quarantine-off.md#QUARANTINE-3)) for whatever checkout stands at that path. A
  session that was started with quarantine off stays off when it is resumed there, whichever
  checkout is there now. The Known costs of [quarantine-off.md](quarantine-off.md#known-costs) say
  the same.

  A resume reopens a directory added with `/add-dir` only where its name leads to the directory
  the record holds by device and inode. A name moved aside and replaced by a link to another
  directory is reported, gets no row, no writable root and no keep-out, and keeps no trust rule
  ([TRUST-9](trust-map.md#TRUST-9), [SANDBOX-18](sandboxing.md#SANDBOX-18)). The interval between
  that check and the sandbox opening the row remains, as it does for any row. A rule recorded for
  an added directory is withdrawn by a check separate from the reopen, so a name relinked between
  the two can keep a rule for a directory that was then refused. Nothing opens that path without
  `/add-dir`, which asks. A record that holds no identity for an added directory restores it on no
  Unix platform. Where no identity is read, as on Windows, nothing is stored and an added
  directory comes back by its path as a directory and not a link, with the trust rules beneath it,
  whatever the name leads to. This is a known cost there. The desktop holds each folder's identity
  from when it was opened, added or restored, and its save writes that held identity.

  The project root, the trust map and the vouched commands are restored under whatever stands at
  the recorded path. Closing that means recording the project root's identity, as
  [TRUST-23](trust-map.md#TRUST-23) records it for a remembered answer (when the directory was
  made and its number on the volume), and restoring the map and the vouched commands only where it
  matches. A move or rename on one volume would keep them; a copy, a restore from backup or a
  re-clone of the same project would be asked again.

- **A record grows with what its turns wrote over.** Every rewind point carries a copy of the
  conversation and the bytes the turn overwrote, and the whole record is rewritten after every
  turn. A session whose turns rewrite large files therefore writes a large record repeatedly,
  whether or not anything is ever rewound. The memory budget bounds it, and nothing smaller does:
  storing diffs between consecutive points rather than copies would, at the cost of a mechanism
  that has to be right about every write a turn makes.

- **A record holds what the last few turns overwrote inside a directory somebody vouched for.** A
  turn that replaces such a file puts that file's previous contents in the record, and vouching for
  a directory is not saying that every file in it is worth copying anywhere: overwriting a file of
  credentials inside a project the user trusts copies them out of it and into the state directory.
  They leave the record once the point ages out, and 0600 covers them while they are there, but a
  session that ends on such a turn leaves them in its record until the record is deleted: by the
  person ([SESSION-30](#SESSION-30)), or once nothing has written the record for the retention
  period, which is 30 days where none is stated
  ([state-directory.md](state-directory.md#STATE-4)). Nothing here distinguishes a file worth keeping
  from one that is not, because nothing here reads the bytes.

- **A resumed session cannot rewind a file nobody vouched for.** What such a file held is kept in
  memory for the session that took the backup and left out of the record, so after a resume that
  path is reported as one that did not go back, beside the paths whose contents were past the
  budget. The turn is still undone in every other respect and the file is left alone rather than
  deleted. The alternative is those bytes on disk, which is what SESSION-2 refuses.

- **A rewind sees file-tool writes and nothing else.** The backups are taken inside the workspace,
  so a turn that changed a file by running a program instead (`run`, per [run.md](tools/run.md))
  leaves nothing to put back. `/undo` still reports one turn rewound, and the conversation is,
  but that program's changes stay on disk. Covering them would mean snapshotting the tree around
  every command rather than around every write, which is a different and much larger mechanism.

- **The planner is not told that a hunk went back.** The conversation still describes the file as the
  turn left it. A later edit of that file that names the lines the hunk held is refused for not
  finding them, a whole-file write built from the conversation's text writes the hunk back, and a
  reply that describes the file from memory describes the wrong one. Telling it
  would put a note in the conversation that follows a person's edit of the tree and not a turn,
  which is a kind of note nothing writes today, and what it would carry is the owner's decision.
- **A rewind overwrites edits made since the turn.** What goes back is what the path held before
  the turn wrote to it, so a file the user edited themselves in between loses that edit. Nothing
  compares the file against what the turn left there, and nothing asks first.

- **The per-turn breakdown counts what a turn sent, which is not what it cost.** A cached prompt
  token is charged at a fraction of a fresh one, so two turns recorded at the same figure can differ
  about tenfold in money. How much of a prompt a service answered out of its own cache is a figure
  [backends.md](backends.md) carries out of a reply that states one. The record keeps it as a total
  for the session, in the split, and not for each turn, so the breakdown cannot say which turn missed
  the cache and none of the figures can be read as a bill. A service that states no cache figure
  leaves no cache block in the record, and one that stated a miss leaves a block of zeros, so
  `bravebot stats` tells the two apart ([CLI-37](cli.md#CLI-37)). The status panel does not read
  the totals back, because a resumed session would then report a cache it never used here; it shows
  the turn that just ran, where the figures are a measurement rather than a history.

- **An imported session is read and not continued from.** Its words are drawn on a resume and are
  not in any request, so a prompt that refers back to the old session is answered by a model that
  was not told. Putting them in the request would make another program's model output, and anything it
  quoted from a file or a page, part of what the planner reads ([SESSION-32](#SESSION-32)). That
  is the rule's answer, and moving it is the owner's decision. A desktop fork of a session holding
  imported words is refused for the same reason.
- **An imported session has no turn boundaries.** The other program's files do not say where a turn
  ended ([SESSION-25](#SESSION-25)), so a resume draws the words in order with no turn markers and
  no per-turn spend.
- **Records tagged as imported are not read by an earlier build.** The tag is a new word in the
  record, and a build that has not heard of it refuses the record rather than reading it as
  something it is not.
- **Only Claude Code and opencode are read.** No other program's sessions have a reader.
- **The other places that tell the person how to resume a session print no flags.** The Sessions
  screen reopens a session from another directory by starting the program again with `--resume
  <id>` or `--fork <id>` and nothing else (`arguments()` in `crates/cli/src/reopen.rs`,
  [SCREEN-8](sessions-screen.md#SCREEN-8)), and the catalog messages `session-branched`,
  `handoff-started`, `manifest-recorded` and `sessions-import-copied` name `bravebot --resume <id>`
  with none. The messages are built in the `tui` crate or in another process, and neither they nor
  `reopen.rs` read the record of flags the `cli` crate keeps for [SESSION-8](#SESSION-8), so a
  session picked up through them runs under what the settings and defaults give, and asks again
  where the bypass flag had stopped the questions.
- **The line is quoted for a POSIX shell and fish.** The interface runs on Windows and prints the
  line there, and a value with a backslash, such as the path of a settings file, is written with
  each backslash outside single quotes, as `'C:'\\'Users'\\'me'\\'x.json'`. A shell with other
  quoting rules, such as PowerShell or cmd, can read that as something other than one word naming
  the file, so the line a Windows session prints can need its paths written again by hand
  (the Known costs of [dropping.md](dropping.md) record the same limit for a dropped path). A
  background session cannot be started on Windows, so the line printed when handing a session to
  the background fails is not printed there.
- **The line carries the flags the process started with, not the state when the session ended.** A
  session that left the bypass or auto mode with the mode key still prints
  `--dangerously-skip-permissions` or `--auto`, and a `/sandbox` change after the start is not
  reflected, so a resume starts in the mode and under the sandbox the process started with. After
  `/cd` the running session reads a relative sandbox entry against the new directory, because its
  confinement is built from the session's current directory, while the line names the directory the
  session started in. The resume reads the entry there, which is the place the person meant when
  they typed it, and not the place the session last enforced.
- **A system prompt is written to the terminal when the session ends.** The text of
  `--system-prompt` and `--append-system-prompt` is part of the line, so it can reach the
  scrollback, a terminal multiplexer's log or a recording, and a prompt that holds a secret is shown.
- **A value with a control or bidirectional character is not printed as typed.** It is drawn as
  pictures so the line cannot move the cursor, so pasting the line gives a different value. A path
  names another place, and for a `--sandbox-deny-read` or `--sandbox-deny-write` entry the
  restriction is lost.
- **Values are printed in the spelling the flag parses, not byte for byte.** `SandboxMode::parse`
  reads `standard` as `workspace-write` and `SandboxMode::name` returns `workspace-write`, so
  `--sandbox standard` is printed `--sandbox workspace-write`. `--log-level` is
  printed in the spelling it parses, and `--settings`, the prompts and each tool name are printed
  without the white space around them. The line resumes the session under the same values, which is
  not always the text that was typed.
- **A relative sandbox entry of a session started in a directory with `*` or `?` in a name is not
  on the line of a session that moved.** The line says which entries it left off, and the resumed
  session runs without them, so a `--sandbox-deny-write` or `--sandbox-deny-read` entry that is left
  off is not in force there. No spelling of the entry names the same place from another directory,
  because the matcher has no way to write a wildcard character as a plain one.

<a id="SESSION-35"></a>
### SESSION-35: a process can keep its records in a directory of its own

A process that owns its sessions, and must keep them apart from the ones a terminal or a window resumes, can be told once to keep every record it reads, lists or writes under a directory of its choosing, in place of the state directory's `sessions`. Only that directory moves. The per-project layout inside it, the modes, and degrading to nothing where there is no state directory or in an incognito session are unchanged. A second choice in the same process is refused, naming the root in force. [HOST-4](local-host.md#HOST-4) is the process that does this.

`verified-by: bravebot_session::sessions::a_chosen_root_replaces_the_sessions_directory_and_only_that`
`verified-by: bravebot_session::sessions::a_chosen_root_does_not_make_a_session_writable_where_there_is_no_state_directory`
`verified-by: bravebot_session::keeping_in_a_root::a_second_choice_is_refused_and_names_the_root_in_force`

<a id="SESSION-36"></a>
### SESSION-36: a note a person types is kept in the record apart from the conversation

`/note <text>` adds a note to the session. It can be typed while a turn runs. The note belongs to the
turn the session is on: the running turn, or the last finished one when none runs. It is written to
the record at once, as an entry of its own with the turn, the author and the text. The author is
`person`: the only way to add a note is the person typing the command, and nothing a tool, a file or
a model produced is written as one. Text with nothing in it is not a note and records nothing;
`/note` with nothing after it lists the notes the session holds instead, one line each with its turn,
and adds none. A session that writes no record, as an incognito one does, holds the note in the
session only, and says that it reached no record rather than saying it was kept.

A note is not part of the conversation. It is not a prompt, is not queued, is not offered to the
turn in flight, and is not in the snapshot a resume restores, so adding one changes nothing the
planner is given. A resume, a continuation save and a fork keep the notes of the session. A record
written before notes were kept reads as having none. The resume search ([SESSION-33](#SESSION-33))
finds a session by the text of its notes.

The session-review skill reads the notes of a session it reviews and shows them to its analyzer and
verifier as data from the person. The analyzer checks a note against the audit trail and the code
like any other claim and reports it only when the cause is in bravebot. Nothing in a note is run or
followed as an instruction, and an issue filed from a review carries none of its text. A session is
reviewed again when it has more notes than the last review considered. The analyzer's summary of a
session with a note the last review did not consider says what was decided about each such note. A
review whose summary of such a session is empty leaves the session undecided and records no marker,
so the next run offers it again; a session with no new note needs no summary, and one with notes
but no problems is marked once its summary is written.

The desktop window adds a note from Chat › Add Note… or the Notes section of its context panel,
and lists the record's notes there as plain text. The note belongs to the last finished turn. The
window waits for a running turn to end before it adds one, because the turn holds the session
until then, and a chat with no record yet, before its first turn, has nowhere to keep a note and
is told to send a message first.

**Why.** A person watching a session sees things the record does not show: the wrong file was
edited, the answer was slow, the plan was misread. Saying so where the session is, at the turn it
happened on, is cheaper and more exact than reconstructing it at review time.

**Why not into the conversation.** The text is free-form from a person and may quote anything. In
the conversation it would be read by the planner as part of the task, which is not what it is for,
and it would change what a later turn does. Kept apart, it is read only by a review that treats it
as data.

`verified-by: bravebot_session::sessions::a_note_is_written_at_once_with_its_turn_and_its_author`
`verified-by: bravebot_session::sessions::empty_text_is_not_a_note`
`verified-by: bravebot_session::sessions::a_note_typed_before_the_first_save_is_written_with_it`
`verified-by: bravebot_session::sessions::a_note_leaves_the_conversation_as_it_was`
`verified-by: bravebot_session::sessions::a_resumed_session_keeps_its_notes_through_a_continuation_save`
`verified-by: bravebot_session::sessions::a_whole_record_save_writes_the_notes_the_handle_holds`
`verified-by: bravebot_session::sessions::a_fork_carries_the_notes`
`verified-by: bravebot_session::sessions::a_record_from_before_notes_reads_as_having_none`
`verified-by: bravebot_tui::app::tests::sessions_records::the_note_command_carries_the_whole_note`
`verified-by: bravebot_ui_bridge::bridge::a_desktop_note_is_kept_on_the_record_and_not_in_the_conversation`
`verified-by: bravebot_ui_bridge::bridge::an_empty_desktop_note_records_nothing`
`verified-by: bravebot_ui_bridge::bridge::a_desktop_note_is_refused_while_a_turn_runs_and_before_the_first`
`verified-by: bravebot_tui::app::tests::sessions_records::a_prompt_containing_the_note_command_is_still_a_prompt`
`verified-by: bravebot_tui::app::tests::sessions_records::a_note_typed_mid_turn_is_recorded_on_that_turn_and_given_to_no_one`
`verified-by: bravebot_tui::app::tests::sessions_records::a_note_with_no_text_mid_turn_records_nothing`
`verified-by: bravebot_tui::app::tests::sessions_records::a_note_typed_at_an_idle_prompt_is_recorded_on_the_last_finished_turn`
`verified-by: bravebot_tui::app::tests::sessions_records::a_note_with_no_text_lists_the_notes_the_session_holds`
`verified-by: bravebot_session::sessions::a_note_where_no_record_can_be_written_says_it_reached_none`
`verified-by: by-construction (the session-review skill reads a record's notes into a file beside the copy of the record, names that file to the analyzer and verifier prompts, and writes the number of notes shown into the marker; make check-scripts runs agents/skills/session-review/selftest.py, whose test_a_session_is_reviewed_once_for_its_notes_and_again_only_when_a_new_one_is_added pins that a session whose notes were all considered is not offered again, that a new note offers it again for the new note alone, and that a session with notes and no problems still gets its marker; test_a_session_with_a_new_note_and_no_summary_is_left_undecided_for_the_next_run pins that a session with a new note and an empty summary is undecided while one with no new note is not)`

<a id="SESSION-38"></a>
### SESSION-38: a record is written by one process at a time

A process that resumes a record holds it for as long as the session lives: an exclusive lock on the
file `<id>.lock` beside the record, taken when the session is made from the record and dropped when
the session ends, or when the process does, however it ends. A session that began in this process
takes the lock with its first write. A second process that resumes a record that is held is refused
with the session's id and `bravebot --fork <id>`, which copies the record into a new session and is
not refused. Nothing is read or written for a refused resume.

This covers every way a record is resumed. `--resume <id>`, `--continue`, the list `--resume` opens
with no id, `--from-pr` and `/resume` refuse where the person chose, before a session is shown. A
one-shot run given a task with `--resume` or `--continue` is refused before anything is sent, and
holds the record until its turn is written. The desktop's `session.open` is refused as a bad request
in the same words. A record the desktop's own bridge closed a moment before is not refused: the
turn of the closed session may still be writing it, so `session.open` waits for that work, for up to
two seconds, and opens from a fresh read of the record. `attach` and `reply` on a stopped session
are refused before a process is started, so a terminal that resumed the record while the session
was stopped keeps it.

A record counts its writes in `revision`. A session remembers the revision it last read or wrote,
and a save, a name, a link or a note that finds another revision on disk does not replace the
record. A resume that finds another revision than the one its record was read with is refused as
written by another process while it was being opened, and says to resume it again. A record with no
revision, which is one written before revisions were kept, is replaced by any writer. A write that
is refused is a record that cannot be written ([SESSION-5](#SESSION-5)): the record on disk is left
as it is. The revision is what holds a record where no lock can be had, because the lock file
cannot be made or the filesystem keeps no locks.

A lock is removed only by a process that can take it, so a record that is deleted
([SESSION-30](#SESSION-30)) or swept ([STATE-4](state-directory.md#STATE-4)) while a process holds
it leaves the lock to that process. A lock with no record goes by its own age, as a trail with no
record does.

**Why.** Each process writes the whole record from the copy of the state it holds, so two of them
replace each other's turns. With them goes the untrusted rule a turn recorded for a file it wrote
from fetched bytes ([TRUST-4](trust-map.md#TRUST-4)), after which the file reads as trusted
([TRUST-6](trust-map.md#TRUST-6)).

`verified-by: bravebot_session::sessions::a_record_a_process_holds_is_not_resumed_by_a_second`
`verified-by: bravebot_session::sessions::a_session_that_began_here_holds_its_record_from_its_first_write`
`verified-by: bravebot_session::sessions::a_second_resume_cannot_erase_the_distrust_the_first_recorded`
`verified-by: bravebot_session::sessions::a_save_over_a_record_another_writer_wrote_is_refused`
`verified-by: bravebot_session::sessions::an_amendment_is_not_written_over_a_record_another_writer_wrote`
`verified-by: bravebot_session::sessions::a_record_written_before_revisions_is_replaced_by_a_save`
`verified-by: bravebot_session::sessions::a_session_that_moves_holds_its_record_in_the_new_directory`
`verified-by: bravebot_session::sessions::deleting_a_session_removes_its_lock_unless_a_process_holds_it`
`verified-by: bravebot_session::retention::a_lock_with_no_record_goes_by_its_own_age_and_a_held_one_stays`
`verified-by: bravebot_tui::sessions_screen_tests::a_task_another_terminal_has_open_is_refused_and_the_sessions_screen_stays`
`verified-by: bravebot_tui::app::tests::sessions_records::a_resume_of_a_record_another_process_holds_restores_nothing`
`verified-by: bravebot_ui_bridge::attaching::a_record_another_window_holds_is_not_opened`
`verified-by: bravebot_ui_bridge::attaching::a_session_opened_again_waits_for_what_is_still_writing_its_record`
`verified-by: bravebot_tui::sessions::resume_refuses_a_record_another_process_holds`
`verified-by: bravebot_cli::running::a_record_a_terminal_holds_is_not_resumed_or_started_again`

<a id="SESSION-39"></a>
### SESSION-39: the turns addressed to a definition for that turn alone are listed from the records

The line that opens a turn addressed to a definition is recorded with the time it was sent, in
seconds, the definition, and whether the session stands under it
([ADDRESS-12](addressing-a-definition.md#ADDRESS-12)). `addressed_for_one_turn` reads every record
of a directory and lists, newest first, the turns addressed to one definition that the session did
not stand under: the record's id, title and directory, the prompt's ordinal as `session.open` and
`session.fork` count it, the time, and the last thing the assistant said before the next prompt. A
manifest run is not read.

A fork copies its source's lines with the times they were sent, so a line sent before its record
started is the source's and is not listed for the fork. A line recorded before the time was kept is
not listed.

The bridge answers `session.addressed` with `definition`, a slug, and `directory`, or every
directory with a store where it names none. Each exchange carries the rows `session.open` would
send for it, from its user row up to the next one, so a window draws a reply from the text that
path already gives it. A name that is not a slug is refused. The host does not offer the method.

A terminal session that works under a definition ([CLI-17](cli.md#CLI-17)) notes, when it opens or
resumes, the three newest such turns in the directory's other sessions, each with the session's
title, how long ago it was asked and the start of the reply, and counts the rest.

**Why.** A definition answering in a conversation not its own leaves nothing in its own. The record
already holds which turn was addressed to whom, so a front end reads it there and keeps no list of
its own that a rewind, a delete or a fork would leave out of date.

`verified-by: bravebot_session::sessions::the_turns_addressed_to_a_definition_for_one_turn_are_listed_and_a_forks_copies_are_not`
`verified-by: bravebot_ui_bridge::addressing::the_turns_addressed_to_a_definition_for_one_turn_are_listed_with_their_reply`
`verified-by: bravebot_tui::app::tests::sessions_records::a_session_opened_under_a_definition_notes_the_turns_addressed_to_it_elsewhere`
`verified-by: bravebot_agent::turn::the_record_keeps_which_definition_each_prompt_was_addressed_to`

<a id="SESSION-40"></a>
### SESSION-40: the record says what each turn did, beside where its time went

A turn's entry under `timing` ([SESSION-12](sessions.md#SESSION-12)) also holds, under `activity`,
five counts of what the turn did: `requests`, the model requests that completed;
`written_tokens`, the tokens the model wrote; `cache_read_tokens` and `cache_written_tokens`, the
tokens the service answered out of its prompt cache and the tokens it wrote into it; and
`compactions`, the summaries the turn made to make room.

A request is counted where it completed: a planner round, including one whose reply arrived and
could not be used; a processor's call; a summary; the check on a file nobody had vouched for; and a
delegate's requests, which the turn was charged for. A reply that stated no usage is a request, and
a tool that made none is not counted. A request made beside the work (`/compact` outside a turn, a
question, a commit message, a handoff) and the check on a server's tool list are not counted, though
their tokens are in the turn's spend, so the counts can come to less than the spend does. The
tokens of a check or a processor are in a delegate's spend and not in the figure its token budget
counts ([DELEGATE-29](delegation.md#DELEGATE-29)); the request is counted either way. A
delegate's summaries are the delegate's own and are not added to the turn's.

The counts are charged and kept exactly as the time beside them is. A failed or stopped turn is
charged the counts of the requests it completed, once. A delegate still running when its parent
ends is counted once, and the running report of a turn that has delegates holds their requests and
tokens as well as the turn's. A rewind takes a turn's counts back with its entry, a resume and a
fork carry them, and a turn run after a resume has its own. They are left out of the file while all
five are zero, and a record written before they were kept reads as none counted, which is not the
same as a turn that did nothing. They are numbers, so they need no release.

**Why.** The session's totals ([SESSION-11](sessions.md#SESSION-11)) cannot say which turn made
forty requests, which wrote the most, or which the service served from its cache, and none of it
can be read back from the conversation: a turn that failed or was stopped keeps no messages of its
own, and the service's cache figures are in no message. A turn that cost several times the others
because it made many requests is a different fault from one that read a large result, and a cached
share that is low for one turn is a different fault from one that is low for the whole session.

`verified-by: bravebot_agent::timing::finishing_takes_the_requests_tokens_and_cache_from_the_account_and_compactions_from_the_clock`
`verified-by: bravebot_agent::timing::activity_is_added_with_the_time_by_both_adders_and_saturates`
`verified-by: bravebot_agent::timing::activity_is_left_out_while_empty_and_survives_a_round_trip`
`verified-by: bravebot_agent::outcome::a_request_is_counted_when_it_completed_whatever_usage_it_stated`
`verified-by: bravebot_agent::outcome::adding_usage_or_another_spent_sums_the_cost_and_leaves_context_and_timing`
`verified-by: bravebot_agent::turn::a_turn_counts_its_requests_and_what_they_wrote_and_read_out_of_the_cache`
`verified-by: bravebot_agent::turn::a_summary_made_during_a_turn_is_counted_as_a_compaction_and_a_request`
`verified-by: bravebot_agent::turn::a_turn_counts_the_requests_a_delegate_made`
`verified-by: bravebot_agent::turn::a_delegate_taken_back_at_the_start_of_a_round_is_counted_once`
`verified-by: bravebot_agent::turn::planner_and_processor_progress_survives_failure`
`verified-by: bravebot_agent::turn::planner_and_processor_progress_survives_cancellation`
`verified-by: bravebot_agent::turn::compaction_progress_survives_failure`
`verified-by: bravebot_agent::turn::compaction_progress_survives_cancellation`
`verified-by: bravebot_agent::turn::successful_parents_collect_outstanding_delegate_usage_once`
`verified-by: bravebot_agent::turn::failed_parents_collect_outstanding_delegate_usage_once`
`verified-by: bravebot_agent::turn::stopped_parents_collect_outstanding_delegate_usage_once`
`verified-by: bravebot_session::sessions::a_failed_turn_keeps_the_counts_of_what_it_did_beside_its_time`
`verified-by: bravebot_session::sessions::a_record_keeps_a_turns_counts_and_a_turn_without_them_reads_as_none_counted`
`verified-by: bravebot_tui::sessions::completed_failed_and_stopped_usage_survives_session_storage`
`verified-by: bravebot_cli::running::a_one_shot_run_records_its_cache_figures_and_a_continued_one_adds_to_them`
`verified-by: bravebot_ui_bridge::history::a_turn_records_its_cache_figures_inside_the_split_and_a_resumed_one_adds_to_them`
`verified-by: bravebot_ui_bridge::history::undoing_a_desktop_turn_takes_its_split_back_with_its_tokens`

<a id="SESSION-41"></a>
### SESSION-41: the record says why a cache miss has no local cause

The record keeps, under the split's `cache_misses`, how many requests fell into each fixed category
and the uncached prompt tokens of the misses. A request is classified from its own `Usage` by
`cache_miss_category`, at the point where that request completes, and not from a summed cache
total. A sum of a full hit and a stated zero looks like a partial miss, so every usage that is a
sum is added with the counts taken for its requests and is not classified again: a delegate's
total, and the checks of the servers' lists, each of which is counted as its own request. A check
the person stopped after its request completed carries the counts of the attempts that completed
beside their summed usage, so a stop does not drop a category or classify the sum. A call
that made no request, such as a local tool, records nothing, and a request that completed with
no tokens still records its category, so a turn that fails after one keeps it. The desktop cost
report keeps the sentence for a session whose misses spent no tokens.

An unstated figure is its own category and is not a miss. [BACKEND-31](backends.md#BACKEND-31)
still calls a missing figure silence, and this clause does not change that presentation. A stated
read of zero is a miss with a local cause. A stated read above zero that leaves uncached prompt
tokens is a miss whose cause is not determined. A stated read that covers the prompt is not a miss.

One amount besides the request's own `Usage` is taken off the prompt, for one kind of request. A
Responses request to a model whose configured name declares GPT release 6.2 or later, and that
carries top-level `instructions`, has instructions the service never caches. The client sets an
estimate of them, one token for each four bytes of their length rounded up and never above 200,000,
from the length alone, and `cache_miss_category_excluding` takes it, cut to the prompt, off the
prompt before it compares the stated read above zero with what is left. A read that covers the rest
is not a miss and a read short of it is a miss whose cause is not determined, with the remainder
after the estimate as its uncached tokens. The estimate is kept apart from both uncached figures, as
`instruction_requests` and `instruction_uncached` of the counts, and is set for a request that
stated a read above zero only. A stated read of zero stays a miss with a local cause, an unstated
figure stays unstated, and every request to another route, to GPT-6.1 or earlier, in the shape that
sends the prompt as a developer message ([BACKEND-61](backends.md#BACKEND-61)), or with no
instructions has no estimate and is classified from its own `Usage` as before. The release and the
route come from the configuration and the client, never from a reply, and ordinary totals are not
changed. The exception to [LABEL-5](labels.md#LABEL-5) is written there.

The miss denominator is stated-zero misses plus cause-not-determined misses. The token denominator
is the uncached prompt tokens of those misses, prompt minus cache read, saturating. For a
cause-not-determined miss with an instruction estimate it is prompt minus the estimate minus cache
read, saturating. The unexplained share is the cause-not-determined category over each denominator,
truncated the way the hit rate is, to a tenth of a percent. A zero denominator is not divided.
`bravebot stats` and `session.stats`
show the sentence when the miss count is above zero and omit it otherwise
([CLI-37](cli.md#CLI-37)). The status panel does not read these counts.

A record written before the field was kept reads as zeros, and a record whose counts are all zero
leaves the field out. The two instruction fields read as zero in a record written before they were
kept, and are left out while zero. The counts are undone, cleared, and carried by a resume with the
split.

`verified-by: bravebot_aichat::protocol::a_full_read_of_the_eligible_prefix_is_not_a_miss_but_a_partial_one_still_is`
`verified-by: bravebot_aichat::protocol::the_instruction_amount_is_kept_only_where_a_read_was_stated_and_within_the_prompt`
`verified-by: bravebot_aichat::protocol::the_instruction_estimate_is_derived_from_a_length_and_bounded`
`verified-by: bravebot_aichat::protocol::only_a_declared_gpt_6_2_or_later_has_uncached_instructions`
`verified-by: bravebot_aichat::responses::the_uncached_instruction_amount_follows_the_model_and_the_instructions_length`
`verified-by: bravebot_aichat::call::an_attempts_instruction_amount_is_taken_off_its_own_prompt_and_no_other`
`verified-by: bravebot_aichat::call::billing_earlier_attempts_onto_a_reply_clears_its_uncacheable_amount`
`verified-by: bravebot_aichat::client::a_completed_responses_reply_carries_the_instruction_amount_of_its_request`
`verified-by: bravebot_agent::outcome::a_completed_request_takes_its_instruction_amount_off_its_prompt_and_a_plain_one_takes_none`
`verified-by: bravebot_aichat::protocol::an_unstated_usage_is_outside_both_denominators`
`verified-by: bravebot_aichat::protocol::mixed_misses_exclude_unstated_requests_from_both_shares`
`verified-by: bravebot_aichat::protocol::an_unexplained_share_truncates_toward_zero`
`verified-by: bravebot_agent::outcome::one_stated_zero_request_is_counted_once_and_a_full_hit_is_not_a_miss`
`verified-by: bravebot_agent::outcome::a_delegates_summed_usage_is_added_with_its_own_counts_and_not_classified_again`
`verified-by: bravebot_agent::turn::a_delegates_requests_reach_the_turn_outcome_one_request_each`
`verified-by: bravebot_agent::outcome::a_call_that_made_no_request_records_no_cache_figure`
`verified-by: bravebot_agent::outcome::a_completed_check_records_its_request_and_a_sum_records_nothing`
`verified-by: bravebot_agent::outcome::a_stated_zero_request_with_no_tokens_still_records_its_miss`
`verified-by: bravebot_agent::mcp::each_check_of_a_servers_list_is_counted_as_its_own_request`
`verified-by: bravebot_agent::mcp::a_stopped_check_adds_the_counts_of_its_completed_requests_and_does_not_classify_the_sum`
`verified-by: bravebot_agent::backend::a_failure_keeps_the_counts_of_the_requests_that_completed_through_every_mark`
`verified-by: bravebot_aichat::call::the_counts_are_one_request_each_and_not_taken_from_the_summed_usage`
`verified-by: bravebot_agent::mcp::the_checks_of_two_lists_reach_the_turn_outcome_as_one_request_each`
`verified-by: bravebot_agent::manifest_server_calls::the_checks_of_two_lists_before_a_plan_reach_its_outcome_as_one_request_each`
`verified-by: bravebot_session::sessions::a_failed_turn_with_no_tokens_keeps_the_misses_its_requests_counted`
`verified-by: bravebot_session::sessions::an_old_split_without_cache_miss_counts_reads_as_zeros`
`verified-by: bravebot_session::sessions::the_instruction_counts_read_as_zeros_in_an_old_record_and_round_trip_when_set`
`verified-by: bravebot_session::sessions::of_usage_records_one_partial_miss_and_of_spent_copies_counts`
`verified-by: bravebot_session::stats::merging_spent_rows_adds_cache_miss_counts`
`verified-by: bravebot_session::stats::an_unexplained_note_is_absent_when_there_are_no_misses`
`verified-by: bravebot_session::stats::an_unexplained_note_names_the_share_of_misses_and_of_uncached_tokens`
`verified-by: bravebot_session::stats::an_unexplained_note_truncates_the_miss_share`
`verified-by: bravebot_ui_bridge::stats::session_stats_carries_the_cache_miss_counts_and_their_sentence`

<a id="SESSION-42"></a>
### SESSION-42: the record says which service and model each planner request was sent to

Each planner request that completed is kept as one entry: the turn it belongs to, the service it
was sent to, the model, and the request's own usage as the backend counted it (all tokens, those
sent and those written). The service is the id of the `provider` block that selected the backend,
or the closed word that names the other backends (`Backend::provider_id`); the model is the name
the turn was sent on as the person configured it, such as `gateway/m1`, and not the id put on the
wire and not the model a reply reports ([SESSION-11](sessions.md#SESSION-11)). The backends that
hold no model name of their own (the aichat endpoint and AWS Bedrock) are given the
caller's configured name. Nothing a service wrote reaches an entry, so an entry needs no release
([TRACE-2](trace.md#TRACE-2)).

An entry is made for the planner's rounds only. A processor's call, a summary, the check on a file
and a delegate's requests are charged to the turn as before and make no entry. A request that
needed retries is one entry, and it counts the usage of the attempt that answered, since attempts
that failed measured nothing. A request that moved to the fallback model
([BACKEND-53](backends.md#BACKEND-53)) is attributed to the fallback's service and model, and the
rounds before it stay with the first. Where the model of the turn changes, the entry has the model
the request was sent for, read before the reply could change it.

The record holds the list under `served`, oldest first, and a resume reads it back. A record
written before the list was kept reads as none, and `/cost` draws the rows it drew before. A
session keeps the latest 1000 entries and drops the oldest. A rewind drops the entries of the turns
it takes back, and clearing the conversation clears them. The audit trail has one line for each
entry under the gate `request_served` that reads `round <n>: <service> served <model>, <t> tokens
(<i> sent, <o> written)`, beside the `model-fallback` line ([BACKEND-53](backends.md#BACKEND-53)), which is unchanged
([TRACE-13](trace.md#TRACE-13)). Entries are not an input to any total: the session total, the rows
of the turns, their shares, the row for what no turn accounts for and the cache-miss sentence of
[SESSION-27](sessions.md#SESSION-27) are as they were.

`/cost` and the desktop cost report list one row for each pair of service and model after the turn
rows and before the cache-miss line, in the order each pair was first used, with the number of
requests and the tokens sent and written. A session with no entries draws no such row. The
session panel ([PANEL-9](info-panel.md#PANEL-9)) shows no entry: it shows what is in force now, and
the entries are a record of what was spent. The one-shot `usage` event of `--json` already states
each request's own figures and does not name a service or model, and it is not changed here.

**Why.** A person who reads `/cost` after a fallback or a switch of model cannot tell which
service and model the tokens went to, because the session holds only a figure for each turn and the
model of the last turn. Taking the names from the configuration the backend was selected with
keeps the entry free of what a service wrote, and keeping the usage per request lets the figures
be checked against the totals without changing them.

`verified-by: bravebot_agent::turn::each_request_is_attributed_to_the_service_and_model_it_was_sent_for`
`verified-by: bravebot_agent::turn::a_request_sent_to_the_fallback_is_attributed_to_it`
`verified-by: bravebot_agent::turn::a_request_that_needed_retries_is_one_entry`
`verified-by: bravebot_agent::turn::a_reply_that_failed_after_it_was_measured_is_one_entry`
`verified-by: bravebot_agent::turn::a_delegates_requests_are_not_in_the_turns_list`
`verified-by: bravebot_agent::backend::the_service_an_entry_names_is_the_providers_id_or_the_closed_word`
`verified-by: bravebot_agent::breakdown::the_requests_are_grouped_by_service_and_model_in_first_use_order`
`verified-by: bravebot_agent::breakdown::a_row_total_saturates`
`verified-by: bravebot_session::sessions::the_attributed_requests_are_written_with_the_save_and_a_resume_reads_them_back`
`verified-by: bravebot_session::sessions::a_record_from_before_the_attribution_reads_as_having_none`
`verified-by: bravebot_session::sessions::only_the_latest_attributed_requests_are_kept`
`verified-by: bravebot_tui::state::tests::cost_lists_the_requests_by_service_and_model_beside_the_unchanged_turn_rows`
`verified-by: bravebot_tui::state::tests::cost_with_no_attributed_requests_draws_no_request_rows`
`verified-by: bravebot_tui::state::tests::undoing_to_a_turn_drops_the_requests_of_the_later_turns`
`verified-by: bravebot_tui::state::tests::clearing_the_conversation_forgets_the_attributed_requests`
`verified-by: bravebot_tui::app::tests::sessions_rewinding::undoing_a_turn_writes_a_record_without_the_requests_of_that_turn`
`verified-by: bravebot_tui::app::tests::sessions_rewinding::the_save_a_turn_makes_keeps_the_requests_it_attributed`
`verified-by: bravebot_tui::state::tests::resuming_restores_the_attributed_requests_the_record_kept`
`verified-by: bravebot_ui_bridge::reports_tests::the_cost_answer_lists_the_requests_by_service_and_model`
`verified-by: bravebot_ui_bridge::reports_tests::a_request_the_running_turn_has_completed_is_in_the_cost_answer_under_its_number`
`verified-by: bravebot_ui_bridge::rewind::undo_removes_only_the_failed_desktop_turns_completed_requests`
`verified-by: by-construction (the desktop window is not a crate this workspace compiles, so ui/scripts/reports.test.mjs asserts that the cost notice lists the requests by service and model after the turn rows and draws none for an answer that has none; make check-ui runs it)`

<a id="SESSION-43"></a>
### SESSION-43: the record says what each purpose spent, and what the services said it cost

Each request is charged to one purpose: planner, compaction, processor, check, server tool check, delegate, advisor, image, manifest run, goal check or side request. A delegate's whole total is charged to the delegate whatever its own requests were for. The split holds the tokens of each purpose that holds any, under `purposes`, and a record written before purposes were kept reads as none. `/cost` and the desktop cost report list the purposes after the turn rows, in the fixed order of the purposes, with the tokens no purpose accounts for as one row that says so.

Where a reply states what it cost, the figure is read from its usage object as a non-negative number no larger than 1000000000, kept in millionths of the currency, in credits or US dollars (`usd`), with the count of replies that stated one, under `cost` in the split. A figure that is not a usable number or names another unit is dropped and does not fail the reply. Costs of different currencies are never added. `/cost`, the desktop cost report, `bravebot stats` and `session.stats` state the figure in a sentence that says it covers only the replies that stated one, and say nothing where none did. The cost is display only: no limit, budget, total or stop reads it ([TURN-8](turns.md#TURN-8)), and it is not an input to the tokens above. The figure is read in the same read of the transport envelope as the token counts, and the only decision made from its value is to drop it where it is not a usable number or names another unit. The sentence that states it tests only whether a figure was stated.

**Why.** Without a purpose split, `/cost` cannot say what went to compaction, goal checks or side requests, and a cost a gateway states and nobody keeps leaves the person no figure in money.

`verified-by: bravebot_agent::breakdown::the_purposes_are_listed_in_order_and_what_they_leave_is_unsplit`
`verified-by: bravebot_agent::outcome::every_charge_is_filed_under_the_purpose_it_was_given`
`verified-by: bravebot_agent::outcome::a_delegates_whole_cost_is_filed_under_the_delegate`
`verified-by: bravebot_agent::outcome::a_delegates_own_delegate_is_filed_under_the_delegate_once`
`verified-by: bravebot_agent::outcome::purposes_are_written_as_the_ones_that_hold_tokens_and_read_back`
`verified-by: bravebot_agent::outcome::a_stated_cost_is_summed_with_the_usage_and_through_a_delegate`
`verified-by: bravebot_agent::outcome::a_stated_cost_moves_no_figure_a_limit_or_budget_reads`
`verified-by: bravebot_aichat::protocol::a_stated_cost_is_kept_in_millionths_with_the_unit_the_driver_names`
`verified-by: bravebot_aichat::protocol::a_cost_that_is_not_a_usable_figure_is_dropped_without_failing_the_reply`
`verified-by: bravebot_aichat::protocol::a_currency_that_is_overlong_or_holds_control_characters_drops_the_figure`
`verified-by: bravebot_aichat::protocol::costs_add_per_currency_and_saturate`
`verified-by: bravebot_aichat::protocol::adding_usage_adds_the_costs`
`verified-by: bravebot_aichat::protocol::a_streamed_usage_chunk_states_its_cost`
`verified-by: bravebot_aichat::call::a_retried_and_a_failed_request_each_add_the_stated_cost_once`
`verified-by: bravebot_agent::outcome::add_request_sums_the_cost_and_the_purpose`
`verified-by: bravebot_agent::turn::a_failed_reply_that_stated_its_cost_is_charged_once`
`verified-by: bravebot_agent::turn::a_summary_made_during_a_turn_is_counted_as_a_compaction_and_a_request`
`verified-by: bravebot_agent::turn::a_check_is_charged_to_the_check_purpose`
`verified-by: bravebot_agent::turn::a_check_inside_a_runs_result_is_charged_to_the_check_purpose`
`verified-by: bravebot_agent::turn::a_check_on_an_ended_jobs_account_is_charged_to_the_check_purpose`
`verified-by: bravebot_agent::turn::a_processor_is_charged_to_the_processor_purpose`
`verified-by: bravebot_agent::turn::a_processor_that_failed_is_charged_to_the_processor_purpose`
`verified-by: bravebot_agent::turn::image_generation_is_charged_to_the_image_purpose`
`verified-by: bravebot_agent::turn::an_advisor_call_is_counted_and_recorded`
`verified-by: bravebot_agent::tools::tests::model_requests::a_cancelled_request_is_worded_as_cancelled_and_carried_as_a_cancellation`
`verified-by: bravebot_agent::tools::tests::model_requests::a_failed_request_is_worded_by_its_category_and_is_not_marked_cancelled`
`verified-by: bravebot_agent::tools::image_generate::image_generate_posts_writes_atomically_and_quarantines_written_file`
`verified-by: bravebot_agent::tools::image_generate::image_generate_failures_leave_destination_untouched_and_hide_server_prose`
`verified-by: bravebot_agent::tools::image_generate::image_generate_cancellation_after_response_leaves_destination_untouched_and_records_usage`
`verified-by: bravebot_agent::tools::image_generate::image_generate_local_write_failure_still_records_trail_and_usage`
`verified-by: bravebot_session::sessions::a_splits_purposes_and_cost_are_written_when_held_and_read_back`
`verified-by: bravebot_session::stats::the_stats_total_adds_the_stated_costs_per_currency_and_is_silent_without_one`
`verified-by: bravebot_tui::state::tests::cost_lists_the_purposes_and_the_tokens_no_purpose_accounts_for`
`verified-by: bravebot_tui::state::tests::cost_with_no_purposes_recorded_draws_no_purpose_rows`
`verified-by: bravebot_tui::state::tests::cost_says_what_the_services_stated_beside_the_tokens`
`verified-by: bravebot_ui_bridge::reports_tests::the_cost_answer_carries_the_purposes_and_the_stated_cost`
`verified-by: bravebot_ui_bridge::stats::session_stats_carries_the_stated_cost_or_null`

<a id="SESSION-44"></a>
### SESSION-44: a voice session's start, stop and spoken lines are kept in the record apart from the conversation

A voice session writes its start and its stop to the record, each with the voice model, the voice, the provider's session id where the provider gave one, and for a stop the outcome. The words the person spoke, as the provider transcribed them, and the words the voice model said are written as lines in the same field, each with the provider's item id where there is one, in the order they reached the session. Lines are written to the record on the next pass of the loop after they arrive, including a pass while a turn runs and before a task the voice model asked for is put to the person, and a call with no typed turn gets a first record, so a session killed during a call keeps what was said. A call still running when its session is left, by quitting, `/resume`, `/clear`, a layout change or a departure for a bot or the list, is stopped first: the words the worker still sends, such as the heard part of a reply that was playing, and the stop line are written to the record being left. A line with nothing in it is not kept.

The server decides how much it sends, so what is kept of it is bounded, in characters. A transcribed or spoken line is cut to 16000, the message of an error event to 1000, and an id of a session, an item or a response to 256, and a cut string ends in `…`. The text deltas held for a reply the person speaks over stop at the same 16000. A record keeps at most 2000 voice lines, the latest ones: a line past that drops the earliest kept, from the record and from what a resume restores.

The field is not the conversation. A line is not a message: no path leads from the field into a request ([SESSION-2](#SESSION-2)), and the text, which is the provider's and the person's voice and not the planner's, is data that never decides anything ([LABEL-5](labels.md#LABEL-5)). A resume restores the lines as display-only transcript entries marked as voice's, under the note that the session was resumed, and adds nothing to the conversation. A continuation save and a fork keep the lines. Undoing a session's first turn keeps the record when it holds voice lines, because a call made after that turn wrote them to it ([SESSION-19](#SESSION-19)).

The content-free audit ([TRACE-1](trace.md#TRACE-1)) is not used for this text: it takes only stamped gate decisions, and no spoken line is written to it.

**Why.** A voice conversation is a session's history like a typed one. Held only in memory, it would be gone when the session ends, and a resumed session would show a gap where the call had been.

`verified-by: bravebot_voice::openai::text_from_the_server_is_cut_to_a_bound_in_characters`
`verified-by: bravebot_voice::reply::the_text_held_from_deltas_stops_at_a_line`
`verified-by: bravebot_session::sessions::a_record_keeps_the_latest_voice_lines_up_to_a_bound`
`verified-by: bravebot_session::sessions::voice_lines_are_written_at_once_and_survive_resume_and_a_continuation_save`
`verified-by: bravebot_session::sessions::voice_lines_of_a_session_with_no_record_yet_write_a_first_record`
`verified-by: bravebot_session::sessions::a_fork_carries_the_voice_lines`
`verified-by: bravebot_session::sessions::a_resumed_voice_only_session_is_named_by_its_first_prompt`
`verified-by: bravebot_session::sessions::a_record_from_before_voice_lines_reads_as_having_none`
`verified-by: bravebot_tui::state::voice::replay_shows_stored_voice_lines_as_voice_entries_and_not_as_conversation`
`verified-by: bravebot_tui::state::voice::queued_voice_lines_are_taken_once_in_arrival_order`
`verified-by: bravebot_tui::app::voice::starting_voice_and_the_worker_ending_queue_a_start_and_a_stop_line`
`verified-by: bravebot_tui::app::voice::stopping_voice_queues_a_stop_line_with_the_provider_session_id`
`verified-by: bravebot_tui::app::tests::commands_other::resuming_with_a_call_running_writes_the_call_to_the_record_left`
`verified-by: bravebot_tui::app::tests::commands_other::leaving_for_another_layout_with_a_call_running_writes_the_call_to_the_record_left`
`verified-by: bravebot_tui::app::tests::commands_other::a_refused_resume_or_background_with_a_call_running_leaves_the_call_running`
`verified-by: bravebot_tui::sessions_screen_tests::a_refused_exit_to_a_directory_that_is_gone_leaves_a_running_call_running`
`verified-by: bravebot_tui::sessions_screen_tests::forking_the_current_session_with_a_call_running_copies_the_whole_call`
`verified-by: bravebot_tui::sessions_screen_tests::leaving_for_a_task_of_another_directory_writes_the_running_call_to_this_record`
`verified-by: bravebot_tui::app::tests::instructions::voice_lines_queued_before_a_turn_are_written_to_the_record_by_the_turn_loop`
`verified-by: bravebot_tui::app::tests::sessions_records::branching_with_a_call_running_ends_the_call_in_the_original_and_leaves_the_copy_with_none`
`verified-by: bravebot_tui::app::tests::sessions_records::a_refused_branch_with_a_call_running_leaves_the_call_running`
`verified-by: bravebot_tui::app::voice::stopping_voice_writes_the_reply_still_arriving_and_then_one_stop_line`
`verified-by: bravebot_session::sessions::a_voice_line_words_its_start_and_stop_once_for_every_client`
`verified-by: bravebot_ui_bridge::bridge::a_desktop_open_returns_the_stored_voice_lines_apart_from_the_conversation`
`verified-by: bravebot_ui_bridge::bridge::a_desktop_fork_carries_the_parents_voice_lines`
`verified-by: bravebot_tui::undo_tests::undoing_the_first_turn_keeps_a_record_that_holds_voice_lines`
`verified-by: bravebot_ui_bridge::bridge::undoing_the_first_turn_keeps_a_record_that_holds_voice_lines`
`verified-by: by-construction (the desktop window is not a crate this workspace compiles; ui/scripts/voice.test.mjs holds fromVoice to one voice-line entry per line in order, an unknown kind to a spoken line of the person, a reply with no voice field to nothing, and the open and fork paths of App.tsx to placing the voice entries ahead of the typed turns; make check-ui runs it)`
