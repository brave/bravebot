---
id: GROUND
title: Telling the planner and the goal judge what actually ran
status: normative
governs:
  - crates/agent/src/outcome.rs
  - crates/agent/src/turn.rs
  - crates/agent/src/turn/delegate_end.rs
  - crates/agent/src/turn/result.rs
  - crates/agent/src/goal.rs
  - crates/agent/src/goal/standing.rs
  - crates/tui/src/goals.rs
  - crates/tui/src/state.rs
  - crates/tui/src/app/turns.rs
  - crates/tui/src/app/side_requests.rs
  - crates/cli/src/goal_run.rs
documented-by:
  - docs/website/docs/customize/agents.md
  - docs/website/docs/reference/commands.md
---

## Scope

Two model claims that nothing else checks:

- a delegate's report to the planner ([delegation.md](delegation.md))
- a goal judge's verdict ([goal.md](goal.md))

bravebot already knows what commands ran and what files were written. This spec has it count them and show the counts next to each claim. It never blocks anything and never changes the claim.

## Why it exists

- A delegate can say "tests pass" without running anything, and the planner then repeats it to you as fact.
- A judge can rule a goal met because the planner said the tests pass, after compaction removed the run that would have shown otherwise.

## Clauses

<a id="GROUND-1"></a>
### GROUND-1: count commands and writes, and whether a command came after the last write

Each run's work record ([TURN-4](turns.md#TURN-4)) also keeps:

- **writes:** calls that changed a file, including a `run` line that left a file in the workspace different from how it found it, other than a write that landed in the session's own directory
- **commands:** calls that ran a program
- whether the last command came after the last write

