---
id: CMD
title: Slash commands
status: normative
governs:
  - crates/tui/src/app.rs
  - crates/tui/src/app/copying.rs
  - crates/tui/src/app/directories.rs
  - crates/tui/src/app/opening.rs
  - crates/tui/src/app/records.rs
  - crates/tui/src/app/turns.rs
  - crates/tui/src/app/side_requests.rs
  - crates/tui/src/app/actions.rs
  - crates/tui/src/app/models.rs
  - crates/tui/src/app/session_commands.rs
  - crates/tui/src/app/keys.rs
  - crates/tui/src/app/mouse.rs
  - crates/tui/src/command_table.rs
  - crates/tui/src/picking.rs
  - crates/tui/src/skills.rs
  - crates/tui/src/caffeinate.rs
  - crates/tui/src/away.rs
  - crates/tui/src/init_command.rs
  - crates/tui/src/review_command.rs
  - crates/tui/src/commit_message_command.rs
  - crates/tui/src/help_command.rs
  - crates/tui/src/open_command.rs
  - crates/tui/src/prompt_files.rs
  - crates/tui/src/state/scheduling.rs
guards:
  - symbol: commands
documented-by:
  - docs/website/docs/reference/commands.md
  - docs/website/docs/customize/model.md
  - docs/website/docs/customize/effort.md
---

## Scope

A line beginning with `/` that this program acts on itself, in place of sending it anywhere. What
every one of them shares: where such a line may come from, when a line is one, and what happens to
the line once it is.

