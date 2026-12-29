---
id: INPUT
title: The input box
status: normative
governs:
  - crates/tui/src/app.rs
  - crates/tui/src/app/turns.rs
  - crates/tui/src/app/side_requests.rs
  - crates/tui/src/app/terminal.rs
  - crates/tui/src/app/keys.rs
  - crates/tui/src/app/mouse.rs
  - crates/tui/src/hangup.rs
  - crates/tui/src/input.rs
  - crates/tui/src/preview.rs
  - crates/tui/src/theme.rs
  - crates/tui/src/state.rs
  - crates/tui/src/state/attachments.rs
  - crates/tui/src/state/queue.rs
  - crates/tui/src/state/vi.rs
  - crates/tui/src/state/completion.rs
  - crates/tui/src/state/editing.rs
  - crates/tui/src/state/scroller.rs
  - crates/tui/src/state/settings.rs
  - crates/tui/src/wrap.rs
  - crates/tui/src/editor.rs
  - crates/tui/src/history_search.rs
  - crates/tui/src/vim.rs
  - crates/tui/src/config_prompt.rs
  - crates/tui/src/list_picker.rs
  - crates/tui/src/sidebar_prompt.rs
  - crates/tui/src/keybindings.rs
  - crates/config/src/settings.rs
  - crates/tui/src/command_table.rs
  - crates/ui-bridge/src/running.rs
  - crates/agent/src/interjections.rs
  - crates/agent/src/turn/cutting.rs
  - ui/src/renderer/interjecting.ts
  - ui/scripts/interjecting.test.mjs
documented-by:
  - docs/website/docs/using/interactive-mode.md
  - docs/website/docs/using/vi-mode.md
---

## Scope

What the user types into: how the box behaves, which keys do what, what the session takes from the
terminal to make any of it work, and where a terminal's own limits show through. What is drawn back is [terminal-transcript.md](terminal-transcript.md), and
pasting is [pasting.md](pasting.md).

## Clauses

<a id="INPUT-1"></a>
### INPUT-1: the box grows with the text, up to a cap

The cap is ten rows, enough for a substantial paragraph while the transcript keeps the majority of
a standard terminal. Beyond it the box scrolls to the cursor rather than growing further, and it
keeps growing while a turn runs. A long list of indicators leaves room for the box and the
transcript, and the box stays beneath the list.

**Why.** The line being composed is the one thing a person must always be able to see.

`verified-by: bravebot_tui::render::tests::the_input_box_grows_with_the_text`
`verified-by: bravebot_tui::render::tests::the_input_box_stops_growing_at_the_cap`
`verified-by: bravebot_tui::render::tests::the_input_box_holds_ten_rows_of_text_and_no_more`
`verified-by: bravebot_tui::render::tests::a_very_long_input_scrolls_to_the_cursor`
`verified-by: bravebot_tui::render::tests::the_box_grows_mid_turn_too`
`verified-by: bravebot_tui::render::tests::a_long_list_leaves_room_for_the_box_and_the_transcript`
`verified-by: bravebot_tui::render::tests::the_box_stays_beneath_the_list`


<a id="INPUT-2"></a>
### INPUT-2: Shift-Enter starts a line, Enter sends

Ctrl-J does the same thing everywhere and needs no terminal configuration, because most terminals
send the same byte for Enter whichever modifier was held. Both work while a turn runs and in shell
mode. A newline lands at the caret, does not arm shell mode, and Enter still sends a paragraph
written this way. Enter on an empty line does nothing.

`verified-by: bravebot_tui::app::tests::input_history_and_box::shift_enter_starts_a_line_instead_of_sending`
`verified-by: bravebot_tui::app::tests::input_history_and_box::ctrl_j_starts_a_line_too`
`verified-by: bravebot_tui::app::tests::input_history_and_box::ctrl_j_is_not_swallowed_while_a_turn_runs`
`verified-by: bravebot_tui::app::tests::input_history_and_box::shift_enter_works_in_shell_mode`
`verified-by: bravebot_tui::app::tests::input_history_and_box::shift_enter_works_while_a_turn_runs`
`verified-by: bravebot_tui::app::tests::input_history_and_box::a_newline_lands_at_the_caret`
`verified-by: bravebot_tui::app::tests::input_history_and_box::a_newline_does_not_arm_shell_mode`
`verified-by: bravebot_tui::app::tests::input_history_and_box::enter_still_sends_a_paragraph_written_with_shift_enter`
`verified-by: bravebot_tui::app::tests::input_history_and_box::enter_submits_the_prompt`
`verified-by: bravebot_tui::app::tests::input_history_and_box::enter_on_empty_input_does_nothing`


<a id="INPUT-3"></a>
### INPUT-3: a marker is deletable, and deleting it takes the thing off

This holds for a folded paste, a pasted picture and a dropped file alike. It
is why a marker exists rather than a list the user cannot edit.

The row beneath the box goes with the marker. What is drawn there is what the line in the box
carries, so a file whose marker has been rubbed out is drawn nowhere, and one whose marker is still
there is drawn whether or not a turn is running.

What a marker named is not itself taken off: the attachment stores keep it until the line is sent or
cleared, and the row and the turn both read the line for which markers still name one. Undoing the
edit that deleted a marker is enough to have the attachment back with it (INPUT-44).

**Why.** The turn was always built from the markers the line still held, so a deleted one already
sent nothing. What lingered was the row, which is the only place a person can see whether rubbing
the marker out worked: left drawn, it says a file is going that is not.

`verified-by: bravebot_tui::drop::deleting_the_marker_takes_the_attachment_off`
`verified-by: bravebot_tui::state::tests::deleting_a_marker_takes_the_picture_back`
`verified-by: bravebot_tui::state::tests::deleting_the_marker_takes_the_paste_back`
`verified-by: bravebot_tui::drop::several_files_dropped_together_each_get_a_marker`
`verified-by: bravebot_tui::drop::sending_a_line_clears_what_was_attached_to_it`
`verified-by: bravebot_tui::render::tests::an_attached_file_is_named_under_the_box`
`verified-by: bravebot_tui::render::tests::deleting_the_marker_takes_the_row_out_from_under_the_box`
`verified-by: bravebot_tui::state::tests::undo_brings_back_a_deleted_marker_with_its_attachment`


<a id="INPUT-4"></a>
### INPUT-4: the keys that stop, and the one that also leaves