They are counted by the rules [TURN-4](turns.md#TURN-4) already uses. A write the person declined or a mode refused changed nothing and does not count. A command stopped with the turn does count. One command line is one command, however many programs it starts. Each write call is one write, even when two calls touch the same file. A call that both ran a program and changed a file counts as the write coming last, since nothing ran after what it wrote.

Whether a `run` line changed a file is the driver's own measurement. The workspace tree is listed before the line starts and again after it has stopped and any destination a scan refused has been put back (one the line created is removed, so it counts for nothing; one that existed is written back with its old bytes and a new modification time, so it counts), and the line changed a file if a path was added or removed or a file's length or modification time differs. Names, lengths and times are compared and no file is opened, so the driver reads only metadata and the count is made from one fact, a yes or a no. The paths that differed, and whether the listing was complete, are recorded in the trail for the person ([TRACE-14](trace.md#TRACE-14)); no count or decision reads them. A program chooses the names, lengths and times it leaves, so it can make that fact true or false by what it writes, as it can with its exit status. The directories every walk of the tree steps over, such as `target`, `node_modules`, `.git` and `__pycache__`, are not listed, so an ordinary build that writes only there is a command and not a write, and "a command ran after the last write" stays true after it. The session stores are not listed either, so a workspace rooted at the home directory does not count the session records a running session saves as the line's write. The line need not have ended well: one that failed halfway has still left what it got to. A line the person declined or a mode refused ran nothing and counts neither. A line started in the background is listed before it starts, and a line moved to the background keeps the listing taken before it started. The second listing is taken once, when the turn learns the job has ended: between rounds, from the `job_output` call that reports the end, or when the turn ends and stops the jobs still running. A job stopped with the turn is listed after it has stopped, since it has still left what it wrote. A change is one write at that point and no command, since the command was counted when the line started, so no command ran after it. A job the session keeps past its turn ([RUN-15](tools/run.md#RUN-15)) is counted in the turn that learns of its end.

A write that landed in the session's own directory is not counted. What a turn puts there is for its own use, outside the project and gone when the session ends, so it leaves nothing to build, and a rewind does not restore it ([sessions.md](sessions.md) records it as a coverage gap). It does not change the order either: a project write followed by a write there is still a write with no command after it, and a command after a project write still follows it. For a write call, whether it landed there is decided on the resolved destination, never on the name typed or on what the file holds. The listing of a `run` line covers the workspace tree only, so what a line writes in that directory is not listed while the directory is outside the tree. Goals add records that already exclude it, so the judge's record of [GROUND-4](#GROUND-4) leaves it out too. The driver keeps a separate count of the write calls that landed there, set from the same resolved destination and never from the name typed. It is not part of the work record, so it changes neither the unbuilt-changes warning nor the judge's record. A delegate in the turn's workspace adds its count to the turn's, as it adds its writes, and one in a checkout given the turn's changes adds none. Only the sentences of [GROUND-2](#GROUND-2) and [GROUND-3](#GROUND-3) say it. It counts write calls (the file tools, a download and a picture) and not a `run` line, whose writes there are not listed.

Records are added in the order the work happened. The later record's counts are added to the earlier one's. A later record with a write settles the order by its own flag. A later record with commands and no write means a command ran after the last write. A record with neither leaves the order as it was. The same rule adds a delegate's record to the turn that takes it back, and a turn's record to a goal's.

A delegate in the turn's workspace adds its whole record. One in a checkout given the turn's changes adds its commands and none of its writes, as [TURN-4](turns.md#TURN-4) counts it ([CHECKOUT-23](checkouts.md#CHECKOUT-23)).

**Why an order and not numbers.** A goal spans turns and a delegate runs alongside its parent, so call numbers would have to be kept across both. Only whether a command came after the last write matters, and that combines record by record.

**Why count calls.** The record is already kept per call, and each call is something you approved. Two writes to one file are two approvals.

`verified-by: bravebot_agent::outcome::each_write_that_changed_a_file_is_counted`
`verified-by: bravebot_agent::tools::tests::loading_skills::a_write_into_the_session_directory_is_not_a_changed_file`
`verified-by: bravebot_agent::turn::writes_in_the_session_directory_roll_up_apart_from_the_work_record`
`verified-by: bravebot_agent::turn::a_run_line_that_wrote_in_the_session_directory_is_not_tallied_as_a_session_directory_write`
`verified-by: bravebot_agent::turn::a_turn_that_only_writes_in_the_session_directory_leaves_nothing_unbuilt`
`verified-by: bravebot_agent::turn::an_edit_a_download_and_a_picture_landing_in_the_session_directory_count_no_write`
`verified-by: bravebot_agent::tools::tests::loading_skills::an_edit_a_download_and_a_picture_in_the_session_directory_are_marked_as_session_writes`
`verified-by: bravebot_agent::outcome::a_command_after_the_last_write_is_recorded_as_after_it`
`verified-by: bravebot_agent::outcome::a_command_in_a_later_turn_is_after_a_write_in_an_earlier_one`
`verified-by: bravebot_agent::turn::a_delegates_counts_are_added_to_the_turns_where_it_worked_on_the_turns_files`
`verified-by: bravebot_agent::turn::a_file_a_worker_delegate_changed_through_a_run_line_is_a_write_of_the_turn`
`verified-by: bravebot_agent::turn::a_file_a_delegate_in_a_checkout_changed_through_a_run_line_is_not_a_write_of_the_turn`
`verified-by: bravebot_agent::turn::a_turns_outcome_carries_the_summary_of_its_work`
`verified-by: bravebot_agent::turn::a_run_line_that_changes_a_file_is_recorded_as_a_write`
`verified-by: bravebot_agent::turn::the_record_of_a_turn_that_delivers_its_change_through_run_lines_counts_those_writes`
`verified-by: bravebot_agent::turn::a_run_line_started_in_the_background_counts_its_write_when_it_ends`
`verified-by: bravebot_agent::turn::a_moved_line_counts_what_it_wrote_before_the_move`
`verified-by: bravebot_agent::turn::a_moved_line_counts_what_it_wrote_after_the_move`
`verified-by: bravebot_agent::turn::a_background_line_that_changes_nothing_counts_no_write`
`verified-by: bravebot_agent::turn::a_job_whose_end_job_output_reports_counts_its_write_once`
`verified-by: bravebot_agent::turn::a_job_whose_end_is_learned_between_rounds_counts_its_write_once`
`verified-by: bravebot_agent::turn::a_job_stopped_with_the_turn_counts_what_it_wrote_before_the_stop`
`verified-by: bravebot_agent::turn::a_kept_job_that_writes_after_its_turn_is_counted_in_the_turn_that_learns_of_it`
`verified-by: bravebot_agent::turn::a_kept_job_whose_end_a_later_job_output_reports_is_counted_as_a_programs_write`
`verified-by: bravebot_agent::turn::a_job_running_across_a_write_tool_counts_that_write_again`
`verified-by: bravebot_agent::turn::a_stop_during_the_check_on_an_ended_jobs_account_still_counts_its_write`
`verified-by: bravebot_agent::turn::a_run_line_that_writes_only_build_output_is_not_a_write`
`verified-by: bravebot_agent::turn::a_run_line_that_changes_nothing_is_not_a_write`
`verified-by: bravebot_agent::turn::a_run_line_that_writes_and_then_exits_nonzero_is_recorded_as_a_write`
`verified-by: bravebot_agent::turn::a_run_line_that_writes_and_then_cannot_open_a_redirection_is_recorded_as_a_write`
`verified-by: bravebot_agent::turn::a_declined_run_line_is_neither_a_write_nor_a_command`
`verified-by: bravebot_agent::turn::a_change_made_by_a_run_line_is_an_unbuilt_change_until_a_command_runs_after_it`
`verified-by: bravebot_agent::workspace::tree_mark::a_new_a_removed_and_a_rewritten_file_each_differ`
`verified-by: bravebot_agent::workspace::tree_mark::what_lands_in_a_directory_every_walk_skips_does_not_differ`
`verified-by: bravebot_agent::workspace::tree_mark::what_lands_in_the_stores_under_a_workspace_holding_home_does_not_differ`
`verified-by: bravebot_agent::workspace::tree_mark::a_tree_past_the_bound_reports_no_change`
`verified-by: bravebot_agent::workspace::tree_mark::a_link_to_a_directory_is_one_entry_and_is_not_followed`
`verified-by: bravebot_agent::workspace::tree_mark::an_unreadable_directory_marks_nothing_and_the_rest_of_the_tree_is_still_marked`

<a id="GROUND-2"></a>
### GROUND-2: tell the planner what each delegate actually did

When a delegate is collected, the planner's message about it gains one sentence: "It ran 2 commands and made 1 write in the project." It says "in its own checkout" in place of "in the project" where the delegate worked in one. Zero is said as zero. Where the delegate made write calls that landed in the session's own directory ([GROUND-1](#GROUND-1)), the sentence continues "and 1 in the session directory", with that count, and says nothing more where there were none. A `run` line's writes there are not counted.

The planner's message also says whether a program ran after the delegate's last write: "A program ran after its last write.", "No program ran after its last write.", or, where it made no writes, "It made no writes, so no program could run after one." It then names the paths the delegate wrote, in the driver's words: "The driver recorded writes to `a.rs` and `b.rs` (it names at most 10).", with how many more there were after the tenth. A name is given only where the delegate typed it to a file tool (`write_file`, `edit_file` and the other tools that write a file) and the driver placed it from that spelling, and it is plain (the rule [CHECKOUT-18](checkouts.md#CHECKOUT-18) uses); a write through a reference or under a name that is not plain is counted and not named. A file a program left through a `run` line, such as a redirection's target, is never named, whether or not the working tree's own count includes it, so a delegate whose only action was such a redirection into a directory the tree skips is told it made no writes and is not told the driver recorded any. Writes that landed in the session's own directory are neither the last write nor named. The record is the delegate's own, so it is the same for a delegate in a checkout and one in its parent's workspace. It says what ran and where, never whether it passed, grants no authority, and ends or extends nothing.

Where the kernel made a scratch directory for the delegate alone, which goes when the delegate ends ([DELEGATE-34](delegation.md#DELEGATE-34)), the planner's message continues "Its scratch directory has been removed, so anything the next step needs must be in the report text or in a file in the project." It follows the count and comes before the time sentences. It holds no path, and it is decided by the kernel's record of having made the directory, never by the report.

The sentence sits beside the report, not inside it: after any sentence about a limit or a budget, and before the report. So the planner reads it when the report is a quarantined reference too.

It is said however the delegate ended: answered, stopped or failed. If the delegate's thread died, nothing came back and nothing is said, including of the directory.

Two sentences about time follow it, as [DELEGATE-9](delegation.md#DELEGATE-9) says: how long the delegate ran and how long the turn has run, each in whole minutes. They come before the report and are not part of the count.

**Why.** It answers "I ran the tests and they pass" from a delegate that ran nothing. The planner is about to build on the report, and to repeat it to you.

`verified-by: bravebot_agent::turn::a_delegates_report_is_put_beside_how_many_commands_it_ran_and_writes_it_made`
`verified-by: bravebot_agent::turn::a_delegate_that_ran_nothing_is_said_to_have_run_no_command`
`verified-by: bravebot_agent::turn::a_quarantined_report_carries_the_same_sentence_about_the_work`
`verified-by: bravebot_agent::turn::a_delegate_that_failed_is_still_said_to_have_done_what_it_did`
`verified-by: bravebot_agent::turn::delegate_end::a_delegate_in_a_checkout_is_said_to_have_worked_there`
`verified-by: bravebot_agent::turn::delegate_end::writes_in_the_session_directory_are_said_apart_from_the_projects`
`verified-by: bravebot_agent::turn::a_delegate_that_wrote_in_the_session_directory_is_said_to_have_done_so`
`verified-by: bravebot_agent::turn::a_worker_that_wrote_in_the_session_directory_is_said_to_have_done_so_and_the_turn_counts_no_write`
`verified-by: bravebot_agent::turn::a_run_line_that_wrote_in_the_session_directory_is_not_tallied_as_a_session_directory_write`
`verified-by: bravebot_agent::turn::delegate_end::written_sentences_say_what_ran_after_the_last_write_and_name_a_bounded_set_of_plain_paths`
`verified-by: bravebot_agent::turn::a_worker_that_ran_a_program_after_its_last_write_is_told_so_and_its_file_is_named`
`verified-by: bravebot_agent::turn::a_worker_that_wrote_after_its_last_program_is_told_no_program_ran_after_the_write`
`verified-by: bravebot_agent::turn::a_worker_that_made_no_writes_is_told_so_and_not_that_no_program_ran_after_one`
`verified-by: bravebot_agent::turn::a_worker_in_a_checkout_and_one_in_the_parents_workspace_are_told_the_same_sentences`
`verified-by: bravebot_agent::turn::a_worker_that_wrote_twelve_files_is_told_ten_names_and_two_more`

<a id="GROUND-3"></a>
### GROUND-3: show the person the same counts, without paths

The note you see when a delegate finishes gains the same counts: "it ran 2 commands and made 1 write in the project", and "and 1 in the session directory" where it wrote there. It does not list the files written. Where the delegate had a scratch directory of its own, the note says "its scratch directory was removed".

**Why no paths.** You already saw each write when it was approved or shown in the transcript. A kept checkout's paths are already listed next to the report ([CHECKOUT-18](checkouts.md#CHECKOUT-18)). The note stays one line.

`verified-by: bravebot_agent::turn::the_note_for_a_finished_delegate_counts_its_commands_and_writes`
`verified-by: bravebot_agent::turn::a_delegate_that_wrote_in_the_session_directory_is_said_to_have_done_so`
`verified-by: bravebot_agent::turn::the_planner_and_the_person_are_told_that_an_answering_delegates_scratch_directory_is_gone`
`verified-by: bravebot_agent::turn::a_delegate_with_its_own_scratch_directory_is_said_to_have_lost_it_however_it_ended`
`verified-by: bravebot_agent::turn::delegate_end::a_delegate_s_own_scratch_directory_is_said_to_be_gone_and_only_then`
`verified-by: bravebot_agent::turn::a_delegate_of_a_session_with_no_scratch_directory_is_told_nothing_of_one_and_still_starts`
`verified-by: bravebot_agent::turn::a_delegate_whose_directory_cannot_be_made_is_given_the_sessions_and_told_it_is_shared`
`verified-by: bravebot_agent::turn::the_planner_and_the_person_are_told_that_a_failed_delegates_scratch_directory_is_gone`
`verified-by: bravebot_agent::turn::the_planner_is_told_that_a_stopped_delegates_scratch_directory_is_gone`
`verified-by: bravebot_agent::turn::the_planner_is_told_that_a_delegate_held_to_its_bounds_scratch_directory_is_gone`
`verified-by: bravebot_ui_bridge::reporting::a_finished_delegates_note_lands_on_its_own_agent`
`verified-by: by-construction (the desktop renderer is not a crate this workspace compiles, so ui/scripts/agents.test.mjs pins it: it folds an agents event through the window's own reducer and asserts each entry's note is held as sent, and it renders the real Agents view and asserts a finished row shows the note under its task, unchanged, and a working row shows none; make check-ui runs it)`

<a id="GROUND-4"></a>
### GROUND-4: give the goal judge the record since the goal was set

The judge's request gains one paragraph before the condition. It says how many commands ran and how many writes were made since the goal was set, and whether a command ran after the last write, or that no file was written. It says this is bravebot's own count and not something the agent said, and that it says nothing about what any command did or whether it succeeded.

A turn hands back its record however it ended, beside its outcome and decisions. The goal adds up the records of the turns since it was set and gives the total to the judge's request. The same holds for a one-shot run's goal.

- A turn already running when the goal was set is not counted. The record starts with the next turn.
- Turns while the goal is paused are counted, since the work is done whether or not it is judged.
- A stopped or failed turn is counted. Its writes are on disk all the same.
- A delegate's work counts where [GROUND-1](#GROUND-1) adds it.
- Lines you run yourself at the `!` prompt are not turns and are not counted.
- A new goal starts a new record. The record is dropped with its goal.

**Why.** The judge only rules a condition met when the conversation shows it ([GOAL-3](goal.md#GOAL-3)). Compaction can shrink the run that showed it to a sentence, or remove it. The count survives compaction. If the judge reads "No command ran after the last write" while the planner says the tests pass, it can answer `NOT MET`.

`verified-by: bravebot_agent::goal::the_judge_is_given_the_commands_and_writes_since_the_goal_was_set`
`verified-by: bravebot_agent::goal::the_judge_is_told_whether_a_command_ran_after_the_last_write`
`verified-by: bravebot_agent::turn::a_turns_outcome_carries_the_summary_of_its_work`
`verified-by: bravebot_tui::goals::the_record_adds_every_turn_the_goal_drives`
`verified-by: bravebot_tui::goals::a_turn_running_when_the_goal_was_set_is_not_counted`
`verified-by: bravebot_tui::goals::a_turn_while_the_goal_is_paused_is_counted`
`verified-by: bravebot_tui::state::tests::a_new_goal_starts_a_new_record`
`verified-by: bravebot_cli::running::a_goal_runs_judge_is_given_the_record_of_what_ran`

<a id="GROUND-5"></a>
### GROUND-5: the judge still decides

The verdict alone decides the goal. A `MET` ends it even if the record shows no commands. bravebot does not compare the record with the verdict, the condition or the reason.

**Why.** Overriding the judge would mean bravebot deciding what the condition means. Many conditions need no command at all. The record is evidence for the judge, not a rule.

`verified-by: bravebot_agent::goal::a_met_verdict_ends_the_goal_whatever_the_record_says`

<a id="GROUND-6"></a>
### GROUND-6: every new sentence is fixed text plus numbers

Every sentence this spec adds is fixed English with counts filled in, like the other sentences about a delegate and like bravebot's other messages to models. None holds any text from a report, an error, a file or a command. The one exception is the sentence of [GROUND-2](#GROUND-2) that names the paths a delegate wrote: each is a name the delegate typed to a file tool, and it is put in the sentence only after the driver's own check that it is plain (at most 200 bytes, of letters, digits and `.` `_` `-` `/` `+` `@` `=` `,` `~`), at most ten of them, each in backticks, the same bound [CHECKOUT-18](checkouts.md#CHECKOUT-18) uses for the paths it names. A name that fails the check is counted and not named.

**Why.** If a sentence carried text from what a delegate or a turn did, it could use that to talk to the planner or the judge. A name of that kind cannot: it is only a path the delegate typed to a file tool, bounded and made of plain characters, so it cannot carry a sentence.

No new row is needed in [LABEL-8](labels.md#LABEL-8). The counts are bravebot's record of its own actions, which [TURN-4](turns.md#TURN-4) already sends to the planner, and the names are the same kind of plain path [CHECKOUT-18](checkouts.md#CHECKOUT-18) already sends.

`verified-by: bravebot_agent::turn::the_note_for_a_finished_delegate_counts_its_commands_and_writes`
`verified-by: bravebot_agent::goal::the_record_put_to_the_judge_holds_no_path_and_no_command`

<a id="GROUND-7"></a>
### GROUND-7: a delegate's goal judge is given the delegate's own record

The judge of a delegate's goal ([DELEGATE-70](delegation.md#DELEGATE-70)) is given the same paragraph as [GROUND-4](#GROUND-4) gives a session's: how many commands the delegate ran and how many writes it made since it started, whether a command ran after the last write, and that the counts are bravebot's own and say nothing about what a command did. They are the counts of that delegate alone, which the driver already keeps for its note ([GROUND-1](#GROUND-1)), and not those of the planner or of any other delegate. Each judgement reads the totals so far.

**Why.** A delegate that says its tests pass and ran no command is the first case this spec names, and a goal that sends it back on the strength of its own sentence would settle it on the same claim. The verdict still decides ([GROUND-5](#GROUND-5)), and the sentence is fixed text and numbers ([GROUND-6](#GROUND-6)).

`verified-by: bravebot_agent::turn::the_judge_of_a_delegates_goal_is_given_that_delegates_own_counts`

## Out of scope

- Checking a processor's remark or a check's reason against the content. You already see the real diff, and the work would touch every interface for little gain.
- Compaction summaries and recalled facts.
- Whether a command succeeded. bravebot has the exit status, but what it means depends on the program.
- Understanding claims. Nothing parses "tests pass" in any language.
- Blocking or approving anything based on a count ([GROUND-5](#GROUND-5)).

## Known costs

- **A run line's writes are seen only inside the workspace tree.** A file written outside the workspace root or in a directory added by name is not counted. A file rewritten to the same length within the file system's time resolution is not seen. A tree of more than 100,000 files is not compared, and a line run there counts no write. The directories to skip are chosen by name, inside a git repository and outside one, and no `.gitignore` is read.
- **A line that writes into a skipped directory is a command and not a write.** A source file kept under `build`, `dist` or `vendor` is not seen.
- **A file changed by something else while a line runs is counted as that line's write.** Another worker delegate in the same workspace, a background job started earlier, an editor, another session or the person changing a file during the line is indistinguishable from the line changing it, so a line that only reads can be recorded as a write, and two lines that overlap can each count the same change.
- **A background job's comparison covers its whole run.** Its tree is listed when its line starts and again when its end is learned, so a change made in between by the planner's own write tools or by a foreground `run` line is counted for that call and again as the job's write, and one made by anyone else is counted as the job's. A job the session keeps is compared in the later turn that learns of its end, so a change made between the turns is counted there too.
- **A kept job that ends with the session is not counted.** No turn learns of its end, so no record takes its write.
- **A build that writes outside the skipped directories counts as a write.** Object files next to the sources, `.coverage`, `out/` and `bin/` are listed, so a line that produces them is a write and "a command ran after the last write" is false until another command runs.
- **A compromised delegate controls its own counts.** A delegate that read untrusted content picks how many commands and writes it makes, and how many of its writes land in the session directory, and the planner sees those numbers. The judge sees the first two. Each of those calls still passed a gate or a person. Kept checkout paths, which carry much more, already reach the planner.
- **A compromised delegate picks how long it runs.** The planner is told the delegate's duration in whole minutes ([DELEGATE-9](delegation.md#DELEGATE-9)), and a delegate that read untrusted content can stall or hurry to choose that figure. It is a count of minutes the driver measured, carries no text, and is the coarsest figure that still lets the planner estimate how long more delegates will take.
- **A write through a link that lands in the session's own directory is not counted**
  ([GROUND-1](#GROUND-1)), so it is hidden from the unbuilt-changes warning
  ([open-loops.md](open-loops.md#known-costs)).
- **A `run` line's write in the session's own directory is not counted at all.** The sentence of
  [GROUND-2](#GROUND-2) counts write calls there and cannot see what a program wrote, so a delegate
  that only ran a program that wrote there is said to have made none.
- **A command is not a test run.** `ls` counts as a command. The judge is told the count says nothing about what ran or how it went.