Not what any particular command then does. `/add-dir`, `/cd`, `/forget-trust` and `/status` are the
trust map's, in [trust-map.md](trust-map.md); `/compact` is [compaction.md](compaction.md)'s;
`/clear` begins a session, which is [sessions.md](sessions.md)'s; `/btw` asks something the
conversation never sees, and where its answer is drawn is [watching.md](watching.md)'s;
`/manifest` starts the other kind of run, which is [manifest.md](manifest.md)'s, and `/workflow run`
starts one from a recipe the person wrote, which is [recipes.md](recipes.md)'s. The `!` prompt is
a different surface entirely and is [shell-mode.md](shell-mode.md). `/copy` has no other spec to
belong to, so what it copies is CMD-11, and neither has `/caffeinate`, so what it holds is CMD-12. `/init` starts an ordinary turn, but the words that turn is given and
when it is refused are CMD-13. `/review` is the same kind of turn, and what it is given and what
it may not do are CMD-18. `/help` is the same kind of turn, given a question and
the name of the skill that carries the documentation, which is CMD-24, and `/changelog` shows text
this program carries and starts no turn, which is CMD-25. `/todos` prints the plan the session holds
and starts no turn, which is CMD-28. `/request` shows the request a turn built, which is
[TRACE-9](trace.md#TRACE-9)'s, and `/context` divides what it measured, which is CMD-19. `/open` is
the keyboard's way to what a click on a link in a reply does, and what it lists is CMD-30. `/issues` and `/prs` list the issues and pull requests the session has met,
which is CMD-31. `/sidebar` opens the checklist that turns the sections of the info panel on or off, and
starts no turn, which is CMD-32. The desktop window's menu items that stand in for `/compact`,
`/handoff`, `/bg`, `/rename`, `/clear`, `/branch` and `/resume` are CMD-34. `/best-of` runs one
task on several models, each in a checkout of its own, which is CMD-39.

**Skills are offered here, and are never commands.** A slash word is offered the skills a turn
starting now would advertise to the planner, beneath the commands at the start of a line and alone
after other words. Taking one writes `/name ` into the line and nothing else, so `/commit-style` is
still a prompt like any other sentence, and the planner is what fetches the skill it names.
[skills.md](skills.md) owns what a skill is and what each source is trusted for, and
[tools/load-skill.md](tools/load-skill.md) owns the fetch. CMD-7 says why no skill becomes a
command, and CMD-9 says what the box offers.

**An MCP server's prompts are offered here, and are never commands.** A prompt of a server this
session reached is a row of the list a slash opens, beside the skills. A line that starts with its
word is sent as the prompt it is, and the turn it starts fetches the prompt. CMD-26 says what a
line may hold and what the person is told, and [mcp.md](mcp.md) says what is labelled and why.

**Prompt files are looked up, and are never commands.** A slash word that names a file in the
person's own `~/.bravebot/prompts` is replaced in the box by the file's text, for the person to read
and send, and a `model` key opens the model picker on that model. CMD-17 says what the lookup reads
and what it never does.

The command to set a swarm board's target is local to the [live board](watching.md). Open it
with F6 by default, type the target and press Enter. No slash command sets it.

## Where a command may come from

<a id="CMD-1"></a>
### CMD-1: only a line a person typed into the box

A command is dispatched from a line a person typed into the input box and from nowhere else. Never a
line the planner produced, never text read out of a file, never anything a processor returned, never
a line reconstructed from a transcript. A model that writes `/clear` has written four characters, and
they reach a person's screen as four characters.

**Why.** Every command here decides something a turn is not allowed to decide on its own: which
directories are reachable, what the conversation consists of, which model thinks. The endorsement
is the keystroke, so the keystroke is the only thing that may produce one. Recalling an earlier
prompt is still a person's own line, so a recalled `/status` is a command again.

**An editor's available commands are a second place a command is read from** ([ACP-13](acp.md#ACP-13)).
Where the person turned on `acp.slashCommands`, the first text block of a `session/prompt` the editor
sent is read for a word of a closed list of two. It is the line the person typed in the editor's own
box, so it is the same kind of line as one typed here. Only that block is read: a later block, an
attachment, and any text of the planner, a tool or a transcript are not.

**A command that waited for a turn to end is carried out with no press behind it** (CMD-8), and it is
still this rule: what waited is the line the box held when somebody pressed Enter on it, and nothing
but that press puts anything in the queue.

`verified-by: by-construction (every dispatch site reads a line that came off the input box: the box's own key handler at rest, the same box's handler mid-turn for a word that does not wait, and the queue that handler put the line in for when the turn ends. No path carries model output, file content or processor output into any of them)`


<a id="CMD-2"></a>
### CMD-2: the whole word, and an argument only after a space

`/rename` is the command. `/renamed the parser` is a prompt, because the word is longer.
`what does /add-dir do` is a prompt, because the word is not the line. The bare word with nothing
after it is the command with an empty argument, answered by saying what it needs, or by doing what
the bare word means where it means something of its own, rather than by doing nothing quietly.
`/loop` on its own says what is repeating, which is [loop.md](loop.md)'s.

The same rule reads the editor's available commands ([ACP-13](acp.md#ACP-13)): the word is the
whole first word of the prompt's first text block, an argument follows a space, and `/statuses` is
text. The line is trimmed first, in the terminal and for the editor alike, by the one function
`bravebot_core::slash_word::argument_to`, so `/status` followed by a newline and ` /compact` are
commands in both.

**Why.** The set of words this program claims is taken out of the language a person can use to
talk to the planner, so it is claimed as narrowly as possible: asking how a command works must
stay a question. Prefix matching would have made `/add-dirs are useful` open a directory called
`s are useful`.

**`exit` and `quit` typed with no slash are not commands, and a line that is only one of them is
sent as the prompt it is, with a note under the box.** The first Enter on a trimmed line equal to
either word in any case sends it as it would any other prompt, and asks nothing of the person first.
While the turn it begins runs, the row under the box says that the line was sent as a prompt, that
Ctrl-C stops it and that `/exit` leaves. The note is drawn for a line the person typed in the box,
sent at once or queued behind a running turn and sent when that turn ends. A turn that a loop's tick,
a watch, a goal or a command begins carries no note, and neither does a line with anything else in it,
which includes two of these words sent together by Ctrl-Enter. In shell mode the line is a command
line (CMD-3) and runs at the first Enter, with no turn to say anything under. The row names Ctrl-C
first because a turn is running and the first press stops it ([INPUT-4](terminal-input.md#INPUT-4)).
`/exit` typed while the turn runs waits for the turn to end like every command in the second row of
the table in [CMD-8](#CMD-8). The row is short enough that any one permission mode name is still
drawn beside it on a terminal eighty columns wide.

**Why.** Other terminal agents leave on the bare word, so a person who types it may expect to leave,
and a turn that starts with nothing on the screen saying the line went to the model reads as an
interface that did not understand. Claiming the word would take it out of the language a person can
use to talk to the planner, and a question about leaving would stop being a question, so it stays a
prompt and the row says so. Holding the first Enter would add a step in front of a line that sends
at once, which no other prompt has. The line is the text of the person's own box, and what it
decides is only whether the note is drawn.

**A command the table gives no argument, typed with words after it, is a prompt, and it gets a note
under the box as well.** `/model gpt-5` opens no picker and sends the line, because the words after a
command that takes none are the person's own (CMD-17 for `/model`). The same holds for every row of
the command table whose argument column is empty, such as `/undo the last change`, `/exit now` and
`/lsp servers`, and a command added to the table with no argument is covered without a second list.
While the turn the line begins runs, the row under the box says that the line was sent as a prompt,
that Ctrl-C stops it and that the bare word runs the command. The note is drawn on the same terms as
the leave words' note: for a line the person typed in the box, sent at once or queued behind a
running turn and sent when that turn ends, and never for a turn a loop's tick, a watch, a goal or a
command begins, for a line sent together with another by Ctrl-Enter, or in shell mode, where the line
is a command line (CMD-3). It is drawn only where the first word is the whole command word: the bare
command runs the command, a command that takes an argument takes the words, `/undone` and `/models`
are longer words and so a prompt of the person's own words with no note, and `why is /model slow` has
a first word that is not a command. In English the note is as wide as the leave words' note, so any
one permission mode name is still drawn beside it, and the vi mode with it, on a terminal eighty
columns wide. The French note is wider, and where the parts of the line do not fit beside a note the
left side is cleared while it is up.

**Why.** A person who types a command and a name expects the command to act on the name, and a turn
that starts with nothing on the screen saying the line went to the model reads as an interface that
did not understand, and the person may cancel it before it answers. Two other routes were rejected.
Opening the picker for `/model gpt-5` and sending nothing would give a no-argument command an
argument that CMD-17 and the table say it does not take, for one command only. Making `/model <name>`
a command would apply the name without the look at the roster that the picker gives. The line is the
text of the person's own box, and what it decides is only which fixed note is drawn.

`verified-by: bravebot_tui::app::tests::commands_words::a_longer_word_starting_with_the_command_is_a_prompt`
`verified-by: bravebot_tui::app::tests::commands_words::an_argument_is_taken_only_after_the_whole_command_word`
`verified-by: bravebot_tui::app::tests::commands_words::a_prompt_containing_the_add_dir_command_is_still_a_prompt`
`verified-by: bravebot_tui::app::tests::commands_words::a_prompt_containing_the_status_command_is_still_a_prompt`
`verified-by: bravebot_tui::app::tests::commands_words::a_prompt_containing_the_cost_command_is_still_a_prompt`
`verified-by: bravebot_tui::app::tests::commands_words::a_prompt_containing_the_copy_command_is_still_a_prompt`
`verified-by: bravebot_tui::app::tests::commands_words::a_prompt_containing_the_clear_command_is_still_a_prompt`
`verified-by: bravebot_tui::app::tests::commands_words::a_prompt_containing_the_compact_command_is_still_a_prompt`
`verified-by: bravebot_tui::app::tests::commands_words::a_prompt_containing_the_model_command_is_still_a_prompt`
`verified-by: bravebot_tui::app::tests::commands_words::a_prompt_containing_the_theme_command_is_still_a_prompt`
`verified-by: bravebot_tui::app::tests::commands_words::a_longer_word_starting_with_theme_is_a_prompt`
`verified-by: bravebot_tui::app::tests::commands_words::a_prompt_containing_the_effort_command_is_still_a_prompt`
`verified-by: bravebot_tui::app::tests::commands_words::a_prompt_containing_the_advisor_command_is_still_a_prompt`
`verified-by: bravebot_tui::app::tests::commands_words::a_longer_word_starting_with_advisor_is_a_prompt`
`verified-by: bravebot_tui::app::tests::commands_words::a_prompt_containing_the_config_command_is_still_a_prompt`
`verified-by: bravebot_tui::app::tests::commands_words::a_longer_word_starting_with_effort_is_a_prompt`
`verified-by: bravebot_tui::app::tests::commands_words::a_prompt_containing_the_rename_command_is_still_a_prompt`
`verified-by: bravebot_tui::app::tests::commands_words::a_prompt_containing_the_exit_command_is_still_a_prompt`
`verified-by: bravebot_tui::app::tests::commands_words::the_bare_add_dir_command_is_still_the_command`
`verified-by: bravebot_tui::app::tests::commands_words::the_bare_rename_command_is_still_the_command`
`verified-by: bravebot_tui::app::tests::commands_words::a_prompt_containing_the_loop_command_is_still_a_prompt`
`verified-by: bravebot_tui::app::tests::commands_words::a_longer_word_starting_with_loop_is_a_prompt`
`verified-by: bravebot_tui::app::tests::commands_words::the_bare_loop_command_says_what_is_repeating`
`verified-by: bravebot_tui::app::tests::commands_words::a_prompt_containing_the_cd_command_is_still_a_prompt`
`verified-by: bravebot_tui::app::tests::commands_words::a_longer_word_starting_with_cd_is_a_prompt`
`verified-by: bravebot_tui::app::tests::commands_words::the_bare_cd_command_is_still_the_command`
`verified-by: bravebot_tui::app::tests::commands_words::a_prompt_containing_the_btw_command_is_still_a_prompt`
`verified-by: bravebot_tui::app::tests::commands_words::a_longer_word_starting_with_btw_is_a_prompt`
`verified-by: bravebot_tui::app::tests::commands_words::the_bare_btw_command_is_still_the_command`
`verified-by: bravebot_tui::app::tests::commands_words::a_prompt_containing_the_caffeinate_command_is_still_a_prompt`
`verified-by: bravebot_tui::app::tests::commands_words::a_longer_word_starting_with_caffeinate_is_a_prompt`
`verified-by: bravebot_tui::app::tests::commands_words::init_with_words_after_it_is_a_prompt`
`verified-by: bravebot_tui::app::tests::commands_words::a_lone_leave_word_is_sent_at_the_first_enter`
`verified-by: bravebot_tui::app::tests::commands_words::a_line_that_holds_more_than_a_leave_word_is_sent_without_the_mark`
`verified-by: bravebot_tui::app::tests::input_keys::the_keys_the_note_on_a_sent_leave_word_names_stop_the_turn_and_leave`
`verified-by: bravebot_tui::app::tests::commands_words::the_exit_command_leaves_on_the_first_enter_and_marks_nothing`
`verified-by: bravebot_tui::app::tests::commands_words::a_bare_leave_word_in_shell_mode_is_run_as_the_command_line_it_is`
`verified-by: bravebot_tui::state::tests::a_turn_begun_on_a_lone_leave_word_is_marked_and_one_on_any_other_line_is_not`
`verified-by: bravebot_tui::state::tests::the_prompt_after_a_marked_turn_does_not_inherit_the_mark`
`verified-by: bravebot_tui::state::tests::a_turn_that_begins_without_a_line_from_the_box_takes_down_the_mark`
`verified-by: bravebot_tui::state::tests::a_lone_leave_word_that_waited_in_the_queue_is_marked_when_its_turn_begins`
`verified-by: bravebot_tui::state::tests::leave_words_hurried_together_are_not_marked_and_one_hurried_alone_is`
`verified-by: bravebot_tui::render::tests::the_row_under_the_box_says_a_sent_leave_word_went_to_the_model_as_a_prompt`
`verified-by: bravebot_tui::render::tests::the_row_under_the_box_says_nothing_of_a_prompt_that_is_more_than_a_leave_word`
`verified-by: bravebot_tui::render::tests::the_note_on_a_sent_leave_word_leaves_the_permission_mode_on_an_eighty_column_row`
`verified-by: bravebot_tui::app::tests::commands_words::a_no_argument_command_given_words_is_sent_as_a_prompt_with_the_mark`
`verified-by: bravebot_tui::app::tests::commands_words::a_line_that_is_not_a_no_argument_command_given_words_is_sent_without_that_mark`
`verified-by: bravebot_tui::app::tests::commands_words::a_no_argument_command_given_words_in_shell_mode_is_run_as_the_command_line_it_is`
`verified-by: bravebot_tui::state::tests::a_turn_begun_on_a_command_given_words_is_marked_and_one_on_any_other_line_is_not`
`verified-by: bravebot_tui::state::tests::the_prompt_after_a_command_marked_turn_does_not_inherit_the_mark`
`verified-by: bravebot_tui::state::tests::a_turn_that_begins_without_a_line_from_the_box_takes_down_the_command_mark`
`verified-by: bravebot_tui::state::tests::a_command_given_words_that_waited_in_the_queue_is_marked_when_its_turn_begins`
`verified-by: bravebot_tui::state::tests::command_lines_hurried_together_are_not_marked_and_one_hurried_alone_is`
`verified-by: bravebot_tui::render::tests::the_row_under_the_box_says_a_command_given_words_went_to_the_model_as_a_prompt`
`verified-by: bravebot_tui::render::tests::the_row_under_the_box_says_nothing_of_a_line_that_is_not_a_command_given_words`
`verified-by: bravebot_tui::render::tests::the_note_on_a_command_given_words_leaves_the_permission_mode_on_an_eighty_column_row`


<a id="CMD-3"></a>
### CMD-3: in shell mode the line is a command line, not a command

With the `!` mode armed, `/status` is a program somebody may have and is run as one. Nothing is
offered for completion there either, since `/usr/bin/env` is a path. A turn running changes none of
that: the line is still a command line, so nothing about it is answered as a command and nothing
about it is sent as a prompt. It waits for the turn the way a command waits (CMD-8), drawn under the
box behind the `!` the scrollback echoes one behind, and when the queue reaches it, it is run. The
mode is left behind as the line is taken, since the mode lasts one command line whether that line
ran at once or waited.

**Why.** The mode is how a person says which of the two they meant, and it is the more specific
statement of the two. Completing in it would rewrite the line under somebody typing a path.

A turn begins with no press behind it, from a loop's tick or a watch firing, so the mode is armed
mid-turn over a line that was typed at rest to be run. What the press may never do there is hand
that line to the turn: `echo pwned` reaching the planner as a sentence somebody said is the one
reading of the keystroke nobody asked for.

`verified-by: bravebot_tui::app::tests::commands_words::a_slash_command_in_shell_mode_is_a_command_line`
`verified-by: bravebot_tui::app::tests::commands_words::shell_mode_offers_no_completions`
`verified-by: bravebot_tui::app::tests::commands_words::a_shell_line_is_not_taken_for_a_command_while_a_turn_runs`
`verified-by: bravebot_tui::app::tests::commands_words::a_command_line_is_not_sent_to_the_running_turn`
`verified-by: bravebot_tui::app::tests::commands_words::the_command_line_queued_while_a_turn_ran_is_run_when_the_turn_ends`
`verified-by: bravebot_tui::app::tests::commands_words::queueing_a_command_line_leaves_shell_mode`
`verified-by: bravebot_tui::app::tests::commands_words::a_queued_command_line_is_not_what_the_turn_took`
`verified-by: bravebot_tui::app::tests::commands_words::a_prompt_queued_behind_a_command_line_is_sent_once_it_has_run`
`verified-by: bravebot_tui::app::tests::commands_words::a_queued_command_line_comes_back_to_the_box`
`verified-by: bravebot_tui::shell_mode::a_waiting_command_line_is_drawn_behind_the_marker`

## What a command does to the line

<a id="CMD-4"></a>
### CMD-4: a command is never sent as a prompt

The line comes off the box and nothing enters the conversation. A session asked to shorten itself
must not answer by talking about shortening itself, and a session asked to clear must not answer
by asking what to clear.

That a command may go on to start a request of its own is a separate thing: `/compact` sends a
conversation to be summarised, which [compaction.md](compaction.md) governs, `/btw` sends a copy of
the conversation with a question on the end of it, which [watching.md](watching.md) governs, and
`/model` reaches the network to list models. `/plan <task>` starts a turn, and what that turn is sent
is the task after the word, which [permission-modes.md](permission-modes.md) governs. None of them sends
the typed line.

`verified-by: bravebot_tui::app::tests::commands_words::typing_the_status_command_reports_rather_than_prompting`
`verified-by: bravebot_tui::app::tests::commands_words::typing_the_cost_command_reports_rather_than_prompting`
`verified-by: bravebot_tui::app::tests::commands_words::typing_the_copy_command_copies_the_latest_reply_rather_than_prompting`
`verified-by: bravebot_tui::app::tests::commands_words::typing_the_clear_command_starts_a_new_session`
`verified-by: bravebot_tui::app::tests::commands_words::the_compact_command_asks_for_a_summary_rather_than_being_sent`
`verified-by: bravebot_tui::app::tests::commands_words::the_add_dir_command_carries_its_directory`
`verified-by: bravebot_tui::app::tests::commands_words::typing_the_model_command_opens_the_picker`
`verified-by: bravebot_tui::app::tests::commands_words::typing_the_theme_command_opens_the_picker`
`verified-by: bravebot_tui::app::tests::commands_words::the_theme_command_carries_its_name`
`verified-by: bravebot_tui::app::tests::commands_words::typing_the_effort_command_opens_the_picker`
`verified-by: bravebot_tui::app::tests::commands_words::typing_the_config_command_opens_the_panel`
`verified-by: bravebot_tui::app::tests::commands_words::the_effort_command_carries_its_level`
`verified-by: bravebot_tui::app::tests::commands_words::typing_the_exit_command_quits`
`verified-by: bravebot_tui::app::tests::commands_words::the_loop_command_sends_what_is_left_after_the_interval`
`verified-by: bravebot_tui::app::tests::commands_words::the_cd_command_carries_its_directory`
`verified-by: bravebot_tui::app::tests::commands_words::the_btw_command_carries_its_question`
`verified-by: bravebot_tui::app::tests::remainder::the_checkouts_command_lists_and_removes_by_number`
`verified-by: bravebot_tui::app::tests::commands_words::a_command_typed_while_a_turn_runs_is_not_sent_as_a_prompt`


<a id="CMD-5"></a>
### CMD-5: the argument is taken verbatim

Whatever followed the space, spaces and all, with the surrounding whitespace trimmed and nothing
else done to it. A leading `~` is expanded only as a whole first segment, so a directory whose own
name begins with a tilde is not a home-relative path. Nothing shortens it, splits it, or asks the
planner what it meant.

A marker standing for something staged beside the line is the exception, and only where the command
cannot carry what it stands for: it is put back before the argument is taken, a picture to words
([pasting.md](pasting.md#PASTE-6)) and a dropped file to its name
([dropping.md](dropping.md#DROP-4)). Where the argument is sent, which is `/btw`, `/manifest` and
`/loop`, a marker the request can carry stays in it as it was typed and what it stands for goes with
it, which is this rule rather than an exception to it. `/workflow` sends nothing and keeps the
marker as well, so that it can refuse the line ([RECIPE-14](recipes.md#RECIPE-14)).

A file dropped on a `/btw` typed while a turn runs is refused and not carried, because reading it
records a rule in the map the turn is answering into (CMD-8). That refusal is pinned by the test
named below. The tests of a waiting line that carries a dropped file use `/manifest`, which still
waits during a turn.

**Why.** The argument is what the command acts on: a directory that becomes trusted, a name a
session is stored under. A person is taken to have endorsed exactly the characters they typed, so
exactly those characters have to arrive.

`verified-by: bravebot_tui::app::tests::commands_words::the_rename_command_carries_the_whole_name`
`verified-by: bravebot_tui::app::tests::commands_words::the_add_dir_command_carries_its_directory`
`verified-by: bravebot_tui::app::tests::commands_words::the_add_dir_close_command_carries_the_directory_to_close`
`verified-by: bravebot_tui::app::tests::commands_words::the_cd_command_carries_its_directory`
`verified-by: bravebot_tui::app::tests::commands_words::the_btw_command_carries_its_question`
`verified-by: bravebot_tui::app::tests::loops_and_goals::a_session_can_ask_for_a_manifest_run`
`verified-by: bravebot_tui::app::tests::remainder::a_tilde_is_expanded_only_as_a_whole_first_segment`
`verified-by: bravebot_tui::app::tests::pasting::a_picture_pasted_into_a_question_goes_with_it`
`verified-by: bravebot_tui::app::tests::pasting::a_picture_a_command_line_named_is_carried_out_as_words_rather_than_as_its_marker`
`verified-by: bravebot_tui::app::tests::dropping::a_picture_dropped_onto_a_question_goes_with_it`
`verified-by: bravebot_tui::app::tests::dropping::a_file_dropped_onto_a_command_line_is_carried_out_as_its_name`
`verified-by: bravebot_tui::app::tests::commands_words::btw_with_a_dropped_file_beside_a_turn_is_refused`
`verified-by: bravebot_ui_bridge::asking_aside::a_picture_pasted_on_a_btw_at_rest_goes_with_the_question_and_not_into_the_exchange`
`verified-by: bravebot_ui_bridge::asking_aside::a_picture_dropped_on_a_btw_at_rest_goes_with_the_question`
`verified-by: bravebot_ui_bridge::asking_aside::a_text_file_dropped_on_a_btw_is_its_name_in_the_question`
`verified-by: bravebot_ui_bridge::asking_aside::a_btw_with_a_dropped_file_beside_a_turn_is_refused`
`verified-by: by-construction (the desktop renderer is not a crate this workspace compiles, so ui/scripts/aside-command.test.mjs asserts that a /btw sends the pictures pasted and the pictures or PDFs dropped on its line as grant ids and a dropped text file as its marker and name, and ui/scripts/drops.test.mjs asserts that the main process forwards a session.btw with only the paths its grants name and no picture or path the window named; make check-ui runs both)`


<a id="CMD-6"></a>
### CMD-6: the set is written down once

One table names every command, its argument, its one-line description and whether it waits for a
turn in flight, and each name is a single constant the one place that dispatches matches on. The
completion list's command rows, Tab and the arrows all read the table, and so do the arms that
carry out or queue a command typed mid-turn (CMD-8), so typing `/` lists every command with what it
does and narrowing, queueing and dispatching all work on one set. The skill rows beneath them read the set a turn would advertise
(CMD-9), and no key on one dispatches anything.

Where the room under the box holds fewer rows than the list, the list scrolls: the row under the
cursor is always drawn, the list moves only as far as the cursor needs, and Down reaches the last
item. The rows drawn are the rows a press can pick, as [mouse.md](mouse.md) describes.

**Why.** A word written down in more than one place is a word that is renamed in one of them,
leaving the rest advertising something that no longer works, which a person discovers by typing
it.

`verified-by: bravebot_tui::app::tests::commands_words::compacting_is_offered_while_a_command_is_being_typed`
`verified-by: bravebot_tui::app::tests::commands_words::the_config_command_is_offered_like_every_other`
`verified-by: bravebot_tui::app::tests::commands_words::every_command_in_the_table_dispatches`
`verified-by: bravebot_tui::render::tests::a_slash_offers_every_command_and_what_it_does`
`verified-by: bravebot_tui::command_table::the_mcp_hint_names_every_subcommand_the_usage_message_names`
`verified-by: bravebot_tui::app::tests::completions::the_list_under_the_box_scrolls_to_keep_the_cursor_drawn`


<a id="CMD-7"></a>
### CMD-7: a command name is written in this program, never read from a directory

The set is fixed when this program is built. No name is enumerated from disk, from a project, or
from anything a person installed, and nothing a turn produced can add to it, remove from it, or
change what one of them does.

**Why.** This is what makes the surface small enough to reason about, and it is why no skill is a
command. A skill's name is content: it is written by whoever wrote the skill, and the rule that an
untrusted skill is counted rather than named exists because such a name can be composed to read
like an instruction on a person's screen. The skill rows CMD-9 draws beside the commands answer
each part of that without adding a word here:

- Only a skill a turn would advertise is offered, read through the same trust gate, so a skill
  from a project nobody trusts is never drawn, and nothing reaches the screen that the planner is
  not already shown.
- Each row says whether it came from the project, the person's own directory or this program, so
  none is drawn as though this program had written it.
- Taking one writes a prompt naming it, never a command line. A name a command claims, or one
  holding a space or a control character, is never a row, so no key on a skill row reaches a line
  that decides something.

`/loop` is the one name a command and a skill share. The word is a string literal in this table
like every other command, and the skill it shares a name with is one written into this program
too, so nothing about either came from a directory. A skill somebody installs still has no line
here, whatever it is called, and installing one called `loop` shadows the built-in body without
touching this table. Neither is a skill row, since the command claims the name.

`/agent` is how definitions are reached, and they get no rows at all. The word is a literal in
this table, and the definition it runs is an argument on the line, compared against the set the
session resolved and never added here, however many definitions a machine holds
([addressing-a-definition.md](addressing-a-definition.md)).

A prompt of an MCP server (CMD-26) does not add to the set either. Its word is offered as a skill's
is and written into the box as a prompt, and what runs it is the turn the sent line starts, so no
dispatch in the box reads a word a server chose.

A prompt file (CMD-17) does not add to the set either. A name is looked up in one directory when
Enter is pressed on a line that starts with it, and is never listed, drawn as a row, or allowed to
claim a word the table holds.

`verified-by: by-construction (the table is an array of string literals fixed at compile time, and no directory listing, configuration value or turn output reaches it)`


<a id="CMD-8"></a>
### CMD-8: while a turn runs the word waits, unless it touches nothing the turn holds

A command typed while a turn is in flight is one of two kinds, and a column of the table says which.

| Kind | Commands | Enter mid-turn |
|---|---|---|
| touches nothing the turn holds | `/cost`; `/context`; `/lsp`; `/open`; `/limit` in every form; `/status`; `/copy`; `/export`; `/rename`, `/issue` and `/pr`; `/issues` and `/prs`; `/note`; `/forget-trust`; `/sandbox` in every form; `/model` and `/model session`, `/theme`, `/effort` and `/effort session`, and `/variant` in every form; `/config`; `/language` in every form; `/crash-reports` in every form; `/advisor`, `/image-model` and `/style` in every form; `/watch` in every form but the one that arms a watch on a path ([FSWATCH-13](file-watches.md#FSWATCH-13)); `/jobs` in every form; `/outputs`; `/sessions`; `/panel`; `/layout`; `/sidebar`; `/diff`; `/todos`; `/caffeinate`; `/voice` in every form; `/redraw`; `/thinking`; `/request`; `/changelog`; `/btw <question>`, which asks over the exchange the turn last sent and holds nothing the turn holds; `/loop` and `/goal` in every form but the one that starts a loop or sets a goal; `/schedule` alone and `/schedule list`, `pending` and `history`; `/mcp` alone and `/mcp list` | carried out as it is typed |
| everything else | every other command, `/workflow` in every form, `/loop <interval> <prompt>`, `/goal <condition>`, `/best-of <models...> -- <prompt>`, every other form of `/schedule` and every other form of `/mcp` | waits for the turn to end |

`/layout` is carried out as it is typed so that it can refuse while a turn runs, which it does with a
line saying why and nothing ended. It is never queued, because a layout opened after the turn ended would
change the screen with nothing typed ([BOT-17](bots.md#BOT-17)).

A command that reads or ends something, or that changes only how the screen is drawn, what the
box edits in or what a later start reads (`/theme`, `/config`, `/language` and `/crash-reports`), goes ahead of every line already waiting, and a line behind
it stays where it was. The exception is a line of the same command already waiting, which it waits
behind: `/loop stop` typed after a waiting `/loop 5m check the deploy` would find no loop to stop
and the loop would start after it, so two lines of one command are carried out in the order they
were typed. `/loop` waits behind a waiting `/after` as well, since that takes the slot a loop takes.
A `/schedule` that only reads (`list`, `pending`, `history` and the bare word) waits behind a waiting
`/schedule` that writes, as `/loop stop` waits behind `/loop 5m ...`: a `list` typed after a waiting
`add` would otherwise answer without the entry the person typed first. A `/mcp` that only lists (the
bare word and `list`) waits behind a waiting `/mcp` in the same way, since the waiting line is one that
starts, turns off or removes a server and the list would otherwise answer without its result. Which
form a `/mcp` is depends on the words the person typed after it and on nothing a server sent: the
bare word and `list` alone are the list, so `/mcp listing` and `/mcp list weather` wait. Where this
section names a waiting `/mcp` as a line that holds another back or leaves it alone, it is one of the
forms that wait.
A command that changes what the session keeps, `/rename`, `/note`, `/issue`, `/pr`,
`/forget-trust`, `/sandbox`, `/model`, `/effort`, `/variant`, `/advisor`, `/image-model` or `/style`, is carried out as it is
typed unless a line waiting ahead of it could change what it acts on, and otherwise waits behind
that line, so it lands where it was typed: `/rename` ahead of a waiting `/clear` would name the
session `/clear` leaves, `/forget-trust` ahead of a waiting `/cd` would forget the directory `/cd`
leaves, and `/effort` ahead of a waiting prompt would change the level that prompt was typed under.
`/effort session` and `/effort session <level>` are `/effort` for this: each waits behind the lines
`/effort <level>` waits behind and is carried out as it is typed behind any other line, and a line
that waited is read by the parse a line typed at rest is read by ([CMD-35](#CMD-35)).
Which lines could change what a command acts on depends on the command. A `/sandbox` line in any
form waits only behind a line typed before it, and it sets nothing but the sandbox mode
([SANDBOX-22](sandboxing.md#SANDBOX-22)), so it holds back no command but another `/sandbox`:
`/note` typed behind a waiting `/sandbox off` is carried out as it is typed, and `/sandbox strict`
typed behind it waits, since the mode typed last is the one the person means to end in. `/issue` and
`/pr` act on the link the record holds ([PANEL-12](info-panel.md#PANEL-12)), which only a line that
starts another record, switches to one or leaves this one changes: `/clear`, `/handoff`, `/branch`,
`/resume`, `/bg` and `/exit`. Behind any other waiting line, a prompt and a command line included,
they are carried out as they are typed. `/model`, `/effort`, `/variant`, `/advisor` and `/image-model` act on what a request is
built with. A prompt reads it, and so does every command that sends a request or leaves for another
session, and the five hold one another back, since the level a model reads and the names `/variant` takes depend on the model. A
command line, `/clear`, `/undo`, `/rewind`, `/hunks`, `/memory`, `/unfinished`, `/reach`, `/branch`, `/add-dir`,
`/cd` and `/mcp` read none of it and change none of it, nor does a waiting `/rename`, `/note`,
`/style`, `/forget-trust`, `/issue`, `/pr` or `/sandbox`, so behind any of those the five are
carried out as they are typed. `/rename` and `/note` act on the name and the notes the record holds. A
note is stamped with the turn count it is typed at, and a rename gives up every rewind point and is
undone by the commands that put one back, so a line that begins a turn changes what they act on:
every prompt, every command that sends a request or begins a turn, `/clear`, `/undo`, `/rewind`,
`/hunks`, `/cd`, `/compact`, `/handoff`, `/branch`, `/resume`, `/bg` and `/exit` hold them back, and
they name it. A command line adds to the conversation and saves the record with the notes and the name
it already holds, and `/add-dir`, `/memory`, `/unfinished`, `/reach`, `/mcp`, `/style`, `/forget-trust`, `/issue`,
`/pr`, `/sandbox`, `/model`, `/effort`, `/variant`, `/advisor` and `/image-model` write neither, so behind any of those, and
behind a waiting `/note` for `/rename` and a waiting `/rename` for `/note`, they are carried out as
they are typed. A `/note` typed behind a waiting `!make` is written at once and stamped with the turn
the running turn is. `/style` acts on the pick that every turn reads when it is built and on the
person's own style files its name is looked up among, which a program cannot write. A file is read
only where its path does not land in the reach the workspace holds: the root, the directories added,
the checkouts the session kept and the paths programs were let reach. A prompt, every command that
begins a turn, and `/clear`, `/cd`, `/add-dir`, `/reach`, `/branch`, `/handoff`, `/resume`, `/bg`
and `/exit` hold it back, since each moves or ends that reach or leaves for another session, and it
names the line. A command line and `/compact`, `/btw`, `/recap`, `/memory`, `/unfinished`, `/undo`, `/rewind`,
`/hunks`, `/mcp`, `/after`, `/rename`, `/note`, `/forget-trust`, `/issue`, `/pr`, `/sandbox`,
`/model`, `/effort`, `/variant`, `/advisor` and `/image-model` do not, so behind any of those it is carried out as it is typed:
`/undo`, `/rewind` and `/hunks` put back files the workspace resolves and move no reach, `/mcp`
starts or ends a server confined so that it cannot write under `~/.bravebot`, and `/after` arms a
prompt that goes out when its delay is up and sends nothing now, so a style typed after it is the
one the turn it sends is built with. The project's own style names are the list held when the line
was typed and the turn reads the pick under its own trust map, so a rewind that changes the map or
the files under the root does not change which names `/style` takes. `/forget-trust` acts on the answer kept about the working directory
and the git worktree around it ([TRUST-24](trust-map.md#TRUST-24)). A prompt and a command line can
run a program that makes the `.git` entry that moves which root is around the directory, a line that
starts a session here reads the answer, and one that moves the directory or leaves the session
changes what is withdrawn, so all of those hold it back, as do `/mcp`, `/undo`,
`/rewind` and `/hunks`, which have not been shown unable to make or remove the `.git` entry. A rewind
removes what a file tool wrote, which may be a `.git` entry written into an added directory that
holds the working directory, and a server `/mcp` starts may write the directory its declaration
names. Behind
`/compact`, `/btw`, `/recap`, `/memory`, `/unfinished`, `/add-dir`, `/reach`, `/branch`, `/after`, `/rename`, `/note`, `/style`,
`/issue`, `/pr`, `/sandbox`, `/model`, `/effort`, `/variant`, `/advisor` and `/image-model` it is carried out as it is typed:
`/after` arms a prompt that goes out when its delay is up and runs nothing now, so the turn it sends
runs under the answer as `/forget-trust` left it whichever of the two is carried out first.
`/add-dir` and `/reach` start no program and move neither the working directory nor the root. The first
opens or closes a directory and a rule in the session's own trust map, and the second writes the
reach record or the workspace's list of paths programs may reach, and neither writes a file the
answer is kept in or makes a `.git` entry, so `/forget-trust` withdraws the same answers before them
as after them. `/branch` copies the session's record and goes on in the copy, forgets the in-session
answers no record keeps and ends the paths programs were let reach. It starts no program, leaves the
working directory where it is and neither reads nor writes the file the answer is kept in or a `.git`
entry, so it withdraws the same answers before it as after it. A
command carried out as it is typed comes off the box and is remembered in the prompt history as it
is at rest: as the words typed, with a folded paste put back to its words, and as the `/agent` line
a pick addresses. Up and Ctrl-R bring it back, and Enter on it is a command again (CMD-1). A command
that waits is remembered when it is typed and not again when it is carried out. What it says goes into the transcript as it is said, so it scrolls with the turn's own
entries and the rest of the history, and it stays there once the turn has ended. Ctrl-Enter on one stops nothing: the command is already done,
and stopping the turn would send the prompts waiting behind it, which nobody asked to hurry.

A command that waits is taken off the box and joins the lines waiting for the turn to end, exactly
as a prompt does: the box clears, the history remembers it, and it is drawn under the box marked as
waiting. It says why it waits, in a line held under the turn as a command's answer is: it acts on
what the turn holds or starts a turn of its own, or it waits behind a line typed before it so that it lands where
it was typed. The line names the command, and for `/mcp` also the first word typed after it
(`/mcp reconnect`), because only some forms of `/mcp` wait and the line says which one does. A command that waits behind a line
names the first line waiting that holds it back: a command as it was typed, such as `/clear`, and
`the prompt before it` or `the shell line before it` where that line is not a command. Its mark
under the box says the same in place of `carried out after this`, as `after /clear`, where the
row has the width for it, and is left as it was for a command that waits for the turn on its own
account, since the lines ahead of that one are not why. What it waits for is different. It is never offered to the turn in flight, so nothing about
it reaches the planner, and when the queue reaches it, it is carried out rather than sent. The queue
is drained in the order the lines were typed, so a command behind a prompt waits for that prompt's
turn.

Neither kind is offered to the turn in flight. Which lines are commands is CMD-2's rule and nothing
narrower, so a sentence mentioning a command is a prompt mid-turn as it is at rest, and a word the
table gives no argument is a prompt with anything after it. A compaction, an aside asked with no
turn running and the other loops that share the working status are not a turn, and every command
typed during one waits. A `/btw` typed during a turn is the exception: it is asked beside the turn
on a thread of its own over the exchange the turn published with its latest request, over the
turn's own file authority and with no sign-in, so it holds nothing the turn holds and no command
waits for it. Typing it puts one line in the transcript that says the question is out and names
the key that opens its answer. The answer is a row of the agents list, with a line that says so, and
does not open the view ([WATCH-19](watching.md#WATCH-19)). A second `/btw` is refused while one is
out, a file dropped on it is refused, a `/btw` typed before the turn has sent a request says there
is nothing to read yet, nothing is saved or closed for it, and a stop of the turn ends the question.
A turn that ends any other way does not: the question is answered between turns, as the row and the
line it would have been, and the record is written again for the row. A prompt or command waiting in
the queue does not hold a `/btw` back: it is asked at once and the waiting lines stay where they
were. Only a `/btw` already waiting holds a later one back, as a waiting line of the same command
does for any command. A click on a row of the info panel that
stands for one of these commands is carried out by the same rule ([MOUSE-29](mouse.md#MOUSE-29)).

**`/btw` in the desktop app.** The desktop composer takes `/btw <question>` typed on Enter, on the
key that queues a line and on the key that interjects one, and sends it to the bridge as
`session.btw`, never as a prompt or an interjection. At rest it is asked over the session's exchange
as the terminal asks it. While a turn runs it is asked at once, beside the turn, over the exchange
the turn published with its latest request and the turn's own file authority, and lines already
queued stay where they were. The bridge refuses it in the terminal's cases: an empty question, a
second question while one is out, a file dropped on it beside a turn, and a turn that has not sent a
request yet. The window draws each refusal as an error note in the bridge's words and puts the line
back in the composer. Stopping the turn stops the question. A turn that ends any other way leaves it
out, and its answer is kept and the record written again once the turn has released the session.
Where the answer is read in the window is [WATCH-19](watching.md#WATCH-19)'s.

**`/manifest` in the desktop app.** The desktop composer takes `/manifest <task>` typed on Enter, on
the key that queues a line and on the key that interjects one, and sends it to the bridge as
`manifest.run` with the session, the task and the model, never as a prompt or an interjection. The
task is drawn as the run's task row, which is not a prompt: it has no ordinal, cannot be forked from
and is not exported. While a turn or another run is in flight the line waits in the queue as
`/schedule` and `/recap` lines do, and starts once the session is free. `/manifest` alone sends
nothing and says that a manifest run needs a task to plan. A line with files on the paperclip or
items staged on it is refused and put back in the composer, since the bridge takes no files on a
run, so the file has to be named in the task. Any other refusal from the bridge takes the task row
back off and is drawn as an error note in the bridge's words. The run itself is
[manifest.md](manifest.md#MANIFEST-9)'s. Chat › Plan and Run…, which has no shortcut, stands in
for typing the word: it is offered while a chat is open, no turn runs and no trust question waits,
with the composer empty or not. It writes `/manifest ` into an empty composer, or turns the draft
already typed into `/manifest <draft>`, puts the caret in the composer and sends nothing, so the
line starts a run only once the person sends it.

**The commands that rewrite the conversation or the workspace wait.** `/clear`, `/compact`,
`/undo`, `/rewind`, `/cd`, `/add-dir` and `/exit` are not carried out while the turn runs, and do
not stop it: stopping a turn costs the work it has done, and a person who typed a command did not
ask for that. Each says why it waits, and Ctrl-Enter on one stops the turn and carries the command
out, as it does for a waiting prompt, since that press is the person asking for it to be hurried. A
turn stopped that way gives its prompt back to the box when it recorded nothing. `/exit` typed
beside a running turn waits for the turn to end like the others and does not stop it. Whether it
should end the session at once is open ([#3473](https://github.com/brave/bravebot/issues/3473)).

**Why the second kind waits.** Enter mid-turn already means the line waits, and that is what a
person pressing it expects of a line they type. What the queue must not do is send a command: a line
waiting there used to be a prompt like any other, and the running turn takes those at its next round
boundary, so a queued `/clear` asked the planner what to clear. Carrying one of these out as it is
typed is no better. Each acts on the conversation, the workspace, the terminal or the network, and
the turn holds all four, so it would change what the turn is running under. Starting a loop or
setting a goal is in this kind for the same reason: `/loop 5m check the deploy` sends its first tick
at once, and a second turn may not begin while one is in flight, while a goal set mid-turn would
have the turn in flight judged against a condition it was never sent with.

**Why the first kind does not.** A loop, a goal, a watch and the spend so far are the session's own,
and the turn holds none of them, so reading or ending one changes nothing the turn is using. The
moment these are wanted is mid-turn: a person who has seen enough of a loop types `/loop stop` while
its tick runs, and an ending carried out after that tick would cost them the next one too if the
queue held a prompt. What a tick asks for once its loop is gone is
[loop.md](loop.md#LOOP-11)'s. The rest of the kind changes what the session keeps and the turn
does not read:

- **`/rename`.** The turn is handed the record's id, and the record is written after the turn
  under whatever name the session has by then. The rename gives up every rewind point
  ([SESSION-19](sessions.md#SESSION-19)), the one the running turn opened among them. `/rename`
  with no name renames nothing and gives up none.
- **`/note`.** The note is written to the record at once, on the turn that is running, and the turn
  is handed nothing ([SESSION-36](sessions.md#SESSION-36)). It gives up no rewind point, since no
  point holds a note. `/note` with no text records nothing: it lists the notes the session holds, or says what it needs when it holds none.
- **`/issue` and `/pr`.** The record is written after the turn with whatever links the session has
  by then, and no turn reads them ([PANEL-12](info-panel.md#PANEL-12)).
- **`/forget-trust`.** What it takes back is the answer kept for the next session in the directory
  ([TRUST-24](trust-map.md#TRUST-24)). The turn runs under the map this session opened with, which
  the command leaves alone.
- **`/model`.** A turn is sent with the model in force when it begins and does not read the choice
  again, so a model picked mid-turn is the next turn's, whether it was picked with the bare word or
  with `/model session`. The turn is still compared with the model
  it was sent with when it ends, and not with the one picked meanwhile. What `/status` and the
  footer name, and the window the context gauge is read against, are the model picked from the
  moment it is picked, since the next request is the one that has to fit.
- **`/theme` and `/effort`.** A theme changes only how the screen is drawn. A turn is sent with the
  level in force when it begins and does not read it again, so a level set mid-turn is the next
  turn's, whether it was set with `/effort <level>` or with `/effort session <level>`. A ChatGPT
  account is sent the level its session began with, so a level recorded there applies from the next
  session and one set with `/effort session` applies from `/clear`
  ([CHATGPT-10](chatgpt-sign-in.md#CHATGPT-10)).
- **`/language`.** It saves the language the interface is read in from the next start, and the
  catalog is chosen once, so nothing the turn holds or the screen draws changes
  ([LOCALE-8](localization.md#LOCALE-8)).
- **`/crash-reports`.** It reads whether crash reports are on, and `on` or `off` writes
  `crashReports` in the person's own settings file, which only a later start reads. The turn holds
  nothing that reads the key, and the crash hook is installed once at start, so nothing the turn
  holds changes ([CRASH-13](crash-reports.md#CRASH-13)).
- **`/config`.** It picks the style the box edits in. The turn does not read it. The keys that stop
  the turn do, so with vi's style chosen Escape reaches the turn only once the box has no use for
  it ([INPUT-24](terminal-input.md#INPUT-24)).
- **The pickers.** The bare word of `/model`, `/theme`, `/effort` and `/config`, and `/model session` and `/effort session`, opens a list. While a turn
  runs the list is a mode of the session and not a loop of its own, so the turn goes on being drawn
  and asked about. The list takes every key the box would have taken, is drawn over the frame with
  the turn still drawn behind it, and is left with Escape or Ctrl-C, which stop nothing. A question
  the turn asks takes the screen for as long as it is open, and the list is there again once it is
  answered. The theme under the cursor is in force while the list is open, and Escape puts back the
  one that was. A row taken is carried out as a name typed is, and what it says goes into the
  transcript as it is said. A list still open when the turn ends stays open and takes the next key. The roster `/model`
  lists is asked for on a thread of its own, so the list is drawn the moment the word is entered,
  at rest and mid-turn, with a line saying the models are loading. The rows are taken on the first
  pass after the endpoints answer. What is typed in the meantime narrows them, and Enter chooses
  nothing until they have arrived. A listing that fails closes the list, leaves the model as it
  was and says why.

  `verified-by: bravebot_tui::app::tests::commands_mid_turn::the_model_command_opens_its_picker_before_the_listing_has_arrived`
  `verified-by: bravebot_tui::app::tests::commands_mid_turn::model_session_typed_mid_turn_opens_its_list_in_the_this_session_scope`
  `verified-by: bravebot_tui::app::tests::commands_mid_turn::a_session_only_model_picked_mid_turn_applies_from_the_next_turn`
  `verified-by: bravebot_tui::app::tests::commands_mid_turn::effort_session_typed_mid_turn_opens_its_list_in_the_this_session_scope`
  `verified-by: bravebot_tui::app::tests::commands_mid_turn::a_session_only_level_picked_mid_turn_applies_from_the_next_turn`
  `verified-by: bravebot_tui::app::tests::commands_mid_turn::a_listing_that_fails_after_the_picker_opened_closes_it_and_says_why`
- **`/sandbox`.** It sets the mode the programs `run` starts are held to
  ([SANDBOX-22](sandboxing.md#SANDBOX-22)). A turn reads the mode again when each call begins, so a
  mode set mid-turn applies to every call the turn makes after that, and a program already started
  keeps its profile. The reply says so. The bare word opens the list of modes ([SANDBOX-22](sandboxing.md#SANDBOX-22)) as it is typed, which is a picker of the session like `/model`'s, and says nothing of the turn: choosing a row is the same as typing its word, the reply included.
  `/sandbox off` is carried out as it is typed, like the other modes, and asks nothing. A managed
  floor refuses a looser mode as at rest, so the refusal is said under the turn. `/status` mid-turn names the mode set
  meanwhile, which is the one the rest of the turn runs its programs under.
- **`/advisor`.** It names the model a later turn's planner may consult
  ([ADVISOR-9](tools/advisor.md#ADVISOR-9)). A turn is offered its advisor, or none, when it
  begins and does not read the choice again, so one named mid-turn is the next turn's. The bare word
  opens no picker, so it is carried out too.
- **`/style`.** It picks the words that open a later turn's system prompt
  ([INSTR-12](instructions.md#INSTR-12)). A turn reads the pick when it begins, so one made mid-turn
  is the next turn's. It opens no picker, so every form is carried out.

- **`/copy`.** It reads the transcript and writes to the clipboard, which a sweep with the mouse
  may do at any time. Mid-turn the latest reply may be what the running turn said on its way to a
  tool call, since that is in the transcript once it is drawn.

- **`/open`.** It reads the transcript and the list it printed last, and hands an address to the
  browser, none of which the turn holds ([CMD-30](#CMD-30)). A number that names a file, with or without
  `edit`, is refused while a turn runs, with a note, and not queued: a click on a path is not answered
  there either, since the file's lines go at the end of the transcript, where the turn is writing, and
  an editor takes the terminal the turn is drawing on.

- **`/export`.** It reads the transcript, which the session keeps, and writes a file under the
  working directory by the rules it has at rest ([SESSION-17](sessions.md#SESSION-17)): a path that
  leaves the directory or names a file that is already there is refused, and the refusal goes into
  the transcript as it is said. The turn works in that directory, but a new file there changes neither the
  directory it works in nor what it may reach, and a name that is taken is never replaced, so
  nothing the turn wrote is lost to it. The file holds the transcript as it stands when the line is
  typed, so a reply the turn is still writing is not in it, and neither is a prompt waiting behind
  the turn. The prompt the turn is working on is marked as still running. A waiting `/cd` or
  `/clear` has not happened yet, so the file goes where the turn is working and holds what the
  transcript holds now, as `/copy` copies the reply it holds now. The file holds what the planner was
  given and nothing a screen alone was shown ([SESSION-17](sessions.md#SESSION-17)).

- **`/btw`.** It asks over a copy of the exchange the turn published with its latest request, on a
  thread of its own, so the turn's conversation, record and rewind point are neither read nor
  changed. The answer is a row of the agents list, and the transcript gets a line when the question
  goes out and a line when the answer is in, neither holding a word of either
  ([WATCH-19](watching.md#WATCH-19)). A file dropped on it is refused, since reading it records a
  rule in the map the turn answers into. Before the turn has sent a request it says there is nothing
  to read yet. What the question cost is charged to the turn ([SESSION-11](sessions.md#SESSION-11)).
  A question still out when its turn ends by itself is left out and answered between turns, because
  the person asked it and stopping it would throw away a request already paid for. A stop of the
  turn stops it, and `/clear` drops it with the rows it clears. The exchange the turn publishes, and the one a question is asked over, hold the messages the
  conversation stores and copy none of them; the quarantine is not shared.

- **`/mcp` and `/mcp list`.** They say which servers the session runs with how their tools stand and
  which requested servers are not running, as `/status` reads the same facts
  ([SERVERS-19](mcp-servers.md#SERVERS-19)). They read the session, the settings and the plugins installed
  under the state directory, and start,
  stop and ask nothing, so the turn does not hold what they read. `reconnect` puts questions to the
  person and takes the terminal, and `disable` and `remove` change the tools the turn offers, so
  those and any other word after `/mcp` wait. The line says so under the turn, naming `/mcp`, as for
  every command that waits for the turn to end.
- **`/plugin`, in every form.** `add <path or git url[#ref]>` installs after a question put to the person and takes
  the terminal, `update <name>` fetches the recorded source again and puts the difference to the
  person, so it takes the terminal too, and `list`, `remove`, `enable` and `disable` change what the next turn is offered
  ([PLUGIN-1](plugins.md#PLUGIN-1)), so every form waits. The line says so under the turn, naming
  `/plugin`. The command is typed: no tool installs a plugin, and a line that arrives by paste is
  text in the box.
- **`/event`, in every form.** The bare word lists the servers that left events waiting, as an alias and
  a count each, and `/event <server> <question>` has the oldest event of that server read in the next
  turn for one of the three fixed questions ([SERVERS-29](mcp-servers.md#SERVERS-29),
  [PROC-17](processors.md#PROC-17)). It sets what the next turn carries, as `/plugin` does, so every form
  waits and the line says so under the turn, naming `/event`. Which form it is depends on the words the
  person typed and on nothing an event holds. The plain interface takes the same line
  ([CLI-14](cli.md#CLI-14)); the desktop window and an editor do not read it.
- **`/status`.** It reads what the session keeps, the workspace and the configuration the turn was
  started with, none of which it changes. The trust map and the vouched programs are the turn's: it
  answers into both as it runs, so a copy taken when it began would state "every run is asked" about
  an earlier moment. The report says they are held by the running turn and states neither, and shows
  them once the turn has ended.

  The desktop window's Chat › Session Status… shows the same report through the bridge's
  `session.report.status`, in the Notice dialog, and is offered while a turn runs. The bridge
  answers it from the session it keeps open and the session's report store, not from the state the
  turn holds. While a turn runs the answer sets `rulesHeldByTurn` and carries no rules, and the
  dialog says the trust and the programs are held by the running turn. Between turns it lists the
  rules as `permissions.list` gives them. The desktop report covers the project, the folders open
  beside it, the model, the agent definition and whether the `agent` setting chose it
  ([ADDRESS-13](addressing-a-definition.md#ADDRESS-13)), the permission and sandbox modes, the
  session's id and title, its turns and tokens, and the rules. It does not cover the rest of the
  terminal's report.

**Why `/jobs stop` is in the first kind.** A job is the turn's, and stopping one changes what the
turn is running. The command does it only by setting a token the driver made for that job, which the
turn reads at its own next step ([RUN-27](tools/run.md#RUN-27)), as the turn reads the stop key. A
job lives only as long as its turn, so a stop that waited for the turn to end would find nothing to
stop.

**What a command says mid-turn is not the turn's doing.** What a keystroke wrote into the
transcript would count as the turn having done something, which is what decides whether a stopped
prompt comes back to be edited, so the entries a command carried out mid-turn adds are not counted:
a stop after one still gives the prompt back where the turn recorded nothing. A waiting command is
held in the queue, and taking back what is waiting gives it back to the box like any other line.
What a command carried out mid-turn says is in the transcript from the moment it is said.

While work runs the commands are offered as at rest ([INPUT-9](terminal-input.md#INPUT-9)), each row
marked with the column above: `now` for a command that is carried out as it is typed, `queued` for
one that waits, and `now/queued` for one that is carried out or waits by what follows the word and
by what is already waiting; a `now` row reads `queued` while a line of the same command waits
(above). During a compaction or an aside with no turn running every row reads `queued`; `/btw` reads
`now` while a turn runs, and a question out beside the turn queues nothing. Tab, or Enter
on a half-typed word, takes the highlighted row and queues nothing; Enter on a whole command is
carried out or queued as above.

`verified-by: bravebot_tui::app::tests::commands_words::a_command_typed_while_a_turn_runs_is_not_sent_as_a_prompt`
`verified-by: bravebot_tui::app::tests::commands_behind_a_waiting_line::only_the_commands_that_touch_nothing_the_turn_holds_skip_the_queue`
`verified-by: bravebot_tui::app::tests::commands_mid_turn::a_command_that_reads_or_ends_what_the_session_keeps_answers_mid_turn`
`verified-by: bravebot_tui::app::tests::commands_behind_a_waiting_line::a_command_that_would_start_a_loop_or_a_goal_waits_for_the_turn`
`verified-by: bravebot_tui::app::tests::commands_behind_a_waiting_line::a_command_typed_behind_a_waiting_one_of_its_own_waits_with_it`
`verified-by: bravebot_tui::app::tests::commands_mid_turn::the_mcp_list_is_carried_out_beside_a_turn_as_it_is_typed`
`verified-by: bravebot_tui::app::tests::commands_mid_turn::the_mcp_list_beside_a_turn_names_the_servers_an_installed_plugin_carries_and_writes_nothing`
`verified-by: bravebot_tui::app::tests::remainder::the_mcp_forms_that_start_or_change_a_server_wait_for_the_turn_in_flight`
`verified-by: bravebot_tui::app::tests::commands_behind_a_waiting_line::a_list_waits_behind_a_waiting_mcp_start_and_not_behind_a_waiting_prompt`
`verified-by: bravebot_tui::app::tests::commands_mid_turn::status_asked_mid_turn_answers_now_and_leaves_the_turns_rules_unstated`
`verified-by: bravebot_tui::app::tests::commands_mid_turn::a_status_report_reads_the_state_directory_of_its_profile_only`
`verified-by: bravebot_tui::status::a_report_whose_rules_are_the_turns_states_neither_the_trust_nor_the_programs`
`verified-by: bravebot_tui::app::tests::commands_behind_a_waiting_line::a_command_typed_during_a_compaction_waits`
`verified-by: bravebot_tui::app::tests::commands_mid_turn::a_stopped_prompt_comes_back_after_a_command_answered_mid_turn`
`verified-by: bravebot_tui::app::tests::commands_mid_turn::ctrl_enter_on_a_command_answered_mid_turn_hurries_nothing`
`verified-by: bravebot_tui::app::tests::command_history::a_command_carried_out_at_rest_is_recalled_and_runs_again`
`verified-by: bravebot_tui::app::tests::command_history::a_command_carried_out_mid_turn_is_remembered`
`verified-by: bravebot_tui::app::tests::command_history::a_command_that_waited_is_remembered_once_and_not_when_it_is_released`
`verified-by: bravebot_tui::app::tests::command_history::a_command_with_a_paste_is_remembered_as_the_words_pasted`
`verified-by: bravebot_tui::app::tests::summoning::a_picked_definition_is_remembered_as_the_agent_line_it_addresses`
`verified-by: bravebot_tui::app::tests::commands_mid_turn::a_session_renamed_mid_turn_is_renamed_as_it_is_typed`
`verified-by: bravebot_tui::app::tests::sessions_rewinding::a_session_renamed_mid_turn_gives_up_the_running_turns_rewind_point`
`verified-by: bravebot_tui::app::tests::commands_mid_turn::a_rename_with_no_name_mid_turn_keeps_the_running_turns_rewind_point`
`verified-by: bravebot_ui_bridge::renaming::a_chat_renamed_mid_turn_is_renamed_when_the_turn_saves`
`verified-by: bravebot_ui_bridge::renaming::the_last_name_typed_mid_turn_wins`
`verified-by: bravebot_ui_bridge::renaming::a_chat_renamed_during_a_compaction_keeps_the_name`
`verified-by: bravebot_tui::app::tests::commands_mid_turn::a_link_set_mid_turn_is_set_as_it_is_typed`
`verified-by: bravebot_tui::app::tests::commands_behind_a_waiting_line::a_command_that_changes_something_waits_behind_what_was_typed_first`
`verified-by: bravebot_tui::app::tests::commands_behind_a_waiting_line::a_note_typed_behind_a_waiting_sandbox_off_is_carried_out_when_typed`
`verified-by: bravebot_tui::app::tests::commands_behind_a_waiting_line::every_settings_command_but_sandbox_is_carried_out_behind_a_waiting_sandbox_off`
`verified-by: bravebot_tui::app::tests::commands_behind_a_waiting_line::a_sandbox_mode_typed_behind_a_waiting_sandbox_off_waits_behind_it`
`verified-by: bravebot_tui::app::tests::commands_behind_a_waiting_line::a_link_typed_behind_a_line_that_keeps_the_record_is_set_when_typed`
`verified-by: bravebot_tui::app::tests::commands_behind_a_waiting_line::a_link_typed_behind_a_line_that_replaces_the_record_waits_behind_it`
`verified-by: bravebot_tui::app::tests::commands_behind_a_waiting_line::a_model_level_or_advisor_typed_behind_a_line_that_builds_no_request_is_set_when_typed`
`verified-by: bravebot_tui::app::tests::commands_behind_a_waiting_line::a_model_level_or_advisor_typed_behind_a_line_that_builds_a_request_waits_behind_it`
`verified-by: bravebot_tui::app::tests::commands_behind_a_waiting_line::a_choice_names_the_first_waiting_line_that_could_change_it`
`verified-by: bravebot_tui::command_table::every_command_that_can_wait_is_placed_against_what_a_waiting_line_could_change`
`verified-by: bravebot_tui::app::tests::commands_behind_a_waiting_line::a_style_typed_behind_a_line_that_cannot_change_it_is_carried_out_when_typed`
`verified-by: bravebot_tui::app::tests::commands_behind_a_waiting_line::a_style_typed_behind_a_line_that_could_change_it_waits_behind_it`
`verified-by: bravebot_tui::app::tests::commands_behind_a_waiting_line::a_forgotten_answer_typed_behind_a_line_that_cannot_change_it_is_carried_out_when_typed`
`verified-by: bravebot_tui::app::tests::commands_behind_a_waiting_line::a_forgotten_answer_typed_behind_a_line_that_could_change_it_waits_behind_it`
`verified-by: bravebot_tui::app::tests::commands_mid_turn::opening_or_closing_a_directory_does_not_change_what_forgetting_trust_withdraws`
`verified-by: bravebot_agent::reach::a_reach_leaves_the_answer_kept_about_the_directory_as_it_was`
`verified-by: bravebot_tui::app::tests::commands_behind_a_waiting_line::a_note_or_a_name_typed_behind_a_line_that_leaves_the_record_alone_is_carried_out_when_typed`
`verified-by: bravebot_tui::app::tests::commands_behind_a_waiting_line::a_note_or_a_name_typed_behind_a_line_that_could_change_the_record_waits_behind_it`
`verified-by: bravebot_session::sessions::a_save_for_a_command_line_keeps_the_name_and_the_notes_given_before_it`
`verified-by: bravebot_tui::app::tests::commands_behind_a_waiting_line::a_theme_or_config_typed_behind_a_waiting_line_is_carried_out_when_typed`
`verified-by: bravebot_tui::app::tests::commands_behind_a_waiting_line::a_language_typed_behind_a_waiting_line_is_carried_out_when_typed`
`verified-by: bravebot_tui::render::tests::a_command_waiting_behind_a_line_names_that_line_on_its_mark`
`verified-by: bravebot_tui::render::tests::a_command_that_waits_for_the_turn_does_not_name_the_line_ahead_of_it`
`verified-by: bravebot_tui::render::tests::a_command_does_not_name_a_line_typed_after_it`
`verified-by: bravebot_tui::render::tests::a_mark_with_no_room_for_the_line_it_waits_behind_says_where_the_line_goes`
`verified-by: bravebot_tui::app::tests::commands_behind_a_waiting_line::a_command_names_the_first_waiting_line_that_holds_it_back`
`verified-by: bravebot_tui::app::tests::sessions_records::export_typed_mid_turn_writes_the_transcript_as_it_stands`
`verified-by: bravebot_tui::app::tests::commands_mid_turn::export_typed_mid_turn_refuses_a_path_outside_the_working_directory`
`verified-by: bravebot_tui::app::tests::commands_mid_turn::every_command_carried_out_mid_turn_answers_in_the_transcript`
`verified-by: bravebot_tui::app::tests::commands_mid_turn::ctrl_enter_on_a_rename_mid_turn_hurries_nothing`
`verified-by: bravebot_tui::app::tests::commands_mid_turn::trust_forgotten_mid_turn_is_forgotten_as_it_is_typed`
`verified-by: bravebot_tui::app::tests::commands_mid_turn::an_effort_named_mid_turn_is_set_as_it_is_typed`
`verified-by: bravebot_tui::app::tests::commands_mid_turn::effort_session_with_a_level_typed_mid_turn_is_carried_out_as_typed_and_recorded_nowhere`
`verified-by: bravebot_tui::app::tests::commands_mid_turn::a_level_set_mid_turn_is_the_next_turns_and_the_running_turn_keeps_its_own`
`verified-by: bravebot_tui::app::tests::commands_behind_a_waiting_line::a_queued_effort_line_is_dispatched_by_the_parse_a_line_typed_at_rest_gets`
`verified-by: bravebot_tui::app::tests::commands_behind_a_waiting_line::effort_session_with_a_level_waits_behind_what_could_change_the_choice_and_not_behind_the_rest`
`verified-by: bravebot_tui::app::tests::commands_mid_turn::a_language_named_mid_turn_is_saved_as_it_is_typed`
`verified-by: bravebot_tui::app::tests::commands_mid_turn::a_sandbox_mode_named_mid_turn_is_set_as_it_is_typed_and_the_turn_follows_it`
`verified-by: bravebot_tui::app::tests::commands_mid_turn::a_bare_sandbox_command_opens_the_picker_mid_turn`
`verified-by: bravebot_tui::app::tests::commands_mid_turn::a_sandbox_row_taken_mid_turn_adds_the_note_that_the_turn_follows_it`
`verified-by: bravebot_tui::app::tests::commands_mid_turn::moving_the_sandbox_to_off_mid_turn_is_carried_out_when_typed`
`verified-by: bravebot_tui::app::tests::commands_behind_a_waiting_line::a_sandbox_mode_named_behind_a_waiting_line_waits_behind_it`
`verified-by: bravebot_tui::app::tests::commands_mid_turn::a_stopped_prompt_comes_back_after_a_sandbox_mode_set_mid_turn`
`verified-by: bravebot_tui::app::tests::commands_behind_a_waiting_line::a_command_that_waits_for_the_turn_says_why`
`verified-by: bravebot_tui::app::tests::commands_mid_turn::a_theme_or_an_effort_nobody_has_is_refused_mid_turn`
`verified-by: bravebot_tui::app::tests::commands_mid_turn::a_command_that_opens_a_picker_opens_it_as_it_is_typed_mid_turn`
`verified-by: bravebot_tui::app::tests::commands_mid_turn::a_level_picked_in_a_picker_opened_mid_turn_is_kept_and_said_in_the_transcript`
`verified-by: bravebot_tui::app::tests::commands_mid_turn::leaving_a_picker_opened_mid_turn_does_not_stop_the_turn`
`verified-by: bravebot_tui::app::tests::commands_mid_turn::a_picker_still_open_when_the_turn_ends_goes_on_at_rest`
`verified-by: bravebot_tui::app::tests::commands_mid_turn::a_row_taken_while_another_working_loop_runs_is_carried_out_afterwards`
`verified-by: bravebot_tui::app::tests::commands_mid_turn::the_model_command_opens_the_model_picker_as_it_is_typed_mid_turn`
`verified-by: bravebot_tui::app::tests::commands_mid_turn::a_model_picked_mid_turn_is_the_next_turns_and_the_running_turn_keeps_its_own`
`verified-by: bravebot_tui::app::tests::commands_mid_turn::a_paste_while_a_picker_is_open_lands_nowhere`
`verified-by: bravebot_tui::app::tests::commands_mid_turn::a_picker_left_open_takes_the_keys_while_a_command_runs`
`verified-by: bravebot_tui::render::tests::a_picker_opened_mid_turn_is_drawn_over_the_turn`
`verified-by: bravebot_tui::theme_prompt::a_key_press_previews_the_row_and_leaving_puts_the_old_theme_back`
`verified-by: bravebot_tui::render::tests::what_a_command_answered_mid_turn_is_drawn_under_the_turn`
`verified-by: bravebot_tui::app::tests::commands_mid_turn::no_command_is_sent_as_a_prompt_while_a_turn_runs`
`verified-by: bravebot_tui::app::tests::commands_mid_turn::a_command_with_an_argument_is_not_sent_as_a_prompt_while_a_turn_runs`
`verified-by: bravebot_tui::app::tests::commands_mid_turn::a_command_that_takes_no_argument_is_only_the_bare_word_mid_turn`
`verified-by: bravebot_tui::app::tests::commands_words::a_prompt_mentioning_a_command_is_queued_while_a_turn_runs`
`verified-by: bravebot_tui::app::tests::commands_behind_a_waiting_line::the_command_queued_while_a_turn_ran_is_carried_out_when_the_turn_ends`
`verified-by: bravebot_tui::app::tests::commands_behind_a_waiting_line::a_prompt_queued_behind_a_command_is_sent_once_the_command_has_run`
`verified-by: bravebot_tui::app::tests::commands_behind_a_waiting_line::a_queued_command_is_not_what_the_turn_took`
`verified-by: bravebot_tui::app::tests::commands_behind_a_waiting_line::a_queued_command_comes_back_to_the_box`
`verified-by: bravebot_tui::app::tests::commands_behind_a_waiting_line::copy_typed_mid_turn_takes_the_reply_without_waiting`
`verified-by: bravebot_tui::app::tests::mouse_controls::a_typed_text_command_copies_a_reply_as_the_screen_shows_it_and_counts_back_as_copy_does`
`verified-by: bravebot_tui::app::tests::mouse_controls::a_typed_text_command_copies_what_the_menu_item_copies`
`verified-by: bravebot_tui::app::tests::mouse_controls::a_typed_text_command_refuses_what_it_cannot_take_and_copies_nothing`
`verified-by: bravebot_tui::app::tests::mouse_controls::a_typed_text_command_takes_the_reply_without_waiting_while_a_turn_runs`
`verified-by: bravebot_tui::app::tests::mouse_controls::tab_finishes_text_after_the_copy_command`
`verified-by: bravebot_tui::app::tests::menu::copy_as_text_and_the_typed_command_put_the_same_words_on_the_clipboard`
`verified-by: bravebot_tui::render::tests::each_command_row_says_whether_it_runs_now_or_waits_while_a_turn_runs`
`verified-by: bravebot_tui::render::tests::every_command_row_reads_the_label_the_spec_table_gives_it`
`verified-by: bravebot_tui::render::tests::every_row_is_queued_during_an_aside`
`verified-by: bravebot_tui::app::tests::commands_behind_a_waiting_line::btw_typed_mid_turn_goes_out_beside_the_turn_and_is_not_queued`
`verified-by: bravebot_tui::app::tests::commands_mid_turn::btw_typed_before_the_first_request_says_there_is_nothing_to_read`
`verified-by: bravebot_tui::app::tests::commands_mid_turn::the_published_exchange_is_kept_and_dropped_when_the_next_turn_begins`
`verified-by: bravebot_tui::app::tests::commands_mid_turn::a_second_btw_beside_a_turn_is_refused`
`verified-by: bravebot_tui::app::tests::commands_words::btw_with_a_dropped_file_beside_a_turn_is_refused`
`verified-by: bravebot_tui::app::tests::commands_behind_a_waiting_line::btw_typed_mid_turn_is_asked_at_once_with_a_prompt_waiting`
`verified-by: bravebot_agent::aside::a_fork_shares_the_stored_messages_instead_of_copying_them`
`verified-by: bravebot_agent::aside::a_question_shares_the_stored_messages_instead_of_copying_them`
`verified-by: bravebot_tui::app::tests::commands_mid_turn::a_stopped_prompt_comes_back_after_a_btw_asked_mid_turn`
`verified-by: bravebot_tui::app::tests::waiting_commands::ctrl_enter_on_a_waiting_command_stops_the_turn_and_carries_the_command_out`
`verified-by: bravebot_tui::app::tests::waiting_commands::exit_typed_mid_turn_waits_for_the_turn_and_does_not_stop_it`
`verified-by: bravebot_tui::app::tests::waiting_commands::a_file_the_open_command_numbers_is_refused_while_a_turn_runs_and_not_queued`
`verified-by: bravebot_tui::app::tests::waiting_commands::a_btw_typed_behind_a_waiting_btw_waits_behind_it`
`verified-by: bravebot_tui::app::tests::commands_mid_turn::stopping_the_turn_stops_the_question_beside_it`
`verified-by: bravebot_tui::app::tests::commands_mid_turn::a_question_still_out_when_the_turn_is_stopped_is_stopped`
`verified-by: bravebot_tui::app::tests::commands_mid_turn::a_question_still_out_when_the_turn_ends_by_itself_stays_out`
`verified-by: bravebot_tui::app::tests::commands_mid_turn::a_btw_answered_after_the_turn_ended_is_a_row_and_a_line_and_leaves_the_view`
`verified-by: bravebot_tui::app::tests::commands_mid_turn::a_btw_that_failed_after_the_turn_ended_says_why`
`verified-by: bravebot_tui::app::tests::commands_mid_turn::settling_with_no_question_out_does_nothing`
`verified-by: bravebot_tui::state::tests::clearing_stops_and_drops_a_question_still_out`
`verified-by: bravebot_agent::turn::the_exchange_is_forked_once_per_parent_request_and_never_for_a_delegate`
`verified-by: bravebot_agent::turn::a_question_over_a_published_exchange_holds_the_prompt_and_ends_with_the_question`
`verified-by: bravebot_tui::render::tests::a_row_reads_queued_while_a_line_of_its_command_waits`
`verified-by: bravebot_tui::render::tests::the_rows_carry_no_label_when_nothing_is_running`
`verified-by: bravebot_tui::app::tests::commands_behind_a_waiting_line::enter_completes_a_half_typed_command_instead_of_queueing_it_while_a_turn_runs`
`verified-by: bravebot_tui::app::tests::commands_behind_a_waiting_line::a_whole_command_is_still_carried_out_or_queued_while_a_turn_runs`
`verified-by: bravebot_tui::app::tests::commands_behind_a_waiting_line::mid_turn_schedule_reads_are_answered_and_every_other_form_waits`
`verified-by: bravebot_tui::app::tests::commands_behind_a_waiting_line::a_schedule_read_waits_behind_a_schedule_write_typed_before_it`
`verified-by: bravebot_schedule::words::only_the_three_readers_and_the_bare_word_are_carried_out_while_a_turn_runs`
`verified-by: bravebot_tui::app::tests::commands_mid_turn::every_schedule_subcommand_reaches_the_shared_function_as_words_and_answers_in_a_note`
`verified-by: bravebot_ui_bridge::reports_tests::the_status_report_leaves_out_the_rules_a_running_turn_holds`
`verified-by: by-construction (the desktop window is not a crate this workspace compiles, so ui/scripts/commands.test.mjs asserts that Chat › Session Status… is offered on an open chat during a turn and after it and is routed to its own action, and ui/scripts/reports.test.mjs that the status says the rules are held by the running turn when the bridge sets rulesHeldByTurn and lists them otherwise; make check-ui runs both)`
`verified-by: bravebot_ui_bridge::asking_aside::a_btw_at_rest_is_answered_over_the_exchange_with_no_tools`
`verified-by: bravebot_ui_bridge::asking_aside::a_btw_is_not_added_to_the_exchange`
`verified-by: bravebot_ui_bridge::asking_aside::a_btw_is_in_the_record_when_the_session_is_opened_again`
`verified-by: bravebot_ui_bridge::asking_aside::an_empty_btw_is_refused`
`verified-by: bravebot_ui_bridge::asking_aside::a_second_btw_while_one_is_out_is_refused`
`verified-by: bravebot_ui_bridge::asking_aside::a_btw_before_the_turn_has_sent_anything_is_refused`
`verified-by: bravebot_ui_bridge::asking_aside::a_btw_beside_a_turn_is_asked_over_the_turns_exchange_and_answered_while_it_runs`
`verified-by: bravebot_ui_bridge::asking_aside::a_second_btw_beside_a_turn_is_refused`
`verified-by: bravebot_ui_bridge::asking_aside::stopping_the_turn_stops_the_btw_beside_it`
`verified-by: bravebot_ui_bridge::asking_aside::a_btw_still_out_when_the_turn_ends_is_answered_and_recorded`
`verified-by: bravebot_ui_bridge::aside::an_empty_question_is_refused`
`verified-by: by-construction (the desktop renderer is not a crate this workspace compiles, so ui/scripts/aside-command.test.mjs asserts that only /btw and /btw <question> are the command, that the composer asks it from the typed line in submit, the queue key and the interject key before anything is sent or queued, that it goes to session.btw while a turn runs without reading the queue, and that its aside.done answer becomes a narration row and never a prompt; make check-ui runs it)`
`verified-by: by-construction (ui/scripts/aside-command.test.mjs asserts that a /btw the bridge answers besideTurn:true draws one line saying it is out and naming the Asides panel, that the bridge's refusals are drawn as error notes in its own words, and that an aside.done arriving while a turn runs adds one line and leaves running, the queue and awaitingOrdinal unchanged; make check-ui runs it)`
`verified-by: by-construction (ui/scripts/aside-command.test.mjs asserts that an answered aside.done is added to the window's asides, that a session opened or resumed seeds them from the asides the bridge returns, and that the Asides panel draws each question and answer as plain text; make check-ui runs it)`
`verified-by: by-construction (the desktop renderer is not a crate this workspace compiles, so ui/scripts/manifest-command.test.mjs asserts that only /manifest and /manifest <task> are the command, that submit, the queue key, the interject key and the queue start it as one manifest.run with the session, task and model and never a turn.send, that the task row is drawn before the call and no user row is added, that a turn_in_flight refusal takes the row off and queues the line, that any other refusal takes the row off and shows the bridge's words, that an empty task sends nothing and adds the note, and that files on the line put the draft back and send nothing; make check-ui runs it)`
`verified-by: by-construction (the desktop menu is not a crate this workspace compiles, so ui/scripts/manifest-command.test.mjs asserts that Plan and Run… is a Chat item with no shortcut, enabled by canStart and grey with no session, a turn running or a trust question waiting, that planPrefill gives /manifest for an empty draft and /manifest <draft> for a typed one, and that its handler writes the draft and focuses the composer and calls nothing on the bridge; ui/scripts/drive-menu.mjs checks in the built app that it leaves /manifest in the composer with the caret there and sends nothing; make check-ui runs the first)`
`verified-by: bravebot_tui::app::voice::voice_command_and_mute_run_mid_turn`
`verified-by: bravebot_tui::app::layout_tests::typed_mid_turn_it_is_refused_at_once_and_never_waits`

## What a slash word is offered

<a id="CMD-9"></a>
### CMD-9: the skills a turn would advertise, and taking one writes a prompt

A slash word at the start of the line is offered the commands it could still become and, beneath
them, the skills it could stand for: first those whose names start with it, then those whose names
hold it, then those whose descriptions hold it, each group in name order and the last two ignoring
case. A word that is a command in full is included, since a longer skill name may extend it (`/pr`
lists `pr-fix`), and a word from what a skill is for finds a skill whose name the person does not
remember (`/cve` lists `peer-advisories`, whose description names CVEs). A server's prompt is found
by its word alone and not by its description, which is the server's text (CMD-26). A slash word
after other words is offered the skills whose names start with it and no commands, since there a
command is a prompt (CMD-2) and a slash word is as often a path (`look at /home`), which Enter on a
row found by a description would rewrite into a skill's name. The skills are the ones a turn starting
now would advertise to the planner, read the same way, and those its file keeps from the planner,
which no turn advertises and which the box lists because it is where a person finds the name to type
([SKILL-20](skills.md#SKILL-20)). Each row says when to use the skill and where it was found: the
project, the person's own directory, or this program, and a skill kept from the planner says that too.
They are read when a line
first holds a slash word and let go when it holds none (CMD-10 also needs the names of a finished
word), so a skill written while the box sat idle is offered at the next line with a slash.

Tab, or Enter on a half-typed name, replaces the word with `/name ` and nothing else; Enter on a
name typed in full sends the line, unless the arrows moved onto another row first. Either way the line is a prompt, sent as it reads. The planner
is told that a prompt naming a skill as `/name` is the person asking for it, and it loads that
skill the way it loads any other. A skill its file keeps from the planner is the exception: the turn
supplies it for the line that names it and the planner makes no call ([SKILL-20](skills.md#SKILL-20)).
The arrows walk down the commands and on into the skills.

The word offered for is the one before the caret, so a slash word typed in front of text already in
the box is offered as it is at the end of a line. Taking a row there replaces the word and leaves
the text after the caret as it was, with a space between them where the text had none, and the
caret goes after that space. In NORMAL and VISUAL mode the character under the caret counts as
before it. A prompt of an MCP server is not offered in front of text, since taking one writes a
stub for each required argument and the text would read as their values (CMD-26).

Nothing is offered in shell mode, while work runs (the commands alone are, CMD-8), or after the
word of a command line, which is CMD-3 and CMD-5 holding for skills as they hold for commands. A
skill whose name a command claims, or whose name holds a space or a control character, is never a
row.

**Why.** A person who knows which skill a task wants should be able to say so without hoping the
planner picks it from its description, and the name is easier to take from a list than to
remember. Writing the name into a prompt, rather than making it a command that loads the body,
keeps the choice where every other skill choice is made: the planner asks for the skill and
fetches it, so one named this way is loaded, recorded and bounded exactly as one it chose on its
own.

Reading the skills once a line, rather than once a session or once a key, is because resolving
reads directories: once a session would go on offering a skill that was deleted, and once a key
would read them on every letter.

`verified-by: bravebot_tui::app::tests::commands_other::a_slash_offers_the_skills_after_the_commands`
`verified-by: bravebot_tui::app::tests::commands_other::a_skill_is_completed_mid_sentence_and_sent_as_a_prompt`
`verified-by: bravebot_tui::app::tests::commands_other::enter_completes_a_half_typed_skill_and_sends_a_whole_one`
`verified-by: bravebot_tui::app::tests::commands_other::a_word_from_a_skills_description_offers_the_skill`
`verified-by: bravebot_tui::skills::a_word_inside_a_name_or_a_description_offers_the_skill_below_the_names_it_begins`
`verified-by: bravebot_tui::skills::a_servers_prompt_is_not_found_by_its_description`
`verified-by: bravebot_tui::skills::a_word_after_other_words_is_found_by_the_start_of_a_name_alone`
`verified-by: bravebot_tui::app::tests::commands_other::the_arrows_walk_from_the_commands_onto_the_skills`
`verified-by: bravebot_tui::app::tests::commands_other::enter_takes_a_skill_row_the_arrows_moved_onto_instead_of_the_typed_command`
`verified-by: bravebot_tui::app::tests::commands_other::a_command_word_typed_in_full_still_offers_the_skills_extending_it`
`verified-by: bravebot_tui::app::tests::commands_other::a_slash_word_written_before_an_argument_is_offered_and_completed`
`verified-by: bravebot_tui::app::tests::commands_other::a_command_written_before_an_argument_is_completed_in_front_of_it`
`verified-by: bravebot_tui::app::tests::commands_other::nothing_is_offered_where_the_caret_is_not_after_a_slash_word`
`verified-by: bravebot_tui::app::tests::commands_other::a_servers_prompt_is_not_offered_in_front_of_text`
`verified-by: bravebot_tui::app::tests::input_vi::escape_leaves_what_a_slash_word_at_the_end_of_the_line_was_offered`
`verified-by: bravebot_tui::app::tests::commands_other::the_skills_are_resolved_once_a_line_and_let_go_after_it`
`verified-by: bravebot_tui::app::tests::commands_other::no_skill_is_offered_in_a_command_line_or_inside_a_command`
`verified-by: bravebot_tui::app::tests::commands_mid_turn::a_slash_offers_every_command_and_no_skill_while_a_turn_runs`
`verified-by: bravebot_tui::skills::the_word_being_typed_is_the_last_one_on_the_line`
`verified-by: bravebot_tui::skills::nothing_is_offered_inside_a_command_line`
`verified-by: bravebot_tui::skills::what_matches_is_every_name_starting_with_the_word_in_name_order`
`verified-by: bravebot_tui::skills::no_offered_skill_completes_to_a_command_line`
`verified-by: bravebot_tui::render::tests::a_skill_row_says_where_it_came_from_within_the_width`
`verified-by: bravebot_agent::skills::the_set_an_interface_resolves_is_the_one_a_turn_would`
`verified-by: bravebot_agent::skills::each_skill_records_which_of_the_three_places_it_came_from`
`verified-by: bravebot_agent::preamble::a_turn_offered_skills_is_told_a_slash_name_is_the_user_asking_for_one`
`verified-by: bravebot_tui::render::tests::a_skill_row_says_when_only_the_person_can_have_it_loaded`
`verified-by: bravebot_tui::skills::a_skill_kept_from_the_planner_is_offered_marked_beside_one_that_is_not`

<a id="CMD-10"></a>
### CMD-10: a recognised slash word is drawn in its own colour, and shows what it takes

In the box, a word that names a command or a skill in full is drawn in the colour of the prompt.
A command is recognised where the line is that command (CMD-2), so `/undo the last change` is
drawn as the prompt it is. A skill is recognised anywhere in the line, since it may be named
mid-sentence, and not inside a command line, whose argument is taken verbatim. A half-typed name,
a name nothing holds, and every word in shell mode are drawn as any other text.

When the line is a recognised word, a space is after it and the caret is at the end, what the word
takes is drawn dimly after the caret: the argument the command table names, or the skill's
`argument-hint` where its file has one ([skills.md](skills.md)). The first character typed
replaces it. It is cut to the row with an ellipsis rather than wrapped, so it never takes a row
the box was not sized for, and a control character in a skill's hint is drawn as a glyph.

**Why.** Colour says the word was understood before Enter is pressed, and the hint says what to
type next without opening a list that has already been closed by the space. Both are read off
names the program holds and the person typed, and the only thing decided from them is how a cell
is drawn. The skills are held while the line holds a slash word, and not only while one is being
typed, because a finished word's name is what is checked. A turn running holds none, so a skill
is not drawn as recognised then, while a command is.

A space typed after `/model` offers the scope words it takes, `project` and `session`, as the rows
`/model project` and `/model session`, and after `/model project ` or `/model session ` offers
`/model project clear` or `/model session clear`. Tab, or a click, finishes a started word to it,
and a model name or another word offers nothing. Enter on `/model `, `/model project `, or
`/model session ` with nothing after the space opens the picker as the word does, and Enter on a
started word takes the offered row. The hint drawn after `/model ` is `[project | session]`, the
hint after `/model project ` or `/model session ` is `[clear]`, and `--help` lists
`/model [project | session]`.

`verified-by: bravebot_tui::render::tests::a_word_that_names_a_command_or_skill_is_drawn_in_its_own_colour`
`verified-by: bravebot_tui::render::tests::nothing_is_drawn_as_recognised_in_shell_mode`
`verified-by: bravebot_tui::render::tests::a_command_shows_what_it_takes_once_it_is_typed`
`verified-by: bravebot_tui::render::tests::a_skill_shows_the_hint_its_file_gave`
`verified-by: bravebot_tui::render::tests::a_turn_running_draws_no_skill_as_recognised`
`verified-by: bravebot_tui::render::tests::a_hint_is_cut_to_the_row_and_holds_no_escape`
`verified-by: bravebot_tui::command_table::typing_model_and_a_space_offers_the_scope_words_and_then_clear`
`verified-by: bravebot_tui::app::tests::commands_other::the_skills_are_resolved_once_a_line_and_let_go_after_it`

## Copying a reply

<a id="CMD-11"></a>
### CMD-11: `/copy` puts a reply, a fenced block of one or its words as drawn, on the clipboard

`/copy` puts the latest reply on the clipboard, and `/copy <n>` the reply `n` back, so `/copy 1` is
the latest. A reply is what the planner said to the person: the answer a turn or a manifest run ends
on, and what it said on its way to a tool call, in this session or in the one it resumed. A prompt,
a note, a tool's row, a delegate's work, an aside's answer and a reply still arriving are not
replies, and a blank reply is not counted. What is copied is the markdown the planner wrote, with
none of the marker, indent or wrapping the screen draws it with. Every control character but a line
break and a tab is left out, as the screen leaves it out of a reply, so a Windows line ending is
copied as one break. How many characters went is drawn at the right of the hint row, where a
sweep's copy is reported, until the next prompt is sent. A sweep's highlight is taken down. A click on the marker that leads a reply copies it the same way ([MOUSE-26](mouse.md#MOUSE-26)).

`/copy block` puts the last fenced block ([VIEW-38](terminal-transcript.md#VIEW-38)) of the latest
reply that has one on the clipboard, and `/copy block <n>` the one `n` back, so `/copy block 1` is
`/copy block`. Blocks are counted through every reply from the latest, the last block of a reply
first, and a reply with none is passed over. A block is counted when it has a line inside it, which
is what draws the word that copies it ([MOUSE-27](mouse.md#MOUSE-27)), so the number a block has here
is the number of its word counted from the end of the transcript. What is copied is the lines between
the fences as the reply wrote them, with the indent of the fence taken off, with the same control
characters left out and the count reported in the same place. `block` is a word of its own, so
`/copy blocks` is read as a number of replies and refused as one. Tab after `/copy b` finishes the
word. It is the keyboard route to the click on a block's word, and what it copies is the same.

`/copy text` puts the latest reply on the clipboard as the screen shows it, and `/copy text <n>` the one
`n` back, counted as `/copy <n>` counts: none of the marks of the markdown it was written in (`**`,
backticks, the `#` of a heading), none of the marker and margin the screen draws before it and no
wrapping, so a paragraph is one line. It is the reply drawn by the widget that draws the transcript at a
width no line reaches, with the same control characters left out and the count reported in the same
place, and it is what the `copy as text` item of the menu a right click opens copies
([MOUSE-52](mouse.md#MOUSE-52)): both ask one function for the words. It is refused as `/copy` is, with
the notes `/copy` gives. `text` is a word of its own, so `/copy texts` is read as a number of replies back
and refused as one. Tab after `/copy t` finishes the word. It is the keyboard route to that item.

Anything but digits after the word, zero, a session with no reply, and a number past the oldest
reply are each refused with a note, and nothing reaches the clipboard. For `/copy block` the same
three are refused with a note of their own: a word after `block` that is not a number or is zero, a
session whose replies hold no block, and a number past the oldest block, which says how many there are. The note for a number past
the oldest says how many replies there are. A copy that no clipboard tool took and that could not be
written to the terminal says so. A terminal that ignores the request gives no answer, so that case
is reported as a copy, as it is after a sweep.

**Why.** A sweep with the mouse copies what was drawn: the marker before a reply's first row, the
indent before every other row, and a line break wherever the terminal wrapped a paragraph. Pasted
into an editor or a message, all of that has to be removed by hand. The transcript holds the reply
before any of it was drawn. A control character is left out because the screen showed none, and
because what is pasted into a shell is read as typed: a reply holding the sequence that ends a
bracketed paste would run what followed it. The count goes with the next prompt because no key
takes it down, and while it is drawn the hint that a picture is on the clipboard is not. A
highlight left up would say the swept text is what the clipboard holds.

Nothing labelled is copied. A tool's quarantined content is drawn in a margin of its own
([terminal-transcript.md](terminal-transcript.md#VIEW-3)) and is never part of a reply, since the
planner never read it. A reply is planner output released for display
([terminal-transcript.md](terminal-transcript.md#VIEW-6)), which a sweep could already copy off the
screen and `/export` already writes to a file.

`verified-by: bravebot_tui::app::tests::commands_words::typing_the_copy_command_copies_the_latest_reply_rather_than_prompting`
`verified-by: bravebot_tui::app::tests::commands_other::copy_takes_how_many_replies_back`
`verified-by: bravebot_tui::app::tests::commands_other::copy_counts_only_the_replies`
`verified-by: bravebot_tui::app::tests::commands_other::a_blank_reply_is_not_one_to_copy`
`verified-by: bravebot_tui::app::tests::commands_other::copy_refuses_what_it_cannot_take_and_copies_nothing`
`verified-by: bravebot_tui::app::tests::commands_other::a_copied_reply_carries_no_control_character_but_its_breaks_and_tabs`
`verified-by: bravebot_tui::app::tests::commands_other::a_copy_says_how_much_it_took_and_a_failed_one_says_so`
`verified-by: bravebot_tui::app::tests::mouse_transcript_clicks::a_typed_block_command_copies_the_words_the_click_on_that_block_copies`
`verified-by: bravebot_tui::app::tests::mouse_transcript_clicks::a_typed_block_command_counts_blocks_back_through_the_replies`
`verified-by: bravebot_tui::app::tests::mouse_transcript_clicks::a_typed_block_command_refuses_what_it_cannot_take_and_copies_nothing`
`verified-by: bravebot_tui::app::tests::mouse_transcript_clicks::a_typed_block_command_runs_mid_turn_and_counts_the_blocks_that_have_a_word`
`verified-by: bravebot_tui::app::tests::mouse_transcript_clicks::tab_finishes_block_after_the_copy_command_and_leaves_a_number_alone`
`verified-by: bravebot_tui::app::tests::mouse_transcript_clicks::the_copy_command_names_block_and_keeps_the_words_after_it`
`verified-by: bravebot_tui::markdown::a_block_with_nothing_between_its_fences_is_not_one_to_copy`
`verified-by: bravebot_tui::app::tests::commands_other::a_copy_takes_down_what_an_earlier_sweep_left_up`
`verified-by: bravebot_tui::app::tests::commands_other::a_copys_count_is_taken_down_by_the_next_prompt`
`verified-by: bravebot_tui::app::tests::commands_other::copy_reaches_the_replies_a_resumed_session_brought_back`
`verified-by: bravebot_tui::app::tests::commands_behind_a_waiting_line::copy_typed_mid_turn_takes_the_reply_without_waiting`

## Keeping the machine awake

<a id="CMD-12"></a>
### CMD-12: `/caffeinate` holds off idle sleep while work is pending, and only then

`/caffeinate` turns keeping the computer awake on, and typed again turns it off. It is off when a
session starts. While it is on, the platform's inhibitor runs whenever the session has work pending,
and is ended once it has none. Work is pending while a turn is in flight and while a loop has a tick
to come, which includes the wait a turn asked for with `schedule_next`
([tools/schedule-next.md](tools/schedule-next.md#SCHED-1)). A background job is covered by its turn,
and a job the session keeps past its turn ([tools/run.md](tools/run.md#RUN-15)) holds nothing
between turns, since the person can see it and stop it there. A watch waiting on a file holds
nothing, and neither does an idle session.

The first `/caffeinate` in a person's state directory turns nothing on. It says what the command
does, that the display can still turn off and the screen can still lock, and that the machine keeps
running with their credentials on it while they are away, and it asks for `/caffeinate` again. That
second one turns it on and writes `confirmed` to `~/.bravebot/caffeinate`, after which it turns on at
once. An incognito session neither reads nor writes that file, so it explains every time.

The inhibitor is a fixed argument vector, and only idle sleep is held off:

| Platform | Program and arguments |
|---|---|
| macOS | `/usr/bin/caffeinate -i -w <this process's id>` |
| Windows | `powershell -NoProfile -NonInteractive -EncodedCommand <script>`, the script calling `SetThreadExecutionState(ES_CONTINUOUS \| ES_SYSTEM_REQUIRED)` and then reading its standard input to the end |
| every other platform | `systemd-inhibit --what=idle --who=bravebot --why=/caffeinate --mode=block <cat>`, `<cat>` being the absolute path of `cat` |

`<cat>` is found as [SANDBOX-30](sandboxing.md#SANDBOX-30) says and passed as an absolute path,
because a lookup of the bare name by `systemd-inhibit` would not judge where a link in a searched
entry leads. When no `cat` is found that way the inhibitor does not start. Whichever platform's
program it is, it is started with only the `PATH` entries that lookup searches, so a program it
looks up by name is found only among them.

Each one's standard input is a pipe this process holds, and each ends the hold when this process
ends, so a crash leaves no machine held awake. An inhibitor that will not start, and one that exits
by itself, is said in the transcript with the program's name, and `/caffeinate` is then off.

The desktop window's Brave Bot › Keep Computer Awake During Turns is the same setting for the whole
app. It is off at every launch, and while it is on the main process holds Electron's
`powerSaveBlocker` with `prevent-app-suspension` whenever any session has a turn in flight, and
lets go once none has, when the setting goes off, when the window closes and when the app quits.
The first time it is turned on a dialog says the same as the first `/caffeinate`, and nothing is
held until the person presses Enable. Enable writes `confirmed` to `~/.bravebot/caffeinate`, the
file the first `/caffeinate` writes, and the dialog is not shown where that file already says so,
so agreeing in the terminal or the window is agreeing in both. The window holds nothing between a
loop's ticks, and a watch holds nothing.

**Why.** A laptop that sleeps during a long turn, a loop or a `schedule_next` wait stops the request
in flight and the programs the turn runs, and the person comes back to a stalled session or a failed
request. Holding the machine only while work is pending keeps it from sleeping through that and lets
it sleep as usual otherwise; a watch is left out because it can wait for as long as the session is
open. The screen still locks, but the machine stays up with whatever credentials it holds, so the
command is off until a person has read that and asked for it a second time, which is where a person
working under a device policy finds out whether it is allowed. A hold that could not be kept turns
the command off, so nobody walks away from a machine they believe is held. Nothing from a model, a
file or a setting reaches the argument vector, and the one program it names is resolved from
directories no confined stage could have written, so the inhibitor is not a process running code we
did not write ([sandboxing.md](sandboxing.md)).

`verified-by: bravebot_tui::state::tests::a_loop_waiting_for_its_next_tick_holds_the_machine_awake`
`verified-by: bravebot_tui::state::tests::a_turn_holds_the_machine_awake_until_it_ends`
`verified-by: bravebot_tui::state::tests::a_missing_inhibitor_is_said_and_turns_caffeinate_off`
`verified-by: bravebot_tui::state::tests::the_first_caffeinate_says_what_it_does_and_holds_nothing`
`verified-by: bravebot_tui::app::tests::commands_other::the_caffeinate_command_explains_before_it_turns_on`
`verified-by: bravebot_tui::caffeinate::an_idle_session_holds_nothing_while_caffeinate_is_on`
`verified-by: bravebot_tui::caffeinate::pending_work_is_held_and_released_once_it_is_done`
`verified-by: bravebot_tui::caffeinate::caffeinate_off_holds_nothing_and_turning_it_off_releases`
`verified-by: bravebot_tui::caffeinate::a_missing_inhibitor_is_reported_and_turns_caffeinate_off`
`verified-by: bravebot_tui::caffeinate::the_first_caffeinate_explains_and_the_second_turns_it_on`
`verified-by: bravebot_tui::caffeinate::starting_a_program_that_does_not_exist_fails`
`verified-by: bravebot_tui::caffeinate::an_inhibitor_that_ended_by_itself_is_reported`
`verified-by: bravebot_tui::caffeinate::the_macos_inhibitor_holds_idle_sleep_for_this_process_alone`
`verified-by: bravebot_tui::caffeinate::the_inhibitor_holds_idle_sleep_and_starts_the_cat_it_was_found_at_byte_for_byte`
`verified-by: bravebot_tui::caffeinate::the_inhibitor_runs_the_installed_cat_and_never_one_a_stage_may_have_written`
`verified-by: bravebot_tui::caffeinate::an_inhibitor_with_no_cat_but_a_planted_one_is_not_started`
`verified-by: bravebot_tui::caffeinate::a_program_the_inhibitor_starts_by_name_is_never_one_a_stage_may_have_written`
`verified-by: bravebot_session::store::only_the_confirmed_word_is_an_agreement_to_caffeinate`
`verified-by: by-construction (the desktop main process is not a crate this workspace compiles, so ui/scripts/caffeinate.test.mjs drives its hold with a stand-in powerSaveBlocker: nothing is held while the setting is off or no turn runs, the hold is taken once and let go when the turns end, when the setting goes off and on quitting, and the menu item is a checkbox ticked from the window state; make check-ui runs the test)`

## Drafting the project's instructions

<a id="CMD-13"></a>
### CMD-13: `/init` asks the planner to draft `AGENTS.md`, and never where one exists

`/init` starts an ordinary turn whose prompt is a fixed text written in this program: write
`AGENTS.md` in the working directory, titled "Repository Guidelines", of 200 to 400 words, covering
structure, build and test commands, style, testing, and commit and pull request conventions. It
takes no argument, so `/init` followed by words is a prompt (CMD-2), and nothing the person typed
reaches the fixed text. The prompt is what the transcript shows as sent.

Where the working directory already holds a file named `AGENTS.md`, nothing starts: the command says
so and no turn runs. This is a check on the name, made without reading the file, so a link with no
target counts and what an existing file says cannot decide anything.

The turn reads what any turn may read, and the prompt adds no reach. In a workspace the person
vouched for, the planner reads the project's files and writes from them. In one they did not, a read
of a project file returns a reference and not the lines ([READ-1](tools/read-file.md#READ-1)), and
the prompt tells the planner to ask the person with `ask_user` and write from their answers. The
write is `write_file`, so it is shown and asked about like any other write, and a file written under
this name is read from the next turn on ([INSTR-7](instructions.md#INSTR-7)).

**Why.** A guide drafted from bytes nobody vouched for would be a standing instruction file built from
untrusted content, and with quarantine on the planner never has those bytes ([AGENTS.md](../../agents/AGENTS.md)), so
the only footing it has there is what the person says. Refusing on the name keeps `/init` from
offering a write over a file somebody wrote, and keeps the check from depending on content.

`verified-by: bravebot_tui::app::tests::commands_other::the_init_command_starts_a_turn_with_the_drivers_own_prompt`
`verified-by: bravebot_tui::app::tests::commands_other::the_init_command_starts_no_turn_where_agents_md_exists`
`verified-by: bravebot_tui::init_command::a_file_of_the_name_is_there_whatever_it_holds`
`verified-by: bravebot_tui::init_command::a_link_with_no_target_is_there`
`verified-by: bravebot_tui::init_command::the_prompt_names_no_path_for_the_person_to_vouch_for`
`verified-by: bravebot_tui::init_command::the_prompt_asks_for_the_file_to_be_written_to_agents_md_with_write_file`
`verified-by: bravebot_tui::init_command::the_prompt_asks_for_the_title_repository_guidelines`
`verified-by: bravebot_tui::init_command::the_prompt_asks_for_between_200_and_400_words`
`verified-by: bravebot_tui::init_command::the_prompt_asks_for_each_of_the_five_areas`
`verified-by: bravebot_tui::init_command::the_prompt_tells_the_planner_to_ask_the_person_with_ask_user_where_it_cannot_see`
`verified-by: bravebot_agent::turn::a_file_the_planner_may_not_see_is_reserved_rather_than_opened`

<a id="CMD-18"></a>
### CMD-18: `/review` asks the planner to review a diff, and the diff reaches no model that may not see it

`/review` starts an ordinary turn whose prompt is a fixed text written in this program, about one of
five targets: the uncommitted changes (the bare command), `staged`, `since <ref>`, `commit <ref>`,
or `pr <number or address>`. Words after the target, or after the command where it names none, are
carried into the prompt as what the person wants looked at. The four target words are reserved only
as the first word, so `/review the staged changes` reviews the uncommitted changes with that focus.
The prompt is what the transcript shows as sent, and typed during a turn the line waits (CMD-8).

A `<ref>` is accepted only if it cannot be read by `git` as something else: not empty, at most 200
characters, no leading `-`, no `..`, and only letters, digits and `. _ / - ~ ^`. A pull request is
digits or a `https://github.com/<owner>/<repo>/pull/<number>` address. Anything else is a usage note
and no turn starts.

The prompt tells the planner to fetch the diff with `run`, and the turn reads what any turn may
read: `run` returns lines or a reference by the same rules as any output
([TOOL-1](tools/tool-surface.md#TOOL-1)), the prompt adds no reach, and it names no path with `@`, so sending it
vouches for nothing. Where the diff comes back as a reference, the prompt tells the planner to hand
the reference to `spawn_processor` and not to read it another way, so the findings are the
processor's remark, drawn for the person as untrusted content ([PROC-7](processors.md#PROC-7),
[PROC-11](processors.md#PROC-11)) and shown to no
model. The prompt also tells the planner to read a `REVIEW.md` in the working directory with
`read_file`, as the project's account of what to flag or leave alone. That read is an ordinary one
([READ-1](tools/read-file.md#READ-1)): the planner sees the lines where the trust map vouches for
the file, and a reference where it does not, in which case the prompt tells it to review without
the file and not to reach it another way. The prompt reads no file to build itself, and the file
guides the report without lifting any limit the prompt sets. The prompt forbids writes, commits,
pushes and comments; the tool surface is what enforces that, as for every turn, and the prompt
asks only. Nothing the driver does branches on the diff,
the findings or a verdict: no part of the turn reads them.

A `/review` is a command, so a prompt file or skill of that name is shadowed by it (CMD-17).

**Why.** A review exists to read changes the planner may not be allowed to see, and the answer to
that elsewhere is a processor whose output goes to the person. A typed record of findings that the
planner could act on would be the driver branching on processor output, which the design reserves for
the exceptions in [labels.md](labels.md) that read a processor's or a check's answer and which needs the maintainers' agreement
before it is built. This command is the part that needs none of that.

`verified-by: bravebot_tui::app::tests::commands_other::the_review_command_starts_a_turn_with_the_drivers_own_prompt`
`verified-by: bravebot_tui::app::tests::commands_other::the_review_command_starts_no_turn_for_a_target_it_cannot_use`
`verified-by: bravebot_tui::app::tests::commands_other::a_prompt_containing_the_review_command_or_a_longer_word_is_still_a_prompt`
`verified-by: bravebot_tui::app::tests::commands_other::the_review_command_waits_for_a_running_turn`
`verified-by: bravebot_tui::app::tests::commands_words::every_command_in_the_table_dispatches`
`verified-by: bravebot_tui::review_command::a_bare_command_reviews_the_uncommitted_changes`
`verified-by: bravebot_tui::review_command::each_reserved_word_names_its_target`
`verified-by: bravebot_tui::review_command::words_after_the_target_are_the_focus`
`verified-by: bravebot_tui::review_command::a_reserved_word_only_counts_as_the_first_word`
`verified-by: bravebot_tui::review_command::a_target_word_without_a_usable_name_is_refused`
`verified-by: bravebot_tui::review_command::a_ref_that_git_would_read_as_something_else_is_refused`
`verified-by: bravebot_tui::review_command::the_prompt_names_the_target_and_carries_the_focus`
`verified-by: bravebot_tui::review_command::the_prompt_names_no_path_for_the_person_to_vouch_for`
`verified-by: bravebot_tui::review_command::the_prompt_sends_a_diff_it_may_not_see_to_a_processor`
`verified-by: bravebot_tui::review_command::the_prompt_reads_review_md_through_read_file_and_goes_on_without_it_when_hidden`

## Picking up another session

<a id="CMD-14"></a>
### CMD-14: `/resume` leaves for another recorded session, restored as `--resume` restores it

`/resume` with no argument draws the list `--resume` draws ([SESSION-8](sessions.md#SESSION-8)),
marking the session being run as the current one, and `/resume <id>` names a record of this directory. Either way
the running session ends and the next begins from the record chosen through the path a start with
`--resume` takes, so its transcript, spend, trust map, programs and rules are the record's own and
nothing the session left granted reaches it: the directories opened and the checkouts kept are
closed, and a loop, a goal and the watches end ([SESSION-31](sessions.md#SESSION-31)). The session
left is written as its last turn left it and stays resumable. Servers started for the process are
not restarted.

Only the id is read from the line, and it is checked for the shape of a session's name before it
reaches a path, so one that climbs out of the sessions directory reads nothing. The line is never a
prompt, and none of it is sent. Escape or Ctrl-C in the list stays in the session. The command is
refused, with a line that does not repeat the id typed, for an id that names no record, for the
session already open, for a manifest run ([SESSION-10](sessions.md#SESSION-10)), and for a record
a running background session holds ([BG-9](background-sessions.md#BG-9)). An id that names no record
gets the one line `no session with that id in this directory`, whether or not the directory holds
another session. Typed during a turn it waits for the turn to end (CMD-8).

**Why.** The picker, the restoration and the refusals already exist for the flag, and a second
route into them would restore a different set. Choosing a record reads none of its content to
decide, so the command only says which one the person meant.

`verified-by: bravebot_tui::app::tests::commands_other::the_resume_command_carries_its_id_and_is_never_a_prompt`
`verified-by: bravebot_tui::app::tests::commands_behind_a_waiting_line::the_resume_command_waits_for_the_turn_in_flight`
`verified-by: bravebot_tui::sessions::resume_by_id_reads_the_record_named_and_refuses_what_it_cannot_continue`
`verified-by: bravebot_tui::sessions::resume_refuses_a_record_a_running_background_session_holds`
`verified-by: bravebot_tui::sessions::resume_by_id_does_not_follow_an_id_out_of_the_sessions_directory`
`verified-by: bravebot_tui::app::tests::commands_other::resuming_ends_the_session_and_leaves_its_record_resumable`
`verified-by: bravebot_tui::app::tests::commands_other::resume_where_the_directory_holds_no_other_session_stays_and_does_not_echo_the_id`
`verified-by: bravebot_tui::app::tests::commands_other::resuming_ends_the_loop_the_goal_the_watches_and_the_checkouts_the_session_kept`
`verified-by: bravebot_tui::app::tests::commands_other::typing_resume_with_an_id_leaves_the_loop_with_the_record_chosen`
`verified-by: bravebot_tui::sessions_screen_tests::a_bare_resume_lists_the_other_sessions_beside_the_current_one_and_keeps_the_session`

<a id="CMD-15"></a>
### CMD-15: `/request` opens the last request built, and takes no argument

`/request` opens a read-only view of the last request a turn built for the planner, which
[TRACE-9](trace.md#TRACE-9) states, including which instruction files were loaded into it and how
many bytes each contributed. It takes no argument, so `/request` followed by words is a
prompt (CMD-2). It reads what the session already holds in memory, so it is carried out as it is
typed while a turn runs (CMD-8), and it starts no turn and sends nothing. It is a command, so only a
line a person typed reaches it (CMD-1).

The desktop window's Chat › Last Request… shows the same request through the bridge's
`session.report.request`, in a read-only dialog. The bridge answers it from the session's report
store, which the turn writes the request into, and not from the state the turn holds, so the item is
offered and answered while a turn runs. Before any turn has sent a request the dialog says so.

**Why.** The view answers what the planner was just sent, which is most worth asking while a turn is
running.

`verified-by: bravebot_tui::app::tests::commands_other::the_request_command_opens_the_view_and_starts_no_turn`
`verified-by: bravebot_tui::app::tests::commands_other::words_after_the_request_command_make_a_prompt`
`verified-by: bravebot_tui::app::tests::commands_behind_a_waiting_line::only_the_commands_that_touch_nothing_the_turn_holds_skip_the_queue`
`verified-by: bravebot_tui::remote_confirm::the_request_a_turn_built_travels_to_the_thread_that_draws_it`
`verified-by: bravebot_ui_bridge::reports_tests::the_request_report_is_none_before_a_turn`
`verified-by: bravebot_ui_bridge::reports_tests::the_reports_are_answered_while_a_turn_holds_the_session`
`verified-by: by-construction (the desktop window is not a crate this workspace compiles, so ui/scripts/commands.test.mjs asserts that Chat › Last Request… is offered on an open chat during a turn and after it and is routed to its own action, and ui/scripts/reports.test.mjs that the dialog says no request has been sent before any turn; make check-ui runs both)`

<a id="CMD-16"></a>
### CMD-16: `/recap` asks for a short account of the session, in the way `/btw` asks a question

`/recap` takes no argument, so `/recap` followed by words is a prompt (CMD-2). It sends a copy of the
conversation with a fixed question on the end, written in this program and never read from the line,
and the exchange is untouched afterwards, as for `/btw` ([watching.md](watching.md)). The request
offers no tools and is made through no processor, because the exchange is what the planner was
already shown. The answer is cut to 400 characters, ending in an ellipsis where it was cut, before
it is drawn and before it is offered to the record, so a model that ignores the length it was asked
for cannot exceed it. It is answered and recorded as an aside is: a row in the mode Ctrl-L opens, and
written down only where the exchange had met nothing untrusted ([SESSION-20](sessions.md#SESSION-20)). It is
not a turn. Typed during a turn it waits for the turn to end (CMD-8).

The desktop composer takes the bare `/recap` and sends it to the bridge as `session.recap`, never as
a prompt. The bridge asks the same fixed question with the same limit and keeps the answer as an
aside labelled `/recap`. While a turn runs the bridge refuses it as `turn_in_flight`, and the window
puts the line in the queue as a recap, asked again when the turn ends rather than sent. Its answer is
read where a `/btw` answer is ([WATCH-19](watching.md#WATCH-19)). The recap the terminal makes on its
own for a person who has been away is the terminal's alone (CMD-20).

**Why.** A person returning to a long session needs to know where it stands, and reading the
transcript back to find out is the cost the command removes. Sending it as a prompt would put the
question and the account into the conversation the planner reads for the rest of the session.

`verified-by: bravebot_tui::app::tests::commands_other::the_recap_command_is_a_recap_and_not_a_prompt`
`verified-by: bravebot_tui::app::tests::commands_other::a_prompt_containing_the_recap_command_or_a_longer_word_is_still_a_prompt`
`verified-by: bravebot_tui::app::tests::commands_words::every_command_in_the_table_dispatches`
`verified-by: bravebot_agent::turn::a_recap_is_cut_to_its_limit_and_leaves_the_conversation_alone`
`verified-by: bravebot_agent::aside::a_recap_longer_than_the_limit_is_cut_to_it`
`verified-by: bravebot_agent::aside::a_recap_within_the_limit_is_not_cut`
`verified-by: bravebot_agent::aside::the_recap_limit_counts_characters_rather_than_bytes`
`verified-by: bravebot_agent::aside::a_recap_asks_its_own_question_with_a_limit_and_leaves_the_exchange_alone`
`verified-by: bravebot_ui_bridge::asking_aside::a_recap_at_rest_asks_the_recap_question_with_no_tools`
`verified-by: bravebot_ui_bridge::asking_aside::a_recap_is_cut_to_its_limit`
`verified-by: bravebot_ui_bridge::asking_aside::a_recap_is_not_added_to_the_exchange`
`verified-by: bravebot_ui_bridge::asking_aside::a_recap_is_in_the_record_when_the_session_is_opened_again`
`verified-by: bravebot_ui_bridge::asking_aside::a_recap_while_a_turn_runs_is_refused_as_turn_in_flight`
`verified-by: bravebot_ui_bridge::aside::an_answer_is_shown_kept_and_charged`
`verified-by: by-construction (the desktop renderer is not a crate this workspace compiles, so ui/scripts/aside-command.test.mjs asserts that only the bare /recap is the command, that a /recap the bridge refuses with turn_in_flight waits in the queue as a recap and is asked again when the turn ends rather than sent as a prompt, and that its aside.done answer becomes a narration row and never a prompt; make check-ui runs it)`

<a id="CMD-17"></a>
### CMD-17: a line starting with the name of a prompt file is replaced by the file's text, and sends nothing

On Enter, a line whose first word is `/name` is looked up as `~/.bravebot/prompts/name.md`. Where the
file exists, the line is replaced in the box by the file's text after its front matter, with
`$ARGUMENTS` set to the rest of the line and `$1` to `$9` to its whitespace-separated words (a
missing word is nothing). The substitution is a single pass, so text from the line is never read for
another placeholder. Nothing is sent: the next Enter sends the text as a prompt, once the person has
seen it. Mid-turn the same press expands and does not queue.

A `name` is ASCII letters, digits, `-` and `_`, so it cannot leave the directory or name a hidden
file. A word the command table claims is never a name, so no file shadows a command or changes
`/init the project` from a prompt (CMD-2). A first word with no file is a prompt as typed. A
project's own `<workspace>/prompts/name.md` is read too, but only where the trust map vouches for
the `prompts` directory, the vouch a skill directory needs ([SKILL-4](skills.md#SKILL-4)): where it
does not, the workspace directory is not read and a line naming a file only there is a prompt as
typed, exactly as if no file named it. Where a name is in both directories, the workspace's file is
used, a project's own shadowing the person's the way a project's own skill shadows a global one of
the same name. Shell mode does not look anything up, nor does a row the person moved to in the
list.

The map is asked again about the file the lookup settled on, at the press that expands the line, and
the file is read only where the map vouches for it and everything under it. A turn that writes
untrusted bytes to `<workspace>/prompts/ship.md` leaves the vouch for the directory standing, so the
vouch that named the directory is not the answer for the file. A file the map no longer vouches for
is refused by name and path and nothing is sent, and the person's own file of the same name is not
read in its place: a name that answered to the project does not quietly answer to somewhere else.

A file that is not a regular file, not UTF-8, over 64 KiB, empty after its front matter, or whose
text would begin with a command word is not used: the line stays as typed, a note says why, and
nothing is sent. The note names the file that was read, so a refusal of a project's own file names
the path under the workspace and not the person's directory, and such a file is refused rather than
falling through to the person's file of the same name. The last refusal keeps CMD-1: no command is
carried out from text read out of a file.

The `agent` and `model` keys each name a form the file fills, and each form is only a line or a
picker until the person acts on it. An `agent: name` key of one word makes the box
`/agent name <text>`, which is sent when the person presses Enter on it, and the name is then
compared against the resolved set as for any other ([addressing-a-definition.md](addressing-a-definition.md)).
A `model: name` key of one word leaves the box holding the text and opens the `/model` picker with
the cursor on the row whose key, and failing that whose name, is `name`, with the model in use still
marked as current. Nothing is chosen until the person presses Enter on a row, and Esc leaves the
model as it was. A name the list does not hold is said, and the cursor opens where `/model` opens
it. It is asked for as `/model` is (CMD-8), so mid-turn it opens as `/model` does, and in a session
started under a definition that fixes the model ([cli.md](cli.md)) it opens no picker and says so,
and the text stays in the box. A `model` or `agent` of more than one word, and a file that has both
keys, are refused as a file that cannot be used is, since the box holds one form. The text of a file
that has a `model` key is held to the same rule as one that has none: it may not begin with a
command word.

`/model` takes the scope words `project` and `session`, each optionally followed by `clear`, and no
model name. `/model project` opens the same picker in the project scope, recording the pick per
project under `~/.bravebot/project-model/<key>`. `/model session` opens the same picker in the scope
that records nothing: Enter puts the row in force for this session only and writes nothing to disk,
so the next session opens on the model it would have had without this one. `/model project clear`
and `/model session clear` clear the corresponding override, falling back to the next precedence
level (`session > project > global`), or report that none is set. Where `/model project clear` cannot
remove the saved record, because the state directory could not be prepared or the file could not be
deleted, the project pick is still gone from this session and the note says the saved model returns
at the next start; a pick the start set aside stays set aside, so the global pick stays masked,
until the record is removed. A session that moves to another
directory with `/cd` reads the project pick of the new directory by the rules the start applied to
the first one: a model `--model` named is not replaced by it, a checkout's settings that outrank a
pick are not overridden by it, and a model this machine may not request is set aside as it is at
the start ([BACKEND-11](backends.md#BACKEND-11)). Attempting to set a lower scope
while a higher-precedence override is active (global `/model` while a project or session model is
set, or `/model project` while a session model is set) is refused with an error naming the clear
command to run first. The bare word opens the picker in the scope
that records the pick for every session, and Tab in the open picker cycles
through the three scopes (`every session`, `this project`, `this session only`) in both directions
([VIEW-14](terminal-transcript.md#VIEW-14)). The words are
matched whole and in lower case, so `/model sessions`, `/model Session`, `/model Project`, and
`/model session now` are prompts. In a session started under a definition that fixes the model,
`/model project`, `/model session`, `/model project clear`, and `/model session clear` are refused
as the bare word is. An incognito session takes any pick and records
nothing. A `model` key in a prompt file opens the picker in the scope of the bare word.

A pick made with `/model session` belongs to the session that made it. `/clear` and `/handoff` begin
a new conversation in the same session and keep the pick. `/branch` goes on in the same session and
keeps it, and writes it into neither the copy's record nor `~/.bravebot/model`. `/resume` opens
another session, which opens on the model a new session would have, the recorded pick, so it does
not carry the pick. A session's record names the model that answered, not the model chosen, so a
resume does not take a pick from it.

Any other word after `/model`, a model name included, is not a command. `/model <name>` stays a
prompt (CMD-2), and the row under the box says so while the turn it begins runs, as it does for any
command typed with words after it where it takes none. The picker is where a name is checked against
the roster and where the person sees the row, and a command that took the name would apply it
without that look. A prompt file's `model` key also leaves the file's text in the box to send after
the choice, which a `/model <name>` line has no room for.

**Why.** A prompt used often should be a word, and the file is the person's own, so it is as trusted
as their typing. A project's own file is read the same way a project's own skill is: only where the
trust map vouches for the directory, so a file nobody vouched for cannot reach the box by its name
alone. The question is asked of the file at the press and not of the vouch that named the directory,
because a turn can write to a file in a directory a person vouched for, and a vouch recorded before
that write does not cover what the write put there. Putting the text in the box before it is sent
keeps what reaches the planner a line the person saw. Refusing a body that opens with a command, and
not looking the name up in a directory listing, keep CMD-1 and CMD-7 whole. The `model` name only
moves a cursor, so no model is put in force by a file, and `!` commands and `@` includes are not
read from a file.

`verified-by: bravebot_tui::app::tests::commands_other::a_prompt_file_expands_into_the_box_and_is_sent_by_the_next_enter`
`verified-by: bravebot_tui::app::tests::commands_other::a_slash_word_with_no_file_is_sent_as_typed`
`verified-by: bravebot_tui::app::tests::commands_other::a_file_named_for_a_command_does_not_replace_it`
`verified-by: bravebot_tui::app::tests::commands_other::a_prompt_file_that_cannot_be_used_is_said_and_not_sent`
`verified-by: bravebot_tui::app::tests::commands_other::a_prompt_file_is_not_expanded_in_shell_mode`
`verified-by: bravebot_tui::app::tests::commands_other::enter_on_a_highlighted_row_takes_the_row_not_a_file`
`verified-by: bravebot_tui::app::tests::commands_other::a_prompt_file_expands_while_a_turn_is_running_before_it_is_queued`
`verified-by: bravebot_tui::app::tests::commands_other::a_prompt_file_naming_a_model_fills_the_box_and_asks_for_the_picker`
`verified-by: bravebot_tui::app::tests::commands_other::a_prompt_file_naming_a_model_opens_no_picker_under_a_definition_that_names_one`
`verified-by: bravebot_tui::app::tests::commands_other::a_prompt_file_naming_a_model_asks_for_the_picker_while_a_turn_is_running`
`verified-by: bravebot_tui::app::tests::commands_other::escape_on_the_picker_a_prompt_file_opened_leaves_the_model_and_the_text`
`verified-by: bravebot_tui::model_prompt::a_picker_opened_for_a_named_model_puts_the_cursor_on_it_when_the_rows_arrive`
`verified-by: bravebot_tui::model_prompt::a_named_model_the_list_lacks_is_said_and_the_cursor_stays_on_the_one_in_use`
`verified-by: bravebot_tui::prompt_files::a_model_in_the_front_matter_is_named_beside_the_body`
`verified-by: bravebot_tui::prompt_files::a_model_that_is_not_one_word_or_comes_with_an_agent_is_refused`
`verified-by: bravebot_tui::prompt_files::arguments_and_positions_are_filled_from_what_followed_the_name`
`verified-by: bravebot_tui::prompt_files::text_that_came_from_the_line_is_not_read_for_placeholders`
`verified-by: bravebot_tui::prompt_files::front_matter_is_not_put_in_the_box`
`verified-by: bravebot_tui::prompt_files::bang_and_at_text_in_a_file_is_left_as_written`
`verified-by: bravebot_tui::prompt_files::an_agent_in_the_front_matter_fills_the_agent_form`
`verified-by: bravebot_tui::prompt_files::an_agent_that_is_not_one_word_is_refused`
`verified-by: bravebot_tui::prompt_files::only_a_plain_name_is_looked_up_and_only_inside_the_directory`
`verified-by: bravebot_tui::prompt_files::a_name_a_command_claims_is_never_a_file`
`verified-by: bravebot_tui::prompt_files::a_body_that_opens_with_a_command_is_refused`
`verified-by: bravebot_tui::prompt_files::a_file_that_cannot_be_used_is_refused_rather_than_ignored`
`verified-by: bravebot_tui::prompt_files::a_vouched_workspace_directory_is_read`
`verified-by: bravebot_tui::prompt_files::a_name_in_both_directories_is_the_workspace_file`
`verified-by: bravebot_tui::prompt_files::with_no_workspace_directory_the_name_is_looked_up_at_home_alone`
`verified-by: bravebot_tui::prompt_files::workspace_directory_is_none_where_the_trust_map_does_not_vouch_for_it`
`verified-by: bravebot_tui::prompt_files::workspace_directory_is_the_prompts_directory_once_vouched_for`
`verified-by: bravebot_tui::prompt_files::a_file_the_map_no_longer_vouches_for_is_refused`
`verified-by: bravebot_tui::prompt_files::a_distrusted_file_does_not_fall_through_to_the_home_file`
`verified-by: bravebot_tui::app::tests::commands_other::a_workspace_prompt_file_expands_into_the_box`
`verified-by: bravebot_tui::app::tests::commands_other::a_name_in_both_directories_expands_the_workspace_file`
`verified-by: bravebot_tui::app::tests::commands_other::a_name_only_in_an_unadopted_workspace_directory_is_sent_as_typed`
`verified-by: bravebot_tui::app::tests::commands_other::a_workspace_prompt_file_that_cannot_be_used_names_the_workspace_path`
`verified-by: bravebot_tui::app::tests::commands_other::an_unusable_workspace_file_does_not_fall_through_to_the_home_file`
`verified-by: bravebot_tui::app::tests::commands_other::a_workspace_file_the_map_no_longer_vouches_for_is_refused`
`verified-by: bravebot_tui::command_table::model_takes_exactly_the_scope_words_with_or_without_clear_and_nothing_else`
`verified-by: bravebot_tui::app::tests::commands_other::model_session_asks_for_the_picker_in_the_this_session_scope`
`verified-by: bravebot_tui::app::tests::commands_other::the_bare_model_command_opens_the_picker_and_marks_nothing`
`verified-by: bravebot_tui::app::tests::commands_other::a_model_taken_in_the_this_session_scope_is_not_recorded`
`verified-by: bravebot_tui::app::tests::commands_other::a_model_taken_in_the_every_session_scope_is_recorded`
`verified-by: bravebot_tui::app::tests::commands_other::model_scope_lines_under_a_definition_naming_a_model_are_refused_as_model_is`
`verified-by: bravebot_tui::app::tests::commands_other::project_model_precedence_clear_and_conflict_refusals`
`verified-by: bravebot_tui::app::tests::commands_other::a_directory_change_reads_the_new_projects_pick_by_the_rules_the_start_applies`
`verified-by: bravebot_tui::app::tests::commands_other::an_incognito_session_takes_a_session_only_pick_and_writes_nothing`
`verified-by: bravebot_tui::app::tests::commands_other::a_prompt_file_naming_a_model_opens_the_picker_in_the_every_session_scope`
`verified-by: bravebot_tui::app::tests::backends_models::a_resume_after_a_session_only_pick_opens_on_the_recorded_pick`
`verified-by: bravebot_tui::app::tests::commands_other::a_branch_keeps_a_session_only_pick_and_records_it_nowhere`
`verified-by: bravebot_tui::app::tests::commands_other::a_session_only_pick_survives_a_clear_and_a_handoff`

<a id="CMD-19"></a>
### CMD-19: `/context` divides the measured count of the last request into fixed sections

`/context` takes no argument, so `/context` followed by words is a prompt (CMD-2). It reports the
count the server gave for the last request ([INPUT-22](terminal-input.md#INPUT-22)) shared out over
eight sections written in this program: the system prompt, the instruction files, the skill list,
the tool definitions, what the person typed, what the planner wrote, tool results, and other
messages. A section is chosen from the role and the origin the driver recorded for a span, and its
size is the length in bytes of what was sent, scaled to the measured count with the remainders
given out so the rows add up to it. No name is read from a file, a result or a skill, no row is
chosen by what a span says, and a section with nothing in it has no row. It reads what the session
holds and sends nothing, so it is carried out as it is typed while a turn runs (CMD-8).

It breaks down the last request only. Where nothing has been measured, or there is no budget to
divide by, it says so as the context reading does; after a compaction it says that the conversation was
compacted, since the request on hand is of the conversation that was shortened; and where a count
is known but this session has built no request, it says that. None of these is drawn as a row of
zeros or as nothing. The figures are marked approximate, because bytes are not tokens.

The desktop window's Chat › Context Breakdown… shows the same breakdown through the bridge's
`session.report.context`, in the Notice dialog, and its Chat › Token Spend… shows what `/cost`
reports through `session.report.cost`. Both are offered while a turn runs. The bridge answers them
from the session's report store, which the turn writes its count, its spend and its request into,
and not from the state the turn holds. The sections are the ones this command uses, divided by the
same function, and each empty state is named in words, as here.

**Why.** One percentage cannot tell a person whether tool definitions, instructions or a few large
results fill the window, and so whether to compact, clear or trim what is loaded. Every input here is
a length the driver already holds, so nothing branches on untrusted content.

`verified-by: bravebot_tui::app::tests::commands_other::the_context_command_divides_the_measured_total_by_section`
`verified-by: bravebot_tui::app::tests::input_history_and_box::the_context_command_says_when_nothing_has_been_measured`
`verified-by: bravebot_tui::app::tests::commands_other::the_context_command_does_not_describe_a_conversation_it_has_no_request_for`
`verified-by: bravebot_tui::app::tests::commands_other::a_prompt_containing_the_context_command_is_still_a_prompt`
`verified-by: bravebot_tui::app::tests::commands_behind_a_waiting_line::only_the_commands_that_touch_nothing_the_turn_holds_skip_the_queue`
`verified-by: bravebot_agent::request_view::a_count_is_apportioned_in_whole_numbers_that_add_up_to_it`
`verified-by: bravebot_agent::request_view::each_span_is_counted_in_the_section_its_role_and_provenance_name`
`verified-by: bravebot_agent::request_view::a_section_with_nothing_in_it_is_left_out`
`verified-by: bravebot_agent::request_view::the_size_of_the_tool_definitions_is_what_was_sent`
`verified-by: bravebot_ui_bridge::reports_tests::the_context_report_divides_the_measured_count_by_section`
`verified-by: bravebot_ui_bridge::reports_tests::the_context_report_says_when_nothing_was_measured`
`verified-by: bravebot_ui_bridge::reports_tests::the_context_report_says_when_the_conversation_was_compacted`
`verified-by: bravebot_ui_bridge::reports_tests::the_context_report_does_not_divide_a_count_it_has_no_request_for`
`verified-by: bravebot_ui_bridge::reports_tests::the_cost_report_counts_the_running_turn_and_what_no_turn_accounts_for`
`verified-by: bravebot_ui_bridge::reports_tests::the_reports_are_answered_while_a_turn_holds_the_session`
`verified-by: by-construction (the desktop window is not a crate this workspace compiles, so ui/scripts/commands.test.mjs asserts that Chat › Token Spend… and Chat › Context Breakdown… are offered on an open chat during a turn and after it and are routed to their own actions, ui/scripts/reports.test.mjs that a measured context is broken down by section and called approximate and that each empty state is named, and ui/scripts/drive-reports.mjs opens every report from the real menu before, during and after a turn; make check-ui runs all three)`

<a id="CMD-20"></a>
### CMD-20: a person who has been away is given a recap, once, without asking

When the terminal has reported being left, at least five minutes have passed since the last turn
completed (or the number of seconds an `awaySummaryIdleSeconds` setting names), and the session has
had at least three turns, the interface does what `/recap` does (CMD-16), once, with nothing queued
behind it. It does not do it again until another turn has completed, and a recap the person asked
for counts as one. A terminal that reports no focus changes is taken to be in front of the person,
so it never recaps by itself. An `awaySummaryEnabled` setting of `false` turns it off, and any other
value, or none, leaves it on. A `false` in the person's own settings file or the file `--settings`
names stands whatever a checkout's `.bravebot/settings.json` or `settings.local.json` says: a
checkout may turn the recap off and may not turn it on, and `doctor` names a file whose `true` was
not obeyed ([BACKEND-24](backends.md#BACKEND-24)). `awaySummaryIdleSeconds` is a whole positive
count: zero, or anything that is not a whole count, leaves the five minutes in force. It is the
terminal interface's alone: a `-p` run and the desktop app have no such view and never make one.

Nothing from the conversation reaches the decision. It reads the clock, the focus reports, a count of
turns and the settings, all of which the interface holds itself.

**Why.** CMD-16 only helps a person who thinks to ask. A person returning to a long session is the one
least likely to remember what it was doing, and the first thing they would do is ask.

`verified-by: bravebot_tui::away::a_recap_is_due_once_every_condition_holds`
`verified-by: bravebot_tui::away::a_recap_waits_for_the_idle_time`
`verified-by: bravebot_tui::away::a_recap_waits_for_the_idle_time_the_setting_names`
`verified-by: bravebot_tui::away::a_recap_waits_for_the_terminal_to_be_left`
`verified-by: bravebot_tui::away::a_recap_waits_for_enough_turns`
`verified-by: bravebot_tui::away::a_recap_is_not_made_twice_in_a_row`
`verified-by: bravebot_tui::away::a_recap_is_not_made_where_the_setting_turned_it_off`
`verified-by: bravebot_tui::away::a_session_with_no_completed_turn_owes_nothing`
`verified-by: bravebot_tui::app::tests::commands_other::leaving_the_terminal_after_a_completed_turn_makes_a_recap_due`
`verified-by: bravebot_config::settings::only_a_boolean_turns_the_away_recap_off`
`verified-by: bravebot_config::settings::the_away_recap_switch_is_among_the_names_reported`
`verified-by: bravebot_config::settings::a_settings_file_names_how_long_before_the_away_recap`
`verified-by: bravebot_config::settings::a_checkout_may_turn_the_away_recap_off_and_not_on`
`verified-by: bravebot_tui::app::tests::commands_other::a_checkouts_away_recap_does_not_turn_the_recap_on`

<a id="CMD-21"></a>
### CMD-21: `/effort` spells out `session` and its levels after the word, and Tab finishes one

Once `/effort ` is typed, the box draws the scope words `project` and `session` and the five levels
it takes, `low`, `medium`, `high`, `xhigh` and `max`, as
`[project | session | low | medium | high | xhigh | max]` after the
caret in place of `[level]`. Once `/effort project ` or `/effort session ` is typed, with the caret
at the end of the line and outside shell mode, it draws `clear` and the five levels,
`[clear | low | medium | high | xhigh | max]`. That
hint is drawn after the exact lower-case words `project` and `session` and after no other word:
`/effort sessions `, `/effort Session `, `/effort Project `, and `/effort high ` have none, and
neither has a line where a second word is already being typed. The completion list keeps `[level]`
in the table, because every row's description starts after the longest word in the list and a
spelled-out hint would push all of them to the right, and it has no row for `/effort ` or
`/effort s`: the words and the levels are offered by the hint and by Tab. `--help` prints the
spelled-out form, `/effort [project | session | low | medium | high | xhigh | max]`. The hint, Tab
and `--help` are built from the set of levels the program accepts and the scope words, so a level
added there appears in all of them. The hint is cut at the edge of the row where the terminal is
narrower than it.

Tab after `/effort ` and the start of a word, with the caret at the end of the line, replaces the
start with `project`, `session`, or the level it fits, so `/effort p` becomes `/effort project`,
`/effort s` becomes `/effort session`, and `/effort h` becomes `/effort high`. Tab after
`/effort project ` or `/effort session ` and the start of a word replaces the start with `clear` or
the level it fits, so `/effort session h` becomes `/effort session high` and `/effort project c`
becomes `/effort project clear`, and scope words are not offered there. A start that fits several
words is carried as far as they agree and no further, so `m`, which fits `medium` and `max`, is
left as typed after `/effort `, `/effort project `, and `/effort session `. A finished word or level,
a word that fits none, a bare `/effort `, `/effort session` with nothing after it, `/effort sessions`,
a level after `/effort Session`, another command, a prompt that only mentions `/effort`, a line in
shell mode and a line whose caret is not at its end are left as typed. Tab never submits the line.

Nothing from the conversation reaches either. They read the typed line, the word `session` and the
fixed set of levels.

**Why.** The words a command takes are what a person cannot guess, and `[level]` did not say them.
Completing a start from the same set the command accepts keeps the hint, the completion and the
refusal for an unknown word in step.

`verified-by: bravebot_tui::render::tests::the_effort_command_offers_its_levels_after_its_word`
`verified-by: bravebot_tui::render::tests::after_a_scope_word_the_box_draws_clear_and_the_levels`
`verified-by: bravebot_tui::render::tests::the_effort_hint_with_both_scope_words_fits_eighty_columns_and_is_cut_below_that`
`verified-by: bravebot_tui::app::tests::commands_effort::the_effort_hint_lists_every_level_and_the_list_stays_short`
`verified-by: bravebot_tui::command_table::typing_effort_and_a_space_offers_the_scope_words_and_then_clear_and_the_levels`
`verified-by: bravebot_tui::command_table::a_start_fitting_session_and_a_level_is_carried_as_far_as_they_agree`
`verified-by: bravebot_tui::command_table::the_effort_hints_and_tab_and_the_levels_the_command_accepts_are_one_set`
`verified-by: bravebot_tui::command_table::the_effort_and_sandbox_hints_and_completions_offer_the_same_words`
`verified-by: bravebot_cli::running::help_lists_the_effort_command_with_the_session_word_and_the_levels`
`verified-by: bravebot_tui::render::tests::a_slash_offers_every_command_and_what_it_does`
`verified-by: bravebot_tui::app::tests::commands_effort::tab_finishes_a_level_started_after_the_effort_command`
`verified-by: bravebot_tui::app::tests::commands_effort::tab_leaves_alone_a_start_it_cannot_finish`
`verified-by: bravebot_tui::app::tests::commands_effort::tab_leaves_a_shell_line_alone`
`verified-by: bravebot_tui::app::tests::commands_effort::tab_leaves_a_line_alone_while_the_caret_is_not_at_its_end`

<a id="CMD-22"></a>
### CMD-22: `/sandbox`, `/limit`, `/review`, `/reach`, `/mcp`, `/procedures` and `/schedule` spell out what they take after the word

Once `/sandbox ` is typed, the box draws the four modes it takes, `strict`, `read-only`,
`workspace-write` and `off`, after the caret in place of `[<mode>]`. `/sandbox standard` is read
as `workspace-write` and is not listed. Tab after `/sandbox ` and the start of a mode, with the caret at
the end of the line, finishes it by the rule CMD-21 gives for `/effort`, so `/sandbox w` becomes
`/sandbox workspace-write`. The bare `/sandbox` opens a list of the same four modes
([SANDBOX-22](sandboxing.md#SANDBOX-22)).

`/limit` draws `[<n>[k|m] | <n> credits | off]`, the figures it takes, and not the words `tokens`
and `credits` as choices. `/review` draws `[staged | since <ref> | commit <ref> | pr <n>] [focus]`,
the targets its parser reads. `/reach` draws the credential scopes, the `write` and `always`
words, `remove <n>` and `keys`. `/mcp` draws `[list | reconnect | disable | remove]`, the
constants its parser reads, and `/procedures` draws `[show | approve | reject | revoke <name>]` the
same way, where the table and the list keep `[action]` for both. In each, the words are
the ones the parser compares against, taken
from the type or constant it reads, so a mode, scope or target added there appears in the hint.
The completion list and the table keep the short form, so the description column does not move
and every row of the list shows its whole description on a terminal 120 columns wide.
`--help` prints the spelled-out form. `/style` and `/theme` list nothing after the word,
because a name there may come from a file a person wrote. `/schedule` completes the subcommand word
from `bravebot_schedule::words::SUBCOMMANDS` ([SCHEDULE-8](schedule.md#SCHEDULE-8)) and nothing
after it.

Nothing from the conversation reaches any of them. They read the typed line and fixed sets.

**Why.** A person cannot guess these words from `[<mode>]` or `[target]`, and a hint written
apart from the parser drifts from it.

`verified-by: bravebot_tui::render::tests::the_sandbox_command_offers_its_modes_after_its_word`
`verified-by: bravebot_tui::render::tests::the_mcp_command_offers_its_subcommands_after_its_word`
`verified-by: bravebot_tui::command_table::the_procedures_hint_names_every_word_the_usage_message_names`
`verified-by: bravebot_tui::render::tests::every_slash_row_shows_its_whole_description_at_120_columns`
`verified-by: bravebot_tui::app::tests::commands_effort::the_sandbox_hint_lists_every_mode_and_the_list_stays_short`
`verified-by: bravebot_tui::app::tests::commands_effort::the_limit_review_and_reach_hints_show_forms_their_parsers_take`
`verified-by: bravebot_tui::app::tests::commands_effort::tab_finishes_a_mode_started_after_the_sandbox_command`
`verified-by: bravebot_tui::command_table::tab_completes_the_schedule_subcommands`

<a id="CMD-23"></a>
### CMD-23: `/commit-message` puts a draft in the box, and the diff and the draft reach no planner

`/commit-message [--staged | --range <a>..<b>] [format]` reads the changes named and has a model
write one commit message for them. No argument and `--staged` are what is in the index and not in
`HEAD`, and `--range` is the changes between two commits, written `a..b` or `a...b`
([GIT-15](tools/read-git.md#GIT-15)). Each name is a branch, tag, hash or `HEAD~2`, with no leading
`-` and no `..` inside it. The two flags count only as the first word, so `/commit-message use
Conventional Commits` is the staged changes in that format. Words after the source are the person's
own and go to the processor as the format they want. A range that is not two such names is a usage
note and nothing is read or sent.

With no words after the source, the draft follows `commitMessage.instructions` where the person's
settings state one, and words typed after the command replace those instructions whole. The key is
read from the person's own settings file and the file `--settings` names only, as `processorModel`
is ([PROC-13](processors.md#PROC-13)): the text steers a model that reads files nobody vouched for,
so a project or local file that writes `commitMessage` is dropped and `doctor` names it
([BACKEND-24](backends.md#BACKEND-24)).

The driver reads the diff with the reader `read_git` uses, under a policy of its own that holds
`FileRead` and the network and no conversation, and hands it to a processor
([PROC-14](processors.md#PROC-14)). It is not a turn: nothing joins the transcript, the
conversation is neither read nor written, and the request carries no tool.

The draft goes to one place, the input box, as text the person reads, edits and sends. What is put
in the box is a fixed line, a blank line and the draft, so the line the person sends starts with a
word the driver wrote and a draft that spells `/clear` is a prompt like any other sentence
([CMD-1](#CMD-1)). Characters a terminal draws as nothing are taken out of the draft first, and the
number is said ([PASTE-10](pasting.md#PASTE-10)). Whatever was in the box is kept as the draft that
Up brings back. Nothing runs on the draft: the next Enter sends it as an ordinary prompt, so the
planner reads it only as words the person chose to send, and a commit follows only from the planner
being asked for one, through `run`, with the person asked about it as for any program.

Nothing is drafted, and the line says which of these held, where the repository is not one
`read_git` opens ([GIT-2](tools/read-git.md#GIT-2)), where the reader shows no file, where the diff
names a path nobody has vouched for ([LABEL-8](labels.md#LABEL-8)), where the diff of vouched paths
holds what looks like a credential ([CRED-15](credential-protection.md#CRED-15)), where the model
could not be used ([PROC-13](processors.md#PROC-13)) or where the answer marks no message. A diff cut
at the reader's cap is drafted from what was read and the line says so. Typed during a turn the
line waits for the turn to end (CMD-8).

A draft is put in the box only where every path the diff names is one the trust map vouches for
([LABEL-8](labels.md#LABEL-8)). Where one is not, the diff is not given to a model: the driver reads
the label the read gave the diff, which is fixed by the paths shown and not by what they hold, and
stops before the diff is scanned or any request is made. No usage is charged, the box is left as it
was and a note says no draft was written. The box is sendable, and the next Enter would send a
model's words about an unvouched path to the planner as the person's own typed line, which is not a
line the person wrote. The same holds `/handoff`'s brief and an enhancement's rewrite to
([SESSION-34](sessions.md#SESSION-34), [INPUT-48](terminal-input.md#INPUT-48)).

**Why.** A message is written from a diff the planner may not be allowed to read, and the answer to
that elsewhere is a processor. The draft is derived from that diff, so its integrity is the diff's,
and the one place it is released is a surface the person edits and a key the person presses. A
draft that would be discarded for that reason is not requested, so the bytes of a file nobody
vouched for decide neither whether a request is made nor which note is shown. A credential in a
diff of vouched paths is refused where the planner's own read would ask, because nobody is at a
prompt to agree.

`verified-by: bravebot_agent::commit_message::a_range_is_two_written_out_revisions`
`verified-by: bravebot_tui::app::tests::commands_other::the_commit_message_command_carries_its_source_and_is_not_sent_as_a_prompt`
`verified-by: bravebot_tui::app::tests::commands_other::the_commit_message_command_starts_no_request_for_a_range_it_cannot_use`
`verified-by: bravebot_tui::app::tests::commands_words::a_prompt_containing_the_commit_message_command_or_a_longer_word_is_still_a_prompt`
`verified-by: bravebot_tui::app::tests::commands_behind_a_waiting_line::the_commit_message_command_waits_for_a_running_turn`
`verified-by: bravebot_tui::app::tests::commands_words::every_command_in_the_table_dispatches`
`verified-by: bravebot_tui::app::tests::commands_other::a_draft_that_spells_a_command_is_sent_as_a_prompt_and_not_carried_out`
`verified-by: bravebot_tui::app::tests::commands_other::a_draft_has_the_characters_a_terminal_draws_as_nothing_taken_out`
`verified-by: bravebot_tui::app::tests::commands_other::a_draft_arriving_over_typed_text_keeps_the_text_as_a_draft`
`verified-by: bravebot_tui::app::tests::commands_other::a_stopped_or_failed_draft_leaves_the_box_alone`
`verified-by: bravebot_tui::commit_message_command::a_bare_command_drafts_from_the_staged_changes`
`verified-by: bravebot_tui::commit_message_command::a_range_names_its_source_and_the_rest_is_the_format`
`verified-by: bravebot_tui::commit_message_command::a_flag_only_counts_as_the_first_word`
`verified-by: bravebot_tui::commit_message_command::a_range_that_is_not_two_plain_revisions_is_refused`
`verified-by: bravebot_tui::commit_message_command::typed_words_replace_the_standing_instructions`
`verified-by: bravebot_config::settings::a_project_layer_cannot_write_the_commit_message_instructions`
`verified-by: bravebot_cli::running::doctor_names_the_file_of_a_checkouts_commit_message_instructions_that_are_not_obeyed`
`verified-by: bravebot_tui::commit_message_command::the_box_begins_with_the_leading_words_whatever_the_draft_says`
`verified-by: bravebot_agent::commit_message::a_range_is_drafted_from_its_diff_and_the_request_holds_no_tool`
`verified-by: bravebot_agent::commit_message::an_index_that_matches_head_sends_nothing`
`verified-by: bravebot_agent::commit_message::a_repository_the_map_does_not_trust_is_not_read_or_sent`
`verified-by: bravebot_agent::commit_message::a_diff_holding_a_credential_is_not_sent`
`verified-by: bravebot_agent::commit_message::an_answer_with_no_marker_is_no_draft`
`verified-by: bravebot_agent::commit_message::an_unvouched_diff_gives_no_draft_and_no_request_whatever_its_text_holds`
`verified-by: bravebot_tui::app::tests::commands_other::an_answer_with_no_message_leaves_the_box_alone_and_says_no_draft_was_written`

## Answering from what this program carries

<a id="CMD-24"></a>
### CMD-24: `/help` asks the planner to answer a question from the documentation this program carries

`/help <question>` starts an ordinary turn whose prompt is a fixed text written in this program
around the question: load the built-in skill `bravebot-help` with `load_skill` and answer from the
pages it lists, not from memory ([SKILL-17](skills.md#SKILL-17)). The question is the argument as
CMD-5 takes it and is carried into the prompt as typed. The prompt is what the transcript shows as
sent, and typed during a turn the line waits (CMD-8).

With no question the command says what it takes and no turn starts. `/help` followed by words is
the command, a longer word that starts with it is a prompt, and so is a sentence that mentions it
(CMD-2).

The fixed words of the prompt name no path with `@`, so sending them vouches for nothing. The
question is the person's own line, so an `@` in it is read as it is in any line they type
([NAME-1](naming-files.md#NAME-1)). The turn is marked as one the driver wrote the prompt of, so it is
not offered a later look at its own line ([SCHED-6](tools/schedule-next.md#SCHED-6)). The pages are
this program's own text and are trusted for that reason ([SKILL-12](skills.md#SKILL-12)). The turn
reads what any turn may read and the prompt adds no reach. Nothing the driver does branches on the
question or on the answer. A skill named `bravebot-help` that a turn would offer from another source
shadows the built-in ([SKILL-12](skills.md#SKILL-12)), and the turn then loads that one. A prompt file
or skill named `help` is shadowed by the command (CMD-17).

**Why.** The planner loads the skill on its own when the description fits the question
([SKILL-13](skills.md#SKILL-13)), and a person's wording may not fit it. The command names the
skill in the prompt, so the question is answered from the documentation of the running version
whatever the wording. The question goes into the driver's sentence and not the other way round, so
the typed line itself is never sent (CMD-4).

`verified-by: bravebot_tui::app::tests::commands_other::the_help_command_starts_a_turn_with_the_drivers_own_prompt_around_the_question`
`verified-by: bravebot_tui::app::tests::commands_other::the_help_command_with_no_question_says_what_it_takes_and_starts_no_turn`
`verified-by: bravebot_tui::app::tests::commands_other::a_help_question_typed_while_a_turn_runs_waits_and_then_starts_its_own_turn`
`verified-by: bravebot_tui::app::tests::commands_other::a_prompt_containing_the_help_command_or_a_longer_word_is_still_a_prompt`
`verified-by: bravebot_tui::app::tests::commands_other::a_help_turn_is_the_drivers_prompt_and_is_offered_no_later_look`
`verified-by: bravebot_tui::app::tests::commands_behind_a_waiting_line::only_the_commands_that_touch_nothing_the_turn_holds_skip_the_queue`
`verified-by: bravebot_tui::app::tests::commands_words::every_command_in_the_table_dispatches`
`verified-by: bravebot_tui::help_command::the_prompt_names_the_help_skill_and_carries_the_question_as_typed`
`verified-by: bravebot_tui::help_command::the_prompt_names_no_path_for_the_person_to_vouch_for`
`verified-by: bravebot_tui::app::tests::commands_other::a_help_questions_file_names_are_the_persons_while_its_prompt_is_the_drivers`

<a id="CMD-25"></a>
### CMD-25: `/changelog` shows the release notes this program carries, and starts no turn

`/changelog` puts the notes of the version that is running in the transcript, from the changelog
compiled into this program. Nothing is read, fetched or sent, and no turn starts. The notes are the
lines under that version's heading, each markdown link drawn as its text, under a heading that names
the version.

Where the changelog has no heading for the running version, the notes shown are the newest
release's and the heading says whose they are and which version runs, so they are not taken for the
running version's. A version matches only as a whole, so `0.1` is not the release `0.17.0`. A program
that carries no release says so.

The command takes no argument, so `/changelog` followed by words is a prompt (CMD-2). It touches
nothing a running turn holds, so typed during one it is carried out as it is typed (CMD-8). A prompt
file or skill named `changelog` is shadowed by the command (CMD-17).

The desktop window's Help › Release Notes… shows the same notes through the bridge's
`changelog.read`, as plain text under a heading that names the version, and says when they are the
newest release's rather than the running version's.

**Why.** The release notes are written for the people who run a version, and the version that
runs is what a person asking has in mind. The text is carried in the program, so the notes match
the build with no network and no checkout, and a model is not needed to read out a file.

`verified-by: bravebot_tui::app::tests::commands_other::the_changelog_command_shows_notes_and_starts_no_turn`
`verified-by: bravebot_tui::app::tests::commands_other::a_prompt_containing_the_changelog_command_or_a_longer_word_is_still_a_prompt`
`verified-by: bravebot_tui::app::tests::commands_other::the_changelog_command_is_carried_out_while_a_turn_runs`
`verified-by: bravebot_tui::state::tests::the_changelog_is_headed_by_the_running_version_and_has_its_links_written_as_text`
`verified-by: bravebot_tui::state::tests::the_changelog_of_a_build_with_no_notes_of_its_own_says_whose_notes_it_shows`
`verified-by: bravebot_tui::state::tests::a_changelog_with_no_release_says_so`
`verified-by: bravebot_agent::help::a_link_is_drawn_as_its_text_and_the_rest_of_the_line_is_untouched`
`verified-by: bravebot_agent::help::brackets_that_are_not_a_link_are_kept`
`verified-by: bravebot_agent::help::an_address_that_is_not_closed_takes_nothing_after_it`
`verified-by: bravebot_agent::help::a_backtick_left_open_does_not_hide_the_links_on_the_next_line`
`verified-by: bravebot_agent::help::an_address_with_parentheses_of_its_own_is_one_address`
`verified-by: bravebot_agent::help::an_image_and_a_link_in_a_code_span_are_kept_and_a_link_after_them_is_not`
`verified-by: bravebot_agent::help::a_release_is_the_lines_under_its_heading_up_to_the_next_heading`
`verified-by: bravebot_agent::help::only_a_line_that_begins_with_the_heading_mark_starts_a_release`
`verified-by: bravebot_agent::help::a_release_is_found_by_its_whole_version_and_else_the_newest_is_given`
`verified-by: bravebot_agent::help::the_carried_changelog_lists_releases_newest_first_and_the_newest_has_notes`
`verified-by: bravebot_ui_bridge::help::the_notes_say_whether_they_are_the_running_versions`
`verified-by: bravebot_ui_bridge::help::a_build_with_no_release_answers_with_no_notes`

## Running a prompt of an MCP server

<a id="CMD-26"></a>
### CMD-26: a line that starts with the word of an MCP server's prompt runs it, and is sent as the line it is

The prompts of the servers a session reached are rows of the list a slash opens, among the skills
(CMD-9) and in name order with them. A row is `/mcp__<alias>__<word>`, says which server it came
from and what the server said about the prompt, and once the word is typed in full the box draws
what it takes after the caret, each required argument as `name=<value>` and each optional one in
brackets. A row is offered, and the word drawn as recognised (CMD-10), only where it begins the
line, since that is the one place a line runs it. Taking a row writes the word and each argument
the prompt cannot run without as a space and `name=`, so the person gives values and retypes no
name the row drew, and nothing else: an optional argument is left to be added, and a prompt that
needs none gets the word and a space. No row is offered while work runs, in shell mode, or for a
server turned off.

A line whose first word is `/mcp__<alias>__<word>`, where the alias is one of a server this session
reached and the word is one a tool may be named, runs that prompt. What follows the word is its
arguments: `name=value` pairs separated by spaces, with a value that holds spaces in double
quotes, where `\"` and `\\` stand for a quote and a backslash. A word that is not a pair, an
argument given twice, a name an argument may not have and a quote that does not close are said, and
the line stays in the box and is not sent, at rest and mid-turn alike. A word that two reached
servers' aliases both begin names neither, since either could be the one meant and the arguments go
to one of them: it is said and the line is not sent. A line that begins this way and names no
server this session reached, or whose word is not one a tool may be named, is a prompt like any
other sentence (CMD-2).

The line is sent as the prompt it is, and the turn it starts fetches the prompt, which
[mcp.md](mcp.md) says how to label. Nothing in the line is compared with what a server listed: the alias is
compared with the servers the person declared, and the word and the arguments are the person's own
and are the whole of the request. A name a taken row wrote is a word of the line like any other,
so a line reads the same whether it was typed or taken. Only a line the person wrote runs a prompt. A line this program
composed to carry a goal on does not, and a prompt file whose text would run a prompt of a server
this session reached is refused as one opening with a command is (CMD-17). A line that reaches a
turn without parsing, as a `/loop`'s prompt can, is sent as the sentence it is and the person is
told the prompt was not fetched.

**Why.** A server's words are its own, so the rows follow the rule skills do (CMD-7): the word is
one a tool may be named, so it cannot read as a sentence, and the row says where it came from. The
line is sent rather than dispatched because the keystroke is the person's endorsement of one fetch
and nothing else. It does not vouch for what the server says, which reaches the planner as a
reference and never as text. A prompt that was a command would have a path that carries a server's
word into a dispatch that decides something.

`verified-by: bravebot_tui::app::tests::commands_other::a_servers_prompt_is_offered_at_the_start_of_a_line`
`verified-by: bravebot_tui::app::tests::commands_other::a_servers_prompt_is_not_offered_after_other_words`
`verified-by: bravebot_tui::app::tests::commands_other::taking_a_prompt_row_writes_its_word_and_required_argument_names_and_sends_nothing`
`verified-by: bravebot_tui::skills::taking_a_row_writes_the_names_of_the_arguments_a_prompt_cannot_run_without`
`verified-by: bravebot_tui::app::tests::commands_other::a_line_running_a_prompt_with_words_that_are_not_arguments_is_said_and_not_sent`
`verified-by: bravebot_tui::app::tests::commands_other::a_line_running_a_prompt_with_words_that_are_not_arguments_is_not_queued`
`verified-by: bravebot_tui::app::tests::commands_other::a_line_the_person_wrote_carries_its_prompt_to_the_turn`
`verified-by: bravebot_tui::render::tests::a_servers_prompt_row_names_its_server_and_what_it_takes`
`verified-by: bravebot_tui::render::tests::a_servers_prompt_is_drawn_as_recognised_only_from_the_first_word`
`verified-by: bravebot_tui::app::tests::commands_other::a_line_naming_two_servers_or_no_argument_name_is_said_and_not_sent`
`verified-by: bravebot_tui::app::tests::commands_other::a_prompt_file_whose_text_would_run_a_servers_prompt_is_refused`
`verified-by: bravebot_agent::mcp::a_typed_line_names_a_prompt_only_of_a_server_this_session_reached`
`verified-by: bravebot_agent::mcp::arguments_are_pairs_and_a_quoted_value_may_hold_spaces`
`verified-by: bravebot_agent::mcp::a_quoted_value_unescapes_a_quote_and_a_backslash_and_nothing_else`
`verified-by: bravebot_agent::mcp::words_that_are_not_arguments_are_refused_naming_the_word`

<a id="CMD-27"></a>
### CMD-27: `/mode <skill>` keeps a skill applied to every turn, and `/mode off` leaves it

`/mode` alone says which skill is the session's mode, or that there is none, and lists the names it
could take. `/mode <skill>` takes one by its whole name, among the skills a turn starting now would
resolve, read the way the box offers them ([CMD-9](#CMD-9)): through the trust map and the rules, so
a skill from a project nobody vouched for is not named, offered or taken. A name that matches none,
a prefix, another case and a name with a space after it, keeps the mode that was there and says so.
`/mode off` leaves the mode. The name is stored in the session's record ([SKILL-21](skills.md#SKILL-21))
and shown in the border of the box while the mode stands, so a person who has forgotten it is told by
the place they type in.

The command's word is written in this program like every other ([CMD-7](#CMD-7)): no skill becomes a
command, and a skill called `mode` is not offered as a row. A command typed in full is offered first, so Enter on
`/mode` runs it although `/model` shares its letters. Only a line a person typed sets or clears
a mode. A mid-turn `/mode` waits for the turn to end, which is the kind CMD-8 gives every command it
does not name: the turn in flight was built without the change.

**Why.** The same words the skill rows carry are the ones a person is choosing between, so a
mode needs no second list. Taking only a name the driver enumerated keeps the mode a choice among
sources already trusted for skills, and not a way to name a file.

`verified-by: bravebot_tui::app::tests::instructions::the_mode_command_puts_a_skill_in_force_by_its_whole_name_and_off_leaves_it`
`verified-by: bravebot_tui::app::tests::commands_other::the_mode_command_takes_a_name_or_nothing`
`verified-by: bravebot_tui::app::tests::instructions::enter_on_mode_typed_in_full_runs_mode_and_not_model`
`verified-by: bravebot_tui::command_table::every_command_that_can_wait_is_placed_against_what_a_waiting_line_could_change`
`verified-by: bravebot_tui::render::tests::a_slash_offers_every_command_and_what_it_does`

<a id="CMD-28"></a>
### CMD-28: `/todos` prints the whole plan, and starts no turn

`/todos` puts the session's plan in the transcript, every task with its status, as
[VIEW-37](terminal-transcript.md#VIEW-37) draws it. The plan is the one the info panel draws
([PANEL-10](info-panel.md#PANEL-10)): the last list the planner reported, and while a turn runs the
list that turn has reported so far. A task that is neither completed, cancelled nor waiting is drawn with
the mark and ink the panel gives it when the command is typed: filled while a turn is running, and
hollow and dim while none is, when the whole row matches the panel's. A waiting task is drawn the
same in both cases, with the mark the panel gives it and its status said as `waiting`. A session with no plan says
so in a note and prints no heading. Nothing is read, fetched or sent, no turn starts, and the printed plan is not kept with
the session as the plan of any turn.

The command takes no argument, so `/todos` followed by words is a prompt (CMD-2). It touches nothing
a running turn holds, so typed during one it is carried out as it is typed (CMD-8). A prompt file or
skill named `todos` is shadowed by the command (CMD-17).

The `todos` key ([INPUT-32](terminal-input.md#INPUT-32)) does what the command does: the same plan, said
in the same way, at the box, and while a turn runs.

**Why.** The panel draws the rows it has room for, each cut to its width, and the plan the planner
is working to is what a person most often wants to read whole. The session already holds it, so no
model is needed to read it out.

`verified-by: bravebot_tui::app::tests::commands_other::the_todos_command_prints_the_plan_and_starts_no_turn`
`verified-by: bravebot_tui::app::tests::commands_other::the_todos_command_says_so_when_there_is_no_plan`
`verified-by: bravebot_tui::render::tests::a_waiting_task_is_drawn_with_its_own_mark_whether_or_not_a_turn_runs`
`verified-by: bravebot_tui::app::tests::commands_other::a_prompt_containing_the_todos_command_or_a_longer_word_is_still_a_prompt`
`verified-by: bravebot_tui::app::tests::commands_other::the_todos_command_is_carried_out_while_a_turn_runs`
`verified-by: bravebot_tui::app::tests::commands_other::the_todos_key_prints_the_plan_as_the_command_does`
`verified-by: bravebot_tui::panel::the_key_and_the_command_print_the_same_whole_plan_and_cut_none_of_it`
`verified-by: bravebot_tui::panel::a_printed_plan_draws_open_rows_as_the_panel_does_and_keeps_that_after_the_turn`
`verified-by: bravebot_tui::app::tests::commands_behind_a_waiting_line::only_the_commands_that_touch_nothing_the_turn_holds_skip_the_queue`
`verified-by: bravebot_tui::app::tests::commands_words::every_command_in_the_table_dispatches`

## Known costs

- **Voice audio uses the operating system's own format conversion, and a change of the default
  device is not followed (CMD-38).** The voice session opens its microphone and speaker at 24 kHz mono
  PCM16 and relies on AudioQueue, winmm's `WAVE_MAPPER` and ALSA's `soft_resample` to convert. A
  device is chosen by name with `voice.inputDevice` and `voice.outputDevice`, and the system default
  is used otherwise. No backend watches for a change of the default device or reopens a device: the
  session ends as a lost device when the stream the operating system moves or removes stops
  delivering, and the person restarts voice to use the new default. A person who wants another
  device names it, and the named device is not replaced by the default.
- **A winmm device is named by its first 31 characters (CMD-38).** The Windows backend lists devices
  with `waveInGetDevCapsW` and `waveOutGetDevCapsW`, which keep that much of a name, so two devices
  that differ only after it are refused as one name that fits several.
- **The macOS device check is a stall watch and does not name the device (CMD-38).** The backend
  reports a lost microphone or speaker when its queue has run no callback for three seconds, and a
  microphone the system refuses when the status read once a second says so, so a device that
  disappears is reported up to three seconds after it did. The microphone status is read through
  the Objective-C runtime (`AVCaptureDevice authorizationStatusForMediaType:`) and not through a
  crate.
- **A reply longer than five minutes loses its end (CMD-38).** Audio past the playback queue's cap is
  not queued so memory stays bounded. The pre-roll is fixed at 100 ms and is not adapted to the
  jitter of a connection.

- **A confirmed voice task's reply goes to the voice model, and the program does not read it
  (CMD-36).** The planner's answer to a task can hold what the planner read from files, the web or
  command output. After the person confirmed the task, up to 2000 characters of that answer go to a
  hosted voice model, which reads them aloud. The person is not asked about the reply. A spoken
  confirmation of the reply is not built. The voice session's trail lines go to a null sink in the
  terminal interface, so the release is checked by the gate and recorded only where a caller gives
  the session a sink.

- **The list is one row per command and per skill, and a screen with no room for it loses the
  last of them.** Nothing bounds it and nothing scrolls it: the rows are handed to the layout and
  whatever does not fit is dropped from the bottom, so a terminal a few rows short of the whole
  list offers the rows at the top of it and silently offers none of the ones below. The skills sit
  beneath the commands, so they are the first to go, and a bare `/` in a session holding many
  skills is the list most likely to be cut. The arrows still walk onto a row that was not drawn,
  which puts the highlight somewhere the person cannot see. Every command and skill is still
  typeable in full, and typing a letter or two narrows the list back onto the screen; what a
  short terminal costs is the discovery the list exists for. Bounding it would mean a window that
  scrolls with the cursor, which is a second scroller beside the transcript's.
- **A lone `exit` or `quit` typed while a turn runs is queued as a prompt, and the note under the
  box is drawn only when a turn begins on it (CMD-2).** Where Enter queues the line behind a running
  turn, nothing starts on it yet, the line is drawn above the box as waiting, and the person can stop
  the turn with Ctrl-C. A line the running turn takes in as an interjection begins no turn of its own,
  so it has no note.
- **The row for a sent `exit` or `quit` is 47 columns, and a terminal narrower than that cuts it at
  the last column, which loses the way out (CMD-2).** It is the row's right-hand note, and the parts
  of the line are fitted against the width it leaves. On a row eighty columns wide that is 31
  columns, which holds the longest permission mode name alone and a shorter one beside a vi mode.
  Where the parts do not fit, the whole left side is cleared while the note is up.
- **The row for a sent `exit` or `quit` is up only while the turn runs (CMD-2).** A turn that
  answers at once takes the note down with it, and a person who looked away has nothing under the
  box to say the word was a prompt. The transcript still shows the line and the reply.
- **`/changelog` shows one release, and a long release scrolls its heading off the screen
  (CMD-25).** The release is the running version's, or the newest where this build has none of its
  own. Between releases the top section holds the notes of changes not yet released, headed with the
  last release's version, so a build made from the commits after a release shows them under that
  version's number. The notes are rows of the transcript, which shows its end, so a
  release with more rows than the terminal has leaves the heading above the rows drawn and a person
  scrolls up to it. The program
  carries every earlier release's notes and no command shows one, so a person upgrading across several
  versions reads the earlier ones on the releases page.
- **A server's prompts are the ones it offered when it started (CMD-26).** A prompt it adds later
  is not a row until the server is started again, since the client does not read the server's
  notice that its lists changed, which #1561 tracks. A server that moved after a redirect keeps the
  list it started with, so a row can name a prompt the server at its new address does not have, and
  running it reports that.
- **Where two aliases both begin a prompt's word, no spelling names either server's (CMD-26).**
  With `a` and `a__b` both reached, `/mcp__a__b__c` is the prompt `c` of `a__b` or the prompt
  `b__c` of `a`, and the line is refused rather than sent to one of them. Aliases a person declares
  are rarely nested this way.
- **A prompt takes named arguments only (CMD-26).** `/mcp__weather__forecast Paris` is refused
  rather than read as the first argument, because reading a value as an argument's means taking
  that argument's name from the server's listing when the line is read, and nothing here decides
  from what a server listed. Taking the row writes each required name as `name=`, so only values
  are typed, and a line typed out by hand names its arguments. Once a name is written the line
  holds more than the word, so the box draws no hint for the optional arguments; the row showed
  them.

<a id="CMD-29"></a>
### CMD-29: `/lsp` says which language servers the session has started

`/lsp` takes no argument, so `/lsp` followed by words is a prompt (CMD-2). It says how many language
servers the session has started and names each by the program the person approved
([LSP-5](tools/lsp.md#LSP-5)), in name order, with what approving one meant and how long it lasts:
it runs with the person's own access until the session ends ([LSP-8](tools/lsp.md#LSP-8)). Where
none has started it says so, and when one starts. The names are the ones the info panel draws
([PANEL-13](info-panel.md#PANEL-13)): programs from the fixed table or from the person's own
declaration, and nothing a server said about itself. It reads what the session keeps beside the
servers and starts or stops none, so it is carried out as it is typed while a turn runs (CMD-8).

**Why.** The panel lists the servers, and a person who cannot see it, because it is closed or the
terminal is too narrow for it, has no other way to ask which programs running with their own access
the session has started. Every word it says is a fixed sentence or a program the person approved, so
nothing branches on untrusted content.

`verified-by: bravebot_tui::app::tests::commands_other::the_lsp_command_says_which_language_servers_the_session_has_started`
`verified-by: bravebot_tui::app::tests::commands_other::a_prompt_containing_the_lsp_command_is_still_a_prompt`
`verified-by: bravebot_tui::app::tests::commands_other::the_lsp_command_answers_at_once_while_a_turn_runs`
`verified-by: bravebot_tui::app::tests::commands_words::every_command_in_the_table_dispatches`
`verified-by: bravebot_tui::app::tests::commands_behind_a_waiting_line::only_the_commands_that_touch_nothing_the_turn_holds_skip_the_queue`

<a id="CMD-30"></a>
### CMD-30: `/open` lists the web addresses and file paths in the latest reply that has any, and opens one

`/open` lists the links of the latest reply that holds any: the reply still arriving where it holds one,
and otherwise the newest reply of the transcript that does. A line says how many there are, and a line
after it for each is numbered from 1 in the order they are drawn, with the text as it is drawn: a path
with the place after the name as it was written (`src/main.rs:9-12`), and an address without the
punctuation of the sentence around it. Where no reply holds one it says so. A person's prompt, a note, a
failure, a program's output, a quarantined block, a call and a table cell hold none, as they hold none
for a click ([MOUSE-40](mouse.md#MOUSE-40), [MOUSE-42](mouse.md#MOUSE-42)).

The links are found as a click finds them. The words of each reply are drawn by the widget that draws the
transcript, at the width the last frame drew it at, and the marks the matcher left in the cells are read
off by the scan the frame reads them with, so which characters are an address or a path, how one wrapped
over rows is joined and which runs are no link are the click's rules and no second set. Where a reply is
longer than the screen a click reaches the links in view and `/open` lists the links of the whole reply,
so every link a click reaches is in the list, up to fifty. The list is the same whatever the screen is: it
is drawn at the width of the last frame, and a link that ends in the last column of a row is not taken
for one that goes on below it. A reply with more than fifty links is listed up to the fiftieth, and a line
after them says how many are left out. A number names only a link that was printed, so one past the
fiftieth is opened by typing it after the command.

Five forms open a link, each the keyboard's way to a click:

| Typed | What it asks for | The click it stands for |
|---|---|---|
| `/open <number>` | for an address, the browser, and for a path, the file shown at the end of the transcript | a click with ctrl held on the address ([MOUSE-40](mouse.md#MOUSE-40)), a click with no modifier on the path ([MOUSE-42](mouse.md#MOUSE-42)) |
| `/open edit <number>` | the file of a path in the person's editor, at the line and column the path gave | a click with ctrl held on the path ([MOUSE-43](mouse.md#MOUSE-43)) |
| `/open <address>` | that address in the browser | a click with ctrl held on an address |
| `/open <path>` | that file, shown | a click with no modifier on a path |
| `/open edit <path>` | that file, in the editor | a click with ctrl held on a path |

A number is read against the list `/open` last printed, which is kept as it was said, and not against the
transcript as it is when the number is typed, so a reply that has arrived since does not change which link
a number names. `/clear`, the start of another turn and a rewind drop the list, as they drop the list of
`/hunks`, and so does `/cd`, since a path in it names a file of the directory it was listed in. A number
typed with no list, after the list was dropped or past the last number of the list says so in the interface's own words, without repeating a link, and opens nothing. A number is digits and
nothing else, and an address given to `edit` by number or typed is refused with a note and opened nowhere,
since the browser is what opens it. Tab after `/open e` finishes `edit`.

Text typed after `/open` that is not a number or `edit` is the address or the path to open, as it was
typed with the blanks around it left out. The person typing the exact field is the endorsement, as typing
`@path` is ([NAME-1](naming-files.md#NAME-1)), so it is not found in a reply and nothing decides which link
it is. Text with `://` in it is an address and passes the check a click's address passes
([MOUSE-40](mouse.md#MOUSE-40)), which a user in front of the host, a character outside printable ASCII, a
backslash, a blank, a scheme that is not a page and no host fail, and says so where it does. Any other text is a path.
It is read as a click reads the place after a name (`:12`, `:12:5`, `:9-12`) where it has one and whole
otherwise, so a name with no extension or with a blank in it, which could not be clicked, can be typed. It
is resolved by the file tools' rules and reach by the action a click's path is carried out by, which
refuses it in the same words. Digits alone are a number, so a file named by digits is typed with its
directory. `edit` with nothing after it says what the command takes.

An address is handed on as the click on it hands it, a path as the click on it asks for the file to be
shown and a path with `edit` as the click with ctrl held asks for the editor, so the function that starts
the browser, the one that reads the file and the one that starts the editor are the click's, with the
same resolution of the name, the same refusals and the same notes ([MOUSE-40](mouse.md#MOUSE-40),
[MOUSE-42](mouse.md#MOUSE-42), [MOUSE-43](mouse.md#MOUSE-43)). An address opens whatever is running,
since opening it changes nothing the work holds. A file is shown and an editor is started where a click
on a path acts, which is where no turn or command runs and no delegate's view is open, since the lines
go at the end of the transcript and the editor takes the terminal, and `/open` asks that question of the
same function: elsewhere it says why not and does nothing.

**What decides.** The person's typed command, naming a number of a list they read or the exact address or
path, and nothing in the bytes of a link: the number does not move with the transcript, and no address or
path chooses an effect. The command is the endorsement of the exact address or path, as the click is of
the cells it is on ([ROUTE-8](routing.md#ROUTE-8)). What the driver reads of a reply is its text already
released for the screen, by the scan that finds the click's targets, and what it writes is its own
sentence and that text as it was drawn with every control character made visible.

It reads what the transcript holds and starts nothing itself, so the list is carried out as it is typed
while a turn runs, what it says going under the turn as any command's answer does (CMD-8), and so is a
form that names an address. While a compaction, an aside or another wait that is no turn is running a
line waits as every command does, and is carried out against the list it was typed beside once the work
is over.

`verified-by: bravebot_tui::link_clicks::the_open_command_lists_the_links_of_the_latest_reply_that_has_any_numbered_from_one`
`verified-by: bravebot_tui::link_clicks::the_open_command_says_one_link_in_the_singular`
`verified-by: bravebot_tui::link_clicks::the_open_command_says_so_where_no_reply_holds_a_link`
`verified-by: bravebot_tui::link_clicks::the_open_command_lists_the_reply_still_arriving_first`
`verified-by: bravebot_tui::link_clicks::what_the_open_command_lists_is_what_a_click_reaches_in_every_shape_the_link_tests_use`
`verified-by: bravebot_tui::link_clicks::a_link_ending_in_the_last_column_of_a_row_is_listed_as_a_click_reaches_it`
`verified-by: bravebot_tui::link_clicks::a_reply_longer_than_the_screen_is_listed_whole_and_holds_every_link_a_click_reaches`
`verified-by: bravebot_tui::link_clicks::a_number_asks_for_what_a_click_on_that_link_asks_for_in_every_shape_the_link_tests_use`
`verified-by: bravebot_tui::link_clicks::a_number_names_the_link_the_list_printed_beside_it_and_not_the_latest_reply_now`
`verified-by: bravebot_tui::link_clicks::a_number_that_names_no_listed_link_opens_nothing_and_says_why`
`verified-by: bravebot_tui::link_clicks::a_number_after_a_list_that_held_no_link_says_the_list_had_none`
`verified-by: bravebot_tui::link_clicks::a_clear_drops_the_list`
`verified-by: bravebot_tui::link_clicks::a_reply_with_more_links_than_the_most_is_listed_to_the_most_and_says_how_many_are_left`
`verified-by: bravebot_tui::link_clicks::a_file_is_shown_where_a_click_on_a_path_acts_and_nowhere_else`
`verified-by: bravebot_tui::link_clicks::edit_and_a_number_ask_for_what_a_ctrl_click_on_that_path_asks_for_in_every_shape`
`verified-by: bravebot_tui::link_clicks::edit_asks_for_no_editor_while_a_turn_is_drawing_on_the_terminal`
`verified-by: bravebot_tui::link_clicks::edit_with_no_listed_link_or_nothing_to_open_opens_nothing_and_says_why`
`verified-by: bravebot_tui::link_clicks::what_is_typed_asks_for_what_a_click_on_that_link_asks_for_in_every_shape_the_link_tests_use`
`verified-by: bravebot_tui::link_clicks::what_is_typed_is_opened_as_it_was_typed`
`verified-by: bravebot_tui::link_clicks::a_typed_address_the_opener_would_refuse_opens_nothing_and_says_so`
`verified-by: bravebot_tui::link_clicks::a_typed_name_is_shown_or_refused_in_the_words_the_click_on_a_path_gets`
`verified-by: bravebot_tui::link_clicks::a_typed_address_opens_while_a_turn_runs_and_a_typed_name_is_refused`
`verified-by: bravebot_tui::app::tests::commands_other::a_prompt_containing_the_open_command_is_still_a_prompt`
`verified-by: bravebot_tui::app::tests::commands_other::tab_finishes_edit_after_the_open_command_and_leaves_a_number_alone`
`verified-by: bravebot_tui::app::tests::commands_other::edit_typed_while_a_summary_runs_waits_and_asks_for_the_editor_when_it_is_over`
`verified-by: bravebot_tui::app::tests::commands_other::edit_with_nothing_to_open_says_what_the_open_command_takes`
`verified-by: bravebot_tui::app::tests::commands_other::a_typed_link_waits_behind_a_summary_and_is_opened_when_it_is_over`
`verified-by: bravebot_tui::app::tests::commands_other::the_open_command_answers_at_once_while_a_turn_runs`
`verified-by: bravebot_tui::app::tests::commands_other::a_number_typed_while_a_turn_runs_starts_the_browser_for_an_address`
`verified-by: bravebot_tui::app::tests::commands_other::a_number_typed_while_a_summary_runs_waits_and_shows_the_file_when_it_is_over`
`verified-by: bravebot_tui::app::tests::commands_other::another_turn_ends_the_list_a_number_was_read_beside`
`verified-by: bravebot_tui::app::tests::commands_other::a_rewind_ends_the_list_a_number_was_read_beside`
`verified-by: bravebot_tui::app::tests::commands_other::moving_to_another_directory_ends_the_list_a_number_was_read_beside`
`verified-by: bravebot_tui::app::tests::commands_words::every_command_in_the_table_dispatches`
`verified-by: bravebot_tui::app::tests::commands_behind_a_waiting_line::only_the_commands_that_touch_nothing_the_turn_holds_skip_the_queue`

<a id="CMD-31"></a>
### CMD-31: `/issues` and `/prs` list the issues and the pull requests the session has met, and start no turn

`/issues` puts the issues the session has met in the transcript, and `/prs` the pull requests. A line
says how many there are, and a line after it for each gives the item as `{owner}/{repo}#{n}`, two
spaces, and its address. The list is the one the info panel draws in its Issues or Pull requests
section ([PANEL-9](info-panel.md#PANEL-9)): the session's own link of that kind first, where it is a
GitHub address whose path names that kind, then each item the session met in the order it was first
met ([PANEL-16](info-panel.md#PANEL-16)), without the item the own link names. A link of any other
shape is not an item, so it is not listed. The one function builds both, so the command and the panel
cannot disagree. A session with none says so in one sentence and prints no heading. Nothing is read,
fetched or sent, no turn starts, and the printed lines are not kept with the session as part of any
turn.

The commands take no argument, so `/issues` or `/prs` followed by words is a prompt (CMD-2), and
`/issues` is not `/issue` with an argument. `/issue` and `/pr` are still the commands that set the
session's own link ([PANEL-12](info-panel.md#PANEL-12)), and `/prs` is not `/pr`. They touch nothing a
running turn holds, so typed during one they are carried out as they are typed, and list what the turn
has found so far (CMD-8). A prompt file or skill named `issues` or `prs` is shadowed by the command
(CMD-17), and a slash offers both words with the commands that begin like them (CMD-9).

**Why.** The panel is cut to the room the screen has and may be closed, and a person who cannot see
it has no other way to read which issues and pull requests a session has named. The session already
holds the list, so no model is needed to read it out. Every item is built from an owner, a repository
and a number that [PANEL-16](info-panel.md#PANEL-16) validated, and nothing a reply or a tool result
said is printed, so nothing branches on untrusted content.

`verified-by: bravebot_tui::app::tests::commands_other::issues_and_prs_are_commands_of_their_own_beside_issue_and_pr`
`verified-by: bravebot_tui::app::tests::commands_mid_turn::issues_and_prs_typed_mid_turn_answer_at_once_from_what_has_been_met`
`verified-by: bravebot_tui::state::references::the_commands_print_each_item_with_its_address_or_say_there_are_none`
`verified-by: bravebot_tui::state::references::the_list_of_a_kind_starts_with_the_own_link_and_leaves_out_what_is_not_one`
`verified-by: bravebot_tui::app::tests::commands_behind_a_waiting_line::only_the_commands_that_touch_nothing_the_turn_holds_skip_the_queue`
`verified-by: bravebot_tui::app::tests::commands_words::every_command_in_the_table_dispatches`

<a id="CMD-32"></a>
### CMD-32: `/sidebar` opens the checklist of the info panel's sections, and starts no turn

`/sidebar` opens a checklist with a row for each section of the info panel, and the rows turn the
sections on or off ([PANEL-17](info-panel.md#PANEL-17)). It reads nothing, sends nothing, spends no
tokens and starts no turn. It takes no argument, so `/sidebar` followed by words is a prompt (CMD-2),
and it is a command of its own beside `/panel`, which shows and hides the whole panel
([PANEL-5](info-panel.md#PANEL-5)) and does not open the checklist. It does not open the panel. It
touches nothing a running turn holds, so typed during one it opens the checklist as it is typed and
the turn goes on (CMD-8), and the same keys and presses work at rest and while a turn runs. A prompt
file or skill named `sidebar` is shadowed by the command (CMD-17), and a slash offers the word with
the commands that begin like it (CMD-9).

**Why.** Which sections the panel draws is a choice about the screen and the person's own
preference, so it needs no model and no turn, and a person who is watching a long turn is the one
most likely to want fewer sections.

`verified-by: bravebot_tui::app::tests::pickers::the_bare_word_sidebar_opens_the_checklist_and_nothing_else_happens`
`verified-by: bravebot_tui::app::tests::panel::a_section_turned_off_mid_turn_is_saved_at_once_and_the_turn_is_not_touched`
`verified-by: bravebot_tui::app::tests::commands_behind_a_waiting_line::only_the_commands_that_touch_nothing_the_turn_holds_skip_the_queue`
`verified-by: bravebot_tui::app::tests::commands_mid_turn::a_command_that_opens_a_picker_opens_it_as_it_is_typed_mid_turn`
`verified-by: bravebot_tui::app::tests::commands_words::every_command_in_the_table_dispatches`

<a id="CMD-33"></a>
### CMD-33: `/redraw` gives the terminal's modes back, asks for them again and draws the whole screen

`/redraw` repairs a terminal that was cleared or reset from outside the program, such as by a
shortcut of the terminal emulator. Such a terminal shows nothing where the interface believes a cell
is already drawn, because a frame sends only the cells that changed since the last one, and it
reports the loss to nothing, so no event can start the repair. The command gives the terminal's
modes back and asks for them again (the alternate screen, mouse reports, bracketed paste, focus
reports and the keyboard flags), clears what the interface believes is on the screen, and draws the
next frame in full. It takes no argument, so `/redraw` followed by words is a prompt (CMD-2). It
reads nothing, sends nothing, spends no tokens, starts no turn and writes nothing to the transcript.
It touches nothing a running turn holds, so typed during one it is carried out as it is typed and
the turn goes on (CMD-8). A prompt file or skill named `redraw` is shadowed by the command (CMD-17),
and a slash offers the word with the commands that begin like it (CMD-9).

**Why.** A person who pressed a shortcut of the terminal by accident sees a blank screen, and
returning to the window sends no event that would repair it. Opening a long list, such as the one a
slash offers, repairs only the rows it covers.

`verified-by: bravebot_tui::app::tests::commands_other::the_redraw_command_retakes_the_terminal_and_runs_mid_turn`
`verified-by: bravebot_tui::app::tests::commands_words::redraw_is_a_command_only_as_the_whole_line`
`verified-by: bravebot_tui::app::tests::commands_behind_a_waiting_line::only_the_commands_that_touch_nothing_the_turn_holds_skip_the_queue`
`verified-by: bravebot_tui::app::tests::commands_words::every_command_in_the_table_dispatches`

## The desktop window's conversation commands

<a id="CMD-34"></a>
### CMD-34: the desktop's Chat menu compacts, hands off and continues in the background as `/compact`, `/handoff` and `/bg` do

The desktop window has no line for commands, so the commands of this spec that act on a
conversation are items of its Chat menu, beside Undo Last Turn… and Add Note…. Each item is enabled
only while a chat is open and no turn runs in it, and each asks before it acts, so none has a
shortcut.

- **Compact Conversation…** asks for an optional focus and sends the request `/compact [focus]`
  sends ([COMPACT](compaction.md)), through the bridge's `session.compact`. The chat shows the
  compacting phase while the request runs, and the `compacted` hooks run as they do in the terminal
  ([HOOK-2](hooks.md#HOOK-2)). It ends with a notice that says how many turns were summarised and how
  many were kept, that there was nothing to shorten, that it was stopped, or that it failed and why.
  While it runs, a message, a fork, an undo and a note in that chat are refused as they are while a
  turn runs, and Cancel Turn stops it. A conversation that has gone untrusted is not shortened
  ([COMPACT-1](compaction.md#COMPACT-1)).
- **Hand Off to New Chat…** asks for the next goal and has the brief written as `/handoff <next goal>`
  has it written ([SESSION-34](sessions.md#SESSION-34)), through `session.handoff`. It is refused,
  with a sentence saying why and nothing requested, with no goal and before a turn of the chat has
  ended. A brief from an exchange that met something untrusted is not offered, and a stopped or
  failed request says so. In each of those cases the message box is left as it was.
- **Continue in Background…** asks to confirm, hands the chat to a background session as `/bg` does
  ([BG-2](background-sessions.md#BG-2)), through `session.background`, and closes the chat in the
  window. It is refused, and the chat stays open, in each case where `/bg` is refused that a chat can
  be in, on a system where background sessions do not run, and where the `bravebot` program is not
  installed beside the bridge.
- **Stop Background Session**, on the right-click menu of a chat in the list that a background
  process holds, stops that session as `bravebot sessions stop` does, through
  `session.background.stop`, without asking to confirm, and keeps the record
  ([BG-11](background-sessions.md#BG-11)). The chat then opens again from the list.
- **Rename Chat…**, and Rename… on a chat's right-click menu and Rename conversation… on its row
  in the list, ask for a name and rename the chat as `/rename` does, through `session.rename`.
  Unlike the items above, Rename Chat… is not held back while a turn runs: a chat the window has
  open, a fresh one with no record yet included, is renamed through its handle, and a name typed
  while a turn runs is written when that turn saves, as the mid-turn table above has it
  ([SESSION-19](sessions.md#SESSION-19)). A chat the window does not have open is renamed by its
  directory and id, and is refused, with a sentence saying why and nothing written, while another
  process holds its record. A name that trims to nothing renames nothing. Neither the right-click
  menu nor the row offers a rename for a chat the window knows a background process holds, nor the
  row for a draft kept with no chat open, which has no record to name. A rename answered while a
  turn runs leaves that turn's end offering no Undo, and a name the person chose, "New Chat"
  included, is not replaced by the chat's first prompt.

Three terminal commands already have a desktop equivalent, and the desktop adds no item for them.
New Chat stands in for `/clear`. Fork From Here… on an entry of the transcript stands in for
`/branch` ([SESSION-31](sessions.md#SESSION-31)), and copies the record up to that entry
([SESSION-18](sessions.md#SESSION-18)). Opening a chat from the list stands in for `/resume`
(CMD-14), and is refused for a record a running background session holds
([BG-9](background-sessions.md#BG-9)).

**Why.** A person who uses the desktop needs to shorten a long chat, start the next piece of work
from a brief, and leave a chat running, as a person in the terminal can. Each item calls the shared
code the terminal calls, so both front ends send the same requests and refuse the same cases.

`verified-by: bravebot_ui_bridge::compacting::a_compaction_asks_with_no_tools_and_reports_what_it_summarised_and_kept`
`verified-by: bravebot_ui_bridge::compacting::a_compaction_with_nothing_to_shorten_says_so`
`verified-by: bravebot_ui_bridge::compacting::a_message_or_a_fork_sent_while_compacting_is_refused_as_a_turn_in_flight`
`verified-by: bravebot_ui_bridge::compacting::a_cancelled_compaction_reports_stopped_and_keeps_the_conversation`
`verified-by: bravebot_ui_bridge::compacting::compacting_an_untrusted_conversation_is_refused`
`verified-by: bravebot_ui_bridge::compaction::each_ending_of_a_compaction_settles_into_its_own_status`
`verified-by: bravebot_ui_bridge::handing_off::a_handoff_with_no_goal_or_before_a_turn_ended_is_refused_and_asks_nothing`
`verified-by: bravebot_ui_bridge::handing_off::a_brief_from_an_exchange_that_met_something_untrusted_is_withheld`
`verified-by: bravebot_ui_bridge::handoff::the_refusals_are_the_terminals`
`verified-by: bravebot_ui_bridge::backgrounding::a_chat_with_no_record_is_not_handed_to_the_background`
`verified-by: bravebot_ui_bridge::backgrounding::a_chat_in_bypass_or_auto_is_not_handed_to_the_background`
`verified-by: bravebot_ui_bridge::backgrounding::a_chat_with_a_turn_running_is_not_handed_to_the_background`
`verified-by: bravebot_ui_bridge::background::each_refusal_of_bg_is_made_from_what_the_bridge_holds`
`verified-by: bravebot_ui_bridge::backgrounding::a_chat_handed_to_the_background_runs_there_and_is_refused_when_opened`
`verified-by: bravebot_ui_bridge::backgrounding::a_chat_handed_to_the_background_is_stopped_from_the_window_and_keeps_its_record`
`verified-by: bravebot_ui_bridge::renaming::an_open_chat_is_renamed_at_once`
`verified-by: bravebot_ui_bridge::renaming::a_chat_renamed_before_its_first_turn_keeps_the_name`
`verified-by: bravebot_ui_bridge::renaming::a_stored_chat_not_open_here_is_renamed`
`verified-by: bravebot_ui_bridge::renaming::a_chat_this_window_holds_is_not_renamed_by_id`
`verified-by: bravebot_ui_bridge::renaming::an_empty_name_renames_nothing_and_keeps_the_rewind_points`
`verified-by: bravebot_ui_bridge::bridge::a_rename_after_the_holder_saved_is_written_once_it_lets_go`
`verified-by: by-construction (the desktop menu and router are not a crate this workspace compiles, so ui/scripts/commands.test.mjs asserts the Compact Conversation…, Hand Off to New Chat… and Continue in Background… rows, that each requires an open idle chat and that the router handles each, that a chat a background process holds offers Stop Background Session and not Open and that the router sends its id to stopBackground, ui/scripts/compacting.test.mjs asserts the notice each ending of a compaction gives, and ui/scripts/rename.test.mjs asserts that Rename Chat… is enabled on an open chat during a turn, that the right-click menu offers Rename… and a background-held chat's does not, that a row offers Rename conversation… except on a background-held chat or an unsent draft, that a chat open here is renamed through the handle taken when the dialog opened, that a turn's end after a rename answered in it offers no Undo, and that a chosen name survives the first prompt; make check-ui runs all three)`

## Setting the effort level for one session

<a id="CMD-35"></a>
### CMD-35: `/effort session` sets the effort level for this session only and records nothing

`/effort` takes the scope words `project` and `session`, each optionally followed by `clear` or one
of the five levels `low`, `medium`, `high`, `xhigh` and `max`. `/effort project <level>` records the
level per project under `~/.bravebot/project-effort/<key>`. `/effort session <level>` puts the level
in force for the running session and writes nothing to `~/.bravebot/effort`: the next session opens
on the level it would have had without this one. `/effort project clear` and `/effort session clear`
clear the corresponding override, falling back to the next precedence level
(`session > project > global`), or report that none is set. Where `/effort project clear` cannot
remove the saved record, because the state directory could not be prepared or the file could not be
deleted, the project level is still gone from this session and the note says the saved level returns
at the next start. `/effort <level>` records the level for
the sessions after this one, as it does without the word, and the bare `/effort` opens the picker in
the scope that records the pick for every session. `/effort project` and `/effort session` with
nothing after them open the same picker in the project or session scope, and Tab in the open picker
cycles through the three scopes ([VIEW-46](terminal-transcript.md#VIEW-46)). A row taken in the
picker is carried out in the scope the picker is in when it is taken, whichever scope it was opened
in. Attempting to set a lower scope while a higher-precedence override is active (global `/effort`
while a project or session effort is set, or `/effort project` while a session effort is set) is
refused with an error naming the clear command to run first, both on command dispatch and when
confirming a pick in the picker.

The word is matched whole and in lower case. The level after it is read in any case, as `/effort
<level>` reads it, so `/effort session HIGH` is the level `high`. A word after `session` that is no
level, such as `highest`, `none` or `high now`, changes nothing, writes nothing and is refused naming
that word, in the sentence `/effort <word>` is refused with. `/effort sessions`,
`/effort sessionhigh`, `/effort Session high` and `/effort sess high` are not the form: each is read
as a level to record that is none, and is refused naming everything typed after `/effort`.

The session says the level it holds in the transcript, in the words it uses for a recorded one.
The row of the picker that asks for no level, taken in the scope that records nothing, puts no level
in force for this session and leaves the recorded level in the file. Taken in the project scope, the
same row records the word `none` for the project: the project then asks for no level while a global
level is recorded, a session opened in it starts on none, another project is not affected, and
`/effort project clear` removes the record and brings the global level back
([BACKEND-43](backends.md#BACKEND-43)). A session that moves to another directory with `/cd` reads
the new project's record by the rules the start applied to the first one: a level `--effort` named
and a checkout's settings that outrank a pick are not replaced by it. Typed while a turn runs,
`/effort session <level>` is carried out as it is typed, said under the turn, and `/effort session`
opens its picker as a mode of the session ([CMD-8](#CMD-8)). A line that waited in the queue is
read by the parse a line typed at rest is read by. A turn is sent with the level in force when it
begins, so a level set with `/effort session`, mid-turn or not, is the next turn's.

A level chosen with `/effort session` ranks as a level chosen in the running session
([BACKEND-43](backends.md#BACKEND-43)): it outranks `/effort project`, the level `--effort` named,
the global recorded level and every settings file for this session. `--effort` is not marked as a
session-only choice. Clearing the session or project override with `clear` restores the next
precedence level and removes its mark. An incognito session
takes the level and records nothing, as it records nothing for a recorded one.

The level belongs to the session that chose it. `/clear` and `/handoff` begin a new conversation in
the same session and keep the level. `/branch` goes on in the same session and keeps it, and writes
nothing to the effort file. `/resume` opens another session, which opens on the level a new session
would have, the recorded one or the settings file's, so it does not carry the level. A session's
record keeps the level in force when its last turn finished, whichever command set that level. A turn
that finished while a level chosen with `/effort session` was in force leaves that level in the record
and in the copy `/branch` writes from it, as it does for a level recorded with `/effort`, and a level
chosen after the last turn finished is in neither. On a ChatGPT account the record holds the level
the account's session began with. Nothing reads a level back out of a record into a running session,
so a resume takes none from it, and `/effort session` never writes the effort file
([SESSION-11](sessions.md#SESSION-11)).

On a ChatGPT account the session is sent the level it began with, so a level chosen with
`/effort session` is not sent until `/clear` begins the next ChatGPT session, which begins at it.
The session says so where the level chosen is not the one the account is sent, in a sentence that
names both levels and says the chosen level applies from `/clear` and is not recorded
([CHATGPT-10](chatgpt-sign-in.md#CHATGPT-10)). The info panel and `/status` say the level is for this
session only ([PANEL-9](info-panel.md#PANEL-9)). A click on the panel's effort row stands for the
bare `/effort` ([MOUSE-11](mouse.md#MOUSE-11)).

Nothing from the conversation reaches the command. It reads the typed line, the fixed set of
levels and the person's pick in a list.

**Why.** A level recorded with `/effort` changes every later session, so trying a level for one
conversation means changing it back afterwards. The scope is a word the person types or a choice
they make in the list, and nothing about it is inferred. The word is matched exactly so that a
sentence mentioning a level is never read as a scope, and a refusal names what was typed so that a
mistyped word is visible.

`verified-by: bravebot_tui::command_table::effort_takes_a_scope_word_then_clear_or_a_level_and_reads_the_rest_as_a_level_to_record`
`verified-by: bravebot_tui::app::tests::commands_effort::effort_session_asks_for_the_picker_in_the_this_session_scope`
`verified-by: bravebot_tui::app::tests::commands_words::typing_the_effort_command_opens_the_picker`
`verified-by: bravebot_tui::app::tests::commands_words::the_effort_command_carries_its_level`
`verified-by: bravebot_tui::app::tests::commands_effort::effort_session_and_a_level_reach_the_action_with_the_level_and_the_scope`
`verified-by: bravebot_tui::app::tests::commands_effort::a_level_named_with_effort_session_is_in_force_and_recorded_nowhere`
`verified-by: bravebot_tui::app::tests::commands_effort::a_word_after_effort_session_that_is_no_level_changes_nothing_and_says_so`
`verified-by: bravebot_tui::app::tests::commands_effort::a_level_this_program_does_not_know_changes_nothing_and_says_so`
`verified-by: bravebot_tui::app::tests::commands_effort::a_level_named_without_session_is_refused_under_a_session_only_one_and_recorded_once_it_is_cleared`
`verified-by: bravebot_tui::app::tests::commands_effort::a_level_picked_in_the_this_session_scope_is_not_recorded`
`verified-by: bravebot_tui::app::tests::commands_effort::a_level_picked_in_the_every_session_scope_is_recorded`
`verified-by: bravebot_tui::app::tests::view::the_effort_picker_opened_at_rest_records_by_the_scope_tab_left_it_in`
`verified-by: bravebot_tui::app::tests::view::the_effort_picker_opened_at_rest_takes_a_second_press_in_the_scope_tab_left_it_in`
`verified-by: bravebot_tui::app::tests::view::tab_in_an_open_effort_picker_switches_the_scope_at_rest_and_under_a_turn`
`verified-by: bravebot_tui::app::tests::commands_effort::a_turn_begun_after_effort_session_is_asked_for_that_level`
`verified-by: bravebot_tui::app::tests::commands_mid_turn::effort_session_typed_mid_turn_opens_its_list_in_the_this_session_scope`
`verified-by: bravebot_tui::app::tests::commands_mid_turn::a_session_only_level_picked_mid_turn_applies_from_the_next_turn`
`verified-by: bravebot_tui::app::tests::commands_mid_turn::effort_session_with_a_level_typed_mid_turn_is_carried_out_as_typed_and_recorded_nowhere`
`verified-by: bravebot_tui::app::tests::commands_behind_a_waiting_line::a_queued_effort_line_is_dispatched_by_the_parse_a_line_typed_at_rest_gets`
`verified-by: bravebot_tui::app::tests::commands_behind_a_waiting_line::effort_session_with_a_level_waits_behind_what_could_change_the_choice_and_not_behind_the_rest`
`verified-by: bravebot_tui::app::tests::commands_mid_turn::a_level_set_mid_turn_is_the_next_turns_and_the_running_turn_keeps_its_own`
`verified-by: bravebot_tui::app::tests::commands_effort::a_level_chosen_for_this_session_is_held_and_recorded_nowhere`
`verified-by: bravebot_tui::app::tests::commands_effort::a_recorded_level_is_refused_under_a_session_only_one_and_applies_once_it_is_cleared`
`verified-by: bravebot_tui::app::tests::commands_effort::a_level_the_command_line_named_or_the_files_settled_is_not_marked_as_this_sessions`
`verified-by: bravebot_tui::app::tests::backends_effort::a_session_only_level_is_asked_for_over_the_record_and_the_files_and_the_next_session_ignores_it`
`verified-by: bravebot_tui::app::tests::commands_effort::project_effort_precedence_clear_and_conflict_refusals`
`verified-by: bravebot_tui::app::tests::commands_effort::the_default_row_in_the_project_picker_keeps_no_level_for_the_project`
`verified-by: bravebot_tui::app::tests::backends_effort::an_incognito_session_takes_a_session_only_level_and_writes_nothing`
`verified-by: bravebot_tui::app::tests::backends_effort::a_session_only_level_survives_a_clear_and_a_handoff`
`verified-by: bravebot_tui::app::tests::sessions_records::a_branch_keeps_a_session_only_level_chosen_after_the_last_turn_and_records_it_nowhere`
`verified-by: bravebot_tui::app::tests::sessions_records::the_record_and_a_branch_hold_the_level_in_force_when_the_last_turn_finished`
`verified-by: bravebot_tui::app::tests::backends_effort::a_resume_after_a_session_only_level_opens_on_the_recorded_level`
`verified-by: bravebot_tui::app::tests::sessions_records::the_effort_a_turn_was_sent_with_is_what_the_record_is_given`
`verified-by: bravebot_tui::persist::a_level_chosen_for_this_session_is_recorded_nowhere_and_the_next_session_ignores_it`
`verified-by: bravebot_tui::app::tests::backends_accounts::a_chatgpt_account_is_sent_the_level_its_session_began_with_when_another_is_chosen_for_this_session_only`
`verified-by: bravebot_tui::app::tests::backends_accounts::a_clear_begins_the_account_session_at_a_session_only_level`
`verified-by: bravebot_tui::app::tests::backends_accounts::a_session_only_level_on_a_chatgpt_account_is_said_to_apply_from_clear_and_not_to_be_recorded`
`verified-by: bravebot_tui::app::tests::commands_effort::a_level_picked_on_a_chatgpt_account_says_the_sentence_of_the_scope_it_was_picked_in`

<a id="CMD-36"></a>
### CMD-36: a task a voice model hands over runs only after a keypress, is labelled as that model's words, carries the person's transcribed words, can be cancelled and reported on by voice, and its reply goes back capped through a one-slot release plan

In voice mode the voice model may hand the planner a task. The words come from a model working on
microphone audio, and the audio need not have come from the person at the keyboard, so the program
never starts a turn on them without asking. Every task is put to the person before the turn begins,
whatever it says, since the program cannot know in advance whether a task writes files or runs
commands. The question shows the whole task behind the margin that marks words somebody else wrote,
and a key answers it: `y` runs the task, and `n`, Esc, Ctrl-C and a terminal that cannot be read
decline it. No key is chosen from what the task says. The question is put only while the box holds
no draft and the Sessions screen is not showing, as a plugin's question is, so a key typed into a
draft is never taken as the answer. The task waits until then, and a second task that arrives while
one waits is declined the same way. A declined task starts no turn, writes nothing
to the transcript, and is answered to the voice model with a fixed sentence the program wrote, so the
voice session leaves its waiting state.

The voice model's task is cut to 4000 characters before it is put to the person, ending in `…`
where it was longer, so a task is confirmed and run as the same bounded text. A `run_task` or
`cancel_task` call whose id is longer than 256 characters is not taken, and neither is one made
while 64 calls already wait for an answer.

The question shows, and a confirmed task's turn is begun with, the task as the voice model wrote it
followed by the tail of the conversation as the voice session heard it: the person's lines as the
speech service transcribed them and the voice model's own lines, each labelled by the event it came
from, under a heading that says the words came from audio, were not typed and may not be the
person's. The tail is at most 4096 characters, oldest lines dropped first, and says when earlier
words were left out. The count reads no word. The tail is part of the same message, so it takes the
label and the record of the task and routes nothing.

While a task runs, microphone audio still goes to the voice model unless the person muted it, so
the person can speak to it. With `vadMode` `manual` ([CMD-37](#CMD-37)) it goes only inside a talk
turn, whether or not a task runs. The voice model has a `cancel_task` tool. A call to it stops the turn
the task began, as the stop key does, and no other turn: the program decides from the call and from
its own record of which turn that is, and the call is answered with a sentence the program wrote. A
call made while no task runs is answered that nothing is running, and one made while a task waits to
be asked about drops that task and answers both calls. A second `run_task` call while a task runs is
answered that the program is busy and starts nothing. A `run_task` call made during a turn the person
typed is answered that the program is busy, starts nothing, and is answered as the call's completion so
the voice session leaves its waiting state. While a task runs the program has the voice
model tell the person, with sentences it wrote, how long the task has run, and that a question is
waiting on the screen when one is. Those sentences hold nothing the task read or the question
asked. They are sent when no response is being generated and the person is not speaking, and at
least 2 seconds after the previous one. Sentences waiting together are sent as one. At most eight
are held, and the oldest is dropped beyond that. A tool
result is sent when no response is being generated, whether or not the person is speaking, so a
speech-stopped event that never arrives cannot leave a call unanswered. Neither a sentence nor a
result is sent while a push-to-talk turn is open, or before the reply that turn asked for has
started. The voice session's events
are drained on every frame of the turn and not only between turns.

The voice model has a second tool, `remain_silent`, declared after `run_task` and `cancel_task`, for
what it heard needing no spoken reply, such as its own voice from the speakers picked up by the
microphone. A call to it is answered at once with one function call output holding no text and no
request for a response, so the model says nothing until the person speaks or a later sentence asks
for a reply. The call starts no task, is not held for a quiet moment, and the program reads nothing
from it. Two settings of the `voice` block cut the echo itself ([CMD-37](#CMD-37)). The session
update asks the service to reduce noise on the microphone audio, `near_field` unless the person
chose another, and the loop sends no microphone audio while the assistant speaks when `halfDuplex`
is on. That is off by default, because the service then cannot hear the person during a reply, so
speaking over the assistant does not interrupt it. A person using speakers without headphones turns
it on.

The stopped turn of a voice task never puts the voice model's words in the box.

A confirmed task begins a turn that is not the person's typing. A `@path` in it vouches for no
file, as in a line the driver wrote. The trail records its character count and that it was spoken
to a voice model and confirmed by the person, and not what it says. The request view labels the
message as a voice model's words from audio, confirmed by the person, and not as `typed` or as the
program's own `driver` sentence.

The reply that goes back to the voice model is the planner's last answer of the task's own turn,
and not a line the voice session recorded while it ran or the reply to a prompt that ran after it.
It can hold content the planner read. At most 2000 characters of it are sent, followed by a fixed notice when
there was more, and the cut counts characters and reads none of them. It passes through the voice
session's own policy, whose release plan names one slot, `task_result`, so the gate records the
release in the trail and refuses any other slot. Where the gate refuses, the voice model is sent a
fixed sentence the program wrote and not the reply.

What the call itself puts on the screen is drawn apart from what was typed and what the planner
answered. A line of a call, and the error and the lost-connection note of a voice connection, which can
hold the server's words, are drawn behind the quarantine margin under a row saying whether they were
heard on the call, said by the voice model or came from the connection. Their characters are drawn as
they came: no markdown is read in them and no address is marked for a click. None of them is the latest
reply to `/copy` or to a link list, and a line heard on the call is not the prompt a file edit is counted
under or the one drawn above the view ([VIEW-44](terminal-transcript.md#VIEW-44)). Which entry is one of
these is set where it is made and never read from its words.

**Why.** A sentence a voice model wrote from audio that need not be the person's would start a turn
that can write files and run commands with nobody asked, and the planner's whole reply, which may
hold a file's text or a web page, would go to a hosted model unbounded and unrecorded. A key from
the person is the only thing that can say the audio was theirs, and a count and a plan fixed before
the reply exists bound what leaves without the program reading the reply.

`verified-by: bravebot_voice::openai::text_from_the_server_is_cut_to_a_bound_in_characters`
`verified-by: bravebot_tui::app::voice::a_voice_line_is_drawn_apart_and_is_no_reply`
`verified-by: bravebot_tui::render::transcript::a_line_heard_on_a_voice_call_is_not_pinned_as_the_prompt`
`verified-by: bravebot_tui::files_mode::a_line_heard_on_a_voice_call_is_not_counted_as_a_prompt`
`verified-by: bravebot_voice::session::a_call_past_the_most_open_at_once_is_not_taken`
`verified-by: bravebot_tui::confirm::voice::the_question_shows_the_task_behind_the_margin`
`verified-by: bravebot_tui::confirm::voice::only_a_y_runs_the_task_and_every_other_answer_declines`
`verified-by: bravebot_tui::confirm::voice::the_task_s_words_do_not_change_what_a_key_does`
`verified-by: bravebot_tui::confirm::voice::no_yes_is_taken_before_every_row_of_a_long_task_has_been_drawn`
`verified-by: bravebot_tui::app::voice::a_declined_voice_task_starts_no_turn_and_is_answered_with_the_fixed_sentence`
`verified-by: bravebot_tui::app::voice::an_interrupted_question_declines_the_voice_task`
`verified-by: bravebot_tui::app::voice::a_confirmed_voice_task_starts_the_turn_and_sends_nothing_yet`
`verified-by: bravebot_tui::app::voice::a_voice_task_is_asked_about_only_while_the_box_holds_no_draft`
`verified-by: bravebot_tui::app::voice::a_held_voice_task_is_dropped_once_the_voice_session_has_ended`
`verified-by: bravebot_tui::app::voice::a_second_voice_task_while_one_is_held_is_declined_and_the_first_is_kept`
`verified-by: bravebot_tui::app::tests::naming::a_name_in_a_voice_task_gives_the_turn_no_file`
`verified-by: bravebot_core::policy::a_voice_task_is_recorded_as_spoken_and_confirmed_and_does_not_lower_the_context`
`verified-by: bravebot_agent::turn::a_voice_task_is_labelled_and_recorded_as_a_voice_models_words`
`verified-by: bravebot_tui::state::voice::a_long_summary_is_cut_and_carries_the_notice_and_a_short_one_is_unchanged`
`verified-by: bravebot_tui::state::voice::a_long_failure_and_a_long_stop_are_cut_after_their_prefix`
`verified-by: bravebot_voice::session::a_task_result_is_released_through_the_plan_and_the_trail_records_it`
`verified-by: bravebot_voice::session::a_task_result_outside_the_plan_is_refused_and_a_fixed_sentence_is_sent`
`verified-by: bravebot_voice::session::a_task_result_is_withheld_when_the_session_has_no_policy`
`verified-by: bravebot_tui::app::voice::the_planner_prompt_is_the_task_then_the_labelled_tail`
`verified-by: bravebot_tui::app::voice::a_confirmed_voice_task_starts_the_turn_on_the_task_and_the_tail`
`verified-by: bravebot_tui::app::voice::the_question_holds_the_tail_and_is_the_text_the_turn_starts_on`
`verified-by: bravebot_tui::app::voice::a_typed_turn_after_a_voice_task_is_not_the_voice_task`
`verified-by: bravebot_tui::app::voice::a_cancel_while_a_task_is_held_drops_it_and_answers_both_calls`
`verified-by: bravebot_tui::app::voice::a_cancel_stops_the_turn_of_a_voice_task_and_no_other`
`verified-by: bravebot_tui::app::voice::a_task_asked_for_while_one_runs_is_answered_busy_and_starts_nothing`
`verified-by: bravebot_tui::app::voice::a_task_asked_for_during_a_typed_turn_ends_the_voice_session_wait`
`verified-by: bravebot_tui::app::voice::the_summary_is_the_task_turns_own_reply_and_not_a_spoken_line_or_a_later_turn`
`verified-by: bravebot_tui::state::voice::the_summary_is_the_last_reply_of_the_turn_and_not_its_narration`
`verified-by: bravebot_tui::state::voice::a_line_typed_into_the_running_turn_does_not_end_the_summary_range`
`verified-by: bravebot_voice::heard::the_tail_is_bounded_in_characters_and_keeps_the_newest_lines`
`verified-by: bravebot_voice::heard::an_announcement_waits_for_a_quiet_moment_and_the_gap`
`verified-by: bravebot_voice::heard::the_announcement_queue_is_bounded`
`verified-by: bravebot_voice::heard::a_tool_result_goes_before_a_sentence_and_is_never_dropped`
`verified-by: bravebot_voice::heard::a_result_goes_while_the_person_is_speaking_and_a_sentence_does_not`
`verified-by: bravebot_voice::session::microphone_audio_is_forwarded_while_a_task_runs_and_not_while_muted`
`verified-by: bravebot_voice::session::a_cancel_call_is_surfaced_and_a_status_sentence_is_sent`
`verified-by: bravebot_voice::session::a_status_sentence_waits_for_the_active_response_to_end`
`verified-by: bravebot_tui::app::voice::the_voice_model_is_told_how_long_a_voice_task_has_run_once_the_interval_passes`
`verified-by: bravebot_tui::app::voice::nothing_is_said_about_a_voice_task_before_the_interval_has_passed`
`verified-by: bravebot_tui::app::voice::a_typed_turn_is_not_reported_on_to_the_voice_model`
`verified-by: bravebot_tui::app::voice::a_question_waiting_on_the_screen_is_said_to_the_voice_model_during_a_voice_task`
`verified-by: bravebot_tui::app::voice::a_message_that_asks_nothing_is_not_said_to_the_voice_model`
`verified-by: bravebot_tui::app::voice::the_stopped_turn_of_a_voice_task_never_puts_the_voice_models_words_in_the_box`
`verified-by: bravebot_voice::openai::cancel_task_is_declared_and_its_call_is_read`
`verified-by: bravebot_voice::openai::remain_silent_is_declared_and_its_answer_asks_for_no_response`
`verified-by: bravebot_voice::openai::the_session_update_carries_the_configured_noise_reduction`
`verified-by: bravebot_voice::session::a_remain_silent_call_is_answered_without_a_spoken_reply`
`verified-by: bravebot_voice::session::half_duplex_withholds_the_microphone_while_the_assistant_speaks`
`verified-by: bravebot_voice::openai::encodes_an_announcement_as_a_system_message_and_a_response_request`

<a id="CMD-37"></a>
### CMD-37: a voice session's provider, endpoint, model and voice come from the person's own settings, the environment or a choice made in the session, and a name the provider does not have is refused before any connection

The `voice` block of `~/.bravebot/settings.json` and of the file `--settings` names holds thirteen keys.
`provider`, `endpoint`, `model` and `voice` are each a non-blank string. `noiseReduction` is a
non-blank string, one of `near_field`, `far_field` and `off`, compared without regard to case, and a
word that is none of them is refused with the list before any connection. It defaults to `near_field`.
`halfDuplex` is a boolean, and a string or a number states nothing. It defaults to `false`. Both are
the person's answer to the assistant's voice being heard by the microphone ([CMD-36](#CMD-36)).
`vadMode` is a non-blank string, `server`, `semantic` or `manual`, compared without regard to case,
and a word that is none of them is refused with the list before any connection. It defaults to
`server`, which keeps the service's own detection of speech, by the three figures below. `semantic`
has the service decide that the person has finished from what was said, and the session update
sends `turn_detection` as `{"type": "semantic_vad"}` with no figures. `manual` is the mode with no
detection by the service, which is push to talk: the session update sends `turn_detection: null`,
the microphone is sent only between
the start and the end of a turn, the start sends `input_audio_buffer.clear`, and the end sends the
remaining audio, `input_audio_buffer.commit` and `response.create`, in that order. The terminal
reports no key release, so `F9` or `/voice talk` starts a turn and the next press ends it; a session
not started with `manual` answers with how to turn it on and sends nothing. Starting a turn
interrupts the reply as speech does under `server`, and so does a reply that starts inside one. A
turn that captured under 100 ms of audio sends neither the commit nor `response.create`, and the
person is told nothing was sent. No turn starts while the microphone is muted or the session is
connecting, and the person is told why. A lost connection closes an open turn. The start message of
a `manual` session says to press `F9`. `F10` or `/voice discard` throws away the open turn: it stops
capturing and sends `input_audio_buffer.clear` only, so nothing is committed and no response is
requested, and the person is told the turn was dropped. With no turn open, or in a session not
started with `manual`, it sends nothing and says so.
`vadThreshold`, `vadPrefixPaddingMs` and `vadSilenceMs` set the figures of `server` detection and are
sent as `threshold`, `prefix_padding_ms` and `silence_duration_ms`. `vadThreshold` is a JSON number
from 0.0 to 1.0 and defaults to 0.5. `vadPrefixPaddingMs` is a whole number of milliseconds from 0 to
10000 and defaults to 300. `vadSilenceMs` is the same and defaults to 500. The two millisecond keys
take a whole number, and a value written with a fraction, such as 300.5, is refused. A string, a
boolean or a null states nothing. A figure outside its range is refused, naming its key, before any
connection, and is neither clamped nor replaced by the default. The three figures are checked in
every mode, so one outside its range refuses a `semantic` or `manual` session too, although only
`server` sends them.
`inputDevice` and `outputDevice` are each a non-blank string naming the microphone and the speaker
to open, and a blank string, a number or a boolean states none. Unstated, the side uses the system
default device ([CMD-38](#CMD-38)).
`outputModality` is a non-blank string, `audio` or `text`, compared without regard to case, and a
word that is neither is refused with the list before any connection. It defaults to `audio`. With
`text` the session update asks for text output only, the reply arrives as `response.output_text`
events and is shown and recorded when it is complete, and no audio the provider sends is queued
for playback. The audio devices are still opened, and the microphone is sent as the other settings
decide. Nothing was played, so a reply is not cut to a share by what was heard. When the person
speaks before a text reply is complete, the text received so far is recorded whole and the complete
text that may arrive after the cancel is not recorded again. A response cancelled before any text
arrived records nothing at the cancel, and its complete text is recorded if it arrives later.
`/voice output [audio | text]` keeps a choice for the next start, and a bare `/voice output`
lists the words.
Each key is settled on its own, strongest first: a choice made in this session with `/voice provider`, `/voice model`, `/voice
voice` or `/voice output`, which is kept for the session and written nowhere; the variable `BRAVEBOT_VOICE_PROVIDER`,
`BRAVEBOT_VOICE_ENDPOINT`, `BRAVEBOT_VOICE_MODEL` or `BRAVEBOT_VOICE_NAME`; the block; the provider's
default. `noiseReduction`, `halfDuplex`, `vadMode`, `vadThreshold`, `vadPrefixPaddingMs`, `vadSilenceMs`, `outputModality`, `inputDevice` and `outputDevice` have no variable, and `/voice output` is the only one with a `/voice` word that sets a key. The others are read from
the block only. A project or local settings file naming the block is ignored and reported
([BACKEND-24](backends.md#BACKEND-24)).

The provider named is one of those the build can speak, which is `openai-realtime`, and a name that
is none of them is refused with the names that are, and is never replaced by the default, since the
default would send the key to a service the person did not choose. The voice is one the provider has,
found without regard to case and kept as the provider spells it, and a voice that is not is refused with
the list. `/voice voices` lists them and `/voice provider` with no value lists the providers. The
endpoint is held to the host check for the key whichever source named it, so a settings file cannot
send a key to a host it does not belong to. A voice session starts the provider `config.provider`
names, and the match that does so has no arm for a provider the build does not connect.

The session update sent and the server events read are the GA shape of the Realtime API. An event the
beta API named (`response.audio.delta`, `response.audio.done` and the beta transcript events) is not read. The text events `response.output_text.delta` and `.done` are read as the reply's text.

**Why.** The endpoint is where the credential goes and the model hears the microphone, so a checkout
that arrives with a clone cannot choose them. A choice that is checked when it is made, and again at
start, fails in front of the person and not in the middle of a connection. One protocol version in the
session update and the parser means a reply in the other version is not mistaken for this one.

**Not built:** a second provider. `VoiceProviderKind` and the dispatch in `start_live` are where one is
added, with its own credential resolution, since the key resolved today is OpenAI's. Each provider has its own session shape, event
names and credential, and one added without a way to run it against the real service would be
untested wire code. The transcription model stays the provider's default and has no setting.

`verified-by: bravebot_voice::config::a_session_choice_beats_the_environment_which_beats_the_file_key_by_key`
`verified-by: bravebot_voice::config::an_endpoint_from_the_settings_file_is_refused_for_another_host`
`verified-by: bravebot_config::voice::vad_mode_is_read_as_a_non_blank_word`
`verified-by: bravebot_voice::config::vad_mode_defaults_to_server_and_is_checked`
`verified-by: bravebot_voice::openai::the_session_update_turns_server_detection_off_for_push_to_talk`
`verified-by: bravebot_voice::openai::the_manual_turn_commands_are_encoded`
`verified-by: bravebot_config::voice::the_vad_number_keys_are_read_from_a_json_number_only`
`verified-by: bravebot_voice::config::semantic_is_a_vad_mode`
`verified-by: bravebot_voice::config::vad_numbers_default_and_a_stated_figure_in_range_is_kept`
`verified-by: bravebot_voice::config::a_vad_number_out_of_range_is_refused_by_key`
`verified-by: bravebot_voice::config::a_vad_number_out_of_range_is_refused_in_every_detection_mode`
`verified-by: bravebot_voice::openai::the_session_update_carries_the_configured_server_detection_numbers`
`verified-by: bravebot_voice::openai::the_session_update_uses_semantic_detection_without_the_server_numbers`
`verified-by: bravebot_voice::openai::the_session_update_pairs_each_detection_mode_with_each_output_modality`
`verified-by: bravebot_voice::session::discarding_a_turn_clears_the_audio_and_the_next_turn_still_commits`
`verified-by: bravebot_voice::session::discarding_with_no_turn_open_does_nothing`
`verified-by: bravebot_voice::session::a_server_detection_session_ignores_discard`
`verified-by: bravebot_tui::app::voice::f10_discards_the_turn_and_does_nothing_with_voice_off`
`verified-by: bravebot_tui::app::voice::f10_while_the_assistant_works_discards_the_open_turn`
`verified-by: bravebot_tui::app::voice::voice_discard_is_a_command_word_and_is_listed`
`verified-by: bravebot_tui::app::voice::a_discard_on_a_server_detection_session_says_how_to_turn_push_to_talk_on`
`verified-by: bravebot_tui::app::voice::a_discard_with_no_turn_open_says_so_and_sends_nothing`
`verified-by: bravebot_tui::app::voice::a_discard_ends_the_open_turn_without_sending_it`
`verified-by: bravebot_voice::session::push_to_talk_sends_audio_only_inside_a_turn_and_then_commits`
`verified-by: bravebot_voice::session::the_last_captured_audio_is_sent_before_the_turn_is_committed`
`verified-by: bravebot_voice::session::a_turn_with_too_little_audio_is_neither_committed_nor_answered`
`verified-by: bravebot_voice::session::a_turn_interrupts_the_reply`
`verified-by: bravebot_voice::session::nothing_else_is_asked_for_during_a_turn_or_before_its_reply_starts`
`verified-by: bravebot_voice::session::a_reconnect_closes_the_open_turn`
`verified-by: bravebot_voice::session::a_server_detection_session_ignores_talk`
`verified-by: bravebot_voice::realtime_e2e::a_manual_configuration_starts_a_push_to_talk_session`
`verified-by: bravebot_tui::app::voice::f9_on_a_server_detection_session_says_how_to_turn_push_to_talk_on`
`verified-by: bravebot_tui::app::voice::f9_opens_and_sends_a_turn_only_while_connected_and_unmuted`
`verified-by: bravebot_tui::app::voice::a_push_to_talk_start_says_to_press_f9`
`verified-by: bravebot_voice::config::a_voice_the_provider_does_not_have_is_refused_with_the_list`
`verified-by: bravebot_voice::config::an_unknown_provider_is_refused_and_a_known_one_is_chosen`
`verified-by: bravebot_voice::openai::session_update_declares_run_task_tool`
`verified-by: bravebot_voice::openai::beta_event_names_are_not_read_and_ga_names_are_`
`verified-by: bravebot_tui::app::voice::a_voice_choice_is_kept_when_the_provider_has_it_and_refused_with_the_list_when_not`
`verified-by: bravebot_tui::app::voice::the_lists_keep_nothing_and_a_model_is_kept_as_typed`
`verified-by: bravebot_tui::app::voice::an_unknown_provider_is_refused_and_not_kept`
`verified-by: bravebot_tui::app::voice::a_bad_provider_in_force_refuses_voice_model_and_listing_words`
`verified-by: bravebot_tui::app::voice::a_bare_provider_lists_the_providers_when_the_file_names_an_unknown_one`
`verified-by: bravebot_tui::app::voice::a_start_uses_the_sessions_choice_over_the_file`
`verified-by: bravebot_config::voice::only_a_non_blank_string_states_a_key`
`verified-by: bravebot_config::voice::the_echo_keys_are_read_as_a_word_and_a_real_boolean`
`verified-by: bravebot_config::voice::the_device_keys_are_read_as_non_blank_names`
`verified-by: bravebot_config::voice::the_output_modality_key_is_read_as_a_word`
`verified-by: bravebot_voice::config::output_modality_defaults_to_audio_and_a_choice_beats_the_file`
`verified-by: bravebot_voice::openai::text_only_asks_for_text_and_reads_the_text_events`
`verified-by: bravebot_voice::session::a_text_only_session_shows_text_and_plays_no_audio`
`verified-by: bravebot_voice::session::a_text_only_reply_interrupted_before_it_is_complete_is_recorded_as_received`
`verified-by: bravebot_voice::reply::a_text_reply_interrupted_before_it_is_complete_is_recorded_as_received`
`verified-by: bravebot_voice::reply::a_complete_text_reply_is_not_recorded_again_by_a_barge_in`
`verified-by: bravebot_voice::reply::a_text_reply_cancelled_before_any_text_is_recorded_when_its_text_arrives`
`verified-by: bravebot_voice::realtime_e2e::a_live_session_plays_audio_only_when_the_configuration_asks_for_audio`
`verified-by: bravebot_tui::app::voice::voice_output_keeps_a_modality_and_refuses_another_word`
`verified-by: bravebot_voice::config::echo_settings_default_to_noise_reduction_on_and_half_duplex_off`
`verified-by: bravebot_voice::config::device_names_reach_the_configuration_for_their_own_side`
`verified-by: bravebot_config::settings::a_project_layer_cannot_write_the_voice_block`

<a id="CMD-38"></a>
### CMD-38: audio that cannot be opened, or stops working, ends voice with a message that says the session continues as text

Voice needs a microphone and a speaker. When the audio library cannot be loaded, no device can be
opened at 24 kHz mono, the target has no audio backend, or an open device is lost, the voice session
ends with an audio failure that is not the connection error and is not described as a missing
microphone when the library is what is missing. The terminal interface shows the audio layer's
description of what failed, says voice is off and that the session continues as text, and leaves no
voice indicator or handle behind, so typing a message and `/voice on` both still work. The audio is
opened before the provider is dialed, so a machine with no audio makes no connection.

On Linux an ALSA error the stream comes back from (an overrun or underrun, a suspend, a signal) is
recovered with `snd_pcm_recover`, a full device buffer is retried, and a device that is gone, an error
with no recovery, or ten recoveries in a row that fail end the stream and the session. A successful
transfer resets the count.

On macOS the microphone status is read before the device is opened, and a microphone that the person
denied or a policy restricts ends the session as an audio failure that says microphone access is not
allowed and where to change it, so the indicator never reads "listening". The status is read again
once a second while voice runs, so an answer given at the system's prompt after the open is
followed, and a microphone or speaker queue that has run no callback for three seconds ends the
session as a lost device. The wait for the microphone starts again while the status is "not
determined", since the system's prompt is on screen. The two callbacks take no lock and allocate
nothing.

The microphone and the speaker are the system default devices unless `voice.inputDevice` or
`voice.outputDevice` ([CMD-37](#CMD-37)) names one. A name is compared with the names of the devices
that have a stream in that direction, without regard to case and without the spaces at its ends. A
name equal to one device's name chooses it. Otherwise a name that is part of exactly one device's
name chooses that device. A name that fits no device, or fits several and equals none, ends the
session as an audio failure that names the setting, says which of the two it was and lists the
devices (or the several it fits), and the default device is not used in its place. On Linux the name
is an ALSA PCM name as `aplay -L` lists it (`pulse`, `plughw:CARD=Device,DEV=0`), passed to
`snd_pcm_open` as written, and one ALSA refuses ends the session the same way. On macOS the device's
UID is set on the queue before it starts. On Windows the name is compared with the 31 characters
winmm keeps of a device's name, and the device's number is opened.

The session opens its devices once. It does not watch for a change of the system default device and
does not reopen a device when one happens. Where the operating system moves a stream on the default
device to the new default, voice continues on the new device, and where it does not, the stream ends
and the session ends as a lost device ([Known costs](#known-costs)). A device the person named is
never replaced by the default. The person restarts voice to use another device.

On Windows the result of every `waveInPrepareHeader`, `waveInAddBuffer`, `waveInStart`,
`waveOutPrepareHeader`, `waveOutWrite` and `waveOutReset` is checked. A result that is not
`MMSYSERR_NOERROR` ends the loop and is reported through the same path as on Linux and macOS: a
removed device, a driver that is gone or a handle that is no longer valid is a lost device, and
any other result is a stream failure, and both name the call and the code. A failed call is
never heard as silence.

On every backend the speaker is fed from one queue. A stretch of reply audio is held back until 100 ms
of it is queued, or until its first sample has waited 150 ms, and after the speaker has played
everything queued or a barge-in cleared the queue the next audio is held the same way, so network
jitter is not heard as gaps. The queue holds five minutes of audio. Audio past that is not queued, so a
long reply keeps its start and loses its end, and a reply is never clipped at the start.

**Why.** Voice that fails by showing "listening" while capturing nothing, or by stopping with an error
that sends the person to check hardware when a library is missing, leaves nothing to act on. A
session that cannot use audio can still be used as text.

`verified-by: bravebot_voice::audio_linux::a_failed_dlopen_reports_an_unavailable_library`
`verified-by: bravebot_voice::audio::a_missing_audio_library_is_not_described_as_a_missing_microphone`
`verified-by: bravebot_voice::audio::a_target_with_no_backend_refuses_the_open_as_unsupported`
`verified-by: bravebot_voice::devices::a_whole_name_finds_its_device_in_any_case`
`verified-by: bravebot_voice::devices::part_of_a_name_finds_the_one_device_that_has_it`
`verified-by: bravebot_voice::devices::a_name_that_fits_several_devices_is_refused_with_the_ones_it_fits`
`verified-by: bravebot_voice::devices::a_name_that_fits_no_device_is_refused_and_does_not_fall_back`
`verified-by: bravebot_voice::devices::a_refused_name_is_not_described_as_a_missing_default_device`
`verified-by: bravebot_voice::devices::an_alsa_name_is_the_default_unless_one_is_given`
`verified-by: bravebot_voice::wave_buffer::a_winmm_result_is_ok_only_for_zero_and_a_failure_names_the_call`
`verified-by: bravebot_voice::wave_buffer::a_removed_device_is_lost_and_other_failures_are_stream_failures`
`verified-by: bravebot_voice::wave_buffer::a_failed_open_says_whether_the_default_or_a_named_device_was_asked_for`
`verified-by: bravebot_voice::wave_buffer::a_name_is_cut_where_winmm_cuts_a_device_name`
`verified-by: bravebot_voice::session::audio_that_cannot_be_opened_ends_the_session_as_unavailable_before_connecting`
`verified-by: bravebot_voice::session::a_device_lost_mid_session_ends_the_session_and_closes_the_provider`
`verified-by: bravebot_voice::audio_linux::a_device_that_is_gone_is_lost_at_once_without_asking_alsa_to_recover`
`verified-by: bravebot_voice::audio_linux::an_overrun_a_suspend_and_a_signal_are_recovered_with_the_reported_error`
`verified-by: bravebot_voice::audio_linux::a_recovery_that_keeps_failing_ends_the_stream_on_the_tenth_failure`
`verified-by: bravebot_voice::audio_linux::frames_between_failures_reset_the_count`
`verified-by: bravebot_voice::playback::audio_shorter_than_the_pre_roll_waits_out_the_patience_and_is_then_played`
`verified-by: bravebot_voice::playback::audio_that_reaches_the_pre_roll_is_played_at_once`
`verified-by: bravebot_voice::playback::audio_after_the_queue_ran_dry_waits_for_its_pre_roll`
`verified-by: bravebot_voice::playback::clearing_the_queue_makes_the_next_audio_wait_for_its_pre_roll`
`verified-by: bravebot_voice::playback::a_reply_longer_than_the_queue_keeps_its_start`
`verified-by: bravebot_voice::session::a_refused_microphone_ends_the_session_as_unavailable_without_listening`
`verified-by: bravebot_voice::health::a_denied_or_restricted_microphone_is_refused_and_an_unasked_one_is_not`
`verified-by: bravebot_voice::health::a_refusal_given_after_the_open_ends_the_session`
`verified-by: bravebot_voice::health::a_stream_that_stopped_calling_back_is_lost_after_the_limit`
`verified-by: bravebot_voice::health::an_unanswered_microphone_prompt_is_not_a_stalled_microphone`
`verified-by: bravebot_voice::ring::a_writer_and_a_reader_on_two_threads_lose_and_repeat_nothing`
`verified-by: bravebot_voice::playback::the_atomic_gate_holds_back_each_stretch_the_way_the_queue_does`
`verified-by: bravebot_tui::app::voice::a_machine_with_no_usable_audio_continues_as_a_text_session_and_says_so`

## Running one task on several models

<a id="CMD-39"></a>
### CMD-39: `/best-of` runs one task on one worker per named model, each in a checkout of its own

`/best-of` takes `<models...> -- <prompt>`. The argument is the characters after the command word,
trimmed as [CMD-5](#CMD-5) trims any argument, and it is split only at the first `--` that is a word
of its own, with whitespace or the edge of the argument on each side. That `--` is the cut
[SANDBOX-23](sandboxing.md#SANDBOX-23) gives `/reach`: a word of its own, and the characters after
it left whole. The words before that `--` are the model names, split on whitespace. The characters after it, trimmed the same way, are the
prompt. A name that holds a space is written in double quotes, and `\"` and `\\` inside those
quotes stand for a quote and a backslash. A quote that does not close, a quoted name that is
empty once trimmed, the bare word, a line with no `--`, a `--` with no name before it or no prompt
after it, and a name given twice are each refused, and nothing starts. The refusal says what the
line needs.

| The argument | What is read |
|---|---|
| `opus sonnet -- fix the parser` | models `opus` and `sonnet`, prompt `fix the parser` |
| `"my model" haiku -- fix the parser` | models `my model` and `haiku`, prompt `fix the parser` |
| `opus sonnet -- fix the -- parser` | models `opus` and `sonnet`, prompt `fix the -- parser` |
| `opus --sonnet -- fix the parser` | refused: `--sonnet` is a name, and it is in no spawn set |
| `opus sonnet fix the parser` | refused: there is no separator, so nothing is a model and nothing is a prompt |
| `opus sonnet --` | refused: there is no prompt |
| `-- fix the parser` | refused: there is no model |

The driver asks the planner nothing about the line. A word is a model because it stands before the
separator, and the prompt is the characters after it because the person put them there
([CMD-5](#CMD-5)).

Each name is checked, before any delegate starts, against the set a `spawn_agent` call may select
from ([AGENT-9](tools/spawn-agent.md#AGENT-9)): the tier words `opus`, `sonnet` and `haiku`, the
keys of `modelNames` in the person's own settings, and each model a loaded definition names. A
name in the set resolves as a call's model does, and the resolved model then passes the checks a
definition's model passes under [DELEGATE-22](delegation.md#DELEGATE-22), the managed layer's
refusal among them ([BACKEND-48](backends.md#BACKEND-48)). A name outside the set, or a resolved
model those checks refuse, refuses the whole command before any delegate starts, and the refusal
names the set or the file that refused. `models.allow` and `models.deny` are that managed-layer
check, read after the name resolves, and they are not a second list the command compares the typed
word with.

When every name passes, the line begins a turn of its own, as a confirmed task does
([CMD-36](commands.md#CMD-36)). That turn is the workers' parent. The driver starts one delegate
per name from it, in the order the names were typed, and starts none of them through the planner.
Each is a `worker` with no definition, so it holds a worker's capabilities under
[DELEGATE-4](delegation.md#DELEGATE-4) and runs to a worker's round limit under
[DELEGATE-6](delegation.md#DELEGATE-6). Its model is the name the line gave it, its `isolation` is
`checkout` ([CHECKOUT-1](checkouts.md#CHECKOUT-1)), and its task is the prompt. With no definition
to name an effort, it asks for the effort of the turn that started it
([DELEGATE-27](delegation.md#DELEGATE-27)), which is the turn the line began. The command sets no
other field. Each delegate is otherwise a delegate like any other, under the same gates. The line
starts every one of them or none of them. The turn's ceiling on delegates
([DELEGATE-7](delegation.md#DELEGATE-7)), the bound
of eight on one call ([AGENT-5](tools/spawn-agent.md#AGENT-5)), a checkout that cannot be made
([CHECKOUT-4](checkouts.md#CHECKOUT-4)), and the time a person's limit in seconds leaves
([DELEGATE-29](delegation.md#DELEGATE-29)) each refuse the whole line before any delegate starts, and
the refusal says why and how many the turn can still start. The time is read once, for the whole
line. A fan-out a planner writes reads it again at each delegate, and may start the delegates that
fit and say which did not ([AGENT-5](tools/spawn-agent.md#AGENT-5)). This line may not, because the
person named the set to compare and a subset of it is a different comparison.

The driver does not compare the delegates' reports, and it does not pick one. Each report stays a
delegate's report ([DELEGATE-8](delegation.md#DELEGATE-8)). The turn waits until every worker it
started has ended, and the driver shows each report to the person beside the line that names the
model. Which candidate to keep is the person's. The turn then ends. It asks its planner nothing:
no request is sent, the reports are not put in front of the planner, and the turn has no reply
from one. That is the exception to [DELEGATE-17](delegation.md#DELEGATE-17), whose wake puts
ended reports in front of the planner and has the planner answer again. This turn has no planner
round to wake.

The checkout beside a report is [CHECKOUT-18](checkouts.md#CHECKOUT-18), and a file comes back
through `apply_checkout` or `/checkouts apply` ([CHECKOUT-14](checkouts.md#CHECKOUT-14)). The
command adds no listing of checkouts or written paths. The line the driver writes beside each
report names the model that worker ran, taken from the spec the driver holds, as well as the kind
([DELEGATE-14](delegation.md#DELEGATE-14)).

The word is a row of the command table ([CMD-6](#CMD-6)), with argument `<models...> -- <prompt>`.
A `/best-of` typed while a turn runs waits for the turn to end ([CMD-8](#CMD-8)), and the turn it
begins starts when that one has ended.

**Why a separator.** A resolved model name may hold a space, and the prompt is whatever the person
typed, so a scan that takes words off the front until one fails to resolve would be the driver
deciding where the prompt begins. The person writes the cut, and a line that does not is refused
rather than guessed. The cut is the one `/reach` already writes, because no command takes a list
and then a prompt. `/loop` can take a token off the front only because an interval has a closed
shape ([LOOP-3](loop.md#LOOP-3)), and a model name does not.

**Why a worker with no definition.** The command compares models on one task. A definition would
change the tools, the round limit or the prompt, and then the runs would differ by more than the
model. A reader writes nothing, so a checkout of its own separates it from nobody
([CHECKOUT-3](checkouts.md#CHECKOUT-3)). A checker holds no write, and the comparison is of work
each candidate did.

**Why the line names the model.** The line beside a number names the definition, because two of
the same kind are otherwise the same line ([DELEGATE-14](delegation.md#DELEGATE-14)). These
workers have no definition, so under that clause alone the line would name only the kind. The
model is on the trail where the delegate starts ([DELEGATE-13](delegation.md#DELEGATE-13)), and
that entry is not the line beside the report. A report is prose a model had a hand in, so the line is written from the spec the
driver holds and never recovered by reading the report.

**Why the spawn set.** The field a person could approve for where a delegate's requests go is
already written down ([AGENT-9](tools/spawn-agent.md#AGENT-9)). The managed layer still refuses a
resolved model, after the name is in that set, as it refuses every other route
([BACKEND-48](backends.md#BACKEND-48)). Comparing the typed word with `models.allow` and
`models.deny` directly would skip the resolution those lists are applied after, and would admit a
name the spawn set does not hold.

`verified-by: none`

<a id="CMD-40"></a>
### CMD-40: a line the person typed during a voice session is also given to the voice model, as their own words

While a voice session is live, a line the person typed is sent to the voice model as a user message, once the voice model is not generating a response, and the planner turn for the line runs as it does without voice. A response is asked for only then, because the API refuses a request for one while another is active, so a line typed during a response waits for it to end. Lines held together go as one message, one line each, and at most eight wait. A reconnect replays the message with the rest of the conversation ([NET-15](network-egress.md#NET-15)), and a message that was waiting when the connection was lost is dropped, as a status sentence is.

Only a line the person wrote goes. A line the driver wrote, a task a voice model handed over and a consolidation turn do not ([CMD-36](#CMD-36)). A slash command is not a prompt and does not go, and neither does the prompt the program writes for `/init`, `/review`, `/help` or a board release or retry. A line that waited in the queue goes when its turn begins, not when it was typed, and one a running turn takes goes when the turn takes it. The voice model's instructions tell it that bravebot is already handling a typed line. The condition is who wrote the line and whether a session is live. Nothing the provider sent decides it, and the transcript records the line as typed, not as heard. The trail records no text of it.

`verified-by: bravebot_tui::app::voice::a_typed_line_reaches_the_voice_model_and_other_authors_do_not`
`verified-by: bravebot_tui::app::voice::a_typed_line_a_running_turn_takes_reaches_the_voice_model`
`verified-by: bravebot_tui::app::actions::a_submitted_line_reaches_the_voice_model_and_a_help_prompt_does_not`
`verified-by: bravebot_voice::session::a_sent_typed_line_is_replayed_and_a_held_one_is_dropped_with_the_connection`
`verified-by: bravebot_voice::session::typed_text_waits_for_the_active_response_and_is_sent_once`
`verified-by: bravebot_voice::openai::encodes_typed_text_as_a_user_message_and_a_response_request`
`verified-by: bravebot_voice::heard::typed_lines_wait_for_a_quiet_response_and_go_together`
`verified-by: bravebot_voice::heard::the_typed_queue_is_bounded_and_drops_the_oldest_lines`