Escape discards a half-typed prompt, and does nothing at all on a line with nothing on it. It
never ends the session. What it discards is kept as a draft for Up ([INPUT-39](#INPUT-39)), as is
the line the first Ctrl-C rung takes. With a selection made by the mouse held, whether or not its
words are in view, the first Escape puts it away and does nothing else
([MOUSE-38](mouse.md#MOUSE-38)).

**Ctrl-C stops the nearest thing there is to stop, and leaves when there is nothing left.** It is
read against what is happening, in this order:

| What is happening | What Ctrl-C does |
|---|---|
| a turn in flight, a summary, an aside or a goal check, or a command running | stops it, and the session stays where it was; an aside asked beside a turn ends with the turn |
| nothing running, a line in the box | takes the line, and offers the way out |
| nothing running, an empty box | offers the way out |
| nothing running, an empty box, the way out already offered | ends the session |

**Nothing on this ladder ends the session on one press.** An interrupt is a single byte, and a
terminal delivers one byte stream without saying who wrote it, so a program able to write into the
pty can press this key: the editor that activates a virtualenv writes one before the line it types
(#403), and on the rung that left, that byte ended the session and handed the rest of the line back
to the shell. Every rung above the last one stops something a person asked for and still answers on
the first press, because those are recoverable and leaving is not. Ctrl-D is held to the same rule
for the same reason, being one byte that leaves an empty box.

**And neither half of that gesture is taken from a key that did not arrive on its own.** Asking for a
second press buys nothing against a writer that sends two, and two bytes in one write are no harder
to send than one: `\x03\x03` would otherwise arm the offer and take it. A run is one read of the
terminal, so everything in it was available at the same instant and no part of it is evidence separate
from the rest ([INPUT-34](#INPUT-34) is where a run is defined). A key that arrived with others
therefore reaches the rungs that stop something, which are recoverable, and not the rung that leaves.
This costs a person nothing, since the run a program sent has ended before they press anything.

**The offer is withdrawn by any input that is not one of the two keys that leave**, a mouse report, a
resize and words another program typed among them, not only by another key. It answers the press just
made, and one left standing through ten minutes of scrolling would let a byte written at the end of
them take it. **Letting go of a key is not such input**, whichever key it was and whichever modifiers
it still carried: a release is the tail of the press being answered, and a person who lets go of the
modifier before the letter must not thereby lose the way out.

**What none of this buys: a program can still stop a turn in flight.** The guard is on the rung that
leaves and on no other, and the reason is not that stopping a turn is cheap. It is what the guard would
have to refuse to be worth having.

A key that **starts** something can wait. The return that sends a line and the key that grants a
directory both hand something to the rest of the program that was not there before, and refusing one
costs a person one more press and a line saying which, with the line still in front of them. A key that
**stops** something cannot wait: somebody watching a turn go wrong has to stop it on the first press,
and refusing theirs because the terminal happened to deliver a resize in the same read would take the
interrupt away at the moment it is most wanted. The asymmetry is in what the refusal costs, not in what
the key costs.

It would also buy nothing. The interrupt an editor writes arrives on its own, so a guard asking whether
it arrived alone passes it, and Escape stops a turn on one byte as well, or on two from vi's INSERT
mode ([INPUT-24](#INPUT-24)). **So an editor writing `\x03`
or `\x1b` into the terminal stops whatever is running, and nothing here prevents it.** What bounds the
damage is that a stopped turn puts its prompt back where the box can take it, so the loss is the tokens
and the time rather than the work. That is a bound and not a defence, and it is written here so nobody
reads the rung that leaves as protecting the rest of the ladder.

Escape only ever stops, and never leaves. A summary, an aside and the check a goal is judged by are
each one request. Both keys stop one the way they stop a turn: the request is walked away from, the
conversation is as it was, and the person is told. A summary that has already come back is kept, the
stop having landed too late to be one. Stopping a goal check also takes the goal off
([GOAL-10](goal.md#GOAL-10)). No press made while one of these is out leaves.

An aside asked beside a running turn (`/btw`, [CMD-8](commands.md#CMD-8)) has no key of its own.
Both keys stop the turn, and the stop ends the question with it. No key stops only the question and
leaves the turn running.

What the table leaves out of all of them is a mode: a picker, a scroller, a delegate's view or a
prompt search open over the request answers both keys itself, exactly as it does over a turn, and
the press that reaches the request is the one after the mode has closed.

Taking the line says so, on the line beneath the box, and says which key ends the session. The
offer lives for exactly one press, since it answers the press just made and the next press is the
answer to it. **An empty box says the same thing**, in the same words and for a stronger reason: a
press that appeared to do nothing and said nothing reads as an interface that has stopped
responding. Any key that is not itself one of the two that leave withdraws the offer, so a press now
and a byte written later are not the two halves of one gesture.

**A turn asked to stop says so until it ends.** From the press that asks for the stop, the working
indicator names the stop ahead of every other word it would use, and keeps naming it until the turn
ends. While delegates the turn started are still running, the word says how many, and the count
falls as they return. A further press while the turn is stopping finds the same word, since it asks
for the stop already underway. The ladder is unchanged: the mark is what the screen says, not a rung.

**Why.** A turn ends once its worker and every delegate it started have returned, which can take
seconds. An indicator still naming the work through that wait reads as a press nobody heard, and
the person presses again, toward the presses at an empty box that end the session.

**Stopping shows a cancelled status, and the prompt comes back when the box can take it.**
The reply stops arriving. When no work followed the prompt, no prompts are queued, and the box is
empty, the prompt returns for editing. The status identifies a deliberate cancellation rather than
a failure or a completed answer.
A prompt that returns leaves the conversation the planner reads as well as the transcript, together
with whatever the turn read for it, so the request that follows a resend holds the prompt once
rather than once for every send. That holds while the planner has done nothing. A turn it had
answered or in which it had called a tool keeps its messages, because what it did is not undone by
taking the prompt back, and so does a turn in which compaction ran. A message that reached the turn
after its prompt, such as one from another session, stays. A prompt that stays sent stays in the
conversation. What the planner was shown is not taken back: the conversation keeps the integrity
and confidentiality it had reached and the references it had handed out. The turn is recorded with
no prompt and no position for one in the conversation.
Dropped files and pasted pictures return with their markers, keeping their identities and order
within each attachment store. Resubmitting includes each once in the new submission, in the
request order described by [dropping.md](dropping.md). Editor attachment stores remain in memory
only.

**A stop withdraws the questions a turn asks after it.** Delegates share one confirmer and take
turns at it, so when a stop answers one delegate's prompt, the next delegate's question is already on
its way. It is declined as that stop declined the first, and is never drawn, so one press stops the
turn however many delegates were waiting.

The prompt stays sent, marked stopped, where any of three things is true: the turn had already
done something that is on the screen, there are prompts waiting behind it, or the box is not empty.
The first two mean there is an order to keep, and a line put back in the box would be out of it.
The third is a box that is taken: what is in it is the line the person is looking at, whether they
typed it during the turn or walked back to it, so the prompt has nowhere to be put back to. Taking
it out of the transcript as well would leave no record of what was asked. Recalling an earlier
prompt is separate: [sessions.md](sessions.md) takes a cancelled prompt out of recall even where
its transcript entry stays.

**Nothing waits out work that is only being waited on.** A reply stops whether or not it has begun
arriving, and whether it is the planner's or a processor's; a running command is killed; a pause
between retries is abandoned; and nothing new is sent once a stop has landed. What still finishes
is a tool call already running, because stopping one part way could leave a file half written.

A request being waited on is walked away from rather than interrupted, since a read in progress
cannot be interrupted. The socket is left to be closed when the far end finishes or the connection
times out, which is sound because reading a reply applies nothing and decides nothing.

**Why.** A stop noticed only between rounds would leave the reply streaming to the end while the
screen said "cancelling…". The key meant to stop the answer would leave the answer running and put
a progress report on the screen about a key press, and the longer the reply the longer somebody
waits for the thing they have already stopped.

**Why.** The press somebody makes while an answer is going wrong in front of them is asking for
the answer to stop, not for the session to end, and answering it by leaving takes the transcript
and everything else with it. Ctrl-C is also how a person leaves a terminal program, which is the
other half: it leaves from an empty box, so both requests have a key.

This is not the arrangement where a key pressed twice means two different things by accident. Each
press has something of its own to answer and the state says which, so no press is one that
silently did another one's job. What makes the ladder safe to walk is that each rung is visible:
the turn stopping is on the screen, and the line going says what the next press will do.

Escape used to leave as well, once the line was empty. That made every press a question of what
was in the box: the key for abandoning a thought ended the session as soon as the thought was
short enough, and pressing it twice in a row meant two different things, the second of which was
the exit. One way out, and it is the one people already reach for.

`verified-by: bravebot_tui::app::tests::input_keys::escape_clears_a_typed_line_without_quitting`
`verified-by: bravebot_tui::app::tests::input_keys::escape_on_an_empty_line_does_not_quit`
`verified-by: bravebot_tui::app::tests::input_keys::escape_twice_clears_and_stays`
`verified-by: bravebot_tui::app::tests::input_keys::ctrl_c_quits_on_the_second_press`
`verified-by: bravebot_tui::app::tests::input_keys::one_interrupt_another_program_wrote_does_not_end_the_session`
`verified-by: bravebot_tui::app::tests::input_keys::any_other_key_withdraws_the_offer_to_leave`
`verified-by: bravebot_tui::app::tests::input_keys::input_that_is_not_a_key_withdraws_the_offer_to_leave`
`verified-by: bravebot_tui::app::tests::input_keys::two_interrupts_that_arrived_together_do_not_end_the_session`
`verified-by: bravebot_tui::app::tests::input_keys::two_end_of_transmissions_that_arrived_together_do_not_end_the_session`
`verified-by: bravebot_tui::app::tests::input_keys::a_refused_way_out_says_so`
`verified-by: bravebot_tui::app::tests::input_keys::letting_go_of_the_keys_in_either_order_still_leaves`
`verified-by: bravebot_tui::app::tests::input_keys::a_press_on_its_own_after_a_run_still_leaves`
`verified-by: bravebot_tui::app::tests::input_keys::an_interrupt_still_stops_a_turn_on_the_first_press`
`verified-by: bravebot_tui::app::tests::input_keys::ctrl_c_stops_a_turn_rather_than_leaving`
`verified-by: bravebot_tui::app::tests::input_keys::ctrl_c_clears_the_line_before_it_leaves`
`verified-by: bravebot_tui::app::tests::input_keys::ctrl_c_leaves_once_there_is_nothing_left_to_stop`
`verified-by: bravebot_tui::app::tests::input_keys::a_taken_line_is_not_claimed_where_the_box_was_empty`
`verified-by: bravebot_tui::app::tests::input_keys::the_way_out_stops_being_offered_at_the_next_press`
`verified-by: bravebot_tui::render::tests::the_way_out_is_offered_where_the_line_went`
`verified-by: bravebot_tui::app::tests::input_keys::escape_only_stops_and_ctrl_c_is_read_against_what_is_happening`
`verified-by: bravebot_tui::app::tests::input_keys::a_stop_key_stops_a_summary_or_an_aside_and_never_leaves`
`verified-by: bravebot_tui::app::tests::input_keys::a_stopped_summary_question_or_brief_says_so_and_is_not_reported_as_a_failure`
`verified-by: bravebot_tui::app::tests::input_keys::a_summary_that_came_back_is_kept_though_a_stop_landed_with_it`
`verified-by: bravebot_agent::turn::a_stop_pressed_during_a_summary_reaches_the_request_and_leaves_the_conversation_whole`
`verified-by: bravebot_agent::turn::a_stop_pressed_during_a_question_reaches_the_request_and_nothing_is_answered`
`verified-by: bravebot_tui::app::tests::loops_and_goals::a_stop_key_takes_the_goal_off_and_stops_the_check`
`verified-by: bravebot_tui::app::tests::loops_and_goals::a_stopped_goal_check_is_not_reported_as_a_failure`
`verified-by: bravebot_agent::turn::a_stop_pressed_while_a_summary_is_out_walks_away_from_the_request`
`verified-by: bravebot_agent::turn::a_stop_pressed_during_a_goal_check_reaches_the_request_and_no_verdict_comes_back`
`verified-by: bravebot_tui::app::tests::input_keys::stopping_the_work_takes_the_offer_to_leave_down_with_it`
`verified-by: bravebot_tui::app::tests::input_keys::stopping_a_single_request_takes_the_offer_to_leave_down`
`verified-by: bravebot_tui::app::tests::input_keys::stopping_a_goal_check_takes_the_offer_to_leave_down`
`verified-by: bravebot_aichat::client::a_stopped_stream_stops_before_the_reply_is_over`
`verified-by: bravebot_aichat::client::a_stream_stopped_before_it_starts_reports_nothing`
`verified-by: bravebot_aichat::client::a_stop_does_not_wait_out_the_pause_between_attempts`
`verified-by: bravebot_aichat::client::a_stop_does_not_wait_for_the_model_to_start_writing`
`verified-by: bravebot_aichat::client::a_stop_does_not_wait_for_a_responses_model_to_start_writing`
`verified-by: bravebot_aichat::client::a_stop_does_not_wait_for_an_endpoint_that_has_not_answered`
`verified-by: bravebot_tui::state::tests::cancelling_before_anything_happens_still_un_sends_the_prompt`
`verified-by: bravebot_tui::undo_tests::a_prompt_stopped_before_any_reply_is_sent_once_when_it_is_sent_again`
`verified-by: bravebot_tui::undo_tests::a_stopped_prompt_that_stays_sent_stays_in_the_conversation`
`verified-by: bravebot_tui::undo_tests::a_prompt_stopped_after_a_round_of_tool_calls_keeps_the_round_in_the_conversation`
`verified-by: bravebot_agent::conversation::a_turn_taken_back_leaves_the_messages_a_turn_that_never_ran_would_have`
`verified-by: bravebot_agent::conversation::a_turn_taken_back_keeps_a_message_that_reached_it_after_its_opening`
`verified-by: bravebot_agent::conversation::a_turn_the_planner_has_answered_is_not_taken_back`
`verified-by: bravebot_agent::conversation::a_turn_taken_back_does_not_forget_what_the_planner_was_shown`
`verified-by: bravebot_agent::conversation::a_turn_taken_back_keeps_the_note_a_resume_added`
`verified-by: bravebot_agent::conversation::a_turn_that_put_in_no_opening_takes_back_nothing`
`verified-by: bravebot_agent::conversation::a_turn_that_compacted_is_not_taken_back`
`verified-by: bravebot_tui::app::tests::input_keys::a_prompt_taken_out_of_the_conversation_is_recorded_without_an_offset`
`verified-by: bravebot_tui::sessions::cancelled_attachments_return_to_the_editor_and_the_next_request`
`verified-by: bravebot_tui::sessions::cancelled_attachments_preserve_a_stashed_draft`
`verified-by: bravebot_tui::sessions::cancellation_keeps_attachment_ownership_when_the_prompt_stays_sent`
`verified-by: bravebot_tui::state::tests::a_turn_stopped_over_a_typed_line_keeps_the_line_and_the_prompt`
`verified-by: bravebot_tui::app::tests::input_keys::a_key_that_would_stop_a_turn_is_answered_during_a_summary`
`verified-by: bravebot_tui::app::tests::input_keys::escape_stops_the_turn_without_ending_the_session`
`verified-by: bravebot_tui::app::tests::input_keys::ctrl_g_asks_for_the_editor`
`verified-by: bravebot_tui::app::tests::input_keys::a_question_queued_behind_a_stop_is_declined_and_never_drawn`
`verified-by: bravebot_tui::app::tests::input_keys::a_question_is_drawn_while_nothing_has_been_stopped`
`verified-by: bravebot_tui::app::tests::input_keys::a_withdrawn_question_is_declined_in_the_shape_of_its_own_kind`
`verified-by: bravebot_tui::render::tests::a_turn_asked_to_stop_says_so_until_it_ends`
`verified-by: bravebot_tui::state::tests::the_stopping_mark_ends_with_the_turn`
`verified-by: bravebot_tui::state::tests::a_stopping_turn_says_how_many_delegates_it_waits_on`
`verified-by: bravebot_tui::render::tests::a_stopping_turn_draws_the_delegates_it_waits_on`
`verified-by: bravebot_tui::app::layout_tests::the_prompt_box_follows_the_ladder_of_the_input_spec`
`verified-by: bravebot_tui::app::layout_tests::escape_clears_a_typed_line_without_quitting`
`verified-by: bravebot_tui::app::layout_tests::escape_on_an_empty_line_does_nothing_and_twice_clears_and_stays`
`verified-by: bravebot_tui::app::layout_tests::ctrl_c_on_a_line_takes_it_and_offers_and_the_second_press_leaves`
`verified-by: bravebot_tui::app::layout_tests::ctrl_c_on_an_empty_box_offers_without_claiming_a_line_went`
`verified-by: bravebot_tui::app::layout_tests::a_key_between_the_two_presses_withdraws_the_offer`
`verified-by: bravebot_tui::app::layout_tests::input_that_is_not_a_key_withdraws_the_offer`
`verified-by: bravebot_tui::app::layout_tests::two_interrupts_in_one_read_do_not_leave_and_arm_nothing`
`verified-by: bravebot_tui::app::layout_tests::two_end_of_transmissions_in_one_read_do_not_leave`
`verified-by: bravebot_tui::app::layout_tests::a_refused_way_out_says_so_in_the_message_of_the_screen`
`verified-by: bravebot_tui::app::layout_tests::ctrl_d_leaves_only_from_an_empty_box_and_on_the_second_press`
`verified-by: bravebot_tui::app::layout_tests::a_press_on_its_own_after_a_run_still_leaves`
`verified-by: bravebot_tui::app::layout_tests::letting_go_of_the_keys_in_either_order_still_leaves`
`verified-by: bravebot_tui::app::layout_tests::ctrl_c_and_ctrl_d_reach_the_ladder_from_the_list`
`verified-by: bravebot_tui::app::layout_tests::the_first_ctrl_c_says_the_next_one_leaves_at_every_width`


<a id="INPUT-5"></a>
### INPUT-5: where a chord cannot reach the process, the fallback is documented rather than silent

Shift-Enter needs a terminal that reports the modifier (Ghostty, Kitty, WezTerm) or one configured
to send a newline; Ctrl-J is the fallback that always works (INPUT-2). Command-V never reaches the
process and can carry only text, so Ctrl-V is the key for a picture, and which key
carries a picture is said once per session. Ctrl-Enter (INPUT-36) needs the same kind of terminal, or
Windows, which reports the modifier without being asked. Elsewhere it arrives as Enter and only
queues the line, so the offer beside the queue is not drawn there, and the way to the same turn is
Up, then Escape, then Enter. From vi's INSERT mode that Escape is two presses (INPUT-24).

**Why.** A chord that silently does nothing reads as a broken feature.

`verified-by: bravebot_tui::app::tests::pasting::which_key_carries_a_picture_is_said_once_per_session`
`verified-by: bravebot_tui::app::tests::pasting::a_paste_clears_the_hint_that_prompted_it`
`verified-by: bravebot_tui::state::tests::the_offer_is_not_made_where_ctrl_enter_cannot_arrive`
`verified-by: bravebot_tui::render::tests::the_offer_to_send_now_is_not_drawn_where_the_key_cannot_arrive`


<a id="INPUT-6"></a>
### INPUT-6: a marker is deleted whole, in one press

Backspace and Delete each take the whole of the marker the caret covers, and Backspace takes the
whole of one it sits just after, whether it stands for a folded paste, a pasted picture or a
dropped file. A covered marker goes before the character in front of it, because it is the thing
the caret is on. Only a marker the box wrote goes this way: square brackets the user typed are
deleted a character at a time, as everything they typed is.

**Why.** A marker is one thing on the screen and one thing to the person looking at it. Taking a
character off the end leaves text that still reads as an attachment standing over something no
longer attached, and the only way to find that out is to keep pressing.

`verified-by: bravebot_tui::state::tests::one_backspace_takes_the_whole_marker`
`verified-by: bravebot_tui::state::tests::backspace_on_a_covered_marker_takes_the_marker`
`verified-by: bravebot_tui::state::tests::backspace_on_a_marker_at_the_start_of_the_line_takes_the_marker`
`verified-by: bravebot_tui::state::tests::one_backspace_takes_the_whole_folded_paste`
`verified-by: bravebot_tui::state::tests::delete_forward_takes_the_whole_marker`
`verified-by: bravebot_tui::state::tests::text_that_merely_looks_like_a_marker_is_deleted_one_character_at_a_time`
`verified-by: bravebot_tui::drop::one_backspace_takes_the_whole_marker`


<a id="INPUT-7"></a>
### INPUT-7: the caret steps over a marker whole, and never rests inside one

One press of Left or Right crosses a marker in either direction, and there is no position within
one for the caret to stop at. Up and Down keep their place along the line, and where that place
falls inside a marker the caret comes to rest on the marker instead.

**Why.** A caret between two halves of a picture is in a place the person cannot see, and whatever
they type next lands there. Counting out the characters a marker happens to be spelled with is a
dozen presses to cross what reads as a single word.

`verified-by: bravebot_tui::state::tests::the_caret_steps_over_a_marker_whole`
`verified-by: bravebot_tui::state::tests::the_caret_cannot_come_to_rest_inside_a_marker`
`verified-by: bravebot_tui::state::tests::the_caret_cannot_come_to_rest_inside_a_marker_on_another_line`
`verified-by: bravebot_tui::state::tests::typing_after_a_move_between_lines_leaves_the_picture_attached`


<a id="INPUT-8"></a>
### INPUT-8: the caret is drawn over the whole marker it is on

Every cell of the marker is covered, including the part of one the box wrapped onto the next row.

**Why.** The caret says what the next press acts on. A block over the opening bracket alone says
the next press takes a bracket, which is the thing that no longer happens.

`verified-by: bravebot_tui::render::tests::the_caret_covers_a_whole_marker`
`verified-by: bravebot_tui::render::tests::a_marker_the_wrap_split_is_covered_on_both_rows`

<a id="INPUT-9"></a>
### INPUT-9: the box behaves the same whether or not a turn is running

Typing, editing, pasting, dropping a file, putting a line away, walking back through earlier
prompts, scrolling the transcript, asking what a turn has done, choosing how much the session asks
before it acts, and asking what the keys are all do while a turn is in flight exactly what they do at
rest. What a running turn refuses is **sending**, and the keys allowed to mean something else are
named here and nowhere else:

| Key | Why it may differ |
|---|---|
| Enter | sends, which is the whole of what is refused (INPUT-10), and a line that is one of the words a slash may begin is carried out as it is typed or waits to be, never sent ([commands.md](commands.md#CMD-8)) |
| Escape, Ctrl-C | stop the turn in flight (INPUT-4), Escape in vi's style only from NORMAL mode with nothing waiting, and Ctrl-`[` with it ([INPUT-24](#INPUT-24)) |
| Ctrl-Enter | queues the line as Enter does, then stops the turn in flight so what is waiting goes now (INPUT-36) |
| Ctrl-D | leaves, which is not something the box does |
| Ctrl-G | hands the screen the turn is drawing on to an editor (INPUT-14) |
| Ctrl-P | does nothing, since the exchange the rewrite is asked over belongs to the turn (INPUT-48) |
| `!` | arms nothing mid-turn and is typed as a character; Enter on a line that begins with it is held in the box with a note ([shell-mode.md](shell-mode.md#SHELL-8)), and a mode armed before the turn began keeps its line waiting ([shell-mode.md](shell-mode.md#SHELL-6)) |
| Up | takes back what is waiting before it walks the history (INPUT-18) |

**What is offered beneath the box while work runs is the commands and the list of keys.** A line
that is a slash word alone is offered the commands it could become, with the rows and keys it has at
rest, because Enter carries a command out or queues it ([CMD-8](commands.md#CMD-8)) and a person has
to be able to find the word. Each row says whether Enter on it runs the command now or waits for the
turn. Nothing else is offered to complete: not the skills, which are not read while work runs, and
not files. The list of keys (INPUT-13) is documentation somebody asked for, and it is drawn whether
or not a turn is running.

**Why.** The box took nothing at all mid-turn once, and it was opened up a piece at a time:
characters, then editing, then pasting. Walking the history was left behind, so a person could
compose a new prompt during a turn but could not reach the one they had just sent, which is the
one they want most when a turn is going wrong in front of them. The keys reached no arm and did
nothing at all, not even the scrolling they fall through to at rest.

A difference between the two has to be a difference about sending, and it has to be in the table.
The two paths therefore answer the same **set** of keys rather than one list each: a test that
walked six key codes said nothing whatever about the keys that were not among them, and three keys
that send nothing were answered by the idle path alone for exactly as long as that. Two of the three
were advertised on every frame of a running turn by the hint line and by the list, so the keys a
person was most likely to reach for while a turn went wrong were the ones that did nothing.

Worst of the three was a key whose flag was set and whose answer was refused a place on the screen.
The press did nothing a person could see, and the list came up when the turn ended, unasked and
attached to no press.

`verified-by: bravebot_tui::app::tests::input_turn::the_two_paths_answer_the_same_set_of_keys`
`verified-by: bravebot_tui::app::tests::input_turn::the_way_out_stops_being_offered_at_the_next_press_while_a_turn_runs`
`verified-by: bravebot_tui::app::tests::input_turn::a_question_mark_lists_the_keys_while_a_turn_runs`
`verified-by: bravebot_tui::app::tests::commands_mid_turn::a_slash_offers_every_command_and_no_skill_while_a_turn_runs`
`verified-by: bravebot_tui::app::tests::commands_words::nothing_is_offered_while_a_turn_runs_for_a_prompt_an_unknown_word_or_a_file`
`verified-by: bravebot_tui::app::tests::commands_words::nothing_is_offered_in_shell_mode_while_work_runs`
`verified-by: bravebot_tui::app::tests::input_turn::tab_completes_a_half_typed_command_while_a_turn_runs`
`verified-by: bravebot_tui::app::tests::commands_behind_a_waiting_line::enter_completes_a_half_typed_command_instead_of_queueing_it_while_a_turn_runs`
`verified-by: bravebot_tui::app::tests::input_turn::the_arrows_choose_the_row_while_a_turn_runs`
`verified-by: bravebot_tui::app::tests::input_turn::the_trail_can_be_asked_for_while_a_turn_runs`
`verified-by: bravebot_tui::render::tests::a_question_mark_lists_every_shortcut_while_a_turn_runs`
`verified-by: bravebot_tui::app::tests::input_turn::up_recalls_a_previous_prompt_while_a_turn_is_running`
`verified-by: bravebot_tui::state::tests::recall_works_while_a_turn_is_running`
`verified-by: bravebot_tui::state::tests::a_recalled_prompt_still_cannot_be_sent_while_a_turn_is_running`
`verified-by: bravebot_tui::app::tests::remainder::a_long_paste_folds_while_a_turn_is_running`
`verified-by: bravebot_tui::app::tests::input_turn::a_file_dropped_while_a_turn_is_running_is_attached`
`verified-by: bravebot_tui::app::tests::input_history_and_box::ctrl_j_is_not_swallowed_while_a_turn_runs`
`verified-by: bravebot_tui::app::tests::pasting::ctrl_v_reads_the_clipboard_during_a_turn_too`

<a id="INPUT-10"></a>
### INPUT-10: a prompt sent while a turn runs goes into that turn, at its next round boundary

Enter mid-turn takes the line out of the box and holds it. It is drawn under the box, marked, so
the person can see that what they sent went somewhere.

**A line that is a command is never sent.** Most are taken the same way and wait to be carried
out: such a line comes off the box and is drawn under it like anything else waiting, but it is not
offered to the turn in flight, so nothing about it reaches the planner. What carries it out is the
queue being reached once the turn has ended, and a prompt behind it goes when it has, as any waiting
prompt does. A command that reads or changes only what the session keeps is carried out as it is
typed instead. Which lines are commands, and which of them wait, is
[commands.md](commands.md#CMD-8)'s.

**The turn in flight takes it.** A turn asks between rounds, after the round's tool calls have run
and before the next request goes out, and everything waiting goes into the conversation there, in
the order it was typed. So an instruction reaches the planner while the work it is about is still
happening. A prompt still waiting when the turn ends becomes a turn of its own, as every queued
prompt used to, and the rest go on waiting under the same rule.

**Why.** A prompt that waits for the turn to end is not an instruction, it is a comment. Somebody
watching an agent read the wrong file and typing "no, the other one" is talking about what is
happening now; delivered after the answer, it arrives after the thing it was meant to prevent, and
the work it would have redirected has been done. This is what Claude Code does, and for this reason.

**The mark says where the line is going.** Beside it, one of five: into this turn at its next
round, for a prompt behind a turn that will take it; as a turn of its own afterwards, for the first
prompt behind something that will not, which is a request of its own such as `/compact`, a plan or
a goal check, or a turn the person has asked to stop; into the next turn, for a prompt behind that
one, since only the prompt that begins a turn leaves the queue it reads; carried out after this,
for a command; run in the person's shell, for a command line. A turn asked to stop is drawn as one
from the press that asked, since it takes nothing at the boundary it stops at and the interface
hears that it has stopped only once it has. The words say what the next round will do, and a turn
that answers without another has no next round: what was going into it waits instead, and the first
of it becomes a turn of its own. Where the width will not hold the words they are left out whole,
and the mark stands alone. On the last row they share the width with the key that sends the queue
now (INPUT-36). Each is short enough that an 80-column row holds both, and where a row does not, the
key keeps its place and the words go.

**Why.** Whether a correction is about to be read is what decides whether to stop the turn over it.
A mark saying only that the line waits leaves that to a guess, and the guess that it will be read is
wrong behind a `/compact` or a turn already stopping, in the direction that costs: the person waits
for a correction that is not coming. Cut short, the words could say the same wrong thing by
stopping at "into this". The key outranks them on the last row because it is the one way to hurry
what is waiting, and the rows above it still say where theirs are going.

**A queue that is too long is cut, and a row says how many are left out.** The queue takes at most
eight rows beneath the box, four prompts of two rows, and no more than the rows the screen has left
after what is attached to the line and what is put away. A queue that fits is drawn whole. A longer
one draws its oldest prompts and then one row, `and N more waiting`, where N is the number of prompts
not drawn, so the count is true at every size. The transcript keeps the rest of the screen, however
many prompts wait. The oldest are the ones drawn because Up takes everything back from the oldest
([INPUT-18](#INPUT-18)) and the words that clear the queue are on its row ([MOUSE-28](mouse.md#MOUSE-28)).
Every prompt stays queued and goes into the turn in order, drawn or not. The key that sends the queue
now (INPUT-36) moves to the count row, since the last prompt's mark is not drawn. The row is left out
whole where the width will not hold its words, and the key is left out whole where it does not fit
beside them.

**Why.** A queue drawn in full takes every row beneath the box and leaves the transcript as little
as one row, and a queue cut without a count hides how long it is, so a person cannot tell that more
prompts wait than they see.

**The mark does not say that a wait is running.** While a `job_output` wait runs, a line sent is
marked like any other behind a turn that will take it, into this turn at its next round, because
that is what happens: the wait comes back within a tick of the line and the turn takes it at the
boundary after. A mark saying a wait was running would describe something that lasts a tick after
Enter, and it would need the interface to be told which call is in flight so as to draw it. The mark
answers whether the line is about to be read, and during a wait it is.

**The turn in flight is the one on the screen.** Work handed out to a delegate is a turn of its own,
and the person typing may not know one is running at all, so what they send waits for the turn they
are watching rather than going to the delegate. A delegate does not ask for one either: the queue is
shared and asking is taking, so a delegate that asked and then declined what it was handed would
throw the line away, leaving the turn it was aimed at to find nothing waiting. A round a turn spends
waiting for a delegate is a round of that turn, and the boundary it reaches when a delegate is back,
or when the person's line is waiting, asks like any other. The turn waits for a `spawn_agent` call
to have as many of its delegates end as its `wake_after` asked for, 1 where it named none, or for a
line, whichever comes first ([DELEGATE-17](delegation.md#DELEGATE-17)), so a line
typed during the wait is read at that wake, while the delegates still work, and not after
the last of them has ended. A turn that answered with nothing in order to wait and then went
straight on to its next request would put the delegate's report to the planner and nothing of what
the person made of it.

Not mid-round. Every call the planner asked for in a round runs, because a round is a set of calls
asked for together and answering some while abandoning others leaves calls unanswered. Stopping in
the middle of one is what the keys in INPUT-4 are for.

**A `job_output` wait ends for a line.** A wait the planner asked for in `job_output` is a call that
can last as long as the prompt cache lifetime allows, so the boundary after it can be that far off.
The wait comes back within one
tick of a line arriving that the turn may take, with the job still running and the turn not stopped,
and the call is answered as any wait is, so the round is whole and the line is taken at its boundary
([RUN-17](tools/run.md#RUN-17)). The call is not abandoned. A line that is a command, or is held
behind one, is not one the turn may take and does not end the wait. A delegate's wait is not ended,
since a delegate takes no line. The wait reads the same arrival handle that cuts a request, which says
whether a line is there and nothing of what it says.

**A reply that is only thinking, or a call being written, is cut for it.** While a request is out,
a prompt sent ends the request when the reply so far is thinking or an open call, and the request
goes out again at once with the prompt in front of it. Nothing of the cut reply is kept: it does not
join the conversation, the next request or the record, and the interface is told the prompt went in
as it is for any interjection. Nothing has run when this happens, since the calls of a round are
known only when its reply is whole, so no call goes unanswered and the turn carries on as though
the prompt had been there when the request was first made.

Only a prompt sent while the request is out ends it. One already waiting when the request goes out,
because it was queued before the turn's first request or ahead of a stop, is read at the next
boundary as above, and a stop still leaves it queued.

A reply that is prose is left to finish. From its first words until the model opens a call, a
person may be reading it, and cutting it would take away text they are in the middle of. The prompt
then waits for the next boundary as above, or becomes a turn of its own when the reply ends the
turn. The sentence before a call does not hold the cut off once the call has opened.

**A request waiting to be sent again is cut for it.** An attempt that failed in transit is thrown
away, and the request waits out a pause before the next attempt goes out. That request has said
nothing, so a prompt sent during the pause ends the wait and the request goes out at once with the
prompt in front of it, as for a reply that is only thinking. The pause a service asked for
([BACKEND-54](backends.md#BACKEND-54)) is ended the same way as one the client chose. The request
that replaces it is a call of its own and starts its own attempts.

Stopping the turn ends a request that a prompt could have cut, as INPUT-4 says for any request:
the request answers to a token of its own, which also reads as cancelled once the turn is. A cut
that finds no prompt left to take, because the person took it back first, is not repeated for the
rest of the turn. A delegate, a plan run and a front end nobody types into cut nothing.

**What decides it.** Whether a prompt is waiting, and which kind of event the stream has delivered
so far: thinking, text, or a call. The clients that decode the stream state whether any text event
has delivered anything as a flag beside the reply's own fields, as they state which call is open,
and the turn reads the flag. No word the model wrote is read or compared, not even to tell blank
text from the rest, and the dropped reply is the model's whole output, so the cut carries nothing
from it anywhere. What the flag changes is when the person's own prompt goes in, and no effect
lands on its account. A reply that opens with blank text counts as text and is left to finish.

A cut stream reports no usage, so the turn's token figures leave out the reply that was cut, as
they do for a stopped one. The connection to the service is left to close when the service next
sends a piece, as for a stop (Known costs).

**Why.** The next boundary can be minutes away. A model that thinks for a minute before writing a
call, or writes a long file as one call, holds a correction for all of that time, and the
correction was meant for that call. Nothing a cut throws away has had an effect, so ending the
request costs the tokens already spent on it and the time to ask again, and waiting costs the work
the person was trying to redirect. Prose is excluded because there the cost lands on a reader.

**It may not route.** Routing is precommitted from the prompt that began the turn and stays that
way, so an interjection reaches the planner as words to read and every effect it goes on to ask for
is gated against the routing the turn began with. It is trusted, on the footing of the opening
prompt and by the same act, since a keystroke has no author but the person at the keyboard. The
audit trail records it as the user's own input, so a turn that changed course halfway through does
not read as one that thought of it unprompted. See [routing.md](routing.md).

**What it carries is text.** A turn already running cannot be handed a file or a picture: it fixed
the shape of its context before it read anything. So markers resolve to words when the line is sent,
and the person keeps looking at what they typed: a dropped file resolves to its name, which the
planner can go and read. See [dropping.md](dropping.md).

A waiting prompt is **not** in the transcript. It has not happened; it moves there at the moment the
planner is given it, whether that is inside the running turn or as a turn of its own, and it is
drawn as waiting only until then. What it names is settled when it is queued, not when it is sent,
because a file the person took off the line afterwards was never part of that prompt. It is in the
prompt history from the moment it is queued, since from the person's side that is when they sent it.

Stopping a turn leaves the queue alone. The turn being stopped takes nothing from it, even at a
boundary it reaches after the stop because the stop came while the round's last call ran and that
call did not say so. The next waiting prompt begins its turn as it would after any turn, and the
rest go on waiting in order. A prompt is taken back out of the queue by asking
for it (INPUT-18), and until then it goes.

The stopped prompt does **not** come back to the box when something is waiting. It stays in the
transcript as sent, marked stopped, and the box stays empty for whatever the person types next.

**Why.** A stop is aimed at the turn in flight, and nothing else. The prompts behind it are ones
the person typed and has not taken back, so throwing them away made stopping a turn that had gone
wrong cost every prompt they had queued while it went wrong, which is a reason not to press the
key at all.

Un-sending it in front of them would be worse than losing it. The conversation has to read in the
order it happened, and a prompt lifted back out of it while the two typed after it are still
running is in neither place: gone from the transcript, and sitting in a box that is about to be
wanted for the next thing.

An interjection this turn already took keeps it sent too, although taking it left nothing waiting.
It is in the conversation the turn carries on with and it is in the transcript where it was said, so
neither prompt moves: handing the opening one back to the box would leave its own entry above as
sent, and lifting the interjection out to make room would take back a line the planner has read.

Shift-Enter still starts a line rather than sending it, so a paragraph can be written mid-turn and
is not sent half-finished.

**The queue and the shared buffer are two containers, and the buffer holds only what the turn may
read.** The terminal keeps `Session::queued` for everything waiting and gives the shared
`Interjections` buffer ([interjections.rs](../../crates/agent/src/interjections.rs)) a copy of each
prompt. A prompt is therefore in both, and the buffer is the one place that says whether the turn
has taken it, which the session reads by asking the buffer (`forget_last`, `held`) and never by
counting its own. The queue stays because the buffer cannot express four things:

- **Commands and command lines.** They wait in order among the prompts but are never offered to the
  turn, so they cannot be in the buffer, which is the one thing that reaches the planner from the
  terminal. The queue is what keeps their place among the prompts.
- **The line as typed.** The buffer holds the line resolved to words (INPUT-10, "What it carries is
  text"), which is what the planner reads. The screen, the history and Up show what the person
  typed, with its markers.
- **What each prompt named.** The files and pictures settled when it was queued, the history ticket
  and the hurried flag (INPUT-36) are kept for the turn a prompt becomes when it is not taken, and
  for Up. The buffer carries lines and no side data.
- **Which prompt the turn took.** The buffer hands a line to the turn without saying which queued
  prompt it was. `Session::interjected` removes the oldest prompt from the queue because the buffer
  is first in, first out and holds a copy of the prompts in the same order.

What is held back from the turn in flight is kept by the buffer and not by the queue: the session
reads the count with `held()` and the buffer keeps those lines out of `take` and `drain`, so the
two cannot disagree about it. Moving the queue into the buffer would need commands in a buffer the
planner reads, or a second kind of line the buffer carries and never hands out, and either leaves
the buffer holding what a person typed alongside what the planner is given.

**Why.** Enter mid-turn used to reach nothing at all. The line stayed in the box until the person
noticed the turn had ended and pressed it again, which is indistinguishable from a key press that
was ignored. This does not weaken what a running turn refuses: a second turn still cannot begin
while the first is in flight, and the queue is what makes that refusal visible instead of silent.

`verified-by: bravebot_tui::app::tests::input_turn::enter_queues_a_prompt_while_a_turn_is_running`
`verified-by: bravebot_tui::app::tests::commands_words::a_command_typed_while_a_turn_runs_is_not_sent_as_a_prompt`
`verified-by: bravebot_tui::app::tests::input_turn::starting_a_line_mid_turn_does_not_queue_it`
`verified-by: bravebot_tui::app::tests::input_turn::a_prompt_queued_mid_turn_is_within_the_running_turns_reach`
`verified-by: bravebot_tui::app::tests::input_turn::a_queued_prompt_joins_the_transcript_when_the_planner_is_given_it`
`verified-by: bravebot_tui::app::tests::input_turn::a_prompt_that_outlived_the_turn_is_sent_once`
`verified-by: bravebot_tui::app::tests::commands_behind_a_waiting_line::a_prompt_queued_behind_a_command_is_sent_once_the_command_has_run`
`verified-by: bravebot_tui::app::tests::input_turn::what_is_still_waiting_stays_in_step_with_what_is_drawn`
`verified-by: bravebot_tui::render::tests::a_queue_too_long_for_the_rows_beneath_the_box_says_how_many_more_wait`
`verified-by: bravebot_tui::render::tests::a_long_queue_leaves_the_transcript_its_rows`
`verified-by: bravebot_tui::render::tests::the_count_of_prompts_left_out_is_the_prompts_not_drawn_at_every_size`
`verified-by: bravebot_tui::render::tests::the_offer_to_send_now_moves_to_the_row_counting_the_prompts_left_out`
`verified-by: bravebot_tui::render::tests::the_count_row_and_the_offer_to_send_now_are_drawn_whole_or_not_at_all`
`verified-by: bravebot_tui::render::tests::a_list_offered_beneath_a_cut_queue_is_picked_on_the_row_that_draws_it`
`verified-by: bravebot_agent::turn::a_prompt_typed_mid_turn_reaches_the_planner_on_the_next_round`
`verified-by: bravebot_agent::turn::a_prompt_typed_mid_turn_is_recorded_as_the_users_own_input`
`verified-by: bravebot_agent::turn::a_prompt_typed_while_a_delegate_runs_still_reaches_the_turn_that_spawned_it`
`verified-by: bravebot_agent::turn::a_line_typed_while_the_delegates_work_reaches_the_planner_before_any_of_them_ends`
`verified-by: bravebot_tui::state::tests::a_prompt_sent_while_a_turn_runs_waits_for_it`
`verified-by: bravebot_tui::state::tests::a_picture_pasted_into_a_line_sent_mid_turn_reaches_the_planner_as_a_sentence`
`verified-by: bravebot_tui::state::tests::a_folded_paste_in_a_line_sent_mid_turn_reaches_the_planner_as_its_words`
`verified-by: bravebot_tui::state::tests::a_waiting_prompt_goes_when_the_turn_ends`
`verified-by: bravebot_tui::state::tests::waiting_prompts_go_in_the_order_they_were_typed`
`verified-by: bravebot_tui::state::tests::stopping_a_turn_keeps_what_was_waiting_behind_it`
`verified-by: bravebot_tui::state::tests::a_stopped_prompt_stays_sent_where_others_are_waiting`
`verified-by: bravebot_tui::state::tests::a_stopped_prompt_comes_back_where_nothing_is_waiting`
`verified-by: bravebot_tui::state::tests::a_stopped_turn_that_took_an_interjection_leaves_both_prompts_where_they_are`
`verified-by: bravebot_tui::sessions::accepted_corrections_survive_cancellation_storage_export_and_the_next_turn`
`verified-by: bravebot_tui::app::tests::input_turn::stopping_a_turn_that_took_a_prompt_mid_turn_hands_nothing_back`
`verified-by: bravebot_tui::state::tests::a_waiting_prompt_is_in_the_history_already`
`verified-by: bravebot_tui::state::tests::there_is_nothing_to_queue_when_the_line_is_blank_or_nothing_is_running`
`verified-by: bravebot_tui::render::tests::a_waiting_prompt_is_shown_as_waiting`
`verified-by: bravebot_tui::render::tests::a_prompt_stops_waiting_once_its_turn_begins`
`verified-by: bravebot_tui::render::tests::a_prompt_stops_waiting_once_the_running_turn_takes_it`
`verified-by: bravebot_tui::render::tests::a_prompt_waiting_on_a_running_turn_is_said_to_go_into_it`
`verified-by: bravebot_tui::render::tests::a_prompt_waiting_on_a_job_output_wait_is_said_to_go_into_the_turn`
`verified-by: bravebot_tui::render::tests::a_prompt_waiting_on_an_aside_is_said_to_go_as_its_own_turn`
`verified-by: bravebot_tui::render::tests::a_prompt_waiting_on_a_turn_being_stopped_is_said_to_go_as_its_own_turn`
`verified-by: bravebot_tui::render::tests::a_prompt_waiting_on_the_turn_after_a_stop_is_said_to_go_into_it`
`verified-by: bravebot_tui::render::tests::each_waiting_line_says_where_it_is_going`
`verified-by: bravebot_tui::render::tests::where_it_is_going_is_dropped_whole_where_it_does_not_fit`
`verified-by: bravebot_tui::render::tests::the_prompts_behind_the_one_that_starts_a_turn_are_said_to_go_into_it`
`verified-by: bravebot_tui::render::tests::the_offer_to_send_now_fits_beside_where_the_last_line_goes`
`verified-by: bravebot_tui::render::tests::the_offer_to_send_now_is_kept_over_where_the_last_line_goes`
`verified-by: bravebot_tui::app::tests::input_turn::a_stop_is_recorded_at_the_press_that_asks_for_it`
`verified-by: bravebot_agent::turn::a_prompt_typed_before_a_stop_is_left_for_the_next_turn`
`verified-by: bravebot_agent::interjections::lines_are_taken_in_the_order_they_were_pushed`
`verified-by: bravebot_agent::interjections::a_clone_shares_the_buffer`
`verified-by: bravebot_agent::interjections::drain_returns_every_line_oldest_first_and_empties_the_buffer`
`verified-by: bravebot_agent::interjections::forget_last_drops_the_newest_and_says_whether_it_did`
`verified-by: bravebot_agent::interjections::a_poisoned_lock_reads_as_empty_and_drops_additions`
`verified-by: bravebot_agent::interjections::a_line_for_a_turn_that_is_not_reading_is_handed_back`
`verified-by: bravebot_agent::interjections::a_held_line_is_not_taken_or_drained_and_keeps_its_place`
`verified-by: bravebot_agent::interjections::a_line_pushed_behind_a_held_line_is_held`
`verified-by: bravebot_agent::interjections::forget_last_drops_a_held_line_before_a_readable_one`
`verified-by: bravebot_agent::interjections::beginning_a_turn_removes_the_oldest_lines_and_keeps_the_rest_in_order`
`verified-by: bravebot_tui::state::tests::prompts_held_back_from_the_turn_are_counted_by_the_shared_buffer`
`verified-by: bravebot_agent::cutting::a_line_typed_while_the_model_is_thinking_is_in_the_next_request_at_once`
`verified-by: bravebot_agent::cutting::a_line_typed_while_a_call_is_being_written_is_in_the_next_request_at_once`
`verified-by: bravebot_agent::cutting::a_line_typed_while_a_failed_request_waits_to_be_sent_again_goes_out_at_once`
`verified-by: bravebot_agent::cutting::a_line_typed_while_the_model_is_writing_prose_waits_for_the_reply`
`verified-by: bravebot_agent::cutting::stopping_the_turn_still_ends_a_request_that_a_line_could_have_cut`
`verified-by: bravebot_agent::cutting::a_cut_that_finds_no_line_is_not_repeated`
`verified-by: bravebot_agent::cutting::a_delegates_request_is_not_cut_for_a_line_waiting`
`verified-by: bravebot_aichat::client::an_anthropic_stream_reports_prose_for_text_and_not_for_thinking_or_a_call`
`verified-by: bravebot_aichat::client::a_responses_stream_reports_prose_for_text_and_not_for_thinking_or_a_call`
`verified-by: bravebot_aichat::client::a_google_express_stream_reports_prose_for_text_and_not_for_thinking_or_a_call`
`verified-by: bravebot_bedrock::lib::progress_reports_prose_for_text_and_not_for_thinking_or_a_call`
`verified-by: bravebot_agent::turn::cutting::a_line_cuts_a_request_that_has_said_nothing_and_leaves_the_turn_going`
`verified-by: bravebot_agent::turn::cutting::a_reply_that_has_begun_to_say_something_is_not_cut`
`verified-by: bravebot_agent::turn::cutting::a_line_waiting_before_the_request_does_not_cut_it_and_one_typed_after_does`
`verified-by: bravebot_agent::turn::cutting::nothing_is_watched_where_nobody_types`
`verified-by: bravebot_agent::interjections::the_count_rises_for_each_line_added_for_the_turn_and_for_nothing_else`
`verified-by: bravebot_agent::turn::cutting::a_held_line_cuts_nothing`
`verified-by: bravebot_agent::interjections::the_arrival_handle_follows_every_way_a_line_enters_or_leaves`
`verified-by: bravebot_agent::interjections::a_held_line_does_not_read_as_waiting`
`verified-by: bravebot_agent::interjections::the_handle_is_shared_by_every_clone`
`verified-by: bravebot_agent::exec::a_wait_for_exit_comes_back_when_a_line_arrives_for_the_turn`
`verified-by: bravebot_agent::exec::a_wait_for_more_comes_back_when_a_line_arrives_for_the_turn`
`verified-by: bravebot_agent::exec::a_wait_for_exit_is_not_ended_by_a_line_the_turn_may_not_take`
`verified-by: bravebot_agent::exec::a_wait_for_exit_lasts_its_bound_again_after_the_line_was_taken`
`verified-by: bravebot_agent::turn::a_line_typed_during_a_job_output_wait_ends_it_and_reaches_the_planner_in_the_next_request`
`verified-by: bravebot_agent::turn::a_line_typed_during_a_delegates_job_output_wait_does_not_end_it`
`verified-by: bravebot_core::cancel::a_child_reads_as_cancelled_once_its_parent_is`
`verified-by: bravebot_core::cancel::cancelling_a_child_leaves_its_parent_alone`
`verified-by: bravebot_tui::remote_confirm::the_turns_confirmer_sees_a_line_as_the_terminal_adds_it`

<a id="INPUT-42"></a>
### INPUT-42: a prompt waiting on a long command moves the command to the background

While a prompt waits to go into the turn in flight ([INPUT-10](#INPUT-10)) and the turn is waiting
on a line the move key could move ([RUN-25](tools/run.md#RUN-25)), the line is moved once it has run
for 10 seconds. A line that has run that long when the prompt is sent is moved at once. The line
goes on as a job, and the turn takes the prompt at the round boundary the move lets it reach.

**Only for a prompt the turn will take.** A command or a command line waiting moves nothing, since
those wait for the turn to end whatever the line does. Nor does a prompt behind a turn being
stopped, which takes nothing more. A line the key could not move is waited for as before.

**Not in the first 10 seconds.** Counted from when the line started. A line about to finish would
otherwise hand the turn a job to ask about in place of output that was on its way.

**It is the move the key makes.** Everything [RUN-25](tools/run.md#RUN-25) says of a moved line
holds: it has no deadline, the planner is told the user moved it and reads its output with
`job_output`, and the trail records the `handoff`. Sending the prompt was the request.

**Why.** A waiting prompt goes in only once every call in the round has run, and a test run or a
build can take minutes, up to [RUN-11](tools/run.md#RUN-11)'s limit. The person had to wait, stop
the turn and lose the line, or know to press ctrl-b. A prompt typed during that wait is meant for
the turn now.

`verified-by: bravebot_tui::state::tests::a_waiting_prompt_moves_a_command_that_has_run_long_enough`
`verified-by: bravebot_tui::state::tests::a_waiting_prompt_leaves_a_command_that_only_just_started`
`verified-by: bravebot_tui::state::tests::only_a_waiting_prompt_moves_the_command`
`verified-by: bravebot_tui::state::tests::a_turn_being_stopped_moves_nothing`

<a id="INPUT-11"></a>
### INPUT-11: what is attached is drawn nearest the box, above what is waiting

The rows beneath the box run in one order: what the line in the box carries, then the prompts
waiting for the turn in flight, then what the half-typed line could still become.

**Why.** An attachment is part of the line still being composed, and the prompts below it have
already gone. Drawn the other way round, a file staged during a turn sat underneath prompts it
was no part of, which reads as though it went with one of them, and the row for the file the
person had just dropped moved further from the box with every prompt they queued.

`verified-by: bravebot_tui::render::tests::what_is_attached_is_drawn_above_what_is_waiting`
`verified-by: bravebot_tui::render::tests::what_is_waiting_is_drawn_above_what_the_half_typed_line_could_become`
`verified-by: bravebot_tui::render::tests::an_attached_file_is_named_under_the_box`
`verified-by: bravebot_tui::render::tests::a_waiting_prompt_is_shown_as_waiting`

<a id="INPUT-12"></a>
### INPUT-12: an empty box says what it is for

An invitation stands in the empty box, behind the same prompt character a typed line gets and in
the column the first character will land in, with the caret on it. The first thing typed takes its
place and nothing on the row moves. It is drawn rather than typed, so it is never part of a prompt
and never has to be deleted. Shell mode has none: the line there is a command, and its own prompt
character, colour and hint line all say so.

**Why.** An empty box says nothing about what it takes, and the one thing somebody opening this
for the first time needs to know is that they may simply ask.

`verified-by: bravebot_tui::render::tests::an_empty_box_says_what_it_is_for`
`verified-by: bravebot_tui::render::tests::the_invitation_stands_where_the_first_character_will`
`verified-by: bravebot_tui::render::tests::the_caret_sits_on_the_first_character_of_the_invitation`
`verified-by: bravebot_tui::render::tests::the_invitation_goes_the_moment_anything_is_typed`
`verified-by: bravebot_tui::render::tests::the_invitation_comes_back_when_the_line_does_not`
`verified-by: bravebot_tui::render::tests::the_invitation_is_not_offered_where_the_line_is_a_command`

<a id="INPUT-13"></a>
### INPUT-13: `?` on an empty line lists every key, and the hint line says only that

The marker is a mode rather than a character, as `!` is (INPUT-2, [shell-mode.md](shell-mode.md)):
nothing is typed into the box, the invitation stays where it was, and there is nothing to delete
afterwards. A second `?` takes the list down, as does Escape or typing anything else. Only on an
empty line, since a `?` in a sentence is the punctuation somebody is asking a question with, and in
shell mode it is a glob for the shell to expand.

**A line arriving in the box takes the list down**, whichever path put it there: recall, a stashed
line coming back, the queue coming back, an editor, or a stopped turn handing its prompt back. The
list stands over the box, so one left up over a line that arrived under it belongs to a press two
prompts ago.

The list is not a completion. There is nothing in it to choose, so Tab and the arrows go on meaning
what they mean everywhere else while it is up.

It is the one place the keys are written down, so a binding that changes cannot leave the list
advertising something that no longer works. It folds into as many columns as the width holds, and no
row runs past the edge: a row that wrapped would put the list a row over the height reserved for it
and push the hint line off the screen.

The hint line carries what the session is doing (the mode in force where it is not asking, the
trail, how full the context is and on what footing it knows that, INPUT-22, a loop that is running
and when its next tick is due, [loop.md](loop.md), how many background jobs the turn has running,
[RUN-26](tools/run.md#RUN-26), the key that opens the delegates where the
session has spawned any, the key that moves the command the turn is waiting on to the background
while it can be moved, [RUN-25](tools/run.md#RUN-25)), then `? for shortcuts`, and then the key
that opens the info panel while the panel is closed and the terminal is wide enough for it
([PANEL-7](info-panel.md#PANEL-7)). It lists no other binding of its own, and it does not report the
confinement. While the info panel is drawn, how full the context is and the cache figure are in the
panel and not on the line ([PANEL-8](info-panel.md#PANEL-8)). The trail key is named only **once a turn has left a trail to look at**: a trail is
recorded when the turn it belongs to ends, so before then the line would be offering a press that
changes nothing on screen. The move key is named for the same reason **only while there is a
command it would move**, and is gone once it has been pressed or the command has ended.

The mode leads the line and is drawn in a colour alongside the vi editing mode (where vi editing is
in force) and the voice mode indicator (while live voice-to-voice mode is active), and asking takes
no room at all: what is drawn is a mode somebody chose, named in
[permission-modes.md](permission-modes.md). Voice mode is absent when off so a quiet session spends
no columns on it; while active it stands beside the modes, is never dropped before the expendable
parts, and `F7` toggles voice mode while `F8` toggles microphone mute, `F9` starts and sends a push-to-talk turn and `F10` discards the open push-to-talk turn, all at rest and mid-turn. A
marker standing there on every session is one people stop reading, and being read is the whole of
what this one is for.

**What does not fit is dropped whole, at a separator.** The parts are given up in order (the key that
opens the info panel, then a reading with no figure in it, then the way to the bindings, then the trail key, then the figures, then the
move key, then the count of jobs, and a running loop after all of them), and the mode is the last to
go. The move key is
kept that late because it is up only while somebody is waiting on a command, which is when they read
this line for a way out of the wait. The loop is kept that late because
it is the only part of the line spending something while nobody is watching, and it is given up at
all because a part nothing may give up would have a narrow terminal clear the whole row and take the
mode with it. The count of jobs goes just before the loop for the loop's reason: a job runs while nobody
watches it, and once the block that started it has scrolled away nothing else on the screen says it
runs. It is counted from the driver's events and never from anything a job printed. In shell mode
the line is the shell's own, and the loop and the count of jobs are said there too, since a loop
spends a turn and a job runs whichever mode the box is in. A note about what a press just did, drawn at the right of
the same row,
takes its room ahead of all of them: the parts are fitted against the width it leaves, since a part
fitted against the whole width is one the note writes over the middle of. Left to the
terminal, the line is cut wherever the final column falls, which puts half a word under the box:
that reads as a rendering fault, where a part that is simply absent reads as a line with no room,
which is the truth.

**Why.** The bindings and the state were on one line together, and the line was wider than the
terminal, so the end of it was cut. Everything a person could look up was taking room from the two
figures they had no other way to see. A binding cut off is one somebody learns once; a context
reading cut off is gone. Moving the bindings behind a key they can press when they want them is what
lets the line fit a terminal eighty wide whole.

The confinement is settled by the platform before the session opens and cannot change while it
runs, so a line reporting it on every frame spends room on a constant. The mark states it once at
startup and `/status` answers for it whenever somebody asks. The delegate key earns the room
instead, because it is the one thing here whose answer changes and which nothing else on a
finished screen says.

The mode outranks all of it because it is the one thing here that changes what the next keystroke
does. A person who cannot see that writes are going through unasked is the case this line exists to
prevent, and a mode read off `/status` after the write is a mode read too late.

`verified-by: bravebot_tui::app::tests::input_history_and_box::a_question_mark_on_an_empty_line_toggles_the_list_without_being_typed`
`verified-by: bravebot_tui::app::tests::input_history_and_box::a_question_mark_inside_a_sentence_is_punctuation`
`verified-by: bravebot_tui::app::tests::input_history_and_box::a_question_mark_in_shell_mode_is_a_glob`
`verified-by: bravebot_tui::app::tests::input_history_and_box::typing_takes_the_list_down`
`verified-by: bravebot_tui::app::tests::input_history_and_box::escape_takes_the_list_down`
`verified-by: bravebot_tui::state::tests::a_line_that_arrives_under_the_list_takes_the_list_down`
`verified-by: bravebot_tui::app::tests::input_history_and_box::escape_takes_the_list_down_in_vis_editing_style`
`verified-by: bravebot_tui::app::tests::input_history_and_box::a_paste_or_a_newline_takes_the_list_down`
`verified-by: bravebot_tui::render::tests::the_shell_hint_line_drops_whole_parts_rather_than_cutting_one`
`verified-by: bravebot_tui::render::tests::a_question_mark_lists_every_shortcut`
`verified-by: bravebot_tui::render::tests::the_list_names_the_chord_that_opens_the_scroller`
`verified-by: bravebot_tui::render::tests::the_shortcuts_are_not_something_to_complete`
`verified-by: bravebot_tui::render::tests::the_shortcuts_use_fewer_rows_where_the_width_allows`
`verified-by: bravebot_tui::render::tests::no_shortcut_row_runs_past_the_edge`
`verified-by: bravebot_tui::render::tests::the_hint_line_says_how_to_find_the_bindings`
`verified-by: bravebot_tui::render::tests::the_hint_line_does_not_report_the_confinement`
`verified-by: bravebot_tui::render::tests::the_hint_line_names_the_delegate_key_once_one_has_run`
`verified-by: bravebot_tui::render::tests::the_hint_names_the_trail_key_only_once_there_is_a_trail`
`verified-by: bravebot_tui::render::tests::the_hint_line_offers_the_move_only_while_a_command_can_be_moved`
`verified-by: bravebot_tui::render::tests::the_hint_line_fits_a_narrow_terminal_whole`
`verified-by: bravebot_tui::render::tests::the_hint_and_the_list_name_the_same_key`
`verified-by: bravebot_tui::render::tests::the_hint_line_names_a_mode_that_is_not_asking`
`verified-by: bravebot_tui::render::tests::the_hint_line_says_nothing_about_the_ordinary_mode`
`verified-by: bravebot_tui::render::tests::the_hint_line_says_a_loop_is_live`
`verified-by: bravebot_tui::render::tests::the_hint_line_says_a_loop_is_live_in_shell_mode_too`
`verified-by: bravebot_tui::render::tests::the_hint_line_says_nothing_about_a_loop_in_a_session_with_none`
`verified-by: bravebot_tui::app::voice::hint_bar_draws_voice_indicator_only_when_active`
`verified-by: bravebot_tui::app::voice::f7_and_f8_toggle_voice_and_mute_idle_and_while_working`
`verified-by: bravebot_tui::render::tests::a_narrow_terminal_gives_up_the_bindings_rather_than_the_mode`
`verified-by: bravebot_tui::render::tests::a_narrow_terminal_gives_up_a_reading_before_the_loop_and_the_loop_before_the_mode`
`verified-by: bravebot_tui::render::tests::the_hint_line_counts_the_jobs_running`
`verified-by: bravebot_tui::render::tests::the_hint_line_counts_the_jobs_running_in_shell_mode_too`
`verified-by: bravebot_tui::render::tests::a_narrow_terminal_gives_up_a_reading_before_the_jobs_and_the_jobs_before_the_loop`
`verified-by: bravebot_tui::render::tests::what_does_not_fit_is_dropped_whole_rather_than_cut_mid_word`
`verified-by: bravebot_tui::render::tests::a_reading_with_no_figure_in_it_is_given_up_before_a_binding`
`verified-by: bravebot_tui::render::tests::a_note_at_the_right_takes_its_room_from_the_parts_rather_than_over_them`
`verified-by: bravebot_tui::shell_mode::the_shortcuts_offer_shell_mode`
`verified-by: bravebot_tui::render::tests::the_shortcut_list_names_the_suspend_chord`
`verified-by: bravebot_tui::render::tests::the_shortcut_list_names_the_todos_chord`

<a id="INPUT-14"></a>
### INPUT-14: Ctrl-G edits the line in the user's own editor, and only what was saved comes back

The editor opens on what has been typed so far, so the key continues a prompt rather than starting
it again, and what was saved replaces the line. Quitting without saving leaves the line exactly as
it was, and so does an editor that failed or was killed: neither says anything about what the user
wanted. The trailing newline an editor leaves is dropped, one only, and line endings come back the
way a paste's do. The file the editor opened is the user's own words, is readable by nobody else,
and does not outlive the edit down any path. The key does nothing while a turn runs.

On Unix the file is made in a directory of its own, `bravebot/editor/<name>` under the account's
cache directory (`~/Library/Caches` on macOS, `$XDG_CACHE_HOME` or `~/.cache` on Linux), and not in
the system temporary directory, which every stage of `run` may write
([SANDBOX-12](sandboxing.md#SANDBOX-12)). A stage that could write the file could replace it before
the editor opens it and after the editor saves it, and what is read back goes into the box or into the
body of a write. The same holds for the transcript's file ([SCROLL-6](scroller.md#SCROLL-6)) and for
the body of a proposed write ([PROMPT-14](prompting.md#PROMPT-14)), which are made the same way. No
row of a stage's profile names the cache directory as a whole, only a directory in it per toolchain
([SANDBOX-15](sandboxing.md#SANDBOX-15)), so no stage may write this one.

Each directory above the one made for the file is made at mode 0700, set to it where it already
exists, and refused where it is a link or belongs to another account. The directory made for the
file is created by this process and never adopted from a name already taken. Its name is 32
hexadecimal digits read from the operating system's random source, so it is not a name a stage can
work out and create first. The file in it is created and not opened, at mode 0600, and is named for
the kind of text it holds, with the extension of the path for a write's body so that the editor
chooses the syntax of the file. The file and its directory are removed once the editor returns, down
any path. Where the account has no cache directory, or a directory cannot be made or is refused,
the editor is not started and the failure is said, as one that cannot start the
editor is. The system temporary directory is never used in its place. An incognito session hands
off in the same place: the cache directory is not the state directory, which that session adds
nothing to ([INCOG-8](incognito.md#INCOG-8)).

**Why.** A prompt worth thinking about outgrows a box ten rows tall with nothing to search or
reflow with. The failure that matters is the one that blanks a paragraph somebody just wrote, so
every path that does not end in a save ends in the line untouched. Handing the terminal to an
editor mid-turn would take the screen from the turn drawing on it. The saved text goes into the box
as though the person had typed it, so a file a stage could replace would let it type for them.

**Known costs.**

- **A stage that can read the cache directory can read what is being edited.** The directory stops a
  stage replacing the file, and does not stop it reading it: the account's cache directory is not
  withheld from reading, and a stage reads what the account does. A prompt or a transcript is what the
  person typed or saw, which the person has chosen to put in front of an editor that may itself be a
  program of the person's choosing. A session opened on the home directory or on the cache directory
  is granted that directory to write as well ([SANDBOX-18](sandboxing.md#SANDBOX-18)), and a stage
  of such a session can replace the file.
- **A process killed with the editor open leaves the directory.** Removal happens as the edit ends,
  and a process that is killed does not end it. The name is random and carries no process id, so a
  later run cannot tell a live directory from a dead one, and nothing sweeps the cache directory, which
  the retention sweep ([STATE-4](state-directory.md#STATE-4)) does not reach. The directories above
  it stay after every edit. A person removes `bravebot/editor` under the cache directory while no
  session is running.
- **On Windows the file stays in the account's temporary directory.** The helper that makes the
  directories is compiled on Unix only, since it checks the owner by a user id and sets a mode, and
  no Windows check of the same kind is written. A Windows stage is granted a `temp` directory inside
  the session's scratch directory and not the account's temporary directory
  ([SANDBOX-12](sandboxing.md#SANDBOX-12)), so the file is out of its
  reach there where the session has a scratch directory, and in it where there is none. The name is
  the process id, a time and a count, and the file is created and not opened. This is not tested on
  Windows.

`verified-by: bravebot_tui::app::tests::input_keys::ctrl_g_asks_for_the_editor`
`verified-by: bravebot_tui::app::tests::input_history_and_box::the_editor_key_does_nothing_while_a_turn_runs`
`verified-by: bravebot_tui::state::tests::a_line_from_the_editor_replaces_what_was_typed`
`verified-by: bravebot_tui::editor::the_editor_opens_on_what_was_already_typed`
`verified-by: bravebot_tui::editor::what_the_editor_saved_becomes_the_line`
`verified-by: bravebot_tui::editor::quitting_without_saving_leaves_the_line_as_it_was`
`verified-by: bravebot_tui::editor::an_editor_that_failed_does_not_produce_a_line`
`verified-by: bravebot_tui::editor::the_newline_an_editor_leaves_at_the_end_is_dropped`
`verified-by: bravebot_tui::editor::the_file_the_editor_opens_is_readable_by_nobody_else`
`verified-by: bravebot_tui::editor::only_the_last_newline_goes`
`verified-by: bravebot_tui::editor::line_endings_come_back_the_way_a_paste_does`
`verified-by: bravebot_tui::editor::the_file_does_not_outlive_the_edit`
`verified-by: bravebot_tui::editor::the_file_is_made_in_a_directory_of_its_own_that_only_this_account_enters`
`verified-by: bravebot_tui::editor::a_link_where_a_directory_above_the_file_should_be_is_refused_and_leads_nowhere_new`
`verified-by: bravebot_tui::editor::with_no_directory_to_make_it_in_nothing_is_made_and_the_temporary_directory_is_not_used`
`verified-by: bravebot_tui::editor::the_name_of_the_directory_made_for_a_file_is_not_one_a_stage_could_work_out`
`verified-by: bravebot_tui::editor::scratch_names_taken_at_once_still_differ`
`verified-by: bravebot_tui::editor_stage::a_stage_replacing_what_it_can_write_changes_neither_what_the_editor_shows_of_the_prompt_nor_what_comes_back`
`verified-by: bravebot_tui::editor_stage::the_file_does_not_outlive_the_edit_wherever_it_was_made`
`verified-by: bravebot_tui::editor::the_file_goes_when_the_editor_exits`
`verified-by: bravebot_tui::editor::the_file_a_body_is_edited_in_is_private_named_for_its_kind_and_removed`
`verified-by: bravebot_tui::incognito::the_editor_hand_off_is_made_under_the_cache_directory_and_adds_nothing_to_the_state_directory`
`verified-by: bravebot_sandbox::private::a_directory_another_account_owns_is_refused`
`verified-by: bravebot_agent::confine::tests::no_stage_of_a_session_beside_the_home_writes_the_directory_the_editor_is_handed_a_file_in`

<a id="INPUT-15"></a>
### INPUT-15: `$VISUAL`, then `$EDITOR`, then a list that prefers a full editor to a last resort

An empty value is not an answer, since exporting a variable to nothing is how a profile takes one
back. With neither set, what opens is the first of `vim`, `vi`, `emacs`, `nano` that is installed,
in that order. A configured editor that will not start is reported as such and nothing else is
tried. An editor that returns before the file has been edited is told to wait, but only where the
user wrote no arguments of their own.

**Why.** Someone with `vim` or `emacs` on their machine chose to install it and will not thank a
guess for opening something else; `nano` is the last resort, for the person who has none of them.
Falling back past a name the user exported would run an editor they did not ask for and blame their
configuration for it. A GUI editor that exits the moment its window opens returns the line
unchanged with nothing anywhere saying why, which is neither a failure nor an edit.

`verified-by: bravebot_tui::editor::visual_answers_before_editor`
`verified-by: bravebot_tui::editor::an_empty_variable_is_not_a_configured_editor`
`verified-by: bravebot_tui::editor::a_full_editor_is_preferred_to_the_last_resort`
`verified-by: bravebot_tui::editor::the_fallback_list_is_the_same_on_every_platform`
`verified-by: bravebot_tui::editor::a_configured_editor_that_will_not_start_ends_the_search`
`verified-by: bravebot_tui::editor::a_gui_editor_is_told_to_wait`
`verified-by: bravebot_tui::editor::a_gui_editor_is_told_to_wait_only_where_the_user_wrote_no_arguments_of_their_own`
`verified-by: bravebot_tui::editor::the_flag_follows_the_program_through_a_path`
`verified-by: bravebot_tui::editor::a_terminal_editor_is_given_no_extra_flag`

<a id="INPUT-16"></a>
### INPUT-16: an editor is started under the name it was asked for

A name is looked for where a shell would look for it, in the `PATH` directories a confined stage
cannot write ([SANDBOX-30](sandboxing.md#SANDBOX-30)), and what runs is that name and not the file a
symlink behind it points at. The name is only kept while it still reaches the same program: a link
that now points elsewhere, or one that no longer resolves, is started by resolved path instead. This
is the editor alone. Everywhere a program is approved before it runs, the approval names the file
that ran, because a name can be repointed afterwards. The editor's own lookups of other programs
search the same directories alone ([SANDBOX-30](sandboxing.md#SANDBOX-30)).

**Why.** MacVim installs `vim`, `vi` and `gvim` as links to a single shim that reads its own
`argv[0]`, stays in the terminal for the `vi*` spellings and forks a detached GUI window for the
`m*` and `g*` ones. Started through the resolved path it is always `mvim`, so asking for `vim` opened
a window, returned at once, and put the prompt back unedited with nothing saying why. An editor is
started rather than approved, and for it the name is part of what the user asked for.

`verified-by: bravebot_tui::editor::a_configured_link_to_a_gui_shim_runs_as_the_link`
`verified-by: bravebot_tui::editor::a_terminal_editor_behind_a_gui_shim_is_started_under_its_own_name`
`verified-by: bravebot_tui::editor::a_program_reached_through_a_link_keeps_the_name_it_was_asked_for`
`verified-by: bravebot_tui::editor::a_name_that_is_no_longer_the_same_program_falls_back_to_the_resolved_path`

<a id="INPUT-17"></a>
### INPUT-17: Ctrl-S puts the line away, and puts it back

One key, read against the line rather than remembered. A line in the box is put away and the box is
emptied; an empty box is where a line put away earlier comes back, with the caret at its end, where
somebody carries on typing. There is one place to put a line, so a second line put away replaces the
first, and a line that comes back is no longer there to come back again: the next press on the empty
box it left has nothing to do, and says nothing. A prompt walked back to is the one line the key does
not put away, and means the search there instead (INPUT-31).

**The words travel and the mode does not.** What is put away is what the user typed, and `!` is a
mode rather than a character (INPUT-2, [shell-mode.md](shell-mode.md)), so it stays where they left
it. A prompt comes back into an armed shell as the command they are writing now, and a command comes
back onto an ordinary prompt as words. The list of keys goes, as it does for anything else that
rewrites the box.

**Nothing is sent, so a turn in flight refuses none of it** (INPUT-9). What a line names is settled
when it is sent and not when it is put away, so a marker in a stashed line stands for something still
staged, and names it again when the words holding it come back.

**A line put away says so, on one row beneath the box, and says which key returns it.** One row
however long the line was, above the prompts that are waiting and below what the line in the box
carries (INPUT-11). No row runs past the edge, and where the width will not hold both, the words stay
and the reminder goes: which line is waiting is the part only this row can say, and the key is in the
list `?` puts up as well.

**Why.** A better thought arrives while a worse one is half written, most often during a turn, and
the two ways out were sending the first or losing it. Escape and Ctrl-C are not a third: they clear
the line, and keep it only as the draft Up returns ([INPUT-39](#INPUT-39)), which is a different
place from this one. The stash is a line put away on purpose, kept until it is brought back and
replaced only by another press of this key. The draft is a line cleared, replaced by the next clear
and dropped by any send. Merging them would let a slip of Escape overwrite a line put away
deliberately, or let Ctrl-S bring back a line it never put away.

The row is the whole of what makes the key safe to press. A press that emptied the box and said
nothing is indistinguishable from one that threw a paragraph away, and the only way to find out
which it had been was to press again and hope. Naming the line is what turns the key from a guess
into a place a thought is being kept.

The caret is not carried. It belongs to an edit that has finished, and restoring it would put a
person back in the middle of a sentence they have not looked at since.

`verified-by: bravebot_tui::app::tests::input_history_and_box::ctrl_s_puts_the_line_away_and_brings_it_back`
`verified-by: bravebot_tui::app::tests::input_history_and_box::the_stash_key_works_while_a_turn_runs`
`verified-by: bravebot_tui::state::tests::a_stashed_line_comes_back_as_it_was`
`verified-by: bravebot_tui::state::tests::the_caret_lands_at_the_end_of_a_line_brought_back`
`verified-by: bravebot_tui::state::tests::stashing_again_replaces_what_was_put_away`
`verified-by: bravebot_tui::state::tests::a_line_brought_back_cannot_be_brought_back_again`
`verified-by: bravebot_tui::state::tests::stashing_an_empty_line_with_nothing_put_away_does_nothing`
`verified-by: bravebot_tui::state::tests::the_mode_is_not_stashed_with_the_line`
`verified-by: bravebot_tui::state::tests::a_command_comes_back_as_words_and_not_as_a_command`
`verified-by: bravebot_tui::state::tests::a_line_can_be_stashed_while_a_turn_runs`
`verified-by: bravebot_tui::state::tests::what_a_stashed_line_named_is_still_named_when_it_comes_back`
`verified-by: bravebot_tui::sessions::cancelled_attachments_preserve_a_stashed_draft`
`verified-by: bravebot_tui::render::tests::a_stashed_line_is_named_under_the_box`
`verified-by: bravebot_tui::render::tests::the_row_goes_when_the_stashed_line_comes_back`
`verified-by: bravebot_tui::render::tests::a_stashed_paragraph_is_one_row`
`verified-by: bravebot_tui::render::tests::what_is_stashed_is_drawn_between_the_attachments_and_the_queue`
`verified-by: bravebot_tui::render::tests::no_stashed_row_runs_past_the_edge`
`verified-by: bravebot_tui::render::tests::a_narrow_terminal_keeps_the_words_and_drops_the_reminder`

<a id="INPUT-18"></a>
### INPUT-18: Up takes back what is waiting before it walks the history

While prompts are waiting, Up puts all of them back into the box in one press, in the order they
were typed, one to a line. Nothing is waiting afterwards, so the rows under the box that said so
go with them. A half-typed line stays below them, where the caret is. What each of them named
comes back staged with it, so a marker in a line that comes back stands for the same file or
picture it stood for when it went. They stay in the prompt history, since from the person's side
they were sent and taking them back does not unsay them.

**Only what the planner has not been given.** A prompt the running turn has already taken
(INPUT-10) cannot be taken back, because it is in the conversation: offering it to the box would
leave the person editing a line that had gone, and sending it again would say it twice. Taking one
back that the turn has *not* reached puts it out of the turn's reach as well, or the key would read
as having done nothing: the line in the box, and the copy arriving at the planner a moment later.
Where the turn has taken every waiting prompt, the press leaves the box exactly as it was.

A click on a waiting prompt takes it back with the ones typed after it, so a click on the oldest
does what the key does ([MOUSE-28](mouse.md#MOUSE-28)). The words on the rows of the queue remove
lines without putting them in the box, one line or all of them, by the same rule about what the turn
has been given.

With nothing waiting the key is unchanged: it walks the history, and scrolls once there is nothing
left to walk. Inside a paragraph it moves between rows first, and reaches the queue from the top
row, the way it reaches the history there.

**Why.** Up is how a person reaches for the last thing they said, and while something is waiting
the last thing they said is in the queue. The history holds a copy of every queued line from the
moment it is queued (INPUT-10), so the key handed back a copy: the person rewrote it, sent it, and
the original went as well. The only way to take a queued prompt back was to stop the turn in
flight, which is aimed at something else entirely and costs the answer being written.

`verified-by: bravebot_tui::app::tests::input_turn::up_takes_back_everything_waiting_rather_than_a_copy_of_it`
`verified-by: bravebot_tui::app::tests::input_turn::up_walks_the_history_again_once_nothing_is_waiting`
`verified-by: bravebot_tui::app::tests::input_turn::up_reaches_the_queue_only_from_the_top_row_of_a_paragraph`
`verified-by: bravebot_tui::app::tests::input_turn::taking_the_queue_back_takes_it_out_of_the_turns_reach`
`verified-by: bravebot_tui::app::tests::input_turn::a_prompt_the_turn_has_taken_cannot_be_taken_back`
`verified-by: bravebot_tui::state::tests::taking_the_queue_back_puts_every_waiting_prompt_in_the_box`
`verified-by: bravebot_tui::state::tests::a_half_typed_line_stays_below_what_comes_back`
`verified-by: bravebot_tui::state::tests::what_a_waiting_prompt_named_is_named_again_when_it_comes_back`
`verified-by: bravebot_tui::state::tests::there_is_nothing_to_take_back_when_nothing_is_waiting`
`verified-by: bravebot_tui::render::tests::the_waiting_rows_go_when_the_queue_is_taken_back`

<a id="INPUT-38"></a>
### INPUT-38: Ctrl-Y puts back what the last Ctrl-U, Ctrl-K, Ctrl-W or Alt-D took

Ctrl-U, Ctrl-K, Ctrl-W and Alt-D (the word after the caret and the blanks before it) keep what they
delete, and Ctrl-Y inserts it at the caret, leaving the caret after it. Kills that go the same way and
follow each other join, as in readline: backward kills (Ctrl-U, Ctrl-W) put the later text first,
forward kills (Ctrl-K, Alt-D) put it last. A kill the other way, or one after any edit or caret move,
starts a new buffer. Ctrl-Y with nothing kept does nothing. Alt-Y does not cycle through earlier kills.

The buffer is vi's register ([INPUT-28](#INPUT-28)), so Ctrl-Y puts back what `d` or `y` took, and `p`
puts back what a kill took, as characters. A kill never changes what `p` does with text `d` or `y`
took. Ctrl-Y inserts a register that holds whole lines as its characters, without the newline. A
marker that was killed comes back as the marker, and names its attachment again for as long as that is
still staged; once it is not, it is text like any other ([INPUT-3](#INPUT-3)). A chord moved onto
`ctrl-y` ([INPUT-32](#INPUT-32)) is read first, and `yank` is not one of the actions a settings file can move.
While `R` is typing over the line ([INPUT-37](#INPUT-37)), Ctrl-U and Ctrl-W are Backspace and keep
nothing, and Alt-D does nothing.

**Why.** The three delete keys threw their text away, so moving a clause with the readline keys was not
possible; Claude Code and Codex keep it and paste it with Ctrl-Y. One buffer for removed text keeps vi
and readline from disagreeing about what was last taken.

`verified-by: bravebot_tui::app::tests::input_history_and_box::ctrl_y_puts_back_what_ctrl_k_took_somewhere_else`
`verified-by: bravebot_tui::app::tests::input_history_and_box::every_delete_key_keeps_what_it_took`
`verified-by: bravebot_tui::app::tests::input_history_and_box::consecutive_kills_join_in_the_direction_they_went`
`verified-by: bravebot_tui::app::tests::input_history_and_box::ctrl_y_with_nothing_killed_does_nothing`
`verified-by: bravebot_tui::app::tests::input_history_and_box::alt_d_at_the_end_of_the_line_keeps_nothing`
`verified-by: bravebot_tui::app::tests::input_history_and_box::a_chord_on_ctrl_y_takes_precedence_over_the_yank`
`verified-by: bravebot_tui::state::tests::a_killed_marker_yanked_back_names_its_picture_again`
`verified-by: bravebot_tui::state::tests::vi_put_reads_what_a_kill_took`
`verified-by: bravebot_tui::state::tests::yank_reads_what_vi_deleted`
`verified-by: bravebot_tui::state::tests::a_kill_does_not_join_a_vi_yank`

## Known costs

- **A stopped request leaves a thread and a socket behind.** The reply goes on being read by
  nobody until the far end finishes or the connection times out, which can be minutes on a
  connection that has died. It costs a thread and a socket for that long, and it is the price of
  answering the person at once: the alternative is waiting for a read that cannot be interrupted.
  Nothing that thread does is visible, since it holds no policy, no workspace and no tool.
- **Asking the terminal about itself at startup delays the first frame.** What is typed meanwhile
  is kept ([INPUT-52](#INPUT-52)), but it is not drawn until the questions are answered or given up
  on: up to 80 ms for the background and 500 ms for the keys on a terminal that answers nothing,
  once per session. On Windows the key question reads nothing and the background is not asked, so
  the wait there is the graphics question's, which is also bounded at 500 ms. A terminal that
  answered the key question after its 500 ms is sent no disambiguated keys for the session
  (INPUT-33).
- **Ctrl-S is the byte a terminal traditionally freezes its output with.** It reaches this process
  because raw mode turns that flow control off for as long as the session holds the terminal, which
  is what makes the chord bindable at all (INPUT-17). The cost is a person's muscle memory: somewhere
  behind a `tmux` or `screen` configured to keep flow control, or an ssh session that does, the key
  can be taken before it arrives, and then it does nothing here. Nothing is lost when that happens,
  since the line stays in the box.
- **A prompt walked back to is the one line that cannot be put away.** The key opens the search there
  instead (INPUT-31), so parking a recalled prompt while something else is typed is a thing the stash
  slot no longer does. What it buys is the search being one key from the walk, which is what makes the
  prompt cheap to reach again: a word typed into the search rather than the walk over again. Touching
  the line is the way to the old meaning, an edit being what ends the walk (INPUT-17).
- **A selection is one stretch of the line and never a column of it.** Vi's block-wise selection,
  which reaches the same columns of several rows, has no equivalent here: what `v` and `V` mark out
  runs from one position to another (INPUT-30). The cost is a person's muscle memory for one chord,
  and it buys a selection that is a pair of offsets rather than a rectangle every operator would have
  to understand separately. A box ten rows tall holding one prompt is also not where somebody edits
  columns of a table.
- **A panic leaves the terminal taken.** Every path that returns hands it back (INPUT-33), and a
  panic returns through none of them: the process ends on the alternate screen, in raw mode, with
  mouse reporting on, and the shell that started it is left needing `reset`. The message that says
  what went wrong is on the screen thrown away with it, which is the worse half. A process-wide
  hook is not the answer on its own: a turn runs off the main thread, and a panic there is a turn
  that failed rather than a session that ended, so a hook that handed the terminal back would do it
  underneath an interface still drawing on it.
- **This interface owns the whole terminal while it runs.** The transcript is a viewport repainted
  in place on a screen of its own rather than lines added to the terminal's scrollback (INPUT-33),
  so what leaves the top of it is reachable through this program's own scroller and through nothing
  else, and a screen repainted in place is not a document a screen reader can follow. What that
  costs is a mode rather than the program: `--plain` is the same session in lines
  ([cli.md](cli.md)), and what it gives up is everything this interface draws, the scroller and its
  search, the key list, the slash commands, `@` naming a file, a picture on the clipboard, and a
  session record to pick up again. So the cost is having to choose, and neither half is the whole
  program.
- **Vi's editing is what this box does with the keys, not what vi does with a file.** There is one
  register rather than named ones, no macro and no mark, and there is no `:` line. Each of those is
  machinery for a file being edited over an afternoon, where this is a prompt being written over a
  minute. The keys that reach for a register, a macro or a mark do nothing, and nor does the key
  after them (INPUT-23). `:` is the exception: it does nothing, and what is typed after it is read as
  the instructions those letters spell. Counts are not on this list, because a count is how a person
  says how far, and a prompt has as much room to go as a file has (INPUT-35). Nor is how far back `u`
  reaches, which is as far as vim's. Redo is missing for another reason: its key is the prompt search
  (INPUT-19), so what `u` took back is typed again (INPUT-28).
- **The key list names Ctrl-Enter on every terminal.** Where the terminal does not report the
  modifier the chord arrives as Enter and only queues the line (INPUT-5). The offer beside the queue,
  which is where somebody reaches for it, is left off there; the list is drawn from one table for
  every terminal, as it is for Shift-Enter.
- **Where the pointer's movement is reported, moving it between the two presses of Ctrl-C withdraws
  the offer to leave.** A movement is a mouse report, and a mouse report withdraws the offer
  ([INPUT-4](#INPUT-4)), so the second press offers again and a third leaves. That is the terminals
  asked for a pointer shape ([PANEL-6](info-panel.md#PANEL-6)); elsewhere only the wheel and a click
  withdraw it. A movement is not exempted, because the offer would then stand through input another
  program can write, which is what withdrawing it is for.
- **Ctrl-Z reaches the box and nothing else.** The question a session opens with, the questions a turn
  puts to a person, the pickers, the scroller, the search over prompts, the view of a delegate and a
  command typed after `!` each read their own keys, and none of them answers a stop (INPUT-47). A
  person at one answers or closes it before the shell can be had. What it buys is a stop that is only
  ever taken from the box, where what has to be given back is the line and nothing is half answered.
- **A request in flight when the session stops may be over by the time it continues.** The stopped
  process answers nobody, so a server closes a connection that stays quiet, and the turn then fails as
  any request does that the network ended. A stop of a moment costs nothing and a stop of an hour costs
  the turn.
- **A command a turn started is held to its time limit by a clock that keeps running while the
  session is stopped.** The stop does not reach the command (INPUT-47), and the session is what reads
  its limit ([run.md](tools/run.md)), so a stop that outlasts what was left of the limit ends the
  command at the first look after the session continues. What it buys is a stop that leaves each
  command's own process group alone, as the terminal's Ctrl-Z leaves it.
- **A session in an orphaned process group is not stopped.** The kernel discards the stop signal for a
  group whose parent is outside its session, such as the first process of a container. The terminal is
  given back and taken again, the screen is drawn afresh, and the key does nothing else.
- **A rewrite can only name what the exchange holds.** The request reads no file and lists no
  directory, so a file the session has not read or been told of is not one a rewrite can name, and in
  a session with no turn yet the rewrite is made from the line alone (INPUT-48). Giving the request
  the workspace would give it a policy that reaches files, which a question asked beside the work does
  not have, and the exchange is all the planner could have been shown. The cost is a rewrite less
  specific than one written over the files.
- **A file a rewrite names is vouched for by the Enter that sends it.** A reference in the box
  vouches for nothing until the line is sent, and sending is the grant
  ([naming-files.md](naming-files.md)), so a person who sends a rewrite without reading it vouches for
  a path a model chose, where `@` otherwise leaves the choice to them. The line is drawn whole in the
  box and nothing sends it but Enter, which is all that stands between the rewrite and the turn
  (INPUT-48). A suggestion (INPUT-43) has the same cost.

<a id="INPUT-19"></a>
### INPUT-19: Ctrl-R searches every prompt sent, and what is chosen goes into the box

Ctrl-R opens a search over the prompt history, at rest and while a turn is running, and closes it
again along with Escape and Ctrl-C. It opens on the newest prompt, seeded with whatever single line
the person typed into the box, and with nothing where that line is a prompt walked back to: the
history put that one there whole, and a search looking for it answers with it alone. While it is open
every letter narrows the list rather than reaching the box, and each word typed has to appear
somewhere in a prompt for it to be offered; the arrows walk the matches, Ctrl-S cycles the scope through
everywhere, this project and this session and back to everywhere, and backspacing past the start closes the search as the
scroller's does. A paste, a dropped file and the empty paste that stands for a picture on the clipboard do
nothing while it is open: they reach neither the box nor the search, no clipboard is read, and
closing it with Escape leaves the box as it was. The chord is on the key list (INPUT-13), and in the border of the box while an older
prompt is being walked back to, which is the moment somebody has shown they want one, except where
that border is too narrow to hold it beside which prompt is being shown (INPUT-31).

Enter puts the prompt under the cursor into the box. It does not send it, and it replaces what was
in the box, that line being what the search was seeded with or the prompt the walk put there.

**Why.** Up walks one prompt at a time, which is the right way in when the wanted prompt is the last
one and no way in at all when it is the hundredth: what a person remembers of an old prompt is a
word out of the middle of it rather than how far back it was. Ctrl-R because every shell answers
that chord with this question.

A paste reaches the session by another route than a letter does, so keeping letters out of the box
does not keep it out. The panel is drawn in place of the box, so a paste that reached the box would
be found only when the search closed, as a prompt that is not the one the person left.

A stored prompt is content, not an instruction: the file can be edited, on a shared machine by
somebody else. Landing it in the box rather than in a request means the keystroke that sends it is
the person's own, after they have read it, exactly as if they had typed it
([sessions.md](sessions.md)).

Mid-turn is when the wanted prompt is most likely to be one that has scrolled away, and searching
sends nothing, which is the whole of what a running turn refuses (INPUT-9). Escape and Ctrl-C reach
the search before they reach the turn, so the key that closes it leaves the turn running and the
press that stops the turn is the next one. A turn is not the only thing they reach it before: the
summary, the aside and the goal check each hold a request of their own, and the search is open over
those the same way.

`verified-by: bravebot_tui::app::tests::input_history_and_box::ctrl_r_searches_the_prompts_already_sent`
`verified-by: bravebot_tui::app::tests::input_history_and_box::the_search_starts_from_what_was_already_typed`
`verified-by: bravebot_tui::app::tests::input_history_and_box::the_search_does_not_start_from_a_prompt_walked_back_to`
`verified-by: bravebot_tui::render::tests::how_to_search_the_prompts_is_said_where_somebody_would_look`
`verified-by: bravebot_tui::app::tests::input_history_and_box::the_prompts_can_be_searched_while_a_turn_is_running`
`verified-by: bravebot_tui::app::tests::input_history_and_box::the_search_answers_the_stop_keys_before_the_turn_does`
`verified-by: bravebot_tui::app::tests::input_history_and_box::the_search_answers_the_stop_keys_before_a_single_request_does`
`verified-by: bravebot_tui::app::tests::loops_and_goals::the_search_answers_the_stop_keys_before_the_goal_check_does`
`verified-by: bravebot_tui::app::tests::input_history_and_box::ctrl_r_with_nothing_sent_yet_opens_nothing`
`verified-by: bravebot_tui::app::tests::input_history_and_box::the_search_starts_from_what_was_already_typed`
`verified-by: bravebot_tui::app::tests::input_history_and_box::a_letter_narrows_the_search_rather_than_reaching_the_box`
`verified-by: bravebot_tui::app::tests::input_history_and_box::enter_puts_the_chosen_prompt_in_the_box_without_sending_it`
`verified-by: bravebot_tui::app::tests::input_history_and_box::escape_closes_the_search_and_leaves_the_box_as_it_was`
`verified-by: bravebot_tui::app::tests::input_history_and_box::a_paste_and_a_drop_do_not_reach_the_line_while_the_search_is_open`
`verified-by: bravebot_tui::app::tests::input_history_and_box::backspacing_past_the_start_of_the_search_closes_it`
`verified-by: bravebot_tui::app::tests::input_history_and_box::the_arrows_walk_the_matches_while_the_search_is_open`
`verified-by: bravebot_tui::history_search::typing_narrows_the_list_to_the_prompts_that_match`
`verified-by: bravebot_tui::history_search::every_word_typed_has_to_match`
`verified-by: bravebot_tui::history_search::narrowing_puts_the_cursor_on_the_newest_match`
`verified-by: bravebot_tui::history_search::the_search_opens_on_the_newest_prompt`
`verified-by: bravebot_tui::history_search::the_cursor_stops_at_the_oldest_and_at_the_newest`
`verified-by: bravebot_tui::history_search::backspacing_widens_the_list`
`verified-by: bravebot_tui::history_search::the_scope_narrows_to_the_prompts_sent_from_this_workspace`
`verified-by: bravebot_tui::history_search::a_prompt_from_before_workspaces_were_kept_is_in_the_wide_list_only`
`verified-by: bravebot_tui::history_search::the_scope_cycles_everywhere_project_session_and_back`
`verified-by: bravebot_tui::history_search::the_session_scope_holds_this_sessions_prompts_and_nothing_else`
`verified-by: bravebot_tui::history_search::an_empty_scope_is_skipped_and_one_scope_left_does_nothing`
`verified-by: bravebot_tui::history_search::changing_the_scope_puts_the_cursor_on_the_newest_match`
`verified-by: bravebot_tui::app::tests::input_history_and_box::a_moved_chord_is_read_inside_the_search_it_opened`

<a id="INPUT-20"></a>
### INPUT-20: the list says which prompt each row is

The search is drawn over the transcript in place of the box, newest at the bottom. Each row carries
how long ago that prompt was sent, and nothing where the entry predates times being kept. The
prompt under the cursor is drawn in full beside the list, with a word for how many lines did not
fit; where the terminal is too narrow for two columns the list is what is kept. A window over more
matches than fit says so, the scope in force is named, and a search matching nothing says that
rather than showing an empty panel. The scope is one of everywhere, this project and this session:
this project holds the prompts sent from the workspace the session runs in, an entry recorded with
no workspace is in everywhere only, and this session holds the prompts this process sent and the
ones a resumed record holds. Up walks the same three scopes (INPUT-40), and the two share one
definition of which entries each holds. A scope holding nothing is skipped by the cycle, and with
one scope left Ctrl-S does nothing. The key line under the search says the chord cycles the scope.

**Why.** A row is one line of what may be a paragraph, and two prompts about the same thing begin
alike: what tells them apart is the rest of the text and when each was sent. An age is the one thing
about an old prompt everybody is sure of, and it is compact here rather than in the words the
session list uses, since it sits in a gutter beside every row rather than in a sentence.

Empty panels are the failure mode of every mode: nothing on screen and no word for it reads as an
interface that has stopped responding rather than as a search that is too narrow.

`verified-by: bravebot_tui::render::tests::the_prompt_search_is_drawn_over_the_transcript_rather_than_instead_of_it`
`verified-by: bravebot_tui::history_search::an_age_is_drawn_beside_every_prompt_that_has_one`
`verified-by: bravebot_tui::history_search::a_prompt_with_no_age_is_drawn_without_one`
`verified-by: bravebot_tui::history_search::the_prompt_under_the_cursor_is_drawn_in_full`
`verified-by: bravebot_tui::history_search::a_prompt_too_long_for_the_panel_says_how_much_is_left`
`verified-by: bravebot_tui::history_search::a_narrow_panel_keeps_the_list_and_drops_the_full_prompt`
`verified-by: bravebot_tui::history_search::a_list_taller_than_the_panel_says_there_is_more_above`
`verified-by: bravebot_tui::history_search::a_search_matching_nothing_says_so`
`verified-by: bravebot_tui::history_search::the_scope_is_named_on_the_panel`

<a id="INPUT-21"></a>
### INPUT-21: Shift-Tab chooses how much the session asks before it acts

The key walks the modes in order and comes back round to the first, so no mode is one a person
cannot press their way out of. Which modes there are, and what each answers, is
[permission-modes.md](permission-modes.md); the mode in force is drawn on the hint line (INPUT-13).

Both spellings of the chord are answered. A terminal asked to disambiguate reports Shift-Tab as Tab
with a modifier, and one that has not sends the older `BackTab`, and which arrives is the terminal's
choice rather than the user's.

The key is read before Tab, so it never completes a half-typed line, and it types nothing: like `!`
and `?` it is a mode rather than a character. It works while a turn runs, which is when it is wanted
most, and the turn in flight keeps the mode it began with.

**Why.** A person watching a turn edit files it should not be editing is deciding about the next
turn, and this is how they say so without stopping the one in front of them. A binding answering one
spelling works on one machine and does nothing on the next, which reads as a broken key rather than
as a terminal difference.

Shift-Tab because it is the chord Claude Code uses for this, and somebody who has used one of these
reaches for it before reading anything.

`verified-by: bravebot_tui::app::tests::input_history_and_box::shift_tab_cycles_the_permission_mode`
`verified-by: bravebot_tui::app::tests::input_history_and_box::either_spelling_of_shift_tab_cycles_the_mode`
`verified-by: bravebot_tui::app::tests::input_history_and_box::the_mode_key_leaves_the_line_alone`
`verified-by: bravebot_tui::app::tests::permissions::the_mode_can_be_changed_while_a_turn_runs`
`verified-by: bravebot_agent::permission_mode::the_key_cycles_four_modes_where_bypass_is_unreachable`
`verified-by: bravebot_agent::permission_mode::a_session_started_in_bypass_can_cycle_out_of_it`


<a id="INPUT-22"></a>
### INPUT-22: the context reading says which of three things the session knows

A session that has measured a request states how full the context is, as a percentage of the budget
the conversation is compacted at, capped at a hundred. A conversation shortened underneath that
figure says it was compacted, and how much room that won back, rather than how full the context
is, because the number it held describes an exchange that is not the one on screen. A session that
has measured nothing says that it has not measured anything.

**No state of the session is drawn as a blank.** A count that arrived with no budget to divide it
by states no percentage, and the session then knows no more about how full the context is than one
that has measured nothing, so it reads the same. A reading absent from the line is the width rule
of INPUT-13 dropping it whole, or the line belonging to the shell (INPUT-2), and neither is
something the session knows about the context.

**A compaction states how much room it won back, as a fraction of the budget it was compacted
at.** The summariser read the part of the exchange that stopped being sent and wrote what replaced
it, so the difference between those two counts is the room the conversation gave back. The figure
is marked approximate in every case, and it only ever over-states: the count of what the summariser
read holds the instructions it was given as well as the exchange, and nothing here can take them
off again. A compaction the server reported no usage for says that the conversation was compacted
and states no figure. A budget adopted after a compaction leaves the figure alone, since what was
won back is a fact about the exchange that was shortened rather than about the window in force
now.

**A percentage against a budget nobody advertised is marked as approximate.** The budget is a
window the endpoint reported for the model in force, a figure somebody set by hand, or a default
standing in for both. The default is a number chosen to be safe against models it knows nothing
about, so a reading against it is drawn with a mark saying it is one.

**A measurement is taken wherever one exists, not only where a turn ended well.** A session resumed
from disk opens with what the last request of the session it read came to. A turn in flight reports
what each round's request came to as the round completes, so the first turn of a session reads a
figure before it ends. A turn that failed after sending a request reports what that request came
to. A turn that sent nothing leaves the reading where it was, which for a session that has sent
nothing at all is absent. A compaction partway through a turn reports no figure, since the last
request measured the conversation the summary replaced, and the reading is next taken when the
round after it completes.

**Why.** This reading is what a person uses to decide whether to compact, and it is the only
account of the size of a conversation that exists here: the server reports what a request cost and
never what it had room for, and there is no tokeniser to count with. Having just compacted is the
moment somebody most wants a figure and the one moment nothing has counted the conversation, since
the shortened one is not counted until the next request goes out; the compaction is itself a
request, so its own reply is where the figure comes from. A state drawn as a blank is
indistinguishable from the other state drawn as a blank, from a line too narrow to hold the figure,
and from a reading that has stopped working, so it makes the figure look intermittent, and a figure
that comes and goes is one people stop reading.

The mark on a guessed budget is the difference between two readings of a hundred per cent that ask
for opposite things. Against a window the endpoint stated, it means shorten the conversation.
Against the default, it may only mean the default is too small for the model in force, and the
answer is to set the budget rather than to compact.

`verified-by: bravebot_tui::state::tests::how_full_the_context_is_comes_back_as_a_percentage`
`verified-by: bravebot_tui::state::tests::a_request_past_the_budget_reads_as_full_rather_than_more_than_full`
`verified-by: bravebot_tui::state::tests::a_context_measured_at_nothing_is_a_context_nobody_has_measured`
`verified-by: bravebot_tui::state::tests::a_compacted_session_reports_what_the_compaction_won_back`
`verified-by: bravebot_tui::state::tests::a_compaction_that_won_no_room_back_states_no_figure`
`verified-by: bravebot_tui::state::tests::room_won_back_with_no_budget_to_state_it_against_is_no_figure`
`verified-by: bravebot_tui::state::tests::a_budget_adopted_after_a_compaction_leaves_what_it_won_back_alone`
`verified-by: bravebot_tui::app::tests::input_history_and_box::the_room_a_compaction_won_back_is_what_it_read_less_what_it_wrote`
`verified-by: bravebot_tui::state::tests::updating_budget_retains_token_count_with_new_capacity`
`verified-by: bravebot_tui::state::tests::a_budget_that_did_not_move_can_still_stop_being_one_anybody_advertised`
`verified-by: bravebot_tui::state::tests::clearing_a_session_forgets_how_full_the_old_one_was`
`verified-by: bravebot_tui::app::tests::input_history_and_box::a_turn_in_flight_reads_how_full_the_context_is_after_its_first_round`
`verified-by: bravebot_tui::app::tests::input_history_and_box::each_round_of_a_turn_replaces_the_reading_with_what_its_request_came_to`
`verified-by: bravebot_tui::app::tests::input_history_and_box::a_round_that_reports_no_request_leaves_the_reading_where_it_was`
`verified-by: bravebot_agent::turn::a_compaction_reports_no_context_figure_for_the_conversation_it_replaced`
`verified-by: bravebot_tui::render::tests::the_hint_line_says_how_full_the_context_is`
`verified-by: bravebot_tui::render::tests::the_hint_line_marks_a_guessed_budget`
`verified-by: bravebot_tui::render::tests::the_hint_line_reports_a_compacted_context`
`verified-by: bravebot_tui::render::tests::the_hint_line_says_how_much_room_a_compaction_won_back`
`verified-by: bravebot_tui::render::tests::a_compaction_with_no_figure_to_give_still_says_the_conversation_was_compacted`
`verified-by: bravebot_tui::render::tests::the_hint_line_says_an_unmeasured_context_has_not_been_measured`
`verified-by: bravebot_tui::render::tests::a_measurement_with_no_budget_to_state_it_against_reads_as_unmeasured`
`verified-by: bravebot_tui::app::tests::input_history_and_box::a_failed_turn_measures_context_if_requests_were_sent`
`verified-by: bravebot_tui::app::tests::input_history_and_box::a_failed_turn_with_no_requests_sent_remains_unmeasured`
`verified-by: bravebot_agent::conversation::a_restored_conversation_remembers_what_its_last_request_came_to`
`verified-by: bravebot_tui::app::tests::input_history_and_box::a_resumed_session_reads_the_context_from_the_request_its_record_measured`
`verified-by: bravebot_tui::app::tests::input_history_and_box::a_finished_compaction_reads_what_it_won_back_and_an_unfinished_one_keeps_the_measured_reading`
`verified-by: bravebot_agent::conversation::compacting_forgets_a_measurement_of_the_conversation_it_replaced`
`verified-by: bravebot_config::lib::a_default_budget_is_marked_as_guessed`
`verified-by: bravebot_config::lib::an_advertised_budget_is_not_marked_as_guessed`
`verified-by: bravebot_config::lib::a_budget_set_by_hand_is_not_marked_as_guessed`
`verified-by: bravebot_config::lib::a_window_nobody_advertised_puts_the_default_back_in_place_of_an_adopted_budget`

<a id="INPUT-23"></a>
### INPUT-23: the box edits the ordinary way or vi's, and only a person chooses which

The style is a preference about the person, so it outlives the session that chose it and applies in
every directory. A choice they made outranks a settings file, the file answers for somebody who has
never made one, and with neither the box is the ordinary one. The choice and the setting are both a
word, and a word naming no style is no choice at all whichever of the two spelled it: a settings file
that names none leaves the ordinary box, a record that names none leaves the file answering, and
neither stops anything from starting.

**A choice is made from a panel `/config` opens**, over the transcript, listing the styles with what
each one means and marking the one in force. Enter takes the row under the cursor and says so on the
transcript; Escape leaves the style alone. Whichever style is chosen, the box comes back taking
letters as letters, with no instruction left waiting for a key.

The checklist `/sidebar` opens ([PANEL-17](info-panel.md#PANEL-17)) is the same picker with the same
keys: Up and Down, and `j` and `k`, walk the list and stop at both ends, and Escape and Ctrl-C close
it. Its rows are boxes, so Enter and Space both turn the row under the cursor on or off and leave the
checklist open, with the cursor on the row. Space with Control, Alt or Shift held turns nothing.

Vi editing has two modes over the same line. INSERT is the box everybody has, where a typed
character lands at the caret. NORMAL takes a letter as an instruction, and a letter it has no
instruction for does nothing at all rather than being typed. NORMAL opens two more for a while,
VISUAL ([INPUT-30](#INPUT-30)) and REPLACE ([INPUT-37](#INPUT-37)). Every session opens in INSERT.

A key beginning one of vi's instructions that this box does not have does nothing either, and nor
does the key vi would give it. `"`, `q`, `@`, `m`, `'`, `` ` ``, `z`, `Z`, `[` and `]` each take
one more key, and so do `g'` and `` g` ``. The operators vi spells after `g` that this box does not
have, which are `g?`, `gq`, `gw` and `g@`, take the stretch they would act on, the way `d` does.
After an operator, `'`, `` ` ``, `[`, `]` and `z` still take their key, so `d'a` does nothing. The
other prefixes end the operator there, as they do in vi, and the key after `dm` is read on its own.
VISUAL mode reads the prefixes the same way, except that the operators under `g` take no key, since
the selection is already the stretch they act on.

The ordinary box is in neither mode, and nothing about a mode is drawn at it.

**Why.** Somebody who edits text in vi reaches for `hjkl` before reading anything, and the cost of
the habit meeting a box without it is a prompt full of stray letters. It is a habit rather than a
property of a checkout, which is why the choice is the person's and why a file in a repository is
the weaker claim.

Opening in NORMAL is the one arrangement worth ruling out. The first sentence somebody typed would
go nowhere, and a box that swallows what is typed into it cannot be told apart from one that has
stopped working.

A letter with no instruction does nothing because the mode is not typing. Falling back to inserting
it would make NORMAL mode a place where half the alphabet quietly edits the prompt, and the person
would find out by reading the line rather than by pressing the key.

A prefix is the same promise one key later. `ma` is one instruction, and a box that did nothing with
the `m` alone would read the `a` as the next one and open INSERT mode. For the same reason `g?iw`
would type a `w`. Taking the key vi would give the prefix keeps the box doing nothing for the whole
of an instruction it does not have. Taking more than that is the opposite failure: after an operator
vi gives `m` no key, and a box that waited for one would swallow the instruction typed next.

`verified-by: bravebot_tui::vim::the_configured_word_for_vi_editing_is_the_one_other_tools_use`
`verified-by: bravebot_tui::vim::the_configured_word_is_read_whatever_its_case`
`verified-by: bravebot_tui::vim::a_word_naming_no_style_is_no_choice_at_all`
`verified-by: bravebot_tui::state::tests::a_box_that_edits_vis_way_still_opens_taking_letters_as_letters`
`verified-by: bravebot_tui::state::tests::the_ordinary_box_is_in_no_vi_mode_and_cannot_enter_one`
`verified-by: bravebot_tui::state::tests::a_letter_typed_in_normal_mode_does_not_reach_the_line`
`verified-by: bravebot_tui::vim::a_prefix_this_box_has_no_instruction_for_waits_for_its_key_and_then_does_nothing`
`verified-by: bravebot_tui::vim::an_operator_vi_spells_after_g_waits_for_the_stretch_it_would_take`
`verified-by: bravebot_tui::vim::an_operator_waits_for_the_key_after_a_prefix_only_where_vi_reads_one`
`verified-by: bravebot_tui::vim::visual_mode_gives_an_operator_under_g_no_stretch`
`verified-by: bravebot_tui::state::tests::a_prefix_this_box_has_no_instruction_for_changes_nothing_whatever_follows_it`
`verified-by: bravebot_tui::state::tests::a_prefix_this_box_has_no_instruction_for_takes_the_key_vi_would_give_it_and_no_more`
`verified-by: bravebot_tui::state::tests::visual_mode_leaves_the_key_after_an_operator_under_g_to_act_on_its_own`
`verified-by: bravebot_tui::state::tests::a_configured_style_is_adopted_and_an_unknown_word_is_not`
`verified-by: bravebot_tui::state::tests::choosing_a_style_of_editing_leaves_the_box_taking_letters`
`verified-by: bravebot_tui::state::tests::choosing_a_style_abandons_an_instruction_still_waiting_for_a_key`
`verified-by: bravebot_session::store::a_stored_style_of_editing_is_read_back_without_its_newline`
`verified-by: bravebot_session::store::a_file_naming_no_style_of_editing_is_not_a_choice`
`verified-by: bravebot_tui::persist::a_recorded_style_of_editing_is_read_back_and_a_word_naming_none_is_not`
`verified-by: bravebot_config::settings::a_style_of_editing_resolves_like_any_other_single_value`
`verified-by: bravebot_config::settings::a_blank_value_is_not_a_choice`
`verified-by: bravebot_config::settings::a_style_of_editing_is_among_the_names_reported`
`verified-by: bravebot_tui::config_prompt::the_picker_opens_on_the_style_in_force`
`verified-by: bravebot_tui::list_picker::the_row_in_force_is_marked_wherever_the_cursor_is`
`verified-by: bravebot_tui::list_picker::the_cursor_stops_at_the_ends_of_the_list`
`verified-by: bravebot_tui::list_picker::escape_and_ctrl_c_cancel`
`verified-by: bravebot_tui::list_picker::the_arrows_and_vis_own_keys_walk_the_list`
`verified-by: bravebot_tui::list_picker::enter_takes_the_row_under_the_cursor`
`verified-by: bravebot_tui::sidebar_prompt::space_and_enter_turn_the_row_under_the_cursor_off_and_on_and_the_cursor_stays`
`verified-by: bravebot_tui::sidebar_prompt::the_arrows_and_j_and_k_walk_the_list_and_stop_at_both_ends`
`verified-by: bravebot_tui::sidebar_prompt::escape_and_ctrl_c_close_the_list_and_keep_what_was_changed`
`verified-by: bravebot_tui::sidebar_prompt::a_space_with_a_modifier_toggles_nothing`
`verified-by: bravebot_tui::app::tests::input_vi::a_style_chosen_in_the_config_panel_is_kept_and_said_in_the_transcript`
`verified-by: bravebot_tui::app::tests::input_vi::the_config_panel_opened_at_rest_keeps_the_style_taken_and_escape_changes_nothing`
`verified-by: bravebot_tui::config_prompt::every_row_says_what_it_means`

<a id="INPUT-24"></a>
### INPUT-24: Escape takes the letters as instructions, and takes nothing else

In vi's style Escape enters NORMAL mode and leaves the line exactly as it was. Ctrl-`[` is the same
request from a terminal that reports the modifier rather than sending the byte Escape already is,
and both are answered. Escape abandons an instruction still waiting for a key, so `d`, Escape, `w`
moves a word rather than deleting one. So does every other press that is not a character, such as
an arrow, Backspace or Enter, which then does what it does alone, and so does the press that stops a
turn. Pressed in NORMAL mode with nothing waiting, Escape is claimed and does nothing.

**While a turn runs, Escape is the box's until the box has no use for it:**

| The box | Escape |
|---|---|
| INSERT, VISUAL or REPLACE | enters NORMAL mode, and the turn keeps running |
| NORMAL, an instruction or a count waiting | abandons it, and the turn keeps running |
| NORMAL, nothing waiting | stops the turn ([INPUT-4](#INPUT-4)) |

Ctrl-`[` is Escape there too, and Ctrl-C stops the turn on the first press from every mode. A summary,
an aside, a goal check and a manifest run read Escape the same way, so it reaches them only from NORMAL mode with
nothing waiting. A command run from shell mode takes no press at the box, so Escape stops one from
every mode, and so does Ctrl-`[`. Discarding a half-typed line is still Ctrl-C. In the ordinary style
Escape discards the line as it always has and stops a turn on the first press (INPUT-4).

The mode the box is in is drawn beneath it, beside the mode that says what the session asks before
it acts, and is given up only after everything that is not a mode. The keys of an instruction still
waiting for more follow the mode word, as vi's `showcmd` draws them: `NORMAL d`, then `NORMAL di`,
and the word alone once the instruction is whole or abandoned.

**Why.** These are two presses of one key in the same box, and a key that both entered a mode and
threw a paragraph away would be one nobody could press safely. Somebody reaching for NORMAL mode
would lose a prompt each time, and the way to find out is to have already lost one.

A stopped turn costs more than a paragraph. A vi user presses Escape to leave INSERT out of habit,
and the box is still in INSERT once the prompt has gone, so a stop from there would end work nobody
asked to stop. Only in NORMAL mode with nothing waiting is the
press not one the box would take. Ctrl-C is the box's in no mode, so a turn going wrong can still be
stopped on the first press.

Answering one spelling of the chord works on one machine and does nothing on the next, which reads
as a broken key rather than as a terminal difference.

The mode earns its place beneath the box because it decides whether the next letter is a letter. A
person who cannot see that they are in NORMAL mode is looking at a box that has apparently stopped
taking what they type, and that is the same failure opening in NORMAL would cause.

An instruction still waiting decides what the next letter does as much as the mode does, so it is
drawn for the same reason and abandoned by the key a vi user presses to mean "not that". A `d` that
survived Escape would make the next motion a deletion, and one drawn nowhere would be found out that
way. Any other press that is not a character cannot be the key the instruction waits for, and a `d`
that survived an arrow would delete from wherever the arrow had put the caret. vi reads an arrow
after `d` as the motion it names; here the arrows belong to the line, so the arrow moves the caret
alone.

`verified-by: bravebot_tui::app::tests::input_vi::escape_enters_normal_mode_without_discarding_the_line`
`verified-by: bravebot_tui::app::tests::input_vi::either_spelling_of_escape_enters_normal_mode`
`verified-by: bravebot_tui::app::tests::input_vi::escape_abandons_an_instruction_still_waiting_for_a_key`
`verified-by: bravebot_tui::app::tests::input_vi::a_press_that_is_not_a_character_abandons_an_instruction_still_waiting_for_a_key`
`verified-by: bravebot_tui::app::tests::input_vi::sending_the_line_abandons_an_instruction_still_waiting_for_a_key`
`verified-by: bravebot_tui::app::tests::input_vi::a_press_while_a_turn_runs_abandons_an_instruction_still_waiting_for_a_key`
`verified-by: bravebot_tui::app::tests::input_vi::stopping_a_goal_check_abandons_an_instruction_still_waiting_for_a_key`
`verified-by: bravebot_tui::render::tests::the_hint_line_draws_an_instruction_still_waiting_beside_the_mode`
`verified-by: bravebot_tui::app::tests::input_vi::the_chord_that_enters_normal_mode_does_nothing_to_the_ordinary_box`
`verified-by: bravebot_tui::app::tests::input_vi::escape_from_insert_mode_mid_turn_enters_normal_mode_and_the_turn_keeps_running`
`verified-by: bravebot_tui::app::tests::input_vi::a_second_escape_mid_turn_stops_the_turn`
`verified-by: bravebot_tui::app::tests::input_vi::escape_mid_turn_abandons_a_waiting_instruction_rather_than_stopping_the_turn`
`verified-by: bravebot_tui::app::tests::input_vi::escape_mid_turn_leaves_visual_and_replace_modes_rather_than_stopping_the_turn`
`verified-by: bravebot_tui::app::tests::input_vi::ctrl_c_stops_a_turn_on_the_first_press_from_every_vi_mode`
`verified-by: bravebot_tui::app::tests::input_vi::the_ordinary_box_stops_a_turn_on_the_first_escape`
`verified-by: bravebot_tui::app::tests::input_vi::the_idle_ladder_enters_normal_mode_before_escape_stops_a_turn`
`verified-by: bravebot_tui::app::tests::input_vi::escape_stops_a_command_from_every_vi_mode`
`verified-by: bravebot_tui::app::tests::input_vi::escape_from_insert_mode_reaches_the_box_during_a_single_request`
`verified-by: bravebot_tui::state::tests::leaving_insert_mode_puts_the_caret_on_a_character`
`verified-by: bravebot_tui::render::tests::the_hint_line_says_which_vi_mode_the_box_is_in`
`verified-by: bravebot_tui::render::tests::the_hint_line_says_nothing_about_a_box_that_edits_the_ordinary_way`
`verified-by: bravebot_tui::render::tests::the_key_list_says_what_escape_does_in_the_box_it_is_drawn_over`

<a id="INPUT-25"></a>
### INPUT-25: six keys open INSERT mode, each saying where the caret lands

`i` before the character the caret is on, `I` at the first character of the line, `a` after the
character the caret is on, `A` at the end of the line, `o` on a new line below, `O` on a new line
above. Opening a line leaves the caret on the new one.

Leaving INSERT mode puts the caret on a character rather than past the end of the line, since in
NORMAL mode the caret sits on the character the next instruction acts on.

`!` and `?` are instructions in NORMAL mode rather than the marks that arm shell mode and put the
key list up (INPUT-2, INPUT-13). Both are a press of `i` away.

**Why.** These are the keys somebody's hands already know, and the only thing that distinguishes
them is where the caret ends up, which is why they are one set rather than six unrelated bindings.

The caret cannot rest past the end of the line because there is no character there for an
instruction to act on, and a block drawn over the column after the line says the next press will
take something that is not there.

Reading `!` as the shell mark would arm a mode from a press asking for something else, and there is
no way out of a shell armed by accident except deleting back past the mark. The same press in
INSERT mode still arms it, which is where somebody who wanted a command is.

`verified-by: bravebot_tui::vim::the_keys_that_open_insert_mode_say_where_the_caret_lands`
`verified-by: bravebot_tui::vim::a_letter_that_means_nothing_in_normal_mode_types_nothing`
`verified-by: bravebot_tui::state::tests::the_keys_that_open_insert_mode_land_the_caret_where_vi_does`
`verified-by: bravebot_tui::state::tests::opening_a_line_leaves_the_caret_on_the_new_one`
`verified-by: bravebot_tui::state::tests::the_shell_marker_is_not_armed_from_normal_mode`
`verified-by: bravebot_tui::state::tests::the_key_list_is_not_opened_from_normal_mode`
`verified-by: bravebot_tui::state::tests::leaving_insert_mode_puts_the_caret_on_a_character`

<a id="INPUT-26"></a>
### INPUT-26: the motions move the caret and nothing else, and never rest inside a marker

| Keys | Where the caret goes |
|---|---|
| `h`, `l`, Space | one character left or right |
| `w`, `e`, `b`, `ge` | the start of the next word, the end of this word or the next, the start of this word or the previous, the end of the word before |
| `W`, `E`, `B`, `gE` | the same four, where a word is a run of anything that is not a blank |
| `0`, `$`, `^` | the first column, the last character, the first character that is not a blank |
| `_` | the first character that is not a blank, on the row the count names counting this one as the first |
| `\|` | the column the count names, counting the first as one |
| `gg`, `G` | the first character that is not a blank on the first line of the input, and on the last |
| `%` | the bracket that pairs with the first one at or after the caret on this line |
| `f`, `F`, `t`, `T` then a character | the next or previous occurrence of it on this line, landing on it or stopping one short |
| `;`, `,` | the last such jump again, and the same jump reversed |

To `w`, `e`, `b` and `ge` a word is a run of letters, digits and `_`, or a run of the other characters
that are not blanks, as it is to `iw` ([INPUT-29](#INPUT-29)): in `src/main.rs` each name is a word,
and so are the slash and the dot. A marker is a word by itself to these four, and to the capitals it
is part of the run it touches. In the first word there is no word before, and `ge` and `gE` go to the
start of the input. An empty row is a stop for `w`, `b` and `ge` and their capitals, and `e` and `E`
cross it.

The caret comes to rest on a character and never in the column after the line, since NORMAL mode's
caret sits on the character the next instruction acts on. A jump looks only along the line the caret
is on, and one that finds nothing leaves the caret where it was. Repeating with nothing to repeat
does nothing.

`%` pairs `(` with `)`, `[` with `]` and `{` with `}`, and counts only brackets of the kind it found,
so `(a]b)` pairs the round ones. It looks along the caret's line alone, and where the bracket it
found has no partner there, or the line has no bracket at or after the caret, it leaves the caret
where it was. `_` and `|` alone are `^` and `0`, and a column past the end of the line is its last
character.

A marker is crossed whole by every one of these, and there is no position inside one for a motion to
leave the caret at. A column that falls inside a marker is the marker, and `%` does not read the
brackets a marker is spelled with as brackets.

**Why.** These are the keys somebody's hands already know, so what they do here has to be what they
do everywhere else. `w` lands on the first character of the next word rather than after the word it
crossed, which is where the word keys under Ctrl land: both are wanted, and the letter has to mean
vi's. The word keys under Ctrl split on blanks alone, as every other line editor's do.

The word ends where vi ends one, and the motions read the classes of character `iw` and `iW` read, so
a motion and an object never disagree about where a word is. Split on blanks alone, `dw` on `src`
would take the whole path. The capitals are for crossing a path or a flag in one press. A marker is a
word by itself because it stands for one picture or paste, and the punctuation beside it is not part
of that. An empty row is a paragraph break, and a `db` that crossed it would take the end of the
paragraph above; `e` crossing it is vim's own exception, kept with the rest.

A jump crossing a newline would land off the row being read, which is not what a key for reaching a
bracket in front of you is for. Leaving the caret at the end of the line when the character is not
there would move it on a press that failed.

`gg` and `G` land on the first word rather than the first column because vi's do, and an indent is
not where anything a person reaches for begins. `_` and `|` are there for their count
([INPUT-35](#INPUT-35)): `^` and `0` name no row and no column, and `_` is how vi spells the doubled
letter for every operator at once ([INPUT-28](#INPUT-28)).

`%` is how somebody checks what a closing bracket closes without counting. It reads the caret's line
alone, as `i(` does ([INPUT-29](#INPUT-29)), so neither `d%` nor `di(` takes text off another row.
vi crosses lines, and the cost is a pair split over
rows, a block pasted in with its closing brace three rows down: `%` does nothing there, and the brace
is `j` and `f}` away. It skips a marker's brackets because they pair with each other, and landing on
the closing one would leave the caret inside a picture.

The marker rule holds because the motions walk through the same caret steps the arrows use, rather
than searching the line's bytes. A motion doing its own arithmetic would have to know the marker
rules itself, and the one that forgot would be the one that put the caret inside a picture: `f]`
names a character a marker is spelled with, and it did exactly that before it walked.

`verified-by: bravebot_tui::vim::space_moves_right_like_the_letter_does`
`verified-by: bravebot_tui::vim::the_four_jumps_to_a_character_differ_only_in_direction_and_where_they_stop`
`verified-by: bravebot_tui::vim::the_press_after_a_jump_key_is_the_character_to_jump_to`
`verified-by: bravebot_tui::vim::reversing_a_jump_changes_its_direction_and_nothing_else`
`verified-by: bravebot_tui::vim::a_pair_beginning_with_g_is_the_start_of_the_input_or_nothing`
`verified-by: bravebot_tui::vim::ge_and_g_capital_e_are_motions_alone_after_an_operator_and_in_visual_mode`
`verified-by: bravebot_tui::vim::the_capital_word_keys_are_motions_of_their_own`
`verified-by: bravebot_tui::vim::the_bracket_underscore_and_bar_keys_are_motions`
`verified-by: bravebot_tui::state::tests::the_character_motions_move_one_character`
`verified-by: bravebot_tui::state::tests::the_word_motions_land_where_vi_lands`
`verified-by: bravebot_tui::state::tests::the_word_motions_stop_where_punctuation_begins_and_ends`
`verified-by: bravebot_tui::state::tests::the_capital_word_motions_cross_a_path_whole`
`verified-by: bravebot_tui::state::tests::ge_goes_back_to_the_end_of_the_word_before`
`verified-by: bravebot_tui::state::tests::a_marker_is_a_word_of_its_own_to_the_word_motions`
`verified-by: bravebot_tui::state::tests::the_word_motions_stop_on_an_empty_row`
`verified-by: bravebot_tui::state::tests::the_line_motions_reach_the_ends_and_the_first_word`
`verified-by: bravebot_tui::state::tests::the_input_motions_reach_the_first_and_last_line`
`verified-by: bravebot_tui::state::tests::the_bracket_key_goes_to_the_partner_of_the_next_bracket_on_the_row`
`verified-by: bravebot_tui::state::tests::the_bracket_key_never_pairs_a_bracket_a_marker_is_spelled_with`
`verified-by: bravebot_tui::state::tests::the_underscore_key_is_the_first_word_of_the_row_its_count_names`
`verified-by: bravebot_tui::state::tests::the_bar_key_is_the_column_its_count_names`
`verified-by: bravebot_tui::state::tests::the_jumps_to_a_character_land_on_it_or_just_short_of_it`
`verified-by: bravebot_tui::state::tests::a_backward_jump_reaches_a_target_that_begins_the_line`
`verified-by: bravebot_tui::state::tests::a_backward_jump_only_looks_behind_the_caret_and_along_its_own_line`
`verified-by: bravebot_tui::state::tests::an_operator_takes_the_stretch_back_to_a_target_that_begins_the_line`
`verified-by: bravebot_tui::state::tests::a_backward_jump_can_land_on_a_marker_that_begins_the_line`
`verified-by: bravebot_tui::state::tests::a_jump_to_a_character_stays_on_its_own_line`
`verified-by: bravebot_tui::state::tests::the_repeat_keys_do_the_last_jump_again_and_then_the_other_way`
`verified-by: bravebot_tui::state::tests::a_repeat_with_nothing_to_repeat_does_nothing`
`verified-by: bravebot_tui::state::tests::a_motion_crosses_a_marker_whole`
`verified-by: bravebot_tui::state::tests::typing_after_the_word_end_motion_leaves_the_picture_attached`
`verified-by: bravebot_tui::state::tests::no_motion_comes_to_rest_past_the_end_of_its_line`
`verified-by: bravebot_tui::state::tests::a_pair_that_means_nothing_ends_the_wait_rather_than_holding_it`

<a id="INPUT-27"></a>
### INPUT-27: three of vi's letters are the keys they spell, wherever those keys reach

`k` and `j` are Up and Down: they walk the rows of a paragraph, then the prompt history, then the
transcript, exactly as the arrows do. `/` opens the search over the prompts already sent, which is
what Ctrl-R opens.

While a key is waiting for the one after it, every press is that key: `f/` jumps to a slash, `fj` to a
`j`, and after an operator `j` and `k` are the rows it takes (INPUT-28). A count in front of `k` or `j`
is the other exception, and it moves rows inside the input alone (INPUT-35).

**Why.** What these reach is not the line. Answering them by moving the caret would leave the prompt
somebody most wants unreachable from the mode they are in, and a person who pressed `k` on an empty
line would get nothing where the arrow beside it walks their history.

A counted one is the exception because a count says how far to go inside something, and the ladder
goes somewhere else at the end of it: `5k` on a two-row paragraph would replace the whole line with a
prompt from three back, and nothing on the screen would say what took the line away.

They are answered by translating the letter into the key it stands for, so there is one ladder rather
than two: a second copy would be a second set of conditions about when the history is reachable, and
the two would drift.

`/` opens that search because it is the only search here. A key that searched the line being typed
would be answering a question about a paragraph in a box ten rows tall, while the prompts a person
cannot see scroll away above it.

`verified-by: bravebot_tui::state::tests::the_letters_that_spell_other_keys_are_named_rather_than_acted_on`
`verified-by: bravebot_tui::state::tests::a_key_waiting_for_its_character_claims_the_letters_that_spell_other_keys`
`verified-by: bravebot_tui::app::tests::input_vi::the_row_keys_walk_a_paragraph`
`verified-by: bravebot_tui::app::tests::input_vi::the_row_keys_reach_the_prompt_history_at_the_ends_of_the_input`
`verified-by: bravebot_tui::app::tests::input_vi::a_slash_opens_the_search_over_earlier_prompts`
`verified-by: bravebot_tui::app::tests::input_vi::the_letters_that_spell_keys_reach_the_history_and_the_search_mid_turn`
`verified-by: bravebot_tui::app::tests::input_vi::the_letters_that_spell_keys_are_typed_in_insert_mode`
`verified-by: bravebot_tui::app::tests::input_vi::an_operator_takes_the_row_keys_rather_than_walking_the_ladder`

<a id="INPUT-28"></a>
### INPUT-28: an operator and an extent, and a marker is taken whole or not at all

`d` takes a stretch out, `c` takes it out and opens INSERT mode where it was, `y` keeps it and leaves
the line alone, `>` and `<` move every row the stretch reaches a step from or towards the margin,
and `gu`, `gU` and `g~` make it lower case, upper case or the other case. Each waits for the stretch
to act on:

| Keys | The stretch |
|---|---|
| any other motion | from the caret to wherever that motion would take it |
| `j`, `k`, `G`, `gg`, `_` | every row from the caret's to the one the key reaches, whole |
| the operator's own letter doubled | the whole line: `dd`, and `guu` or `gugu` |
| `D`, `C`, `x`, `s` | to the end of the line, and the character under the caret |
| `X` | the character before the caret, taken out as `dh` would |
| `Y`, `S` | the whole line |

`~` changes the case of the character under the caret and moves the caret past it. `r`, or `gr` as
vim spells it too, makes that character the key typed next, whatever the key is, so `r3` puts a `3`
there. Counted, `r` changes that many characters, or none where the line holds fewer, and leaves the
caret on the last one it changed; `r` then Enter is the Enter alone ([INPUT-24](#INPUT-24)). The case
operators leave the caret where their stretch begins. A case change is one character for one, as vim
makes it. A letter is raised to Unicode's one-character capital, and one with none stays as it is,
except that `ß` raised is `SS`. A letter with a capital is lower case, so the title-case `ǅ` is raised
by `U` and `~` and left by `u`, and only other letters are lowered.

Only `d`, `c`, `y` and the keys spelled from them fill the register. A shift, a case change and `r`
leave it holding what it held.

Whether the character the motion landed on is taken depends on the motion: `de` takes the word's last
letter, `dw` stops before the next word's first. `ge` and `gE` take both ends, the character they land
on and the one the caret was on, so `dge` on the first letter of a word takes that letter and the last
of the word before. `%` takes both ends too, so `d%` takes both brackets and what lies between them
from either one, and `|` takes neither, so `d|` is `d0`. `cw` on a character that is not a blank
leaves the space after it, and on a blank takes it, and so does `cW`. On the last character of a word
`cw` changes that character alone. The last word a `w` or `W` counts under an operator ends at the
end of its line, so `dw` on the last word of a row leaves the newline, and on an empty row takes that
row.

After an operator `j` and `k` are the row below and the row above, and where there is no such row they
take nothing. The rows those five keys name are whole lines to every operator, as the doubled letter's
are: `dj` closes the gap and `cj` leaves one empty row to type on. An empty row is a row to every
operator that takes whole ones: `dd` and `dG` take it, `cc` opens INSERT on it, and `yy` puts it back
as an empty row. `>` leaves an empty row empty, as vi does.

`p` and `P` put the register back after and before the caret. A stretch that was whole lines comes
back as a line of its own. `J` makes this line and the one below into one with a single space where
the newline was, and `gJ` with nothing there and the blanks the line below began with left as they
were.

`u` puts back what the last change took, and pressed again the change before that, as far back as a
thousand changes; a count says how many. Everything typed in INSERT mode after `c` or a key that
opens it ([INPUT-25](#INPUT-25)) is one change with the key, so one `u` takes back `o`'s new row and
all that was typed on it, and a session that leaves the line as it was, an opening with nothing
typed or a `c` that typed back what it took, is no change. Nor is what is typed
in the INSERT mode a session and a newly chosen style begin in, before any key has opened it.
Sending, clearing or putting a line away leaves nothing to undo, and so does a line the box is
handed whole: recalled, chosen from the search, taken back from the queue, put back from the stash
or brought back from the editor ([INPUT-14](#INPUT-14)). Changing to the other style leaves nothing
to undo either ([INPUT-23](#INPUT-23)); choosing the style already chosen keeps what there was.

`.` does the last change again at the caret. After `c`, `s`, `S`, `C`, `i`, `a`, `I`, `A`, `o` and
`O` that is the key and what was typed after it, so `cwX`, Escape, `w`, `.` changes the next word to
`X` too; what is typed again is what the line was left holding, so a letter taken back with Backspace
is not in it. `p`, `P`, `J` and `gJ` are changes it makes again. It makes nothing again where what
it would type again holds a marker or an `@`, or was chosen from a list the box offered, or where
the line was edited somewhere other than where the typing went. Nor does it make again what `d` or
`c` did to a character-wise selection, what `r`, a case change, `J`, `gJ`, `p` or `P` did to any
selection, or what `R` typed over the line ([INPUT-37](#INPUT-37)). After one of those `.` does
nothing rather than make the change before it. What it makes again on a recalled prompt makes that
prompt the line being edited, as typing on it would ([INPUT-27](#INPUT-27)).

A marker is taken whole by every operator, or not at all, and taking one takes the attachment off.
A case change goes around a marker and leaves it as it was, and `r` over one does nothing.

**Why.** One operator over one set of extents is why `dw`, `cw` and `yw` are one idea rather than
three bindings, and why `d$` works without being listed: the letter says what happens and the rest
says where.

The row keys take whole rows because a row is what they count in, which is vi's rule. Read by the
character, `dG` would leave the last row standing with what was left of the caret's row joined onto
it, and `dj` from the middle of a row would split two rows apart. `j` and `k` are the history ladder
on their own (INPUT-27), and an operator waiting for its stretch claims them, since a stretch cannot
reach into a prompt that is not in the box. `_` takes rows because in vi it is the doubled letter for
every operator at once, so `d_` is `dd` and `d3_` is `3dd`.

The inclusive and exclusive motions are vi's distinction and not decoration, and `ge` is inclusive in
vim going back as well. `cw` behaving as `ce`, and `cW` as `cE`, is vi's own special case, kept
because the alternative is useless: a word replaced and run into the next one is never what somebody
meant, and typing the space back each time is what the key would cost. Run on from a word's last
character, it would take the next word too, and a slash in a path is such a word. A `dw` crossing the
newline after the last word would join the next row onto this one.
All of these were measured against vim rather than reasoned about, since they are facts about what
people's hands expect.

The register is vi's unnamed one and the only one. Named registers are a filing system, and a box
holding one line of thought has nothing to file. It is not the system clipboard, which Ctrl-V owns
and which a person shares with every other window they have open. Only what takes a stretch away or
copies it goes there, which is vi's rule: the others leave what they acted on in the line, and a
register they filled would lose the word somebody had yanked to put back.

`r` changes all the characters its count asks for or none, as vim does. A count the line cannot hold
is not one anybody meant, and replacing what there is would be a guess at what they did mean. One
character for one is vim's case rule too, and cutting a two-character case to its first would turn
`ß` into an `S` that had lost a letter.

`gJ` is for the line broken in the middle of a word or a path, where any space would be one the text
never had, and stripping the blanks after the break would take an indent somebody is keeping.

Undo goes as far back as vim's does by default because `.` is what makes changes cheap to pile up:
`x..` is three changes, and a person who finds the second was a mistake reaches for `u` twice. A
thousand steps are a thousand copies of a prompt, which is sentences rather than a file. The typing a
box begins with is the prompt being written rather than a change to it, and a `u` pressed once too
often would otherwise take the whole of it. The steps go when a line arrives whole because they are
copies of the line that was there, and `u` after a send would put back the prompt that had just
gone. The ordinary style keeps no steps, so a step kept across a change of style would put back a
line from before what was typed in it. There is no redo because its key, Ctrl-R, is the prompt
search in both styles ([INPUT-19](#INPUT-19)), so what `u` went past is typed again.

`.` does the instruction again rather than put back the line it produced, which is the whole point
of the key, and in vi what was typed after `c` or `i` is part of the instruction: `cw` then `X` is
"change the word to `X`", and repeating the `cw` alone would take the next word and put nothing in
its place. What is typed again is read off the line at Escape rather than recorded key by key, so a
session that moved off its own text and edited elsewhere is one that typing the same characters
again would not reproduce, and `.` makes nothing rather than something else. A marker or an `@` is
left out because typing it again would attach the same file or picture a second time, which nobody
who pressed `.` asked for, and a choice from a list is not typing.

A marker is one thing on the screen and one thing to the person looking at it, so half of one stands
for nothing and text that still reads as an attachment over something no longer attached is the
outcome to rule out. It holds because a stretch is measured between positions the caret could rest
at, and no such position is inside a marker. A case change goes around one because a marker is
found by its text: raised to `[IMAGE #1]` it names no picture, and the picture would be left off the
prompt while the line still read as though it carried one. `r` is refused over one for the reason a
selection holding one is ([INPUT-30](#INPUT-30)).

`verified-by: bravebot_tui::vim::an_operator_takes_any_motion_as_its_stretch`
`verified-by: bravebot_tui::vim::an_operator_takes_the_row_keys_as_its_stretch`
`verified-by: bravebot_tui::vim::a_motion_says_whether_an_operator_takes_whole_rows`
`verified-by: bravebot_tui::vim::the_doubled_letter_is_the_whole_line_and_only_its_own`
`verified-by: bravebot_tui::vim::an_operator_over_a_jump_waits_again_for_the_character`
`verified-by: bravebot_tui::vim::a_motion_says_whether_an_operator_takes_the_character_it_landed_on`
`verified-by: bravebot_tui::vim::j_joins_with_a_space_and_gj_with_nothing`
`verified-by: bravebot_tui::vim::the_yank_is_the_operator_that_only_reads`
`verified-by: bravebot_tui::vim::a_case_change_under_g_is_an_operator_and_doubled_is_the_line`
`verified-by: bravebot_tui::vim::the_keys_for_one_character_name_it_and_r_waits_for_what_it_becomes`
`verified-by: bravebot_tui::vim::only_the_operators_that_take_or_copy_the_stretch_fill_the_register`
`verified-by: bravebot_tui::vim::a_case_change_is_one_character_for_one_as_vim_makes_it`
`verified-by: bravebot_tui::vim::a_case_change_raises_a_letter_to_the_capital_vim_gives_it`
`verified-by: bravebot_tui::state::tests::the_delete_operator_takes_the_stretch_a_motion_names`
`verified-by: bravebot_tui::state::tests::a_row_key_under_an_operator_takes_the_rows_there_are`
`verified-by: bravebot_tui::state::tests::every_operator_over_a_row_key_takes_the_rows`
`verified-by: bravebot_tui::state::tests::an_operator_over_the_underscore_key_takes_the_rows_the_doubled_letter_does`
`verified-by: bravebot_tui::state::tests::an_operator_over_the_bracket_key_takes_both_brackets`
`verified-by: bravebot_tui::state::tests::an_operator_over_the_bar_key_leaves_the_column_it_reaches`
`verified-by: bravebot_tui::state::tests::an_empty_row_is_a_row_to_every_line_wise_operator`
`verified-by: bravebot_tui::state::tests::indenting_leaves_an_empty_row_empty`
`verified-by: bravebot_tui::state::tests::the_character_and_the_line_are_extents_of_their_own`
`verified-by: bravebot_tui::state::tests::the_change_operator_takes_the_stretch_and_starts_typing`
`verified-by: bravebot_tui::state::tests::changing_a_word_leaves_the_space_after_it`
`verified-by: bravebot_tui::state::tests::the_capital_word_motions_cross_a_path_whole`
`verified-by: bravebot_tui::state::tests::ge_goes_back_to_the_end_of_the_word_before`
`verified-by: bravebot_tui::state::tests::cw_on_the_last_character_of_a_word_changes_that_character_alone`
`verified-by: bravebot_tui::state::tests::dw_on_the_last_word_of_a_row_takes_it_and_leaves_the_newline`
`verified-by: bravebot_tui::state::tests::the_yank_operator_leaves_the_line_alone`
`verified-by: bravebot_tui::state::tests::a_yanked_line_comes_back_as_a_line`
`verified-by: bravebot_tui::state::tests::the_register_goes_back_on_either_side_of_the_caret`
`verified-by: bravebot_tui::state::tests::putting_back_an_empty_register_does_nothing`
`verified-by: bravebot_tui::state::tests::the_line_shifts_by_spaces_and_stops_at_the_margin`
`verified-by: bravebot_tui::state::tests::the_caret_follows_every_row_a_shift_moves`
`verified-by: bravebot_tui::state::tests::joining_puts_one_space_where_the_newline_was`
`verified-by: bravebot_tui::state::tests::the_bare_join_puts_nothing_where_the_newline_was`
`verified-by: bravebot_tui::state::tests::the_bare_join_of_an_empty_row_leaves_the_caret_on_the_line`
`verified-by: bravebot_tui::state::tests::undo_puts_back_what_a_change_took`
`verified-by: bravebot_tui::state::tests::there_is_nothing_to_undo_after_a_yank_or_before_a_change`
`verified-by: bravebot_tui::state::tests::the_repeat_key_does_the_last_change_again_at_the_caret`
`verified-by: bravebot_tui::state::tests::a_repeat_after_a_change_it_cannot_make_again_does_nothing`
`verified-by: bravebot_tui::state::tests::the_repeat_key_types_again_what_a_change_typed`
`verified-by: bravebot_tui::state::tests::the_repeat_key_opens_again_and_types_again`
`verified-by: bravebot_tui::state::tests::the_repeat_key_types_what_backspace_left`
`verified-by: bravebot_tui::state::tests::the_repeat_key_does_nothing_after_typing_that_moved_off_its_own_text`
`verified-by: bravebot_tui::state::tests::the_repeat_key_does_nothing_after_typing_that_attached_something`
`verified-by: bravebot_tui::state::tests::the_repeat_key_puts_back_and_joins_again`
`verified-by: bravebot_tui::state::tests::a_repeat_on_a_recalled_prompt_stops_browsing_history`
`verified-by: bravebot_tui::state::tests::undo_goes_back_a_change_at_a_time`
`verified-by: bravebot_tui::state::tests::undo_goes_back_a_thousand_changes_and_no_further`
`verified-by: bravebot_tui::state::tests::a_line_that_arrives_whole_has_nothing_to_undo`
`verified-by: bravebot_tui::state::tests::an_insert_session_is_one_change_to_undo`
`verified-by: bravebot_tui::state::tests::an_operator_takes_a_marker_whole`
`verified-by: bravebot_tui::state::tests::an_operator_that_takes_a_marker_takes_the_attachment_with_it`
`verified-by: bravebot_tui::state::tests::a_case_change_leaves_a_marker_naming_its_picture`
`verified-by: bravebot_tui::state::tests::replacing_characters_across_a_marker_leaves_the_line_alone`
`verified-by: bravebot_tui::state::tests::r_replaces_as_many_characters_as_the_count_says`
`verified-by: bravebot_tui::state::tests::r_is_one_change_to_undo_and_to_repeat`
`verified-by: bravebot_tui::state::tests::tilde_changes_the_case_under_the_caret_and_moves_on`
`verified-by: bravebot_tui::state::tests::tilde_lands_after_a_letter_whose_other_case_is_shorter`
`verified-by: bravebot_tui::state::tests::tilde_is_one_change_to_undo_and_to_repeat`
`verified-by: bravebot_tui::state::tests::capital_x_deletes_the_characters_before_the_caret`
`verified-by: bravebot_tui::state::tests::the_case_operators_change_the_stretch_a_motion_names`
`verified-by: bravebot_tui::state::tests::a_case_operator_doubled_is_the_line`
`verified-by: bravebot_tui::state::tests::a_case_operator_is_one_change_to_undo_and_to_repeat`
`verified-by: bravebot_tui::state::tests::a_key_that_leaves_the_stretch_in_the_line_leaves_the_register_alone`

<a id="INPUT-29"></a>
### INPUT-29: a text object is a stretch named by what it is

After an operator, `i` and `a` say the stretch is a thing rather than a distance, and the next press
says which thing: `w` a word, `W` a run of anything that is not a blank, and a quote or either half of
a bracket pair for what lies between them, with `b` for the round pair and `B` for the curly one. `i`
takes what is inside and `a` takes what surrounds it too. All on the line the caret is on.

A word object is the run the caret is in, and a run of blanks is a run, so the caret is always in
something. `aw` takes the blanks after the word, or the ones before it where there are none after. A
pair is the one enclosing the caret, or else the next one along the line. `a` over a quote pair takes
the blanks in front of it and over a bracket pair does not.

A key naming no kind of thing does nothing. A marker is taken whole or left alone, and to the word
objects it is what it is to the word motions ([INPUT-26](#INPUT-26)): a word by itself to `iw` and
`aw`, and part of the run it touches to `iW`.

**Why.** `ci(` is what somebody means when they want the arguments replaced, and the alternative is
counting characters to a closing bracket they can see perfectly well.

The pair being the next one along, and not only the enclosing one, is what makes `ci(` work with the
caret on the name in front of the bracket, which is where it usually is. `b` and `B` are vi's names
for the two pairs a block is written in, and somebody whose hands know `dib` has no reason to reach
for the bracket instead.

Three classes of character rather than two, because `w` treats punctuation as a word of its own: in
`src/main.rs` the slashes are part of neither name. `W` is the same machinery with punctuation folded
in, which is the whole of the difference between the two and the reason a path is one object.

The blank rules and the difference between a quote pair and a bracket pair were measured against vim
rather than reasoned about. They are facts about what people's hands expect, and the bracket case is
vim's own inconsistency: what a quote delimits reads as a word, so the blank beside it belongs to it,
where a bracket follows the name it belongs to.

The marker rule needs stating separately here because an object is found by reading the line, not by
walking the caret's own positions like every other stretch. A marker is spelled with brackets and a
digit, so `di[` named the brackets one is written with and left half of it standing for nothing.

`verified-by: bravebot_tui::vim::i_and_a_after_an_operator_name_a_text_object`
`verified-by: bravebot_tui::vim::either_half_of_a_pair_names_the_same_object`
`verified-by: bravebot_tui::vim::a_quote_closes_itself`
`verified-by: bravebot_tui::vim::a_key_naming_no_kind_of_object_means_nothing`
`verified-by: bravebot_tui::vim::the_block_letters_name_the_round_and_curly_pairs`
`verified-by: bravebot_tui::state::tests::a_word_is_a_text_object_with_and_without_the_blanks_around_it`
`verified-by: bravebot_tui::state::tests::a_bigword_is_everything_that_is_not_a_blank`
`verified-by: bravebot_tui::state::tests::a_pair_of_delimiters_is_a_text_object`
`verified-by: bravebot_tui::state::tests::a_pair_is_the_one_around_the_caret_or_the_next_one_along`
`verified-by: bravebot_tui::state::tests::a_pair_named_from_its_own_delimiter_is_that_pair`
`verified-by: bravebot_tui::state::tests::a_block_letter_is_a_text_object_over_the_pair_it_names`
`verified-by: bravebot_tui::state::tests::a_text_object_works_with_every_operator`
`verified-by: bravebot_tui::state::tests::a_pair_naming_no_kind_of_object_does_nothing`
`verified-by: bravebot_tui::state::tests::a_text_object_over_a_marker_takes_it_whole_or_not_at_all`
`verified-by: bravebot_tui::state::tests::a_marker_is_a_word_of_its_own_to_the_word_objects`

<a id="INPUT-30"></a>
### INPUT-30: a stretch can be marked out first, and it is drawn while it is chosen

`v` marks out a stretch character-wise and `V` line-wise. Both ends cover the character they sit on, so
the stretch is never empty. Motions move the end the caret is at, `o` puts the caret at the other end,
and a text object becomes the selection.

An operator there needs no extent and acts on the selection: `x` is `d` and `s` is `c`, having nothing
left to distinguish. The capitals act on every row the selection crosses, whole, whichever kind it
is: `D` and `X` take the rows, `Y` keeps them, and `C`, `S` and `R` change them. `r` or `gr` replaces
every selected character with one, and `~`, `u` and `U` change the case, as do `g~`, `gu` and `gU`,
the selection being the stretch they would otherwise wait for. A case change there goes around a
marker as it does over a motion ([INPUT-28](#INPUT-28)). A line-wise selection goes into the register
as lines, and so do the rows a capital takes. `.` after `D`, `X`, `C`, `S` or `R`, or after `d`,
`c`, `>` or `<` over a line-wise selection, makes the change again to as many rows from the caret.

`p` puts the register where the selection is and leaves what the selection held in the register.
`P` does the same and leaves the register as it was. A count is how many copies. Rows stay rows:
over a line-wise selection the register replaces the rows, a copy to a row, and rows put over a
character-wise one split the line either side of it. The caret ends on the last character put. Where
the characters run over more than one row it ends on the first, and where rows went in, on the first
character of the first of them that is not a blank. A selection on the empty last row holds no
character, and the register goes there all the same and keeps what it held. With nothing yanked
neither key does anything, and the selection stays.

The key that opened the mode closes it, the other of the two changes which kind is in force, and
Escape abandons the selection. Every operator ends it, and so does an edit of the line it was marked
on, whether the edit came from one of vi's own keys or from a key VISUAL mode does not claim. A press
that deletes nothing has not edited the line and leaves the stretch standing; choosing a style of
editing abandons it along with the mode that showed it.

`gv` marks out again the last selection that ended, however it ended, of the same kind and with the
caret at the end it was at. Each end comes back at the row and the column it held before the key that
ended the selection acted, so after `V>` it is the same rows, now shifted. Where the line no longer
reaches that far an end stops where the line does, and one that falls inside a marker is the marker.
Pressed in VISUAL mode, `gv` trades the selection on the screen for the one before it, and a second
`gv` brings that one back. With no selection ended yet it does nothing, and a line that arrives
whole, sent, recalled or put away, is one on which none has ended.

**The whole marked stretch is drawn**, on every row it crosses, and the caret is not drawn within it.

A selection holding a marker is not replaced character by character: that press does nothing.

**Why.** Marking a stretch out and then saying what to do with it is the other way round from an
operator, and the reason to have both is that the stretch is on the screen while it is being chosen.
Which makes drawing it the whole point rather than a decoration: the next key acts on it, and a person
who cannot see which stretch is guessing. A caret drawn inside a reversed block says nothing, so the
selection takes its place.

`u` meaning lower-case here and undo without a selection is why each mode reads its own table. The
motions fall through to the other table rather than being restated, or a motion added to one would be
missing from the other.

The capitals take rows because that is what they do in vi, and what they mean without a selection,
the end of the line or the character before the caret, has no counterpart over a stretch already
marked out. `R` is among them for the same reason: replace mode over a selection has nothing to
replace that `c` would not. `.` counts rows because the selection is gone by the time it is pressed,
and a stretch nothing marks out any longer would leave the key doing nothing. vim repeats a change to
rows the same way.

`p` over a selection is how one stretch is swapped for another: `p` and then `p` again trades two, and
`P` puts one yank over several without the second press putting back what the first replaced. Rows
split the line for the reason a yanked row goes back as a row of its own ([INPUT-28](#INPUT-28)). vim
takes the selection out before finding nothing to put, which is a delete nobody asked for, so an empty
register leaves the selection standing instead. The empty last row is a place a person can put
something, as it is in vim, and the register keeps what it held because nothing was taken out to fill
it with. The caret is where vim leaves it in every case, measured rather than reasoned about.

Every operator ending the selection is what stops the next press acting on a stretch again for reasons
nothing on the screen explains. Escape abandoning it is the same rule from the other side.

A marker is not a run of characters to overwrite, and replacing the text either side while leaving it
standing would be a line nobody could read.

An edit ending the selection is what a stretch being a pair of positions costs: nothing about the two
says which line they were taken from, and the keys that edit are mostly not vi's own. Backspace, the
readline bindings, a paste, and the prompt an arrow recalls all reach the box while VISUAL mode is
open, and a selection they left standing would name characters that have moved or gone. Drawing that
is not a stretch drawn wrong but a line read outside itself, and the draw is on every frame. The
stretch is read off the line as it stands for the same reason, rather than trusted to be within it.

A press that deletes nothing is exempt because the stretch it would end is still exactly the one on
the screen, and a key that closed it would be doing something visible while doing nothing to the
line. The style of editing is the other way round: it is chosen away from the box, and the box it
comes back to may have no key that could act on a stretch and no mode to draw one for.

`gv` is for a selection an operator has just spent: shifting the same rows again, or changing a
stretch and then yanking it. Two positions would name other characters once the key that ended the
selection had moved any, so the ends are kept as rows and columns, which is what vim keeps too. They
are taken before that key acts because some keys move the caret as they end the selection, and `v1jU`
would otherwise come back as the one character the caret was left on. After `p` over a selection vim
marks out what was put; this box marks out the selection that was there, which is a known cost.

Block-wise selection is a known cost rather than a clause.

`verified-by: bravebot_tui::vim::an_operator_in_visual_mode_acts_on_the_selection`
`verified-by: bravebot_tui::vim::a_capital_in_visual_mode_acts_on_the_rows_the_selection_crosses`
`verified-by: bravebot_tui::vim::putting_in_visual_mode_goes_over_the_selection`
`verified-by: bravebot_tui::vim::the_letters_the_two_modes_disagree_about`
`verified-by: bravebot_tui::vim::the_motions_mean_the_same_thing_in_both_modes`
`verified-by: bravebot_tui::vim::a_text_object_in_visual_mode_selects`
`verified-by: bravebot_tui::vim::replacing_a_selection_waits_for_the_character`
`verified-by: bravebot_tui::vim::an_object_has_no_character_beyond_it`
`verified-by: bravebot_tui::vim::only_normal_and_visual_mode_take_letters_as_instructions`
`verified-by: bravebot_tui::state::tests::a_selection_is_marked_out_and_then_acted_on`
`verified-by: bravebot_tui::state::tests::a_selection_covers_the_character_it_opened_on`
`verified-by: bravebot_tui::state::tests::the_line_wise_selection_takes_whole_lines`
`verified-by: bravebot_tui::state::tests::a_capital_takes_every_row_the_selection_crosses`
`verified-by: bravebot_tui::state::tests::a_repeat_takes_as_many_rows_as_the_selection_crossed`
`verified-by: bravebot_tui::state::tests::putting_over_a_selection_replaces_it`
`verified-by: bravebot_tui::state::tests::rows_put_over_a_selection_stay_rows`
`verified-by: bravebot_tui::state::tests::the_case_keys_act_on_the_selection`
`verified-by: bravebot_tui::state::tests::swapping_the_ends_moves_the_other_one`
`verified-by: bravebot_tui::state::tests::a_motion_or_an_object_extends_the_selection`
`verified-by: bravebot_tui::state::tests::the_selection_key_opens_and_closes_and_changes_kind`
`verified-by: bravebot_tui::state::tests::escape_abandons_the_selection`
`verified-by: bravebot_tui::state::tests::an_operator_ends_the_selection`
`verified-by: bravebot_tui::state::tests::an_edit_of_the_line_abandons_the_selection`
`verified-by: bravebot_tui::state::tests::a_visual_key_that_changes_the_line_abandons_the_selection`
`verified-by: bravebot_tui::state::tests::a_press_that_changes_nothing_leaves_the_selection`
`verified-by: bravebot_tui::state::tests::choosing_a_style_of_editing_abandons_the_selection`
`verified-by: bravebot_tui::state::tests::the_selection_is_read_off_the_line_as_it_stands`
`verified-by: bravebot_tui::render::tests::an_edit_under_a_selection_still_draws`
`verified-by: bravebot_tui::state::tests::replacing_a_selection_holding_a_marker_leaves_it_alone`
`verified-by: bravebot_tui::state::tests::a_selection_naming_a_marker_keeps_its_ends_on_it_and_draws_the_whole_of_it`
`verified-by: bravebot_tui::render::tests::the_selection_is_drawn_over_the_whole_stretch`
`verified-by: bravebot_tui::render::tests::a_selection_across_rows_is_drawn_on_all_of_them`
`verified-by: bravebot_tui::render::tests::the_ordinary_box_draws_no_selection`
`verified-by: bravebot_tui::vim::replace_mode_and_the_last_selection_have_keys_of_their_own`
`verified-by: bravebot_tui::state::tests::gv_marks_out_the_last_selection_again`
`verified-by: bravebot_tui::state::tests::gv_after_a_shift_marks_out_the_rows_that_were_shifted`
`verified-by: bravebot_tui::state::tests::gv_marks_out_the_selection_as_it_was_before_the_key_that_ended_it`
`verified-by: bravebot_tui::state::tests::gv_in_visual_mode_trades_places_with_the_selection_before`
`verified-by: bravebot_tui::state::tests::gv_with_no_selection_made_yet_does_nothing`
`verified-by: bravebot_tui::state::tests::gv_on_a_line_that_arrived_whole_does_nothing`
`verified-by: bravebot_tui::state::tests::gv_over_a_line_that_has_changed_comes_back_where_the_caret_can_rest`
`verified-by: bravebot_tui::state::tests::taking_back_a_queued_prompt_with_a_selection_open_lets_go_of_it`

<a id="INPUT-31"></a>
### INPUT-31: Ctrl-S on a prompt walked back to searches this workspace instead

While the box holds a prompt reached by walking back through the history, Ctrl-S opens the search over
the prompts sent, with the scope already on this project: the scope the search's own Ctrl-S
cycles to after everywhere (INPUT-19). It is that search in every other respect, opened on the newest match with nothing
typed into it, closed the same way, and the other scopes are further presses of the same key from inside it.
On any other line the key still puts the line away or brings one back (INPUT-17), and a line put away
earlier is still there afterwards. The border of the box names this chord beside Ctrl-R while an older
prompt is being walked back to, and gives the two up one at a time where the row will not hold them
beside which prompt is being shown: this one first, then the search over every prompt.

**Why.** Pressing Up says the wanted prompt is an old one, and of the old ones the prompts sent from
the workspace somebody is sitting in are the likelier answer. Up walks one prompt at a time, which is
no way to reach the hundredth, so a person who has pressed it several times is on a path with no end
and this is the key that takes them off it. The list it opens on has to be worth reading for any of
that to hold, which is what nothing being typed into it is for (INPUT-19).

The key means this here without being remembered, which is what makes it one key rather than two: the
line in the box is one the history put there rather than one the person typed, and the history holds it
already, so putting it away stores a second copy of something stored.

Which prompt is being shown is what only that row says, so it is what the row keeps, and the narrower
scope goes before the search it narrows because that search is the one also written down on the key
list. A title drawn anyway lands on top of the position and cuts it mid-word, which reads as a
rendering fault rather than as a border with no room for all of it.

`verified-by: bravebot_tui::app::tests::input_history_and_box::ctrl_s_searches_this_workspace_while_an_older_prompt_is_shown`
`verified-by: bravebot_tui::render::tests::how_to_search_the_prompts_is_said_where_somebody_would_look`
`verified-by: bravebot_tui::render::tests::a_border_gives_up_the_ways_in_one_at_a_time`

<a id="INPUT-40"></a>
### INPUT-40: Up walks every stored prompt, and the scope chord cycles it through this project and this session

Up and Down walk every stored prompt, from every session and workspace, and Up stops at the oldest
of them (INPUT-18). While a sent prompt is on screen, the scope
chord, Ctrl-N by default, cycles the walk through every stored prompt, the prompts sent from this
workspace, and the prompts this session sent and the ones its record holds when it was resumed,
and back to every stored prompt, staying on the prompt on screen where it is in the new scope.
Where the prompt on screen is not in the new scope, the walk lands on the newest prompt of the
new scope before it, and failing that the oldest of it. An entry stored with no workspace is in
every stored prompt only. The search shares the three scopes and the definition of what each
holds (INPUT-19). The border of the box names the scope with the position, `All 78/83`,
`This project 12/20` or `This session 2/3`, and the chord that changes it. The scope
stays where the person put it: ending the walk, editing the line and sending do not change
it. `/clear` starts a new session's own prompts and puts the scope back on every stored prompt,
and a prompt queued during a turn counts as sent from the moment it is queued (INPUT-10). The
stored file is unchanged: which prompts are this session's is known from what this process sent
and from the turns of a resumed record. A turn of a resumed record is matched to a stored prompt
with the same words that was sent since the session began, since a prompt such as `continue` is
stored by many sessions, and a cancelled turn is matched to none, since its prompt left the
history when it was cancelled ([sessions.md](sessions.md#SESSION-6)).

A scope that holds nothing is skipped by the cycle: where this session has sent nothing the
session scope is skipped, and where no stored prompt belongs to this workspace the project scope
is. Where one scope is left, the chord is not offered on the border and pressing it does nothing.
Withdrawing the last prompt of the scope in force puts the walk back on every stored prompt. Where the history has nothing to switch, in a
line being typed or with nothing recalled, the chord is not typed and does nothing, except that a
chord moved onto a line-editing key still edits there. Ctrl-Left, Ctrl-Right, Alt-Left and
Alt-Right are the caret's word motion everywhere, a recalled prompt included, since a prompt is
recalled in order to be edited and a terminal may deliver the arrows with a modifier as something
other than the key (macOS reserves Ctrl-Left and Ctrl-Right for Mission Control). The chord is
one a settings file can move (INPUT-32), and the border names the chord in force. A
person who moved it, or whose terminal delivers nothing for it, still reaches this workspace's
prompts through the search (INPUT-19).

`bravebot --incognito` stores nothing, so the prompts Up walks are the ones this session sent.

While a stored prompt is on screen, Up and Down walk the history even where a list of what could
be typed is open under the line: a command carried out is stored ([CMD-8](commands.md#CMD-8)), and a recalled command is
a lone slash word that opens the list of commands, as a recalled prompt ending in `@` and a few
letters opens the list of files. Editing the line ends the walk and gives the arrows back to the
list, and so does Down past the newest prompt. Tab and Enter take what the list offers as they do
for a typed line.

**Why.** A person who presses Up is looking for something said before, and which session said it
is not what they know. The walk reaches all of it by default, and the narrow scope is one chord
away for a person who wants only this conversation's last prompts. The scope holds once chosen,
because a person who narrowed it to this conversation would otherwise be put back on last week's
prompts by the next send. A scope with nothing in it is not offered, since the chord would
have nothing to move to. The switch is a letter chord because a letter chord reaches the
app in every terminal, while a Ctrl arrow chord may be taken by the system (Mission Control on
macOS) and never arrive. It is one chord that cycles because a pair of directions is two things
to remember, and the search answers to the same three scopes so that what a person learns in
one carries to the other.

`verified-by: bravebot_tui::app::tests::input_turn::the_scope_chord_narrows_the_walk_to_this_sessions_prompts_and_widens_it_again`
`verified-by: bravebot_tui::app::tests::command_history::up_and_down_walk_past_a_recalled_command_while_the_list_is_open`
`verified-by: bravebot_tui::app::tests::command_history::up_walks_past_a_recalled_command_while_a_turn_runs`
`verified-by: bravebot_tui::app::tests::command_history::up_walks_past_a_recalled_prompt_while_the_file_list_is_open`
`verified-by: bravebot_tui::app::tests::command_history::the_arrows_return_to_the_list_once_a_recalled_command_is_edited`
`verified-by: bravebot_tui::history::the_scope_cycles_everywhere_project_session_and_back`
`verified-by: bravebot_tui::history::a_scope_switch_before_every_prompt_of_the_scope_lands_on_the_oldest`
`verified-by: bravebot_tui::history::a_prompt_with_no_recorded_project_is_in_the_everywhere_scope_only`
`verified-by: bravebot_tui::history::a_scope_with_nothing_in_it_is_skipped`
`verified-by: bravebot_tui::history::with_one_scope_left_the_chord_is_not_offered_and_does_nothing`
`verified-by: bravebot_tui::history::the_project_scope_holds_across_the_walk_and_clearing_puts_it_back`
`verified-by: bravebot_tui::history::withdrawing_the_last_prompt_of_this_project_puts_the_scope_back_on_everywhere`
`verified-by: bravebot_tui::render::tests::the_border_names_all_three_scopes_and_the_one_the_chord_moves_to`
`verified-by: bravebot_tui::app::tests::input_turn::the_scope_chosen_holds_after_the_walk_ends_and_after_sending`
`verified-by: bravebot_tui::app::tests::input_turn::switching_scope_keeps_a_prompt_that_is_in_both`
`verified-by: bravebot_tui::app::tests::input_turn::ctrl_and_alt_arrows_on_a_recalled_prompt_move_the_caret_and_leave_the_scope`
`verified-by: bravebot_tui::app::tests::input_turn::the_scope_chord_does_nothing_in_a_line_being_typed`
`verified-by: bravebot_tui::app::tests::input_turn::a_moved_scope_chord_switches_and_the_old_one_does_not`
`verified-by: bravebot_tui::app::tests::input_turn::a_moved_scope_chord_is_not_typed_and_keeps_the_edit_it_landed_on`
`verified-by: bravebot_tui::app::tests::input_turn::the_word_keys_still_move_the_caret_outside_a_recalled_prompt`
`verified-by: bravebot_tui::app::tests::input_turn::up_in_a_new_session_walks_the_stored_prompts_and_offers_no_switch`
`verified-by: bravebot_tui::app::tests::input_turn::the_scope_chord_works_while_a_turn_runs`
`verified-by: bravebot_tui::app::tests::input_turn::a_prompt_queued_during_a_turn_is_one_this_session_sent`
`verified-by: bravebot_tui::app::tests::input_turn::clearing_the_session_empties_the_scope_the_chord_narrows_to`
`verified-by: bravebot_tui::render::tests::the_border_names_the_scope_and_offers_the_switch_only_where_it_works`
`verified-by: bravebot_tui::render::tests::the_border_names_the_scope_chord_a_settings_file_moved`
`verified-by: bravebot_tui::state::tests::a_resumed_sessions_own_prompts_are_in_its_session_scope`
`verified-by: bravebot_tui::state::tests::a_cancelled_turn_of_a_resumed_record_is_given_no_entry`
`verified-by: bravebot_tui::history::a_resumed_prompt_is_not_matched_to_an_entry_sent_before_the_session_began`
`verified-by: bravebot_tui::history::an_entry_with_no_stamp_is_still_matched_to_a_resumed_prompt`
`verified-by: bravebot_tui::history::up_walks_every_stored_prompt_by_default`
`verified-by: bravebot_tui::history::this_sessions_scope_is_offered_only_from_a_prompt_when_the_session_has_sent_one`
`verified-by: bravebot_tui::history::the_scope_stays_where_it_was_put_when_the_walk_ends`
`verified-by: bravebot_tui::history::narrowing_from_a_prompt_of_another_session_lands_on_the_one_before_it`
`verified-by: bravebot_tui::history::narrowing_picks_the_nearest_earlier_prompt_not_the_oldest`

<a id="INPUT-32"></a>
### INPUT-32: a settings file can move seventeen chords, and nothing else

A `keybindings` block in `settings.json` names an action and the chord it is to answer, spelled
`ctrl-x`, `alt-o` or `ctrl+x`. It layers per action the way `env` does: a project file moving one
action's key says nothing about the others. There is no second file and no other spelling of the
block, so one place answers what a key does. Seventeen actions can be moved on a platform that can
suspend the session, sixteen on one that cannot (INPUT-47), and nothing else can be moved:
- `background` (default: `ctrl-b`): move the command the turn is waiting on to the background
  ([RUN-25](tools/run.md#RUN-25)).
- `editor` (default: `ctrl-g`): open external editor for the current prompt.
- `watch` (default: `ctrl-l`): open the list of delegates and asides ([WATCH-7](watching.md#WATCH-7)).
- `outputs` (default: `alt-l`): open what commands printed, background jobs included, by the path
  `/outputs` takes ([WATCH-7](watching.md#WATCH-7)). Alt and not Ctrl because every Ctrl letter is
  taken.
- `scroller` (default: `ctrl-o`): open the transcript scroller.
- `history` (default: `ctrl-r`): open prompt history search.
- `stash` (default: `ctrl-s`): stash the current input line or bring it back.
- `trail` (default: `ctrl-t`): toggle turn execution trail visibility.
- `paste` (default: `ctrl-v`): paste from clipboard.
- `panel` (default: `ctrl-x`): show or hide the info panel ([PANEL-5](info-panel.md#PANEL-5)).
- `todos` (default: `alt-a`): print the whole plan, as `/todos` does ([CMD-28](commands.md#CMD-28)). It
  works at the box, and while a turn runs. In the files state ([FILES-4](files-mode.md#FILES-4)), the
  watch view, the transcript scroller outside a search and the pickers that take no letters it does
  nothing. Where the prompt search, a search typed in the transcript scroller or the model picker
  takes letters, it is read as the letter it carries, as is any chord a mode did not ask the
  bindings about. Alt and not Ctrl because every Ctrl letter is taken.
- `peek` (default: `alt-v`): open the full text of the folded paste the caret is on in the info
  panel ([PASTE-13](pasting.md#PASTE-13)). It works at the box, and while a turn runs. With the caret
  on no marker it does nothing. In the state it opens, the files state and the other modes that ask
  the bindings first, it does nothing, and the state's own keys are not moved by it. Alt and not Ctrl
  because every Ctrl letter is taken.
- `scope` (default: `ctrl-n`): switch the prompt history Up walks between every stored prompt and
  this session's prompts (INPUT-40).
- `undo` (default: `ctrl-_`): put back the last edit to the line (INPUT-44).
- `suspend` (default: `ctrl-z`): stop the session and give the terminal to the shell (INPUT-47). Not
  an action on Windows, so a settings file naming it there names nothing.
- `enhance` (default: `ctrl-p`): rewrite the line in the box to be more specific (INPUT-48).
- `panes` (default: `alt-p`): move focus between the prompt and the panes of the bots layout
  ([BOT-17](bots.md#BOT-17)). In the default layout the chord types its letter. The bindings
  report it as a chord, and the layout does not take the key.

**A chord has to carry Ctrl or Alt.** Every unmodified key is answered already: a character is
typed into the line, Enter sends, Escape clears it, Tab takes what is offered, and the arrows walk
the caret and the history. Shift over a character is refused as well, because a terminal reports
Shift-A as `A` with Shift held, so a chord written `shift-a` or `ctrl-shift-a` names an event that
never arrives. Four chords are refused while carrying Ctrl: Ctrl-C, which stops and then leaves,
and Ctrl-D, which leaves (INPUT-4), and Ctrl-J and Shift-Enter, which start a line (INPUT-2).

**Why.** The arms that read a configured chord sit above the arm that types, so a letter handed to
an action is a letter that can no longer be written: a settings file could take `x` out of the
alphabet. Refusing the whole unmodified half of the keyboard is one rule a person can hold rather
than a list of the keys that happen to be taken today, and the keys the issue is about, Ctrl-S and
Ctrl-O, are reachable under it.

**Every action is left on a key of its own.** A chord the parser cannot read, or one the box
already answers, leaves that action on its default. So does a chord two actions would both answer,
and both of them give it up rather than one keeping it. Two actions trading chords is not a conflict
and both take what they asked for, since a chord is contested only where some other action still
stands on it once every request has been read.

**Why.** Two actions on one chord is worse than either falling back: the routing reads one of them
first, so the other cannot be reached at all, and the list `?` puts up names the same chord twice
while one of the two lines is a lie. Which action wins would come down to the order the code reads
them in, which is nothing a person could predict from what they wrote, so neither wins.

**A chord this terminal cannot send is given up, and said.** A chord on Escape arrives only from a
terminal that reports keys the way the disambiguation protocol does (INPUT-48). One that was not
asked, or that refused, has no bytes for Ctrl-Escape and sends `ESC ESC` for Alt-Escape, which is
read as the Escape key pressed on its own. So where the terminal does not report keys that way,
`alt-esc` and `ctrl-esc` leave the action on its default, and a line at startup names the action,
the chord asked for and the key it stayed on: `keybindings.stash: "alt-esc" cannot be delivered by
this terminal, so stash stays on ctrl-s`. More than one is one line with a count behind it. No other
chord is given up for this reason, since every other one arrives without the protocol.

**Why.** The chord is dead either way, and the person pressing it gets the Escape key's own
behaviour: the line they typed is cleared. Leaving the action on the chord would also make the list
`?` puts up name a key that does nothing, since the rows are asked of the chord in force. Saying it
at startup is the only moment anything can: the settings file is read once, and a key that does
nothing is not something a person can tell from a key they pressed wrongly.

**A mode reads the chord that opened it.** Inside the search over prompts, the chord that puts a line
away narrows the scope and the one that opened the search closes it (INPUT-19, INPUT-31); inside the
view of what a delegate is doing, the chord that opened the view leaves it, and the `outputs` chord
leaves the view over the commands and switches to them from the agents ([watching.md](watching.md)). Ctrl-C keeps its own
meaning in both, and the chord an action was moved off of does nothing. In the view so does every
other key held with a modifier but Shift, the chord an action was moved onto among them, save the
scroller's Ctrl-U, Ctrl-D and Ctrl-B ([SCROLL-3](scroller.md#SCROLL-3)), which the view borrows.
The move key at its default is therefore a page back in the view and in the scroller, and moves a
command only from the box.

**Why.** Every character narrows the prompt search and bare letters walk the delegate list, so a
chord these modes did not ask the bindings about is not merely unanswered: it is read as the letter
it carries, and the search a person moved a chord to open narrows itself to prompts holding an `s`.
Shift is spared because Shift-Tab arrives carrying it.

**A configured chord takes precedence over line editing.** When a chord is moved onto one of the
readline editing keys (such as `ctrl-u` or `alt-b`), the action answers rather than the line
editing arm. A chord moved onto Escape carrying a modifier answers as well, rather than the arms
that clear the box and that put an enhancement away, which answer Escape pressed alone. In vi's
normal mode, `/` translates to the chord configured for history search.

The keys of the Sessions screen are a table of their own, `sessionsKeys`, and a bare character is
on offer there ([SCREEN-14](sessions-screen.md#SCREEN-14)).

**The screen names the chord that answers.** `?` lists the keys from the one place they are written
down (INPUT-13), and the rows above are asked of the chord in force rather than spelled out
there. So is every other line that names one: the row saying what brings a stashed line back
(INPUT-17), the border while an older prompt is being walked back to (INPUT-31), the keys under the
search (INPUT-19), the last row of the info panel's plan ([PANEL-10](info-panel.md#PANEL-10)), the hint saying there is something to watch, the note left where a picture on the
clipboard needs a key of its own, and the scroller's way out
([SCROLL-7](scroller.md#SCROLL-7)). A translated line names the chord by taking it as an argument, so
no catalog has to be revisited when a default moves. Where a clause of this spec or another names one
of the chords above, it names the default.

**Why.** A list is worth having only where it is right, and a person reads it at the moment a key
they pressed did nothing. Keeping a second copy for the defaults is the same list twice: the copy
`?` was drawn from had already stopped saying that Ctrl-S searches as well (INPUT-31), and nothing
on the screen would have shown it. The scroller's way out named Ctrl-C in the keys and again in the
meaning beside them, which reads as two different presses. A sentence with the chord written into it
is worse than either, because the words around it are the reason somebody believes it.

`verified-by: bravebot_tui::keybindings::parses_hyphen_and_plus_delimiters`
`verified-by: bravebot_tui::keybindings::reserved_keys_are_rejected`
`verified-by: bravebot_tui::keybindings::a_key_the_box_already_answers_is_not_on_offer`
`verified-by: bravebot_tui::keybindings::a_chord_carrying_ctrl_or_alt_is_on_offer`
`verified-by: bravebot_tui::app::tests::input_keys::a_settings_file_cannot_take_a_letter_away_from_typing`
`verified-by: bravebot_tui::keybindings::invalid_chord_falls_back_to_default`
`verified-by: bravebot_tui::keybindings::conflicting_chords_fall_back_to_defaults`
`verified-by: bravebot_tui::keybindings::no_two_actions_are_left_on_one_chord`
`verified-by: bravebot_tui::keybindings::two_actions_can_trade_chords`
`verified-by: bravebot_tui::keybindings::a_chord_on_escape_is_given_up_where_the_terminal_cannot_send_it`
`verified-by: bravebot_tui::keybindings::a_terminal_that_cannot_disambiguate_keeps_every_chord_but_one_on_escape`
`verified-by: bravebot_tui::keybindings::the_chord_a_terminal_cannot_send_is_said_with_the_key_it_stayed_on`
`verified-by: bravebot_tui::app::tests::input_keys::a_chord_on_escape_is_dropped_and_said_where_the_terminal_cannot_send_it`
`verified-by: bravebot_tui::app::tests::input_keys::two_chords_the_terminal_cannot_send_are_said_in_one_line_with_a_count`
`verified-by: bravebot_tui::app::tests::input_keys::a_chord_on_escape_stands_unsaid_where_the_terminal_sends_it`
`verified-by: bravebot_tui::app::tests::input_keys::stash_moved_onto_alt_escape_stashes_instead_of_clearing_the_box`
`verified-by: bravebot_tui::app::tests::input_keys::undo_moved_onto_ctrl_escape_fires_instead_of_clearing_the_box`
`verified-by: bravebot_tui::app::tests::input_keys::stash_moved_onto_alt_escape_stashes_the_enhancement_instead_of_restoring_the_draft`
`verified-by: bravebot_tui::keybindings::unknown_actions_in_map_are_ignored`
`verified-by: bravebot_tui::keybindings::custom_chords_override_defaults`
`verified-by: bravebot_tui::keybindings::the_background_chord_is_ctrl_b_and_can_be_moved`
`verified-by: bravebot_tui::keybindings::the_scope_chord_is_ctrl_n_and_can_be_moved`
`verified-by: bravebot_tui::keybindings::the_suspend_chord_is_ctrl_z_and_can_be_moved`
`verified-by: bravebot_tui::keybindings::a_chord_contested_with_suspend_is_given_up_by_the_request`
`verified-by: bravebot_tui::keybindings::the_enhance_chord_is_ctrl_p_and_can_be_moved`
`verified-by: bravebot_tui::keybindings::the_outputs_chord_is_alt_l_and_can_be_moved_but_not_onto_another_actions_chord`
`verified-by: bravebot_tui::keybindings::the_todos_chord_is_alt_a_and_can_be_moved`
`verified-by: bravebot_tui::keybindings::another_action_cannot_take_the_todos_chord_and_the_todos_action_cannot_take_another`
`verified-by: bravebot_tui::keybindings::the_peek_chord_is_alt_v_and_can_be_moved`
`verified-by: bravebot_tui::keybindings::another_action_cannot_take_the_peek_chord_and_the_peek_action_cannot_take_another`
`verified-by: bravebot_tui::app::tests::peeking::the_key_opens_the_viewer_with_the_caret_on_a_marker`
`verified-by: bravebot_tui::app::tests::peeking::the_key_does_nothing_with_the_caret_off_a_marker`
`verified-by: bravebot_tui::app::tests::commands_other::the_todos_key_prints_the_plan_as_the_command_does`
`verified-by: bravebot_tui::app::tests::input_keys::the_todos_key_prints_nothing_in_the_files_state`
`verified-by: bravebot_tui::app::tests::input_keys::a_mode_that_types_letters_reads_the_todos_key_as_the_letter`
`verified-by: bravebot_tui::model_prompt::an_alt_chord_narrows_the_list_as_the_letter_it_carries`
`verified-by: bravebot_tui::keybindings::the_panes_chord_is_alt_p_and_can_be_moved`
`verified-by: bravebot_tui::keybindings::the_panes_chord_is_contested_like_every_other`
`verified-by: bravebot_tui::app::layout_tests::the_shortcut_list_names_the_panes_chord_in_the_bots_layout`
`verified-by: bravebot_config::settings::a_keybindings_block_is_read_from_settings`
`verified-by: bravebot_config::settings::a_keybindings_entry_that_is_not_a_chord_is_dropped`
`verified-by: bravebot_config::settings::a_project_layer_overrides_keybindings_per_name`
`verified-by: bravebot_config::settings::a_local_layer_overrides_project_and_global_keybindings`
`verified-by: bravebot_tui::render::tests::the_shortcut_list_reflects_custom_keybindings`
`verified-by: bravebot_tui::render::tests::the_shortcut_list_names_the_scope_chord`
`verified-by: bravebot_tui::render::tests::the_shortcut_list_names_the_todos_chord`
`verified-by: bravebot_tui::render::tests::the_stashed_line_names_the_custom_stash_chord`
`verified-by: bravebot_tui::render::tests::the_help_names_the_chord_the_scroller_was_opened_with`
`verified-by: bravebot_tui::render::tests::the_help_names_every_key_that_closes_the_scroller`
`verified-by: bravebot_tui::render::tests::how_to_search_the_prompts_is_said_where_somebody_would_look`
`verified-by: bravebot_tui::history_search::the_keys_under_the_search_name_the_chord_that_narrows_it`
`verified-by: bravebot_tui::render::tests::the_row_that_says_what_the_turn_is_doing_leaves_the_key_to_the_hint_line`
`verified-by: bravebot_tui::render::tests::a_picture_on_the_clipboard_says_which_key_carries_it`
`verified-by: bravebot_tui::app::tests::input_history_and_box::a_moved_chord_is_read_inside_the_search_it_opened`
`verified-by: bravebot_tui::app::tests::watching::a_moved_chord_leaves_the_view_it_opened`
`verified-by: bravebot_tui::app::tests::watching::the_chord_an_action_was_moved_off_does_nothing_inside_the_view`
`verified-by: bravebot_tui::app::tests::watching::a_chord_moved_onto_a_key_the_view_reads_is_not_that_key`
`verified-by: bravebot_tui::app::tests::watching::a_letter_held_with_any_other_modifier_is_not_that_letter`
`verified-by: bravebot_tui::app::tests::watching::the_keys_the_view_reads_with_a_modifier_held_still_answer`
`verified-by: bravebot_tui::app::tests::input_keys::custom_keybindings_route_actions_and_old_chords_are_ignored`
`verified-by: bravebot_tui::app::tests::input_keys::custom_keybindings_work_while_a_turn_runs`
`verified-by: bravebot_tui::app::tests::input_keys::vi_mode_search_prompts_uses_configured_history_chord`
`verified-by: bravebot_tui::app::tests::input_keys::configured_keybinding_overrides_readline_editing`
`verified-by: bravebot_tui::app::tests::input_keys::ctrl_alt_c_and_ctrl_alt_d_are_not_the_chords_that_stop_and_leave`

<a id="INPUT-33"></a>
### INPUT-33: a session takes the terminal for its length, and gives every part of it back

Starting a session in the interface that draws puts the terminal in raw mode and moves it to a
screen of its own, so what was in the terminal beforehand is untouched and is back on the screen
afterwards. A session in lines ([cli.md](cli.md)) takes none of what follows, and this
clause is about the one that draws. With that screen the
session asks for mouse reporting of the buttons, the wheel and motion with a button held and with
none, in every terminal; bracketed paste; focus reporting; and, only where the terminal says it
understands the request, disambiguated keys. A terminal that sends no motion with no button held shows
no target under the pointer and loses nothing else. The mouse modes are written in one run: the three
tracking modes, 1000, 1002 and 1003 in that order, then the forms of coordinates, 1015 and 1006, of
which 1006 names a column or a row past 223 ([MOUSE-53](mouse.md#MOUSE-53)). They are given back in
the reverse order before the screen is left.

Every one of those is given back when the session ends, including when it ends by failing rather
than by being left, and again around each handover of the terminal to another program: the editor
a prompt is written in, the viewer a transcript is read in and the shell a stop leaves the terminal
to (INPUT-47) all get the terminal as it was found, and the same set is taken again on the way
back. The modes are given back before raw mode is left, and raw mode is left whether or not they
could be written, so a report of the pointer that arrives in between is not left for the shell to
echo.

**Why.** Each mode is asked for because something here cannot work without it. The wheel scrolls
the transcript only while the mouse is reported, and the position of the pointer with no button held
is what the target under it, and the shape the pointer is given over the info panel's border
([PANEL-6](info-panel.md#PANEL-6)), follow. A pointer crossing the window sends a position for each
cell. A burst of them is read as the last ([INPUT-49](#INPUT-49)) and a frame is asked for only when
the target under the pointer changes, so a pointer crossing the window costs one frame for each target
it crosses. The coordinates are asked for in the form that has no limit of 223, so a click at a column
past it is read as the cell it names. Bracketed paste is what stops a pasted prompt sending itself, since without it
the newline most clipboards carry arrives as Enter; it is also the only thing that says a paste came
off a clipboard at all, so where a terminal does not send those markers a paste arrives as bare keys
and nothing downstream can tell it from what a program wrote. Focus reporting is what makes the
clipboard
worth a look at the one moment a picture appears on it, rather than polled for ever. Disambiguated
keys are what make Shift-Enter arrive at all, a terminal otherwise sending the same byte however
Enter was pressed.

Giving them back is owed because none of them is this program's to keep. A mode left on outlives
the process: mouse reporting turns a later click into unreadable bytes, bracketed paste prints its
markers into whatever is typed next, and a keyboard enhancement pushed and never popped sits on a
stack the terminal keeps for every program after this one. The failing exit is the case that
matters most, since a terminal left in raw mode on a screen that is not its own is worse for the
person than whatever error put it there.

`verified-by: bravebot_tui::app::tests::input_terminal::a_session_draws_on_a_screen_of_its_own`
`verified-by: bravebot_tui::app::tests::input_terminal::every_mode_a_session_asks_for_is_given_back`
`verified-by: bravebot_tui::app::tests::input_terminal::a_pushed_keyboard_mode_is_popped_and_an_unpushed_one_is_not`
`verified-by: bravebot_tui::app::tests::mouse_controls::every_terminal_is_asked_to_report_the_pointer_and_ends_in_the_mode_that_reports_all_of_it`
`verified-by: bravebot_tui::app::tests::input_terminal::the_terminal_is_asked_for_sgr_with_the_tracking_modes_and_given_all_of_it_back_in_order`
`verified-by: bravebot_tui::app::tests::input_terminal::what_every_way_out_of_the_interface_writes_includes_every_mode_asked_for`
`verified-by: bravebot_tui::app::tests::input_terminal::the_modes_are_given_back_before_raw_mode_is_left_and_it_is_left_whatever_they_do`
`verified-by: bravebot_tui::app::tests::input_terminal::disambiguated_keys_are_asked_for_only_where_the_terminal_says_it_understands_them`
`verified-by: bravebot_tui::app::tests::input_terminal::raw_mode_is_entered_before_anything_is_written_and_the_takeover_ends_where_it_cannot_be`
`verified-by: bravebot_tui::app::tests::hangup::a_session_that_ends_by_failing_has_handed_the_terminal_back_and_says_how_it_failed`
`verified-by: bravebot_tui::app::tests::hangup::a_session_that_is_left_has_handed_the_terminal_back_and_returns_what_it_ended_with`
`verified-by: bravebot_tui::app::tests::hangup::where_the_session_failed_and_the_terminal_cannot_be_handed_back_that_failure_is_returned`
`verified-by: bravebot_tui::app::tests::handover::the_terminal_is_given_back_before_the_program_runs_and_taken_again_after_it`
`verified-by: bravebot_tui::app::tests::handover::the_terminal_is_taken_again_when_the_program_failed`
`verified-by: bravebot_tui::app::tests::handover::nothing_runs_after_a_terminal_that_could_not_be_given_back`
`verified-by: bravebot_tui::app::tests::handover::a_terminal_that_could_not_be_taken_again_is_returned_as_a_failure`
`verified-by: bravebot_tui::app::tests::handover::every_handover_goes_through_the_one_that_gives_back_and_takes_again`
`verified-by: bravebot_tui::app::tests::handover::every_handover_takes_the_terminal_again_with_the_mouse_choice_the_session_holds`
`verified-by: bravebot_cli::terminal_modes::the_editor_a_prompt_is_written_in_is_started_on_a_terminal_that_is_out_of_raw_mode`
`verified-by: bravebot_cli::terminal_modes::the_interface_that_draws_has_the_terminal_in_raw_mode_so_a_key_is_not_echoed`
`verified-by: bravebot_cli::terminal_modes::a_session_in_lines_takes_none_of_what_the_interface_that_draws_takes`

<a id="INPUT-34"></a>
### INPUT-34: what arrived together is not two presses

A terminal delivers one byte stream and says nothing about who wrote it, so a person at a keyboard and
a program holding the other end of the pty arrive identically and no reader can ask which it has.
**Nothing here tries.** Every event is delivered exactly as the terminal reported it, but for a pointer
position that another one waiting behind it supersedes ([INPUT-49](#INPUT-49)), and what is added is one
fact beside each: whether it was the whole of what was waiting, or arrived together with others.

One event waiting is what a person pressing a key looks like, since nothing fills the buffer between
one read and the next. Two or more were available at the same instant, so **no one of them is evidence
separate from the rest**, whatever they are: a key beside a resize is no more a separate press than two
keys are.

**A report of the mouse is not counted either.** The session is told where the pointer is with no
button held ([INPUT-33](#INPUT-33)), so a person moving the mouse as they press a key shares the read
with a position. Counted, it would refuse that key. A position, a click or a turn of the wheel is not a
key, and a run of keys, which is what the guards below ask about, is still a run with one among them:
two presses in a read are two whatever else the read holds. A report of the mouse is delivered exactly as
the terminal reported it.

**A key release is the tail of a press and not a second arrival.** A terminal may report one, and
Windows reports one for every keystroke, so there a press and the release of the same key land in one
read whenever the interface was busy longer than somebody held the key down. Counted, that would make
one keystroke look like two on a whole platform, and every guard below would refuse a press nobody
shared with anything. A release is still delivered exactly as the terminal reported it, since nothing
here withholds; it is only not counted, which it can afford to be because nothing answers one.

**What asks for it is anything that decides, and nothing else.** The rung that ends a session
([INPUT-4](#INPUT-4)), the question a session opens with ([PROMPT-7](prompting.md#PROMPT-7)), the
return that takes the line out of the box, and the key that suspends the session ([INPUT-47](#INPUT-47)).
Each of the first three grants or spends something a person cannot get back, and a program able to write
bytes at the terminal writes the key that does it: an editor typing a virtualenv activation ends its line
with a return, and taking that return sent a line nobody wrote to the planner. The last takes the
terminal from a person who did not ask for the shell, which one byte written at the terminal would
otherwise do. Every other reader answers the event it was given, exactly as before this existed, because
moving the caret or narrowing a list costs nothing if a program does it.

**The line stays where it is when the return is refused**, and the refusal is said. Words that vanish
leave somebody with no account of what happened, and a key that does nothing without a word reads as an
interface that has stopped answering. So the text can be read and then sent deliberately or cleared,
which is also why a program cannot make it look touched: an arrow and a return in one write are two
keys that arrived with each other, so neither is a press.

**Why it is one reader.** What arrived together can only be seen where the whole of it is visible. A
prompt reading the terminal itself takes the first key of a burst with nothing behind it and believes
it arrived alone, which is the fact this exists to get right, so every reader in the interface goes
through this one rather than calling the terminal.

**What this deliberately does not do.** It does not decide that a person's keystrokes were a program's.
A reader doing that is wrong about a fast typist behind a slow redraw, about tmux and about ssh, since
what lands in one read is decided by everything between the keyboard and this program rather than by
how fast anybody typed; and being wrong that way costs somebody their own line. Nothing is withheld,
reclassified or delayed. **So this does not stop a program that writes at the terminal from answering a
question**, and nothing here should be read as claiming it does: a question answered by a bare letter
is answered by a bare letter whoever wrote it. What it buys is the one distinction a terminal leaves
available, spent in the one place where a second press is the whole of what is being asked for.

`verified-by: bravebot_tui::input::the_queue_is_answered_before_the_terminal_and_in_arrival_order`
`verified-by: bravebot_tui::input::a_press_and_its_own_release_are_one_keystroke`
`verified-by: bravebot_tui::input::two_keystrokes_in_one_read_arrived_together`
`verified-by: bravebot_tui::input_alone::the_shipped_reader_says_whether_an_event_arrived_alone`
`verified-by: bravebot_tui::input::a_report_of_the_mouse_in_the_read_of_a_key_is_not_another_arrival`
`verified-by: bravebot_tui::input::keys_with_reports_of_the_mouse_among_them_are_still_a_run`
`verified-by: bravebot_tui::app::tests::input_terminal::what_the_reader_says_arrived_together_reaches_the_rung_that_leaves`
`verified-by: bravebot_tui::app::tests::input_keys::two_interrupts_that_arrived_together_do_not_end_the_session`
`verified-by: bravebot_tui::app::tests::input_keys::two_end_of_transmissions_that_arrived_together_do_not_end_the_session`
`verified-by: bravebot_tui::app::tests::input_keys::a_press_on_its_own_after_a_run_still_leaves`
`verified-by: bravebot_tui::app::tests::input_terminal::a_return_that_arrived_with_other_keys_does_not_send`
`verified-by: bravebot_tui::app::tests::input_terminal::every_refused_return_is_said_and_not_just_the_first`
`verified-by: bravebot_tui::app::tests::input_terminal::a_return_that_arrived_with_other_keys_is_not_queued_while_a_turn_runs`
`verified-by: bravebot_tui::app::tests::input_keys::a_refused_way_out_says_so`
`verified-by: bravebot_tui::app::tests::input_terminal::a_return_of_its_own_still_sends`
`verified-by: bravebot_tui::app::tests::input_terminal::a_program_cannot_send_its_own_line_with_an_arrow_and_a_return`
`verified-by: bravebot_tui::suspend_tests::a_ctrl_z_that_arrived_with_other_keys_does_not_suspend`

<a id="INPUT-35"></a>
### INPUT-35: a count in front of an instruction says how many

`1` to `9` begin a count and every digit after one continues it, so `0` is still the key for the
first column and is a digit only once a count has begun: `10l` is ten characters and `0` alone is
column one. A count in front of an operator and a count in front of its motion multiply, so `2d3w`
is `d6w`.

| What it counts | Keys |
|---|---|
| how many times over the motion is meant | every motion of [INPUT-26](#INPUT-26) but `%` and the ones below, and `;` and `,` |
| which row to go to | `G` and `gg`, and `_`, counting the caret's row as the first |
| which column to go to | `\|` |
| how many rows to move inside the input | `j` and `k`, which reach no history counted ([INPUT-27](#INPUT-27)) |
| how much of the extent the operator takes | `3dd`, `d3w`, `3x`, `3X`, `3~`, `3rx`, `3gUU`, `3>>` |
| how many copies, and how many rows end as one | `p`, `P`, `J` and `gJ`, where `3J` is three rows and `2J` is the bare key |
| how many the repeat is of, in place of the count recorded | `.` |
| how many changes back | `u` |

A counted motion moves the end of a selection as far as it moves a bare caret, so `v2j` marks three
rows out. A count in front of `%` is spent and the caret stays where it was, and so does the line
under `d2%`. The extents that name no quantity take no count, since there is no second end of the line
to reach, no second thing the keys named and no second selection: `3D`, `d3iw`, and a counted
operator or capital in VISUAL mode act on what the uncounted one would. The keys that open INSERT
mode take no count, and nor does `.` making one of them again: `3ix` and Escape types one `x`.

**The line bounds a count, and not the number typed.** Every counted motion stops at the first step
that moves nothing, so `999l` costs the length of a line, and an extent takes what there is, so
`9dd` on a two-row paragraph takes the two rows. `r` takes all of its count or nothing, so `5rx`
with two characters left changes neither ([INPUT-28](#INPUT-28)). `p` is the one that can ask for
more than the line holds, since a copy always goes somewhere: what bounds it is the cap the digits
are read up to, and nothing else. A digit typed past the cap leaves the count there.

**A counted change is one change and one step to undo.** A count is spent by the instruction it was
typed in front of, including one that means nothing, and it is abandoned by everything that abandons
an instruction still waiting for a key ([INPUT-24](#INPUT-24)). It is drawn beside the mode word
with the rest of that instruction, so three presses are `NORMAL 2d3`.

A digit a key is already waiting for is that key rather than a count: `f3` jumps to a `3`, and a
prefix with no instruction here swallows one the way it swallows a letter ([INPUT-23](#INPUT-23)).

**Why.** A count is how a vi user says how far, and it is the half of the grammar that makes the
motions worth having: `3j` and `d2w` are two of the first things such a person types. Without one
the digits were keys that did nothing, which reads as a box that has stopped answering.

Bounding by the line rather than by the number is what keeps that safe. A count is read before the
instruction it belongs to is known, so somebody leaning on a digit spells a number nothing on the
line can reach, and a box that walked it out one position at a time would stop answering for as long
as it took.

One change and one undo step is the rule an instruction already keeps ([INPUT-28](#INPUT-28)), read
against one the count made bigger. Carried out as one change per step, `3x` would take three presses
of `u` to put back what one instruction took.

A count in front of an opening key is spent because what vim does with it, type the text that many
times over, is a way of filling a file with rows, and a prompt that wants one word three times is
typed faster than it is counted.

`%` takes no count because in vi a count makes it a different key, the row that many hundredths of
the way through the file, and a prompt's handful of rows is what `G` already names. Read as more of
the same, `3%` would bounce between the two brackets and land on whichever the number happened to be
odd or even for.

The count is drawn for the reason a half-typed instruction is: it decides what the next letter does,
and a person who typed one by accident would otherwise find out from what the next letter did.

`verified-by: bravebot_tui::vim::a_digit_begins_a_count_only_where_it_is_not_zero`
`verified-by: bravebot_tui::vim::a_count_stops_growing_at_the_cap`
`verified-by: bravebot_tui::vim::a_digit_is_a_count_only_where_nothing_is_waiting_for_that_key`
`verified-by: bravebot_tui::vim::the_two_counts_of_an_instruction_multiply`
`verified-by: bravebot_tui::state::tests::a_count_repeats_a_motion`
`verified-by: bravebot_tui::state::tests::a_count_moves_the_end_of_the_selection`
`verified-by: bravebot_tui::state::tests::a_count_moves_the_caret_by_rows`
`verified-by: bravebot_tui::state::tests::a_count_stops_where_the_line_does`
`verified-by: bravebot_tui::state::tests::a_count_makes_the_input_motions_a_row`
`verified-by: bravebot_tui::state::tests::the_underscore_key_is_the_first_word_of_the_row_its_count_names`
`verified-by: bravebot_tui::state::tests::the_bar_key_is_the_column_its_count_names`
`verified-by: bravebot_tui::state::tests::a_counted_bracket_key_moves_nothing`
`verified-by: bravebot_tui::state::tests::the_bare_join_puts_nothing_where_the_newline_was`
`verified-by: bravebot_tui::state::tests::a_count_claims_the_row_keys_and_leaves_the_search_key`
`verified-by: bravebot_tui::state::tests::r_with_fewer_characters_left_than_its_count_changes_nothing`
`verified-by: bravebot_tui::state::tests::undo_goes_back_a_change_at_a_time`
`verified-by: bravebot_tui::state::tests::the_repeat_key_opens_again_and_types_again`
`verified-by: bravebot_tui::state::tests::an_extent_that_names_no_quantity_takes_no_count`

<a id="INPUT-36"></a>
### INPUT-36: Ctrl-Enter stops the turn and sends what is waiting, as one turn

Ctrl-Enter mid-turn takes the line out of the box exactly as Enter does ([INPUT-10](#INPUT-10)), and
then stops the turn in flight as Ctrl-C does ([INPUT-4](#INPUT-4)). What was waiting when it was
pressed goes once the turn has ended, and the prompts among it go as **one** turn, one to a line, in
the order they were typed. Over an empty box it does the second half alone.

**A turn of its own, with what a turn gets.** Routing is precommitted from all of them together, and
every file and picture each of them named goes with it, because this is a turn beginning rather than
words handed to one already running (INPUT-10). It sends what Up, Escape and Enter would have sent
([INPUT-18](#INPUT-18)), without the box in between. Nothing reaches the planner twice: none of them
is left where the turn it begins could take it again as an interjection.

**Only as far as the first line that is not a prompt.** A command or a command line waiting among
them keeps its place. The prompts ahead of it go together, it is carried out, and the prompts behind
it go together after it, so what was typed first still happens first. A command with no prompt ahead
of it is carried out as soon as the turn has stopped, which is reason enough to press the key.

**Only what was waiting when it was pressed.** A prompt queued afterwards, while the turn was still
stopping, was queued with Enter and waits for a turn of its own.

**Only a turn is stopped.** A compaction, a question asked aside with no turn running, a goal check and a manifest run are
not turns, so there the key queues the line as Enter does and stops nothing, and Escape is still the
key that stops one. With nothing waiting and nothing typed it stops nothing either, since there would
be nothing to send. Otherwise the stop is a stop like any other: a running loop
ends with it ([LOOP-11](loop.md#LOOP-11)), and a hurried turn that is itself stopped comes back to the
box whole, every prompt in it leaving the history as a single stopped prompt does.

**The offer is drawn beside the last waiting row.** While a turn runs with something waiting, and
only where the chord can arrive ([INPUT-5](#INPUT-5)), the mark under the last queued line says
`ctrl-enter to stop the turn and send now`. Not once a stop has been asked for, since the turn is
already stopping and what waits goes when it has. One offer for the whole queue, since the key sends
the whole queue, and dropped whole where the width will not hold it. The key list names it too
([INPUT-13](#INPUT-13)).

**Why.** A queued prompt waits for the answer being written, which is right while the person wants
that answer (INPUT-10). Once they have seen enough, having the queue go now took three keys and the
knowledge that Up takes the queue back. A stop that sent the prompts one at a time would begin a turn
for the first that the second was written to correct, so they go as one, which is what the person
would have typed had they known in advance.

`verified-by: bravebot_tui::app::tests::input_turn::ctrl_enter_queues_the_line_and_stops_the_turn_where_enter_only_queues`
`verified-by: bravebot_tui::app::tests::input_turn::ctrl_enter_stops_the_turn_in_flight_and_enter_does_not`
`verified-by: bravebot_tui::app::tests::input_turn::ctrl_enter_over_an_empty_box_sends_what_is_already_waiting`
`verified-by: bravebot_tui::app::tests::input_turn::ctrl_enter_with_nothing_to_send_leaves_the_turn_running`
`verified-by: bravebot_tui::app::tests::input_turn::ctrl_enter_during_a_single_request_only_queues`
`verified-by: bravebot_tui::app::tests::input_turn::what_ctrl_enter_hurried_goes_as_one_turn_once_the_turn_stops`
`verified-by: bravebot_tui::state::tests::hurried_prompts_go_as_one_turn_carrying_what_each_of_them_named`
`verified-by: bravebot_tui::state::tests::a_prompt_queued_after_the_hurry_waits_for_a_turn_of_its_own`
`verified-by: bravebot_tui::state::tests::a_command_between_hurried_prompts_keeps_its_place`
`verified-by: bravebot_tui::state::tests::there_is_nothing_to_hurry_without_a_turn_running_and_something_waiting`
`verified-by: bravebot_tui::state::tests::stopping_a_hurried_turn_forgets_every_prompt_in_it`
`verified-by: bravebot_tui::render::tests::the_offer_to_send_now_is_drawn_under_the_last_waiting_prompt`
`verified-by: bravebot_tui::render::tests::the_offer_to_send_now_is_dropped_whole_where_it_does_not_fit`
`verified-by: bravebot_tui::state::tests::the_offer_is_not_made_to_a_turn_already_stopping`
`verified-by: bravebot_tui::render::tests::the_list_names_the_chord_that_sends_what_is_queued`
`verified-by: bravebot_tui::state::tests::a_count_says_how_much_of_the_extent_an_operator_takes`
`verified-by: bravebot_tui::state::tests::a_counted_change_is_one_change_and_one_undo_step`
`verified-by: bravebot_tui::state::tests::a_count_in_front_of_the_repeat_key_replaces_the_recorded_one`
`verified-by: bravebot_tui::state::tests::a_count_is_how_many_copies_the_register_puts_back`
`verified-by: bravebot_tui::state::tests::a_count_is_how_many_rows_join`
`verified-by: bravebot_tui::state::tests::a_digit_a_waiting_key_asked_for_is_that_key`
`verified-by: bravebot_tui::state::tests::an_instruction_spends_the_count_typed_in_front_of_it`
`verified-by: bravebot_tui::state::tests::escape_abandons_a_count`
`verified-by: bravebot_tui::state::tests::the_count_is_part_of_what_the_hint_line_draws`
`verified-by: bravebot_tui::app::tests::input_turn::a_counted_row_key_never_reaches_the_prompt_history`
`verified-by: bravebot_tui::render::tests::the_hint_line_draws_the_count_in_front_of_an_instruction`

<a id="INPUT-37"></a>
### INPUT-37: `R` types over the line, and Backspace puts back what it took

`R` in NORMAL mode opens REPLACE mode, and the hint line says `REPLACE`. Each character typed there
takes the place of the one under the caret, and the caret moves past it; a letter is a letter, as it
is in INSERT. Where there is no one character to take the place of, the character goes in beside the
caret instead: at the end of a row, which it lengthens rather than eating the newline, and on a
marker, which stays whole ([INPUT-3](#INPUT-3)). A new line ([INPUT-2](#INPUT-2)) goes in beside as
well, breaking the row and taking nothing, and Enter sends as it does from INSERT.

Backspace takes back the last character typed and puts back the one it took the place of, as far back
as where `R` was pressed. Once the caret has moved off the end of what was typed, Backspace steps the
caret left and takes nothing. Ctrl-W and Ctrl-U are Backspace as far as the start of the word and of
the row. Escape goes back to NORMAL mode, while a turn runs as well ([INPUT-24](#INPUT-24)).

Everything typed between `R` and Escape is one change, and `u` puts the line back as it stood before
the first character. An `R` left with nothing typed is no change, so `u` after it still takes back the
change before. Any other edit of the line, such as a paste, Delete, or a line sent or recalled, ends
the change, and what is typed over after it is a change of its own that Backspace takes back alone.
`.` repeats none of it and does nothing after it ([INPUT-28](#INPUT-28)). A count in front of `R` is
spent and says nothing.

**Why.** `R` is how vi fixes a stretch of the same length without counting it out first, and in a box
that had no instruction for it the letters after it were read as instructions. Backspace taking back
only what was typed is vi's rule, and the reason for it: the mode is for typing over a line, and a key
that went on to eat the line the person came to would be INSERT's Backspace under another name. Ctrl-W
and Ctrl-U follow it for that reason, as they do in vim. A marker is typed beside rather than over
because a marker with its first bracket gone names no attachment.

The change begins at the first character rather than at `R` because an `R` pressed and left would
otherwise be a change that changed nothing, and the next `u` would put back nothing. Another edit ends
it because the change is kept as the line it began on, and REPLACE mode outlives a prompt being sent:
typing on after one, `u` would put back what had already gone. vim repeats the
typing with `.` and types it over as many times as a count says. Neither is here, since what REPLACE
mode typed is not an instruction the session keeps; both are known costs.

`verified-by: bravebot_tui::vim::replace_mode_and_the_last_selection_have_keys_of_their_own`
`verified-by: bravebot_tui::vim::only_normal_and_visual_mode_take_letters_as_instructions`
`verified-by: bravebot_tui::state::tests::capital_r_types_each_character_in_place_of_the_one_under_the_caret`
`verified-by: bravebot_tui::state::tests::capital_r_past_the_end_of_a_row_adds_to_it`
`verified-by: bravebot_tui::state::tests::a_new_line_while_typing_over_breaks_the_row_without_taking_a_character`
`verified-by: bravebot_tui::state::tests::typing_over_a_marker_goes_in_beside_it`
`verified-by: bravebot_tui::state::tests::backspace_while_typing_over_puts_back_what_was_there`
`verified-by: bravebot_tui::state::tests::typing_over_is_one_change_to_undo_and_none_to_repeat`
`verified-by: bravebot_tui::state::tests::typing_over_a_line_that_arrived_whole_is_a_change_of_its_own`
`verified-by: bravebot_tui::state::tests::a_count_in_front_of_capital_r_is_spent`
`verified-by: bravebot_tui::state::tests::the_keys_that_delete_backwards_take_back_what_was_typed_over`
`verified-by: bravebot_tui::render::tests::the_hint_line_says_which_vi_mode_the_box_is_in`
`verified-by: bravebot_tui::app::tests::input_turn::the_two_paths_answer_the_same_set_of_keys`

<a id="INPUT-39"></a>
### INPUT-39: a line cleared with Escape or Ctrl-C comes back with Up

A line with something in it that Escape clears in the ordinary box, or that the first Ctrl-C rung
takes ([INPUT-4](#INPUT-4)), is kept as a draft. Up brings it back ahead of the newest sent prompt:
the first press puts it in the box with the caret at its end and sends nothing, and further presses
walk the sent prompts as before ([INPUT-18](#INPUT-18)). Down walks forward through it to the line
that was being typed. This holds when no prompt has been sent yet.

There is one draft. The next line cleared replaces it, and sending any prompt drops it. Bringing it
back does not remove it, so Up finds it again until one of those happens. A blank line is not kept.
A prompt walked back to is not kept either, since the history holds it already, and clearing it
leaves the draft as it was.

**The draft is the person's own typing, and not a sent prompt.** It is kept for the session only. It
is not written to the stored history, is not offered by the search ([INPUT-19](#INPUT-19)), is not
counted in the position the border of the box names ([SESSION-6](sessions.md#SESSION-6) is where
sent prompts are kept). With it in the box, Ctrl-S puts it away like any typed line,
where on a sent prompt it opens the search ([INPUT-31](#INPUT-31)). The words travel and the mode
does not, as for the stash ([INPUT-17](#INPUT-17)): a command cleared in the armed shell comes back
as words. A marker in it names what it named while that is still staged, and clearing leaves what is
staged where it was.

**Why.** Escape and Ctrl-C clear in one press, so one slip lost a paragraph with nothing to get it
back from. Claude Code keeps a cleared draft in the history for Up, after a second Escape. The single
press stays here, and recovery costs no press on the clear itself. Dropping the draft on a send is
what keeps it from outliving the thought it belonged to. The stash is a separate slot because it is
a line put away on purpose ([INPUT-17](#INPUT-17)).

`verified-by: bravebot_tui::app::tests::input_turn::escape_keeps_the_cleared_line_for_up`
`verified-by: bravebot_tui::app::tests::input_turn::ctrl_c_keeps_the_cleared_line_for_up`
`verified-by: bravebot_tui::app::tests::input_turn::a_second_clear_replaces_the_kept_draft`
`verified-by: bravebot_tui::app::tests::input_turn::sending_a_prompt_drops_the_kept_draft`
`verified-by: bravebot_tui::app::tests::input_turn::clearing_a_recalled_prompt_does_not_replace_the_draft`
`verified-by: bravebot_tui::app::tests::input_turn::clearing_an_empty_or_blank_line_keeps_no_draft`
`verified-by: bravebot_tui::app::tests::input_turn::the_kept_draft_is_not_a_candidate_for_the_search`
`verified-by: bravebot_tui::app::tests::input_turn::ctrl_s_on_the_recalled_draft_puts_it_away`
`verified-by: bravebot_tui::state::tests::what_a_cleared_line_named_is_named_again_when_the_draft_comes_back`
`verified-by: bravebot_tui::state::tests::the_caret_lands_at_the_end_of_a_recalled_draft`
`verified-by: bravebot_tui::state::tests::a_cleared_command_comes_back_as_words_and_not_as_a_command`
`verified-by: bravebot_tui::history::up_brings_the_draft_back_before_the_newest_prompt`
`verified-by: bravebot_tui::history::down_walks_forward_through_the_draft_to_the_typed_line`
`verified-by: bravebot_tui::history::a_draft_is_recalled_when_nothing_has_been_sent`
`verified-by: bravebot_tui::history::a_second_draft_replaces_the_first`
`verified-by: bravebot_tui::history::sending_drops_the_draft`
`verified-by: bravebot_tui::history::the_draft_is_not_a_stored_entry`
`verified-by: bravebot_tui::history::the_draft_has_no_position_in_the_list_of_sent_prompts`

<a id="INPUT-41"></a>
### INPUT-41: a change in the terminal's size is drawn without waiting for another event

While the box is idle, a change in the terminal's size draws a frame at the new size. The frame is
the one a terminal of that size would have drawn from the start, so the hint row and the status row
sit on the new bottom row, fitted to the new width. A burst of size changes from dragging a window
edge is coalesced into frames like any other burst of input, not drawn once per event.

**Why.** Without a frame on a size change, the idle loop draws nothing until a key arrives, so the
screen keeps the old size's layout, and the bottom row suffers most. Every other loop draws on each
pass, so only the idle loop needs this event.

`verified-by: bravebot_tui::app::tests::input_terminal::a_resize_while_the_box_is_idle_asks_for_a_frame`
`verified-by: bravebot_tui::render::tests::a_frame_drawn_after_a_resize_is_the_frame_of_a_terminal_that_size_from_the_start`

<a id="INPUT-43"></a>
### INPUT-43: an empty box may hold one suggested next prompt, which only Tab or Right takes

With the `suggestions` setting `true`, a turn that ended with a reply is followed by one request, to
the model `summaryModel` names where it names one, as [compaction.md](compaction.md) has it, and the session's own model
otherwise, over the exchange the planner already holds and with no tools. The request asks for the
prompt the person is most likely to type next. It is not made in plan mode, in an incognito
session, after a turn that failed or was stopped, or while a loop or a watch has a prompt to send.
It is made once per turn, without the box waiting for it.

What comes back is offered only if it holds 2 to 12 words, fewer than 100 characters and one line.
The driver counts and nothing else: it does not read what the words say, and an answer outside the
counts is not offered, rather than being cut to something the model did not write. Nothing is
offered where the answer is one the planner could not have held, which is an exchange that has met
something untrusted, as a handoff brief is not (see [sessions.md](sessions.md)). An offer is
drawn dimmed in the box where the invitation is, and only while the box is empty and the session
idle.

Tab or Right pressed bare moves the offer into the box as text, which the person edits and sends as
any line. Nothing sends it, and one that begins with `/` is words in the box until Enter is pressed
on it, as [commands.md](commands.md) has it. Any other key removes it and is then read as it always was. A modifier pressed alone
does not remove it. What the request cost is charged to the session and its trail kept, whether or
not the answer was offered.

Only a boolean `true` turns the setting on; a quoted `"true"` is absence, and the default is off,
because the request spends on every turn. A project or local settings file may state `false` and
cannot state `true`: its `true` is dropped, over the person's own `false` and over a person who
stated nothing, and `doctor` names the file ([BACKEND-24](backends.md#BACKEND-24)). The person's own
settings and the file `--settings` names are the only files that turn it on.

**Why.** The request is the driver's own words over the planner's own context, which holds no
untrusted content, and the answer is text a person must take and send themselves, so it decides
nothing. Counting is the only judgement the driver makes of it, which keeps this on the right side
of the rule that the driver does not branch on what a model wrote. Off by default because a spend
nobody asked for on each turn is the cost this setting exists to let a person choose.

`verified-by: bravebot_agent::aside::a_suggestion_is_offered_only_inside_its_counts`
`verified-by: bravebot_agent::aside::the_suggestion_limit_counts_characters_rather_than_bytes`
`verified-by: bravebot_agent::aside::a_suggestion_asks_its_own_question_and_leaves_the_exchange_alone`
`verified-by: bravebot_config::settings::only_a_boolean_turns_suggestions_on`
`verified-by: bravebot_config::settings::a_checkout_may_turn_suggestions_off_and_not_on`
`verified-by: bravebot_cli::doctor::a_checkout_suggestions_that_turns_them_on_is_reported_with_the_file`
`verified-by: bravebot_ui_bridge::settings::a_checkout_suggestions_turned_on_is_listed_as_ignored`
`verified-by: bravebot_tui::app::tests::backends_models::a_checkouts_suggestions_do_not_turn_the_session_on`
`verified-by: bravebot_tui::app::tests::input_turn::tab_and_right_move_the_suggestion_into_the_box_and_send_nothing`
`verified-by: bravebot_tui::app::tests::input_turn::a_suggestion_that_begins_with_a_slash_is_text_until_enter`
`verified-by: bravebot_tui::app::tests::input_turn::any_other_key_removes_the_suggestion_and_still_types`
`verified-by: bravebot_tui::app::tests::input_turn::a_modifier_on_its_own_leaves_the_suggestion_standing`
`verified-by: bravebot_tui::app::tests::input_turn::a_suggestion_is_offered_only_to_an_idle_empty_box_with_the_setting_on`
`verified-by: bravebot_tui::app::tests::input_turn::a_suggestion_is_asked_for_only_after_a_turn_that_answered`
`verified-by: bravebot_tui::app::tests::input_turn::a_suggestions_cost_is_charged_to_the_session`
`verified-by: bravebot_tui::app::tests::input_turn::a_suggestion_from_an_exchange_that_met_something_untrusted_is_not_offered`
`verified-by: bravebot_tui::app::tests::input_turn::an_answered_request_is_charged_recorded_and_offered`
`verified-by: bravebot_tui::app::tests::input_turn::an_answer_that_is_not_usable_is_still_charged_and_recorded`
`verified-by: bravebot_tui::app::tests::input_turn::a_request_not_yet_answered_is_waited_on`
`verified-by: bravebot_tui::app::tests::input_turn::a_worker_that_ends_without_answering_is_forgotten`
`verified-by: bravebot_tui::app::tests::input_turn::an_answer_that_arrives_after_typing_is_charged_and_not_offered`
`verified-by: bravebot_tui::app::tests::input_turn::no_request_is_made_where_the_setting_is_off_or_no_turn_answered`
`verified-by: bravebot_tui::render::tests::a_suggestion_is_drawn_in_the_empty_box_in_place_of_the_invitation`
`verified-by: bravebot_tui::render::tests::a_suggestion_is_dimmed_as_the_invitation_is`

<a id="INPUT-44"></a>
### INPUT-44: the ordinary box has an undo step too, one per edit and one for a run of typing

Ctrl-_ puts the line and the caret back as they stood before the last edit, as far back as a
thousand edits, the depth vi's own `u` keeps (INPUT-28). Backspace, Delete, Ctrl-W, Alt-D, Ctrl-U
and Ctrl-K each open a step before taking what they take, and a paste, a dropped file or a pasted
picture opens one before writing the marker or the stretch of text it writes, so one press of the
chord puts back the whole of what any of them took or wrote. Ctrl-Y opens a step before putting
text back, as do the presses above. A run of characters typed one after another is one step
rather than one per character, the first key of the run opening it and the rest sharing it, the
way everything typed in one vi INSERT session shares the step that session opened.

Sending the line, clearing it, putting it away, bringing it back, choosing the other style or
recalling an earlier prompt leaves nothing to undo, the way each already does for vi (INPUT-28): the
line in the box did not stand under any step still on the stack once one of these has run.

A marker a step puts back names its attachment again while that attachment is still staged, for the
reason INPUT-3 keeps a deleted marker's attachment staged at all: nothing takes it off until the line
is sent or cleared, so a step that puts the marker's text back is the whole of what has to happen.

Ctrl-_ reaches both styles rather than only the ordinary box's, since the stack it puts back a step
from is the one `u` already does. Pressed in vi's INSERT mode it reaches back past the session open
there to the last change already on the stack, without first pressing Escape to reach `u`, and the
session stays open in INSERT mode. What the session has typed since it opened is not itself on the
stack until Escape closes it (INPUT-28), so Ctrl-_ there does not reach it either, the same as `u`
could not reach it if INSERT read letters as anything but themselves. It carries no count, so one
press is one step back in either style, where a count in front of `u` asks vi for several. Ctrl-Z is
not used for it: that chord suspends the session (INPUT-47).

`undo` is one of the chords a settings file can move (INPUT-32), defaulting to `ctrl-_`, and
the `?` list shows it (INPUT-13). While it stands on that default, the chord also answers to Ctrl-7,
Ctrl-Shift-_, Ctrl-/ and Ctrl-Shift-/, the spellings a terminal reports for the same byte or the same
key by another name, so the key that undoes on a terminal reporting one answers on a terminal
reporting another. An alternate is read only where a settings file has not moved another action onto
that exact chord: moving `trail` onto `ctrl-/` takes the chord from undo, which goes on answering to
its remaining alternates and to its default.

A settings file that moves another action onto `ctrl-_` contests undo's default, so that request
gives way as every contested request does (INPUT-32), and the action keeps its own default instead.
Undo keeps `ctrl-_`, since nothing was asked of it to give up.

**Why.** With no step kept, one wrong key loses a paragraph for good, which Claude Code, Gemini CLI
and OpenCode each document a key against. Folding a run of typing into one step is what makes the
key worth having rather than one that only ever takes back the last character of a sentence somebody
has otherwise finished typing.

`verified-by: bravebot_tui::keybindings::the_undo_chord_is_ctrl_underscore_and_can_be_moved`
`verified-by: bravebot_tui::keybindings::every_spelling_a_terminal_sends_for_ctrl_underscore_answers_the_default`
`verified-by: bravebot_tui::state::tests::a_typing_run_in_the_ordinary_box_is_one_change_to_undo`
`verified-by: bravebot_tui::state::tests::ctrl_u_then_undo_restores_the_line_and_caret_in_the_ordinary_box`
`verified-by: bravebot_tui::state::tests::undo_after_a_send_has_nothing_to_restore_in_the_ordinary_box`
`verified-by: bravebot_tui::state::tests::undo_brings_back_a_deleted_marker_with_its_attachment`
`verified-by: bravebot_tui::app::tests::input_history_and_box::the_undo_chord_puts_back_what_a_delete_took`
`verified-by: bravebot_tui::app::tests::input_history_and_box::the_undo_chord_takes_back_a_whole_typing_run`
`verified-by: bravebot_tui::app::tests::input_history_and_box::the_undo_chord_leaves_the_next_run_able_to_open_its_own_step`
`verified-by: bravebot_tui::app::tests::input_vi::the_undo_chord_works_in_vi_insert_mode_without_leaving_it`
`verified-by: bravebot_tui::app::tests::input_history_and_box::the_undo_chord_works_while_a_turn_is_running`
`verified-by: bravebot_tui::state::tests::a_second_typing_run_after_undo_opens_its_own_step`
`verified-by: bravebot_tui::state::tests::typing_after_a_yank_opens_its_own_run`
`verified-by: bravebot_tui::state::tests::undo_after_clearing_has_nothing_to_restore_in_the_ordinary_box`
`verified-by: bravebot_tui::state::tests::undo_after_stashing_has_nothing_to_restore_in_the_ordinary_box`
`verified-by: bravebot_tui::state::tests::undo_after_a_style_switch_has_nothing_to_restore_in_the_ordinary_box`
`verified-by: bravebot_tui::state::tests::undo_after_recalling_history_has_nothing_to_restore_in_the_ordinary_box`
`verified-by: bravebot_tui::keybindings::an_alternate_spelling_given_to_another_action_no_longer_answers_undo`
`verified-by: bravebot_tui::keybindings::an_alternate_spelling_given_to_enhance_no_longer_answers_undo`
`verified-by: bravebot_tui::keybindings::a_block_written_before_undo_existed_that_named_ctrl_underscore_gives_it_up`

<a id="INPUT-45"></a>
### INPUT-45: a typed character is drawn as soon as it is handled, at a cost that does not grow with the conversation or the directory

A key, a paste or a focus change is drawn as soon as it has been handled, with no deferral behind
other queued events. Only a stream of pointer events or of size changes is coalesced, so a burst of
them is drawn once (INPUT-41).

Drawing a frame after a keystroke does no work in proportion to the length of the transcript. The
lines the entries are drawn as are kept until an entry, the width, the theme or the trail's
visibility changes, and only the rows on the screen are handed to the terminal. The reply still
arriving is drawn again only when its words change. What `@` and `/` offer is worked out once for
the line a key press leaves, however many callers ask, and a directory that has gone unchanged for
two seconds is listed once, not on every key.

**Why.** A frame that lays the whole conversation out again makes typing lag in proportion to the
length of the session, and listing a directory of many files on every key makes each key after an `@`
slow. A typed character is the one thing a person watches the screen for, so nothing that scales
with something else may stand between it and the screen.

`verified-by: bravebot_tui::input::only_a_stream_of_positions_or_sizes_is_an_event_a_frame_waits_out`
`verified-by: bravebot_tui::render::tests::a_keystroke_is_drawn_without_measuring_the_transcript_again`
`verified-by: bravebot_tui::render::tests::an_entry_edited_after_a_frame_is_drawn_as_edited`
`verified-by: bravebot_tui::render::tests::a_change_of_width_or_trail_is_not_answered_from_the_lines_kept_before_it`
`verified-by: bravebot_tui::render::tests::drawing_the_visible_slice_matches_wrapping_the_whole_transcript`
`verified-by: bravebot_mentions::lib::a_settled_directory_is_not_read_again_while_it_is_unchanged`
`verified-by: bravebot_mentions::lib::a_changed_or_recently_touched_directory_is_read_afresh`
`verified-by: bravebot_tui::references::the_callers_of_one_key_press_share_one_reading_of_the_directory`

<a id="INPUT-46"></a>
### INPUT-46: the desktop window sends Enter into the turn that is running, and queues only when asked

Enter in the message box while a turn runs sends the line into that turn, as [INPUT-10](#INPUT-10)
says for the terminal: the planner reads it at the turn's next round boundary, after the round's
calls have run, as the person's own words and under the routing the turn began with. The window
sends it with `turn.interject`, which takes the session, the words and optionally the target of the
turn it is for. The bridge answers `{ "accepted": true }` when the turn is running, is not being
stopped and asks between rounds, and `false` otherwise. A plan run asks nothing between rounds, so
it never accepts one.

A line `turn.interject` adds is cut in for a reply that is only thinking or a call being written,
as [INPUT-10](#INPUT-10) says for the terminal: the request in flight ends and goes out again with
the line in front of it, and a reply that is prose is left to finish.

The window draws the line under the box as sent to this turn. It is in the transcript only once the
bridge sends `turn.interjected`, at the moment the planner is given it, and lines are read in the
order they were sent. A line the bridge does not accept, and a line still unread when the turn
ends, becomes a turn of its own and goes at once, ahead of anything queued, even when a Stop has
paused the queue. A turn that failed for any other reason leaves the line in the queue it paused.

Alt+Enter, or **Queue for after**, holds the line for after the turn instead. That queue is the one
Stop pauses and **Resume** releases, and each message in it starts a turn of its own with the files
it names.

**What it carries is words.** A dropped file resolves to its name and a pasted picture to a
sentence saying it cannot be shown, as in [DROP-8](dropping.md#DROP-8). The window sends the line as
written with `files`, each a marker and a name, and `pictures`, each a marker, and the bridge puts
them into words with the same Rust functions the terminal does (`bravebot_filetype::markers`), so
the two front ends give the planner the same line. The main process forwards the session, the
target, the line and those names and markers of a `turn.interject` and nothing else, so no path,
file or picture reaches the running turn through it. A message with a file chosen by the attach button, and any
message sent while the bot's memory update runs, is queued instead.

**Why.** A correction such as "no, the other one" that is held until the turn ends arrives after
the work it was meant to prevent, and stopping the turn to deliver it sooner also pauses the queue.
Enter is the key a person presses to say something to the agent, and the terminal already gives it
this meaning.

`verified-by: bravebot_ui_bridge::interjecting::a_line_typed_while_a_round_runs_is_in_the_next_request`
`verified-by: bravebot_ui_bridge::interjecting::a_turn_that_is_stopping_or_over_does_not_take_a_line`
`verified-by: bravebot_ui_bridge::interjecting::a_blank_line_and_an_unknown_session_are_refused`
`verified-by: bravebot_ui_bridge::interjecting::markers_in_a_line_become_a_name_and_a_sentence_in_the_bridge`
`verified-by: bravebot_ui_bridge::interjecting::a_malformed_marker_list_is_refused`
`verified-by: bravebot_ui_bridge::interjecting::a_plan_run_does_not_take_a_line`
`verified-by: bravebot_filetype::markers::a_picture_becomes_a_sentence_naming_its_marker_and_the_reason`
`verified-by: bravebot_filetype::markers::a_dropped_file_becomes_its_name_and_text_around_it_is_kept`
`verified-by: bravebot_ui_bridge::interjection_tests::work_that_asks_nothing_between_rounds_takes_no_line`
`verified-by: bravebot_ui_bridge::interjection_tests::lines_are_read_in_the_order_they_were_typed`
`verified-by: bravebot_ui_bridge::interjection_tests::the_turns_confirmer_sees_a_line_as_it_is_added`
`verified-by: bravebot_agent::interjections::a_line_for_a_turn_that_is_not_reading_is_handed_back`
`verified-by: by-construction (the renderer and the main process are not crates this workspace compiles, so ui/scripts/interjecting.test.mjs drives the window's own event reducer with the bridge's events: a line is in the transcript only after turn.interjected and in the order it was sent, a line unread when the turn is done or stopped goes on past a paused queue, one left by a failed turn waits, a refused line returns to the head of the queue, the window names its markers and writes no words, a paperclip file or the memory update queues the line, and turn.interject forwards only its line and the names of its markers; make check-ui runs the test)`

<a id="INPUT-47"></a>
### INPUT-47: Ctrl-Z suspends the session to the shell and `fg` brings it back, on Unix

Ctrl-Z in the box stops the session and leaves the terminal to the shell that started it, until the
shell continues the session with `fg`. The session holds the terminal in raw mode, so the terminal
driver never turns the key into a stop, and the session sends the stop itself, to its whole process
group as the driver does. A session started in a pipeline or by a wrapper has other members in its
group, and a shell reports a job stopped only when every member of it has stopped.

The terminal goes to the shell as it is given back for an editor (INPUT-33): raw mode, the screen of
its own, mouse reporting, bracketed paste, focus reporting and the keyboard mode the session pushed
are all off before the process stops. When the shell continues it, the same set is asked for again
and the screen is cleared and drawn afresh. The stop changes nothing the session holds: the line, the
caret, what is attached to the line, what is waiting in the queue and the mode the box is in are as
they were. The press is a key like any other for what waits on the next one. It withdraws the offer to
leave ([INPUT-4](#INPUT-4)), so the first Ctrl-C after `fg` offers again and does not leave, it
abandons a half-typed vi instruction ([INPUT-24](#INPUT-24)), and it removes a suggested next prompt
([INPUT-43](#INPUT-43)).

A session the shell continues with `bg` is outside the terminal's foreground group. The terminal
stops it again at the first mode it sets, which the shell reports as stopped for terminal output, and
`fg` carries it on from there: the call that was stopped is made again, and the session does not end.

The key is the box's. It works at rest and while a turn runs, in either editing style and in shell
mode. The scroller, the search over prompts, a picker, the view of a delegate and the questions the
session puts to a person read their own keys and do nothing with it. A Ctrl-Z that arrived with other
keys in one read stops nothing, in the way a Ctrl-C that arrived so does not leave (INPUT-34): the
press is refused and said, and the line stays.

**A turn stops with the process.** Nothing it holds runs while the process is stopped, the time it
shows keeps counting, and it carries on when the process does. A command it started leads a process
group of its own ([run.md](tools/run.md)), which the stop does not reach: the command keeps running,
and what it prints waits in its pipe until the session reads it again, so a command that prints more
than the pipe holds waits as well.

`suspend` is a chord a settings file can move (INPUT-32), for a person whose terminal or multiplexer
answers Ctrl-Z itself, and the `?` list names the chord in force (INPUT-13). Windows has no stop to
send: the key does nothing there, the list does not name it, and a settings file has no `suspend` to
move.

**Why.** Raw mode is why the key does nothing otherwise, and a person who wants the shell for a moment
has to leave the session or open another terminal. Stopping keeps the session exactly where it is,
which leaving does not. Claude Code, Gemini CLI and OpenCode each stop on Ctrl-Z and continue with
`fg`. The signal goes to the group because a shell cannot tell that a job has stopped while one of its
members still runs. The refusal for a key that arrived with others is the one the rung that leaves
has, since one byte another program writes should not take the terminal from the person at it.

`verified-by: bravebot_tui::suspend_tests::ctrl_z_suspends_the_session_and_leaves_the_box_as_it_was`
`verified-by: bravebot_tui::suspend_tests::ctrl_z_suspends_while_a_turn_runs_and_leaves_the_box_as_it_was`
`verified-by: bravebot_tui::suspend_tests::ctrl_z_suspends_in_either_editing_style_and_in_shell_mode`
`verified-by: bravebot_tui::suspend_tests::a_ctrl_z_that_arrived_with_other_keys_does_not_suspend`
`verified-by: bravebot_tui::suspend_tests::a_mode_over_the_box_reads_ctrl_z_itself_and_does_not_suspend`
`verified-by: bravebot_tui::suspend_tests::a_working_loop_hands_the_stop_back_to_the_pump_that_holds_the_terminal`
`verified-by: bravebot_tui::app::tests::input_terminal::the_turns_key_reader_hands_ctrl_z_back_and_leaves_the_turn_running`
`verified-by: bravebot_tui::suspend_tests::the_offer_to_leave_does_not_survive_a_stop`
`verified-by: bravebot_tui::suspend_tests::stopping_reaches_the_group_and_returns_only_once_continued`
`verified-by: bravebot_tui::suspend_tests::the_terminal_is_given_back_before_the_stop_and_taken_again_after_it`
`verified-by: bravebot_tui::suspend_tests::a_call_a_stop_interrupted_is_made_again`
`verified-by: bravebot_tui::suspend_tests::a_call_that_failed_for_another_reason_is_not_made_again`
`verified-by: bravebot_tui::suspend_tests::a_terminal_that_cannot_be_given_back_is_not_stopped_over`
`verified-by: bravebot_tui::suspend_tests::the_suspend_chord_can_be_moved`
`verified-by: bravebot_tui::suspend_tests::the_suspend_chord_answers_on_keys_the_ladder_reads_whatever_is_held_with_them`
`verified-by: bravebot_tui::suspend_tests::a_moved_suspend_chord_takes_precedence_over_line_editing`
`verified-by: bravebot_tui::keybindings::the_suspend_chord_is_ctrl_z_and_can_be_moved`
`verified-by: bravebot_tui::keybindings::a_chord_contested_with_suspend_is_given_up_by_the_request`
`verified-by: bravebot_tui::keybindings::suspend_moved_onto_an_undo_spelling_takes_it_from_undo`
`verified-by: bravebot_tui::keybindings::where_nothing_suspends_ctrl_z_is_free_for_another_action`
`verified-by: bravebot_tui::render::tests::the_shortcut_list_names_the_suspend_chord`
`verified-by: bravebot_tui::app::tests::input_terminal::every_mode_a_session_asks_for_is_given_back`

<a id="INPUT-48"></a>
### INPUT-48: a key rewrites the line to be more specific, and the rewrite waits in the box for the person to edit

With a prompt in the box and no turn running, the enhance key makes one request, to the model the
session is using, over the exchange the planner already holds and with no tools. The request is the
line as written, a folded paste put back to its words, behind an instruction the driver writes: make
the message more specific and easier to act on, keep what was asked for, add no requirement, file
name or fact that neither the line nor the exchange gives, and write the message only. The exchange
is read and not changed, the request reads no file, and what it cost is charged to the session and
its trail kept. The box goes on taking what is typed while the request is out, and the keys that stop
a turn stop it and leave the line as it was ([INPUT-4](#INPUT-4)).

What comes back replaces the line in the box as text, and nothing is sent to a turn. The person edits
it, and Enter sends the line as a prompt whatever it begins with: a line a model wrote is not carried
out as a command, so a rewrite that begins with `/` is words. A `@` reference in it is text like any
other, names nothing while it is in the box, and is vouched for only by the Enter that sends the line,
as [naming-files.md](naming-files.md) has it.

Escape in the ordinary style, and Ctrl-C in either style, put back the line that was in the box
before the rewrite and keep the rewrite as the draft Up brings back, so an edit made to it is not
lost. The next press clears the line as it clears any. In vi's style Escape leaves INSERT as it does
everywhere. Enhancing a rewrite again keeps the first line as the one put back. Emptying the box, or
replacing its line by recalling a prompt or by taking it back from an editor, ends the enhancement,
and a line typed afterwards is an ordinary line.

The driver reads the answer for its length and for characters a terminal draws as nothing, and for
nothing else. It is offered only where the exchange has met nothing untrusted, because words written
over such an exchange are ones the planner could not have held ([sessions.md](sessions.md)), and
otherwise the person is told so and the line stays. An answer that is empty, or longer than 4000
characters, is not offered rather than cut to something the model did not write. Characters a
terminal draws as nothing are taken out of what is offered and counted, as they are from a paste
([pasting.md](pasting.md)). An answer is not written over a line the person has typed into since the
request went out, and says so.

The key does nothing for an empty box, in shell mode, and while a turn runs, since the exchange
belongs to the turn then (INPUT-9). For a line whose first word is a slash and a name, which is how a
command or a skill is written, for one holding a picture or a dropped file, which a rewrite of words
would lose, and for one longer than 4000 characters, which a rewrite could not be offered at, it says
so and leaves the line as written. A first word with a second slash in it is a path, and a line
beginning with one is a prompt. The key is one of the chords a settings file can move (INPUT-32), and
the `?` list shows it (INPUT-13).

**Why.** A prompt that says what is wanted, how done looks and which parts of the work it touches
gets a better turn than one that leaves the planner to ask, and the exchange already holds what is
known of those parts. The request is the driver's own words over the planner's own context, and the
answer lands where the person reads and edits it before it is anything a planner sees, so it decides
nothing. Counting is the only judgement the driver makes of it, which keeps this on the right side of
the rule that the driver does not branch on what a model wrote. Nothing is sent until Enter because
only the person can say whether the rewrite is what they meant, and the original comes back because a
key that could lose the line would not be safe to press. A key and not a command because a person
reaches for it with the line half written, where a command word would have to be typed in front of it.

`verified-by: bravebot_agent::aside::an_enhancement_is_offered_whole_or_not_at_all`
`verified-by: bravebot_agent::aside::the_enhancement_limit_counts_characters_rather_than_bytes`
`verified-by: bravebot_agent::aside::an_enhancement_asks_for_the_draft_over_the_exchange_and_leaves_it_alone`
`verified-by: bravebot_agent::aside::an_enhancement_carries_what_the_exchange_had_met`
`verified-by: bravebot_agent::aside::an_enhancement_is_told_to_rewrite_and_not_to_answer`
`verified-by: bravebot_agent::turn::an_enhancement_asks_for_the_draft_over_the_exchange_and_leaves_the_conversation_alone`
`verified-by: bravebot_agent::turn::an_enhancement_over_an_untrusted_exchange_is_not_offered_for_the_box`
`verified-by: bravebot_tui::keybindings::the_enhance_chord_is_ctrl_p_and_can_be_moved`
`verified-by: bravebot_tui::app::tests::input_keys::the_enhance_chord_asks_for_the_line_and_sends_nothing`
`verified-by: bravebot_tui::app::tests::input_keys::the_enhance_chord_has_nothing_to_rewrite_in_an_empty_box_or_a_shell_line`
`verified-by: bravebot_tui::app::tests::input_keys::a_line_written_like_a_command_or_a_skill_is_left_as_written_and_says_so`
`verified-by: bravebot_tui::app::tests::input_keys::a_prompt_that_starts_with_a_path_is_rewritten_like_any_other`
`verified-by: bravebot_tui::app::tests::input_keys::a_line_too_long_to_be_rewritten_is_left_as_written_and_says_so`
`verified-by: bravebot_tui::app::tests::input_keys::a_line_holding_a_picture_is_left_as_written_and_says_so`
`verified-by: bravebot_tui::app::tests::input_keys::a_folded_paste_goes_to_the_request_as_its_words`
`verified-by: bravebot_tui::app::tests::input_keys::a_moved_enhance_chord_enhances_and_the_old_one_does_not`
`verified-by: bravebot_tui::app::tests::input_keys::the_enhance_chord_answers_in_every_mode_of_vi_s_style`
`verified-by: bravebot_tui::app::tests::input_turn::the_enhance_chord_does_nothing_while_a_turn_runs`
`verified-by: bravebot_tui::app::tests::input_keys::an_enhancement_is_placed_in_the_box_and_nothing_is_sent`
`verified-by: bravebot_tui::app::tests::input_keys::escape_puts_back_what_was_written_and_the_next_escape_clears_it`
`verified-by: bravebot_tui::app::tests::input_keys::ctrl_c_puts_back_what_was_written_in_either_style`
`verified-by: bravebot_tui::app::tests::input_keys::enter_on_an_enhancement_sends_it_as_a_prompt_whatever_it_begins_with`
`verified-by: bravebot_tui::app::tests::input_keys::enter_on_an_enhancement_mid_turn_queues_it_as_a_prompt_and_never_as_a_command`
`verified-by: bravebot_tui::app::tests::input_keys::a_line_typed_after_the_enhancement_was_wiped_out_is_a_new_line`
`verified-by: bravebot_tui::app::tests::input_keys::enhancing_an_enhancement_still_puts_back_the_line_the_person_wrote`
`verified-by: bravebot_tui::app::tests::input_keys::an_enhancement_from_an_exchange_that_met_something_untrusted_is_not_offered`
`verified-by: bravebot_tui::app::tests::input_keys::an_enhancement_that_is_empty_or_too_long_is_not_offered_and_says_so`
`verified-by: bravebot_tui::app::tests::input_keys::an_enhancement_is_not_written_over_a_line_typed_since_the_request_went`
`verified-by: bravebot_tui::app::tests::input_keys::a_stopped_or_failed_request_leaves_the_line_and_says_so`
`verified-by: bravebot_tui::app::tests::input_keys::the_note_names_the_key_that_puts_the_line_back_in_each_style`
`verified-by: bravebot_tui::app::tests::input_keys::an_enhancements_cost_is_charged_to_the_session`
`verified-by: bravebot_tui::app::tests::input_keys::characters_that_draw_as_nothing_are_taken_out_of_an_enhancement_and_counted`
`verified-by: bravebot_tui::render::tests::the_shortcuts_name_the_enhance_chord_in_force`

<a id="INPUT-49"></a>
### INPUT-49: a burst of pointer positions is read as the last of it

A terminal told to report the pointer with no button held sends a position for each cell the pointer
crosses. The reader hands out such a position only when no other is waiting directly behind it, so a
burst of them is one event, the last, which says where the pointer is. A report with a button held, a
press, a release, a turn of the wheel, a key and every other event are handed out as the terminal
reported them, and a position is not dropped across any of them: a press that follows a position is
read at the place the pointer was then. The one handed out keeps the fact whether it arrived alone that
the terminal's read gave it, since that is a fact about the read ([INPUT-34](#INPUT-34)).

This is the one exception to every event being delivered as the terminal reported it. It withholds
nothing a person or a program decides with, since a position decides nothing and the next one says it
again.

**Why.** A position is asked what is under the pointer ([MOUSE-50](mouse.md#MOUSE-50)), and a
pointer crossing the window sends hundreds of them in the time it takes to draw one frame. The
earlier ones are answered with where the pointer was and are out of date before the screen could show
the answer, so handling each is work for nothing, while handling the last is all the screen needs.

`verified-by: bravebot_tui::input::a_burst_of_pointer_positions_is_read_as_the_last_of_it`
`verified-by: bravebot_tui::input::only_a_position_directly_behind_another_is_not_handed_out`
`verified-by: bravebot_tui::input::the_queue_is_answered_before_the_terminal_and_in_arrival_order`

<a id="INPUT-50"></a>
### INPUT-50: the desktop window rewrites its message box to be more specific, and the rewrite waits there to be edited

The window's message box has the control the terminal has as Ctrl-P ([INPUT-48](#INPUT-48)): a
button beside the attach button, and Ctrl+Shift+E (⌘⇧E on macOS) in the box. It sends
`session.enhance`, which takes the session and the draft and answers `{ "started": true }` at once,
and the answer comes later as an `enhance.done` event. The request is the one the terminal makes,
[`bravebot_agent::aside::Question::enhance`](../../crates/agent/src/aside.rs): the draft behind the
driver's instruction, over the exchange the planner already holds and with no tools. The exchange is
read and not changed, the request reads no file, and nothing is sent to a turn. What it cost is
charged to the session. `session.enhance.cancel` stops a request that is out, which the window offers
as **Stop** and as Escape, and closing the session stops it too.

`enhance.done` carries a `status`. `ready` carries `text`, the rewrite, and `removed`, how many
characters that draw as nothing were taken out of it ([pasting.md](pasting.md)); `untrusted` offers
nothing, because the exchange has met something the planner would not be shown, so words written
over it are ones the planner could not have held; `unusable` is an answer that is empty or longer
than 4000 characters, offered rather than cut to something the model did not write; `stopped`; and
`failed` with the sentence the failure gives. The bridge reads the answer for its length and for
those characters and for nothing else, and the window reads nothing of it at all.

A `ready` rewrite replaces the draft as text, and the person edits it and sends it as they send any
message. It is written only over the line it was asked for: a draft changed since the request went
out is left alone and the window says so. Escape in the box, or **Put back mine** on the note, puts
back the line the person wrote, and enhancing a rewrite again keeps the first line as the one put
back. Emptying the box, which sending does, ends the rewrite, so a later Escape means what it meant
before. Where nothing was offered the draft is as written and the note says why.

The request is refused while a turn runs, since the exchange belongs to the turn then, for an empty
draft and for one longer than 4000 characters. The window leaves a draft that names an attached
picture, a dropped file or a picked bot as written, because a rewrite of words would lose the marker
that stands for it, and it says so. A draft that begins with a slash and a name is not special here:
the window sends such a line as a prompt.

**Known costs.** The characters taken out of a rewrite are every one that
[`bravebot_core::invisible::draws_as_nothing`](../../crates/core/src/invisible.rs) names, joiners and
variation selectors included, where a terminal's paste keeps the ones a script or an emoji sequence is
written with, so a rewrite with an emoji joined by a zero-width joiner comes back as separate emoji.

**Why.** A prompt typed in a hurry leaves the planner to guess the file, the function and what done
looks like, and the terminal already helps with that. The window sends the same request through the
bridge so that both front ends share the one Rust implementation, and puts the answer where a person
reads and edits it, since a rewrite a model wrote is the person's message only once they send it.

`verified-by: bravebot_ui_bridge::enhance::a_rewrite_the_exchange_kept_is_offered`
`verified-by: bravebot_ui_bridge::enhance::a_rewrite_the_exchange_did_not_keep_is_withheld`
`verified-by: bravebot_ui_bridge::enhance::a_rewrite_that_is_empty_or_too_long_is_not_offered`
`verified-by: bravebot_ui_bridge::enhance::characters_that_draw_as_nothing_are_taken_out_and_counted`
`verified-by: bravebot_ui_bridge::enhance::a_stopped_request_is_not_a_failure`
`verified-by: bravebot_ui_bridge::enhance::what_a_withheld_answer_cost_is_reported`
`verified-by: bravebot_ui_bridge::enhance::a_draft_with_nothing_in_it_or_too_much_is_refused_before_a_request`
`verified-by: bravebot_ui_bridge::enhancing::a_draft_is_rewritten_over_the_exchange_with_no_tools_and_no_turn`
`verified-by: bravebot_ui_bridge::enhancing::a_rewrite_is_not_added_to_the_exchange`
`verified-by: bravebot_ui_bridge::enhancing::a_draft_with_nothing_in_it_or_too_much_asks_nothing_of_the_service`
`verified-by: bravebot_ui_bridge::enhancing::a_running_turn_refuses_a_rewrite_and_asks_nothing_of_the_service`
`verified-by: bravebot_ui_bridge::enhancing::cancelling_a_rewrite_that_is_out_ends_it_as_stopped`
`verified-by: by-construction (the renderer is not a crate this workspace compiles, so ui/scripts/enhancing.test.mjs drives the window's own functions with the bridge's answers: a rewrite replaces only the line it was asked for and keeps that line to put back, a draft typed since is left alone, a second rewrite still puts back the first line, an answer that offers nothing leaves the box and says why, the box is refused for a staged marker, the one refusal the bridge cannot make, and emptying the box ends the rewrite; make check-ui runs the test)`

<a id="INPUT-51"></a>
### INPUT-51: a session ends when its terminal hangs up

A terminal that closes ends the session by the signal it sends. A session whose terminal is a pty it
was only handed as standard input and output, as a launcher or a test with no session of its own
hands one, is sent no signal when that pty closes, and reading the terminal then returns nothing for
ever. The interface that draws looks at its terminal twice a second, from a thread of its own
because the thread that reads does not come back from a terminal that has gone, and ends with status
129, which a shell reports for a program ended by SIGHUP, the first time the other end has closed.
The look begins before the terminal is taken, so the questions asked of it on the way in are
covered. The interface can find the closed terminal before the next look, when a write to it fails
on the way in or on the way out. It then looks at once, and on a hangup it ends with 129 without
writing anything more, since a write to the closed terminal from the cursor's restore or a
message on standard error would end the program with a panic. A key waiting to be read is not a
hangup, and nothing is looked at where standard input is not a terminal.

**Why.** crossterm takes a read of nothing for no event yet and reads again, so a session whose
terminal has gone spins at a core's worth of CPU for as long as it lives, and every other process on
the machine slows with it. Sessions left behind this way add up, one core each.

**Known costs.** The session ends as the signal ends it, without the cleanup of a normal exit.

`verified-by: bravebot_tui::hangup::a_terminal_that_is_idle_or_has_a_key_waiting_has_not_hung_up`
`verified-by: bravebot_tui::hangup::a_terminal_whose_other_end_closed_has_hung_up`
`verified-by: bravebot_tui::hangup::a_watch_calls_once_the_terminal_hangs_up_and_not_before`
`verified-by: bravebot_tui::app::tests::hangup::a_run_whose_terminal_cannot_be_handed_back_asks_whether_it_hung_up`
`verified-by: bravebot_cli::hangup::a_session_whose_terminal_closed_ends_with_the_status_of_a_hangup`
`verified-by: bravebot_cli::hangup::a_session_whose_terminal_closed_while_it_wrote_ends_with_the_status_of_a_hangup`

<a id="INPUT-52"></a>
### INPUT-52: keys typed while the terminal is asked about itself at startup are kept, in order

Before its first frame the interface that draws asks the terminal about its background, its keys
and its graphics, and reads the answers off the tty. A byte read there that is not part of an
answer is a key typed meanwhile. It is handed to the event reader ahead of anything still on the
tty, so it reaches the session in the order it was typed. On Windows only the graphics question
reads the console, and it reads input records instead of bytes; a record that is not part of an
answer is handed to the event reader the same way. A byte that is part of no event, such
as a sequence an answer cut short, is counted, and where any was the session says so in a note
before the first prompt. Keys handed back in one read arrived together
([INPUT-34](#INPUT-34)), so a `y` among them does not answer the question a session opens with;
the row above that question's keys says they were refused, and they are carried to the box. A
terminal that answered no question about its keys within 500 ms is not asked about its graphics,
and the graphics question waits at most 500 ms for an answer.

**Why.** A key read by these questions and not handed back is lost without a word, and on a
terminal that answers nothing, such as a pty with nobody behind it, a driver or a slow ssh link,
the questions hold the first frame for as long as they wait.

`verified-by: bravebot_tui::input::keys_a_startup_query_read_are_handed_to_the_event_reader_in_order`
`verified-by: bravebot_tui::input::records_a_startup_query_read_are_handed_to_the_event_reader_in_order`
`verified-by: bravebot_tui::app::tests::startup_input::a_session_that_lost_keys_typed_at_startup_says_so_on_the_screen`
`verified-by: bravebot_tui::theme::keys_read_around_the_background_reply_are_kept_in_order`
`verified-by: bravebot_tui::theme::keys_read_while_no_background_reply_comes_are_kept`
`verified-by: bravebot_tui::preview::keys_read_around_the_picker_replies_are_kept_in_order`
`verified-by: bravebot_tui::preview::keys_read_when_no_picker_reply_comes_are_all_kept`
`verified-by: bravebot_tui::preview::console_records_read_around_the_picker_replies_are_kept_in_order`
`verified-by: bravebot_tui::preview::console_records_read_when_no_picker_reply_comes_are_all_kept`
`verified-by: bravebot_tui::preview::a_terminal_that_answered_nothing_is_not_asked_about_graphics`
`verified-by: bravebot_tui::preview::the_graphics_query_waits_no_longer_than_the_keyboard_query`
`verified-by: bravebot_tui::trust_prompt::the_loop_says_when_it_refused_keys_that_arrived_together`
`verified-by: bravebot_cli::startup_queries::an_unanswered_keyboard_query_is_not_waited_on_for_two_seconds`

<a id="INPUT-53"></a>
### INPUT-53: the first bytes of a sequence do not hold the interface in a read of the terminal

A read of the terminal that completes no event, such as the first two bytes of `ESC [`, goes back
to waiting with the timeout the caller of `input::poll` gave, and reads again only where more input
is already waiting. The interface therefore draws, handles a change of the window's size and reads
its next key while the rest of a sequence is still to arrive, which a terminal writing slowly, as an
ssh link does, makes ordinary.

**Why.** The terminal is a blocking descriptor, so a read with nothing waiting does not return
until the next byte arrives. A read loop that reads again after a read that completes no event, as
the published crossterm does, stays in that read past the caller's timeout: nothing is drawn and a
resize is ignored until the person types the rest of the sequence, seconds later or never.

**Known costs.** One extra `ioctl(2)` on the terminal after each read that completed no event.

`verified-by: bravebot_cli::partial_sequence::a_window_resized_while_half_a_sequence_is_waiting_is_drawn_again`

<a id="INPUT-54"></a>
### INPUT-54: a reply to a start-up query that arrives late is not typed into the input box

A terminal can answer a start-up query after the wait for it has ended, so the answer arrives
among the keys. An application program command, which is the bytes from `ESC _` to the next
`ESC \` and is how a terminal answers the graphics query (`ESC _ G i=31;OK ESC \`), is read as no
event, however many reads it arrives in, and the keys after it are read as typed. `ESC _` alone,
with nothing after it, is still the key Alt+_. A command with no `ESC \` within 4096 bytes is read
as the key Alt+_ followed by each byte after `ESC _` as a key, none of them lost, so that one that
never ends cannot take the typing that follows. This holds whether the bytes arrive in one read or
many. The same holds for bytes handed back to the event reader by a start-up query, and they are
not counted as lost.

**Why.** The published crossterm parser reads `ESC _` as Alt held with the next key, so a late
reply was typed into the input box as `_Gi=31;OK` and a backslash. The waits are bounded to keep
the first frame from waiting on a slow terminal, so a late answer cannot be ruled out.

**Known costs.** A terminal that sends a command ending in another way, such as the 8-bit string
terminator, is still read as keys. The parser rescans a waiting command from its start on each
byte, which the 4096 byte bound keeps small.

`verified-by: bravebot_tui::input::a_late_reply_to_the_graphics_query_makes_no_keys`
`verified-by: bravebot_tui::input::keys_typed_after_a_late_reply_to_the_graphics_query_are_read_in_order`

<a id="INPUT-55"></a>
### INPUT-55: Tip of the Day is shown by default on startup and controlled by `tipOfTheDay`

When `tipOfTheDay` is absent or `true` in `~/.bravebot/settings.json`, the terminal opening screen
and the desktop welcome screen show one curated feature tip per UTC day (with an optional
documentation URL). Only the person's own home settings file decides `tipOfTheDay`; a checkout's
settings file cannot override it ([backends.md](backends.md)). Tip titles and bodies are resolved
from the active message catalog ([localization.md](localization.md)). A person may turn tips on or
off from `/config` in the terminal or from General Settings and the welcome card in the desktop
window through `tip_of_the_day.get` and `tip_of_the_day.set`, which are local-window bridge methods
denied to remote host clients. When the settings file cannot be written, the terminal notes that
the change applies only to the current session and the desktop bridge reports `saved: false`.

`verified-by: bravebot_config::tip_of_the_day::default_is_enabled_and_explicit_false_disables`
`verified-by: bravebot_config::tip_of_the_day::daily_rotation_advances_once_per_utc_day_and_wraps`
`verified-by: bravebot_config::settings::tip_of_the_day_home_layer_cannot_be_overridden_by_a_checkout`
`verified-by: bravebot_i18n::tips::every_tip_has_non_empty_localized_title_and_body`
`verified-by: bravebot_tui::logo::tip_of_the_day_renders_title_body_and_optional_doc_url`
`verified-by: bravebot_tui::render::transcript::the_opening_screen_shows_tip_of_the_day_when_on_and_omits_it_when_off`
`verified-by: bravebot_tui::app::tests::pickers::picking_tip_of_the_day_in_config_updates_session_and_opening_screen`
`verified-by: bravebot_tui::incognito::picking_tip_of_the_day_when_save_fails_notes_session_only_and_hides_tip`
`verified-by: bravebot_tui::persist::picking_tip_of_the_day_in_config_writes_the_settings_file`
`verified-by: bravebot_tui::persist::picking_tip_of_the_day_when_the_settings_file_cannot_be_written_applies_to_this_session_only`
`verified-by: bravebot_ui_bridge::tip_of_the_day::defaults_to_enabled_with_catalog_and_persists_toggle`
`verified-by: bravebot_ui_bridge::tip_of_the_day::pre_upgrade_settings_default_to_enabled_and_preserve_existing_keys`
`verified-by: bravebot_ui_bridge::tip_of_the_day::unwritable_settings_file_reports_unsaved`
`verified-by: bravebot_ui_bridge::host_process::the_tip_of_the_day_methods_are_refused_to_a_client_of_the_host`
`verified-by: by-construction (the renderer is not a crate this workspace compiles, so ui/scripts/tip-of-the-day.test.mjs asserts that Turn off tips on the welcome card hides it once the bridge kept the choice, restores it with the save error on saved: false or a rejected request, and sends one save per press; that General Settings off and on hide and restore the card without a relaunch; and that the main process allows both methods)`
