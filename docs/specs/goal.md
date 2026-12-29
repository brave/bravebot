---
id: GOAL
title: Working towards a condition
status: normative
governs:
  - crates/agent/src/goal.rs
  - crates/agent/src/preamble.rs
  - crates/agent/src/goal/standing.rs
  - crates/tui/src/goals.rs
  - crates/tui/src/app.rs
  - crates/tui/src/app/turns.rs
  - crates/tui/src/app/side_requests.rs
  - crates/tui/src/app/actions.rs
  - crates/tui/src/app/keys.rs
  - crates/tui/src/state.rs
  - crates/tui/src/state/queue.rs
  - crates/tui/src/state/entry.rs
  - crates/tui/src/command_table.rs
  - crates/ui-bridge/src/goal.rs
  - crates/ui-bridge/src/goal_tests.rs
  - crates/ui-bridge/src/bridge.rs
  - ui/src/shared/goal.ts
  - ui/src/renderer/use-goal.ts
  - ui/scripts/goal-command.test.mjs
guards:
  - symbol: Session::start_goal
  - symbol: Session::goal_not_met
  - symbol: Session::goal_judged
  - symbol: goal::assess
  - symbol: goal::read
documented-by: docs/website/docs/reference/commands.md
---

## Scope

`/goal`: one condition a person wrote, put to a judge when a turn ends, so the session carries on
until the condition holds. What the condition is, who decides whether it holds, what the driver may
do with that decision, and what ends a goal.

Not how a turn goes about it: what a turn is told about the condition is here, and the work itself
is a turn like any other. The judge is one request over a copy of the exchange, which is the shape
[watching.md](watching.md) describes for a question asked beside the work. That a `/` line is a
command at all, and that only a key press produces one, is [commands.md](commands.md).

`bravebot --goal` runs the same loop in a one-shot run, which [cli.md](cli.md) specifies.

**A delegate may have a goal of its own.** It is not this goal: a person's `/goal` is judged after
each turn of the session, and a delegate's is set by the planner's call or a definition and judged
each time that delegate would answer ([DELEGATE-70](delegation.md#DELEGATE-70)). It reuses the
judge, the three verdict words ([GOAL-4](#GOAL-4)), the driver's sentence that sends the work back
([GOAL-7](#GOAL-7)), the gate on reading a verdict ([GOAL-5](#GOAL-5)), the stop on rounds with no
tool call ([GOAL-20](#GOAL-20)) and the model of [GOAL-19](#GOAL-19). It differs in who sets it
(never the person typing, never the delegate), in its cap of five send-backs where the session's is
ten ([GOAL-9](#GOAL-9)), in that its rounds and its judge's tokens come inside the delegate's own
round and token bounds, and in that it has no pause and no `/goal` command.

**A goal never gets ahead of the person.** A prompt they queued while a turn ran is sent before the
judge is asked, so the condition is judged against an exchange holding everything they have said.

**The desktop app takes the same steps when the window asks for them.** The bridge holds the goal
for each open chat and never starts work nobody requested, and the window holds the queue. So once a
turn under a goal ends and the prompts the person queued are sent, the window sends
`session.goal.continue`. Where a check is due that request sends the check, and where the last
verdict was not met it sends the work back. A goal goes no further while no window asks. Both
methods, `session.goal` and `session.goal.continue`, are the window's alone: no host client or ACP
client may send them.

## What is judged

<a id="GOAL-1"></a>
### GOAL-1: the condition is the one the person typed, for as long as the goal stands

The argument to `/goal` is settled when Enter is pressed and is the condition every check is taken
against. Nothing a turn reads, writes, says or returns can add to it, edit it or replace it, and
there is no tool by which a planner may propose one. Only another `/goal` changes it.

**Why.** The condition is what decides when this session is allowed to stop. A turn that could
write its own would be a turn that decides when it has finished, and a turn that reached content an
attacker wrote would be handing that decision to them. The person endorsed a sentence, so that
sentence is what is judged.

`verified-by: bravebot_tui::app::tests::commands_words::the_goal_command_carries_the_whole_condition`
`verified-by: bravebot_agent::goal::the_condition_is_marked_as_one_rather_than_left_on_the_end_of_the_work`
`verified-by: bravebot_ui_bridge::allowlist::the_goal_command_is_denied_to_a_client_of_the_host`

<a id="GOAL-2"></a>
### GOAL-2: setting a goal starts no work

A goal is a condition and has no prompt, so arming one sends nothing and the session stays idle.
What it keeps going is whatever the person asks for next.

**Why.** There is no line here anybody endorsed. A condition is a description of the finished
state, and turning one into a first prompt would send a request the person did not write, phrased
by this program, about work it had guessed at.

`verified-by: bravebot_tui::state::tests::setting_a_goal_starts_no_turn`
`verified-by: bravebot_tui::app::tests::loops_and_goals::the_goal_command_sets_a_condition_without_sending_anything`
`verified-by: bravebot_ui_bridge::goal_tests::setting_a_goal_starts_no_turn_and_says_the_goal_changed`
`verified-by: by-construction (the desktop renderer is not a crate this workspace compiles, so ui/scripts/goal-command.test.mjs asserts that only /goal and /goal <condition> are the command, that exitOf routes the typed line to the goal and a longer word such as /goals to a prompt, and that the composer sends the line to session.goal before send, interject or the queue; make check-ui runs it)`

<a id="GOAL-3"></a>
### GOAL-3: the judge is a separate request, with no tools, over a copy of the exchange

The exchange is forked, the condition is put on the end of it, and one request goes out with no
tools offered and one round. The conversation itself is not written to, so the exchange the next
turn resumes is the one that was there before the check ran. The judge is told it has no tools and
that a condition about the state of the world holds only where the exchange shows it being
observed.

**Why the exchange rather than the last reply.** What was asked, what was run and what came back
are the only evidence there is, and a reply saying the work is done is a claim about them.

**Why no tools.** A judge that could run a command would be a turn, and it would be a turn whose
job is deciding whether turns stop. The one round is what leaves nothing for a reply to steer.

The request also carries the count of commands and writes since the goal was set
([GROUND-4](grounding.md#GROUND-4)).

`verified-by: bravebot_agent::turn::a_goal_check_reaches_the_model_and_comes_back_as_a_verdict`
`verified-by: bravebot_agent::goal::the_exchange_goes_out_with_the_condition`
`verified-by: bravebot_agent::goal::checking_leaves_the_exchange_the_length_it_was`
`verified-by: bravebot_agent::goal::the_judge_is_told_it_cannot_observe_anything_the_exchange_does_not_show`

## What a verdict is

<a id="GOAL-4"></a>
### GOAL-4: the verdict is the first line, matched whole against three words

`MET`, `NOT MET` or `IMPOSSIBLE`, alone on the first line, compared for equality ignoring ASCII
case. Everything after it is the reason. A first line that is anything else is not a verdict, and
no meaning is read out of the prose.

Equality rather than a prefix, so no ordering between the three is load-bearing and `NOT MET`
cannot be read as `MET`.

**Why not guess.** Reading a verdict out of a sentence nobody constrained would let the judge's
prose decide whether this session keeps working, and a sentence explaining that the condition is
*nearly* met would read as either answer depending on which words were searched for.

`verified-by: bravebot_agent::goal::a_first_line_of_met_is_the_condition_holding`
`verified-by: bravebot_agent::goal::a_first_line_of_not_met_carries_what_is_missing`
`verified-by: bravebot_agent::goal::a_first_line_of_impossible_carries_why`
`verified-by: bravebot_agent::goal::not_met_is_never_read_as_met`
`verified-by: bravebot_agent::goal::a_sentence_about_the_condition_is_not_a_verdict`
`verified-by: bravebot_agent::goal::a_first_line_that_only_begins_with_a_verdict_word_is_not_a_verdict`
`verified-by: bravebot_agent::goal::a_verdict_with_nothing_after_it_still_reads`

<a id="GOAL-5"></a>
### GOAL-5: the driver reads a verdict only where the planner could have held it

The judge's answer goes past the gate that decides what may be put in front of a planner. Where it
comes back quarantined, the driver does not read it, does not act on it, and the goal ends.

**Why this clause exists at all.** Acting on a verdict is a branch, and the driver does not take
branches from untrusted bytes. What makes the ordinary case sound is that the judge is given the
exchange the planner was given, and nothing untrusted is ever in that: quarantined content is a
reference, not the bytes. So the verdict is a function of trusted input and is labelled as one.

Where an exchange has met something untrusted, that reasoning stops holding and the gate is what
notices. It is not a case that arises today, because a context only becomes untrusted by resuming
one that already was. The gate is here so that a change letting untrusted bytes into an exchange
stops goals, rather than handing whoever wrote those bytes the sentence that decides whether this
program keeps working.

`verified-by: bravebot_agent::goal::the_check_carries_what_the_exchange_had_met`
`verified-by: bravebot_agent::turn::a_check_over_an_exchange_that_met_something_untrusted_comes_back_quarantined`
`verified-by: bravebot_tui::state::tests::only_a_condition_not_met_yet_carries_the_work_on_and_every_other_outcome_ends_the_goal`

<a id="GOAL-6"></a>
### GOAL-6: one verdict carries the work on, and every other outcome ends the goal

| What came back | What happens |
|---|---|
| the condition is not met yet | the work goes back for another turn, with the reason |
| the condition is met | the goal is over, and the reason is what the person is shown |
| the condition can never be met | the goal is over, and the reason says why |
| the first line was not a verdict | the goal is over |
| the answer may not be read | the goal is over |
| the request failed | the goal is over |

**Why the unreadable cases stop rather than retry.** A stopping condition nobody can read is not a
reason to keep a session working, and the failure this is built to have is a goal that ends early
rather than one that spends a budget on a judge that has stopped answering.

`verified-by: bravebot_tui::state::tests::only_a_condition_not_met_yet_carries_the_work_on_and_every_other_outcome_ends_the_goal`
`verified-by: bravebot_tui::state::tests::a_verdict_against_no_goal_sends_nothing`
`verified-by: bravebot_ui_bridge::goal_tests::a_goal_that_is_met_ends`

<a id="GOAL-7"></a>
### GOAL-7: the work goes back as the driver's own sentence, naming the condition

The prompt that carries the work on is written here, says that a stopping condition has not been
met, names the condition, and quotes the judge's reason inside it. The reason is never sent on its
own.

**Why.** A bare reason arriving as a user message reads as the person having typed it, and the
planner answers it as a fresh request. It has to know that a condition it did not choose is what is
holding the session open, or it treats the reason as the whole of the job.

The same condition and latest reason are carried into the first prompt of a session that `/handoff`
starts, as a marked snapshot the driver adds ([SESSION-34](sessions.md#SESSION-34)). It is added
when a goal is set, paused or stalled and the judge has given a reason (an empty one included), and
omitted with no goal or no reason yet. It does not arm a goal in the new session and changes no
state of the goal it was taken from.

`verified-by: bravebot_agent::goal::the_work_is_sent_back_with_the_condition_and_not_only_the_reason`
`verified-by: bravebot_agent::goal::work_sent_back_without_a_reason_says_nothing_about_one`
`verified-by: bravebot_tui::state::tests::a_goal_that_is_not_met_sends_the_work_back_with_the_condition_and_the_reason`
`verified-by: bravebot_ui_bridge::goal_tests::a_goal_not_met_sends_the_work_back_as_the_drivers_sentence_naming_no_file`
`verified-by: bravebot_agent::aside::the_condition_and_latest_reason_cross_exactly_and_before_the_next_goal`
`verified-by: bravebot_agent::aside::no_snapshot_is_made_without_a_goal_or_without_a_reason_and_the_prompt_is_unchanged`
`verified-by: bravebot_agent::aside::an_empty_reason_is_carried_as_the_reason`
`verified-by: bravebot_agent::aside::a_paused_or_stalled_goal_is_snapshotted_and_left_as_it_was`
`verified-by: by-construction (the desktop renderer is not a crate this workspace compiles, so ui/scripts/goal-command.test.mjs asserts that the prompt a goal.carried event announces is drawn as the driver's row and not as a line the person typed; make check-ui runs it)`

<a id="GOAL-8"></a>
### GOAL-8: a path named in that sentence vouches for nothing

`@path` in the prompt that carries the work on is prose. No file is opened by it and nothing about
it is treated as trusted context. The same words in a line the person typed still name a file, as
they always have.

**Why.** A keystroke is the whole of what makes `@path` an endorsement: the person read the name
and pressed Enter. The sentence a goal sends back is this program's, quoting a judge, so there is
no keystroke behind an `@` inside it. Reading one would let a model open a file wearing an
endorsement nobody gave, and it would do so on a path the person never saw.

`verified-by: bravebot_tui::app::tests::loops_and_goals::a_path_named_in_a_sentence_the_driver_wrote_vouches_for_nothing`
`verified-by: bravebot_tui::app::tests::loops_and_goals::a_path_named_in_a_line_the_person_queued_still_names_a_file`
`verified-by: bravebot_ui_bridge::goal_tests::a_goal_not_met_sends_the_work_back_as_the_drivers_sentence_naming_no_file`

## What ends one

<a id="GOAL-9"></a>
### GOAL-9: a goal sends the work back ten times and then gives up

The tenth round is the last, and the reason from it is kept so a goal that has given up can still
say what it kept hearing.

**Why a bound at all.** Every round is a whole turn with the conversation re-sent, and the
conversation is longer each time. Without this, a condition nobody can satisfy is a session that
spends until somebody notices, and the person who wrote a condition slightly wrong is the one who
pays for it.

`verified-by: bravebot_tui::goals::a_goal_stops_sending_the_work_back_once_its_rounds_are_spent`
`verified-by: bravebot_tui::goals::the_reason_from_the_round_that_gave_up_is_still_kept`
`verified-by: bravebot_tui::state::tests::a_goal_that_runs_out_of_rounds_stops_rather_than_sending_the_work_back_again`
`verified-by: bravebot_tui::state::tests::a_goal_that_gives_up_says_what_the_last_check_said`
`verified-by: bravebot_ui_bridge::goal_tests::the_eleventh_not_met_ends_the_goal_as_spent`
`verified-by: bravebot_ui_bridge::goal_tests::a_spent_goal_says_the_last_reason_after_its_figures`
`verified-by: bravebot_ui_bridge::goal_tests::a_line_break_in_the_last_reason_adds_no_line_to_the_notice`

<a id="GOAL-20"></a>
### GOAL-20: three rounds in a row with no tool call stop the work going back, and leave the goal set

A round that made no tool call is one the turn answered without running anything. After three of
those in a row the goal sends nothing back, says so and keeps its condition, so the next prompt the
person sends is judged against it as a stopped turn is ([GOAL-10](#GOAL-10)). A round that made a
call starts the count again, and so does the stop.

**Why.** A turn that answers the judge in prose is sent the same request with a longer
conversation, and nothing about the next round makes it likelier to run something. Ten of those is
the whole budget ([GOAL-9](#GOAL-9)) spent on a turn that is not working.

**Why the count of calls.** The branch is on how many calls the driver recorded for the turn, never
on what a reply or a result said, so no untrusted byte decides it.

`verified-by: bravebot_tui::goals::rounds_with_no_tool_call_in_a_row_stop_the_goal_without_clearing_it`
`verified-by: bravebot_tui::goals::a_round_that_made_a_call_starts_the_count_again`
`verified-by: bravebot_tui::state::tests::rounds_that_make_no_tool_call_stop_the_goal_and_leave_it_set`
`verified-by: bravebot_tui::state::tests::rounds_that_make_a_call_are_not_a_stall`
`verified-by: bravebot_ui_bridge::goal_tests::a_turn_under_a_goal_arms_no_watch_and_its_calls_are_counted`
`verified-by: bravebot_ui_bridge::goal_tests::a_stalled_goal_is_an_open_loop`
`verified-by: bravebot_ui_bridge::goal_tests::a_stalled_goal_says_the_last_reason_and_no_figures`
`verified-by: bravebot_ui_bridge::goal_tests::a_line_break_in_the_last_reason_adds_no_line_to_the_notice`

<a id="GOAL-10"></a>
### GOAL-10: four things end a goal besides a verdict, and each of them says so

| What | When |
|---|---|
| the person asks | `/goal clear` |
| the person interrupts | Ctrl-C, read against the goal after a mode open over the session, the turn in flight and the line in the box, and before leaving; during a check Escape reaches the goal as well, where it would stop a turn ([INPUT-24](terminal-input.md#INPUT-24)), and neither key reaches it while a mode is open |
| the session moves on | `/clear`, and leaving |
| the rounds run out | [GOAL-9](#GOAL-9) |

A goal also stops being sent back, and stays set, when rounds make no tool call
([GOAL-20](#GOAL-20)).

Pausing is not one of them: [GOAL-18](#GOAL-18) holds a goal still without ending it. A turn that
failed is not one of them either, and neither is a turn somebody stopped. Both are recorded
as failures and neither is judged: a request that never came back says nothing about whether the
work is finished, and an interrupted turn says only that the person did not want that turn. The
goal stays set, and what is judged is the next turn there is something to judge.

Ctrl-C therefore means one thing at a time: a mode open over the session, then the half-written
line, then the turn in flight, then the goal, then leaving. Each is nearer than the next. A person
watching a goal go somewhere wrong stops that turn and says something else, which is the only way to
steer work that keeps going, and a key that took the condition off along with the turn would leave
them retyping it every time. The press that ends the goal is the one made with nothing running.

**A check in flight is stopped with the goal behind it.** Either key takes the goal off and walks
away from the request ([INPUT-4](terminal-input.md#INPUT-4)). A verdict that arrives about a goal
somebody has just taken off is not acted on and not reported: the stop and the verdict can cross,
and the session they would be told about is not the one they are in. A stop that took only the
request would leave the goal armed, and the tenth round would go out after the key pressed while
the ninth was being judged.

A command the person typed while a turn ran waits in the queue and is carried out before the goal is
judged, so a queued `/exit` or `/clear` ends the goal before another round is sent.

A mode open over the session is nearer than the goal here as well. A picker, a scroller, a delegate's
view or a prompt search takes both keys itself, as [scroller.md](scroller.md), [watching.md](watching.md)
and [terminal-input.md](terminal-input.md) have them do everywhere else, and the check is the
likeliest place to meet one: nothing closes a view when a turn ends, so one opened during the turn
just judged is still standing there.

**In the desktop app** the person asks with `/goal clear`, and the session moves on when the chat is
closed or deleted. The window draws a check as a running turn, so the stop button and Escape during
a check send `turn.cancel`, and the bridge, finding a check out, stops it and clears the goal with
it. A verdict that crosses that stop is neither acted on nor reported. A turn the person stopped, or
one that failed, is not judged and leaves the goal set, as in the terminal. A prompt the person
sends before the window asks for the next step goes first: it clears the check that was due, and its
own turn's end makes the check due again.

`verified-by: bravebot_tui::state::tests::clearing_a_goal_says_so_and_says_nothing_when_there_was_none`
`verified-by: bravebot_tui::app::tests::loops_and_goals::interrupting_takes_the_goal_off_before_it_leaves`
`verified-by: bravebot_tui::app::tests::loops_and_goals::a_stop_key_takes_the_goal_off_and_stops_the_check`
`verified-by: bravebot_tui::app::tests::loops_and_goals::a_stopped_goal_check_is_not_reported_as_a_failure`
`verified-by: bravebot_agent::turn::a_stop_pressed_during_a_goal_check_reaches_the_request_and_no_verdict_comes_back`
`verified-by: bravebot_tui::app::tests::watching::the_view_answers_the_stop_keys_before_the_goal_check_does`
`verified-by: bravebot_tui::app::tests::loops_and_goals::the_search_answers_the_stop_keys_before_the_goal_check_does`
`verified-by: bravebot_tui::app::tests::loops_and_goals::stopping_a_turn_leaves_the_goal_set`
`verified-by: bravebot_tui::app::tests::loops_and_goals::a_turn_that_failed_leaves_the_goal_where_it_was`
`verified-by: bravebot_tui::state::tests::clearing_the_session_takes_the_goal_off`
`verified-by: bravebot_tui::state::tests::clearing_a_session_with_no_goal_says_nothing_of_one`
`verified-by: bravebot_tui::state::tests::a_verdict_after_the_goal_was_cleared_is_neither_acted_on_nor_announced`
`verified-by: bravebot_tui::app::tests::loops_and_goals::a_goal_is_not_judged_after_the_person_asked_to_leave`
`verified-by: bravebot_tui::app::tests::loops_and_goals::a_goal_is_not_judged_while_a_command_waits_in_the_queue`
`verified-by: bravebot_ui_bridge::goal_tests::pause_resume_and_clear_say_when_they_changed_nothing`
`verified-by: bravebot_ui_bridge::goal_tests::a_stop_during_the_check_takes_the_goal_off_and_no_verdict_follows`
`verified-by: bravebot_ui_bridge::goal_tests::a_failed_turn_leaves_the_check_undue_and_the_goal_set`
`verified-by: bravebot_ui_bridge::goal_tests::a_stopped_turn_leaves_the_check_undue_and_the_goal_set`
`verified-by: bravebot_ui_bridge::goal_tests::a_prompt_the_person_sends_goes_before_the_check`
`verified-by: by-construction (the desktop renderer is not a crate this workspace compiles, so ui/scripts/goal-command.test.mjs asserts that the window asks for the next step only once nothing runs, no question waits and no queued prompt is waiting or on its way, that it asks once and clears the request first, that a check is drawn as a running turn so the stop key reaches it, and that the stop key sends turn.cancel; make check-ui runs it)`

<a id="GOAL-11"></a>
### GOAL-11: a goal and a loop are never both running

Whichever was asked for second stands, and the one it replaced is reported as stopped. A paused
goal ([GOAL-18](#GOAL-18)) is not running, but it is still a goal: a person's `/loop` replaces it
and says so, and a loop or watch a turn asks for is refused under it, as under a running one. Setting
a goal ends every live loop and watch, each reported as ended by the goal, and says so in its
answer. A turn under a goal, paused or not, arms neither a watch nor a loop, including a turn that
began before the goal was set and ends under it. A `/loop` or `/after` that is refused leaves the
goal as it was. This holds in the terminal and in the desktop app. Both call `goal::start`,
`goal::taken_off_by_a_loop`, `goal::refuses_a_turns_loop` and `goal::held` of `bravebot_agent`, which
own the transition, and say in their own words what ended.

A goal check out to the judge when a person's `/loop` or `/after` replaces the goal is left to
settle, so the chat takes no turn and the desktop sends no loop tick until it has. Its verdict is
dropped: it is not reported, ends no loop and stores no step.

**Why.** Both keep a session working without anybody typing, and together neither is the thing that
was asked for: the interval stops meaning anything once a tick can be held open for ten more turns,
and the condition is judged against a turn that was going to be repeated anyway.

`verified-by: bravebot_tui::state::tests::a_goal_and_a_loop_are_never_both_running`
`verified-by: bravebot_agent::goal::starting_a_goal_ends_every_loop_and_names_each_by_its_number`
`verified-by: bravebot_agent::goal::starting_a_goal_with_no_loop_live_ends_none`
`verified-by: bravebot_agent::goal::starting_a_goal_replaces_one_already_set_paused_or_not`
`verified-by: bravebot_agent::goal::a_loop_takes_the_goal_off_whether_or_not_it_is_paused`
`verified-by: bravebot_agent::goal::a_goal_set_or_paused_refuses_a_loop_a_turn_arranged`
`verified-by: bravebot_agent::goal::a_goal_is_held_as_none_in_force_or_paused`
`verified-by: bravebot_ui_bridge::goal_tests::setting_a_goal_ends_the_watches`
`verified-by: bravebot_ui_bridge::goal_tests::setting_a_goal_ends_every_loop_and_says_so`
`verified-by: bravebot_ui_bridge::goal_tests::a_persons_loop_replaces_a_goal_paused_or_not_and_says_so`
`verified-by: bravebot_ui_bridge::goal_tests::a_persons_after_replaces_a_goal_paused_or_not_and_says_so`
`verified-by: bravebot_ui_bridge::goal_tests::a_refused_loop_or_after_leaves_the_goal_as_it_was`
`verified-by: bravebot_ui_bridge::goal_tests::a_turn_under_a_goal_starts_no_loop_even_when_the_goal_was_set_while_it_ran`
`verified-by: bravebot_ui_bridge::loop_command_tests::a_turn_that_asked_to_look_again_under_a_goal_starts_no_loop`
`verified-by: bravebot_ui_bridge::goal_tests::a_goal_check_out_when_after_replaces_the_goal_neither_ends_nor_starts_a_loop`
`verified-by: bravebot_ui_bridge::goal_tests::a_turn_under_a_goal_arms_no_watch_and_its_calls_are_counted`

<a id="GOAL-12"></a>
### GOAL-12: a goal is never written down

It is not in the session record, so it is not restored by a resume and does not survive the
process.

**Why.** A condition judged against an exchange from another day would take a conversation somebody
opened to read and start working it, with nothing in the transcript to say why. The gesture that
sets a goal is the gesture that keeps it: while this session is open.

`verified-by: by-construction (the goal is a private field of the interface's session state and is not among the fields written to a session record; in the desktop bridge it is a slot on the open chat beside its watches, outside the state the record is written from)`
`verified-by: bravebot_ui_bridge::goal_tests::the_saved_record_says_nothing_of_the_goal`

<a id="GOAL-13"></a>
### GOAL-13: what is holding the session open is on the screen

Each verdict is announced as it arrives, and `/status` says the condition and how many rounds have
gone. `/goal` and `/status` also say how long the goal has been set and what the session has spent
since, and a goal that is met, cannot be met or gives up says the same as it ends. The figures are
counts the driver already holds, counted from when the goal was armed. The spend includes what the
turn in flight has spent so far. A session with no goal says
nothing about goals.

**Why.** A turn nobody typed a prompt for is the one thing about a session that cannot be read off
the transcript, and the count is the difference between a goal that is converging and one that is
about to give up.

`verified-by: bravebot_tui::state::tests::each_verdict_is_announced_as_it_arrives`
`verified-by: bravebot_tui::status::the_report_says_what_the_session_is_working_towards_and_how_many_rounds_are_left`
`verified-by: bravebot_tui::status::a_session_with_no_goal_does_not_mention_one`
`verified-by: bravebot_tui::status::the_report_says_how_long_a_goal_has_run_and_what_it_has_spent`
`verified-by: bravebot_tui::state::tests::a_goal_says_what_it_has_cost_since_it_was_set`
`verified-by: bravebot_tui::state::tests::the_goal_report_counts_what_the_turn_in_flight_has_spent`
`verified-by: bravebot_tui::status::the_goal_spend_includes_the_turn_in_flight`
`verified-by: bravebot_tui::goals::a_goal_counts_what_was_spent_and_how_long_from_the_moment_it_was_armed`
`verified-by: bravebot_ui_bridge::goal_tests::the_status_report_says_the_goal_and_nothing_without_one`
`verified-by: bravebot_ui_bridge::goal_tests::a_goal_that_ends_says_how_long_it_was_set_and_what_was_spent`
`verified-by: bravebot_ui_bridge::goal_tests::a_check_that_does_not_end_the_goal_on_a_verdict_gives_no_figures`
`verified-by: bravebot_ui_bridge::goal_tests::the_figures_a_goal_ends_with_change_unit_at_a_minute_and_at_a_thousand_tokens`
`verified-by: bravebot_ui_bridge::goal_tests::a_reason_with_a_line_break_adds_no_line_to_the_goals_notice`
`verified-by: by-construction (the desktop renderer is not a crate this workspace compiles, so ui/scripts/goal-command.test.mjs asserts that a check ends with its verdict as a row, that a verdict of several lines is one row drawn and copied with every line, that the row's style draws each line as a block with a gap between them, that the goal panel shows the condition, rounds left, time set and tokens spent, and that a paused or stalled goal says so in words; make check-ui runs it)`

## What a turn is told

<a id="GOAL-14"></a>
### GOAL-14: every turn under a goal is told the condition

While a goal stands, each turn's system prompt states the condition, says the turn is judged
against it once it ends, and says the turn cannot change it. The first round carries it as much as
the tenth. A turn with no goal is told nothing about one, and neither is a turn under a paused goal
([GOAL-18](#GOAL-18)).

**Why.** The driver is the only thing that knows a goal is set. A turn that is not told works on
whatever the person's line said and is then judged against a condition it never saw, so the first
round goes somewhere unrelated and comes back with a reason about work that was never aimed at
the condition. Stating it is the difference between ten rounds converging and ten rounds of a judge
explaining the condition to a turn that cannot hear it.

**Why the system prompt rather than a message.** [GOAL-1](#GOAL-1) is what makes this the right
place: the condition is settled, so it is the same sentence every turn, and a message would leave
one copy of it in the conversation per round.

`verified-by: bravebot_agent::turn::a_turn_under_a_goal_is_told_the_condition_it_is_working_towards`
`verified-by: bravebot_agent::turn::a_turn_with_no_goal_is_told_nothing_about_a_condition`
`verified-by: bravebot_agent::preamble::a_turn_under_a_goal_is_told_it_cannot_change_the_condition`
`verified-by: bravebot_tui::app::tests::loops_and_goals::a_turn_under_a_paused_goal_is_told_nothing_about_a_condition`
`verified-by: bravebot_tui::app::tests::loops_and_goals::the_task_a_turn_is_built_with_carries_the_goal_only_while_it_is_in_force`
`verified-by: bravebot_ui_bridge::goal_tests::a_turn_under_a_goal_is_told_the_condition_and_a_paused_goals_is_not`

<a id="GOAL-15"></a>
### GOAL-15: a turn is told to wait for the world inside the turn

The same words say that a condition waiting on something the session does not control is waited
for in the turn, by running `sleep` and looking again, and they name `sleep` because that is what
is available for it.

**Why.** A turn that answers so as to be sent back spends one of the rounds [GOAL-9](#GOAL-9)
bounds, a judge's reading of the whole conversation, and a whole further turn, and it spends all
of that on a condition only somebody else can satisfy. Waiting inside the turn
spends a round of tools. Ten rounds of the first is a goal that gives up minutes before the thing
it was waiting for happens, which is the ordinary outcome for a condition about a file a person
has yet to write.

**Why the mechanism is named rather than left to the planner.** The line a `run` call carries is
compiled here rather than handed to a shell, and control flow is refused: see
[command-line.md](tools/command-line.md). So a planner working out how to wait writes a loop that
does not compile, and reads the refusal as there being no way to wait at all.

`verified-by: bravebot_agent::preamble::a_turn_under_a_goal_is_told_how_to_wait_for_something_outside_the_session`

<a id="GOAL-16"></a>
### GOAL-16: a turn is told that the condition is what to work on

The same words say not to stop and ask what to do or whether to carry on, and that a question
genuinely the person's to settle is still worth asking.

**Why.** A goal is set so the work carries on without the person driving each turn, and a turn
that asks what to work on is asking something the condition has already answered. Where nobody is
watching, that question comes back declined and the turn guesses, which is how a goal ends up
doing something unrelated with confidence.

**Why not a refusal instead of a sentence.** A fork only the person can settle is what the
question is for, and a goal is not a reason to guess at one. The rule is about the question the
condition answers, not about asking.

`verified-by: bravebot_agent::preamble::a_turn_under_a_goal_is_told_the_condition_is_what_to_work_on`

<a id="GOAL-17"></a>
### GOAL-17: a check asks for no cache of the exchange it judges

The judge's request marks its own instructions for caching and marks nothing on the end of the
exchange it carries.

**Why.** A cache write is charged above the fresh tokens it covers, and it buys something only where
a later request sends the same prefix again. The check after this one carries a turn's work on the
end of the same exchange, in front of the same condition, so the prefix a mark here would store is
never asked for again. This is where that adds up: a check goes out after every turn of a session
working towards a condition, and each one carries the whole conversation.

**The instructions keep their mark**, being the same bytes every check, which is what marking a
prompt is for. What is given up is a write and no read.

`verified-by: bravebot_agent::turn::the_judge_asks_for_no_cache_of_the_exchange_it_judges`

<a id="GOAL-18"></a>
### GOAL-18: a paused goal keeps its condition and is neither told nor judged

`/goal pause`, the whole argument, holds the goal still, and `/goal resume`, the whole argument,
arms it again. While it is paused the condition is not in a turn's system prompt
([GOAL-14](#GOAL-14)), no check is sent when a turn ends, and `/status` and the panel
([GOAL-13](#GOAL-13)) say it is paused. The condition and the rounds spent are the ones it had, so
resuming is not setting ([GOAL-1](#GOAL-1)): the next turn after it is judged against the same
sentence. A verdict, or a failure, that arrives for a goal paused while its check was in flight is
not acted on and not reported, as for a goal that was cleared ([GOAL-10](#GOAL-10)). `/clear`,
`/loop` and `/goal clear` still end a paused goal, and it is still never written down
([GOAL-12](#GOAL-12)). Both words are typed by a person and read as whole words, so `/goal pause the
deploy first` sets a goal, and neither runs a turn, so both are carried out as typed
([CMD-8](commands.md#CMD-8)).

**Why.** Without a pause, stopping a goal from judging an unrelated turn means clearing it and
typing the condition again. The state the person wants is the one they already have, with the
judging held off, and a pause that is only ever a word the person typed puts nothing the driver did
not get from them into the decision.

**Why not a count.** A pause is not a round, so nothing is spent by it: giving a goal fewer rounds
for having been interrupted would punish the detour the pause exists for.

`verified-by: bravebot_tui::goals::pause_and_resume_are_whole_words_and_not_prefixes`
`verified-by: bravebot_tui::goals::pausing_keeps_the_condition_and_the_rounds_and_resuming_arms_it_again`
`verified-by: bravebot_tui::state::tests::a_paused_goal_is_kept_but_not_in_force_until_it_is_resumed`
`verified-by: bravebot_tui::state::tests::pausing_or_resuming_says_when_it_changed_nothing`
`verified-by: bravebot_tui::state::tests::a_verdict_after_the_goal_was_paused_is_neither_acted_on_nor_announced`
`verified-by: bravebot_tui::state::tests::a_paused_goal_is_replaced_by_a_loop_and_still_refuses_one_a_turn_arranged`
`verified-by: bravebot_tui::app::tests::loops_and_goals::the_goal_command_pauses_and_resumes_the_goal_even_mid_turn`
`verified-by: bravebot_tui::status::the_report_says_a_goal_is_paused`
`verified-by: bravebot_tui::panel::a_paused_goal_is_drawn_and_says_it_is_paused`
`verified-by: bravebot_ui_bridge::goal_tests::pause_resume_and_clear_say_when_they_changed_nothing`

<a id="GOAL-19"></a>
### GOAL-19: the judge runs on the model `summaryModel` names

The check goes to the model the `summaryModel` setting names, and to the session's own model where
the key names nothing. The key, the layers it is read from and the refusal for a model with no
sign-in are [COMPACT-15](compaction.md#COMPACT-15)'s; one setting names the model for both side
requests, so a person capping what background work costs caps it once.

A model needing a sign-in this machine has not made sends no check, and neither does one the
machine-level layer excludes or one no configured service answers for. The goal ends, as it does for every other request that failed
([GOAL-6](#GOAL-6)), and the reason says which model could not be reached and which of the three it
was. A model that searches the web before it replies, reached over chat completions
([LABEL-8](labels.md#LABEL-8)), sends no check either, and the reason says that it searches the web.

**What does not change with the model.** The verdict is still read as [GOAL-4](#GOAL-4) has it, and
still only where the gate lets the driver hold it ([GOAL-5](#GOAL-5)): the judge is given the
exchange the planner was given, so what licenses reading its answer is the context rather than the
model that answered. The judge is still offered no tools and still gets one round
([GOAL-3](#GOAL-3)).

`verified-by: bravebot_agent::turn::a_check_runs_on_the_summary_model_the_settings_name`
`verified-by: bravebot_agent::turn::a_check_with_no_summary_model_runs_on_the_sessions_own`
`verified-by: bravebot_agent::turn::a_summary_model_needing_a_sign_in_sends_no_check`
`verified-by: bravebot_agent::turn::a_summary_model_nothing_serves_sends_no_check_and_ends_the_goal_on_that_reason`
`verified-by: bravebot_agent::compact::a_summary_model_the_machine_refuses_is_not_the_one_a_side_request_runs_on`
`verified-by: bravebot_agent::turn::a_summary_model_the_machine_excludes_sends_no_check`
`verified-by: bravebot_agent::turn::a_summary_model_that_searches_the_web_sends_no_check`
`verified-by: bravebot_agent::compact::a_summary_model_no_configured_service_answers_for_is_refused_rather_than_sent`

## Known costs

- **The judge reads the transcript, not the world.** It cannot run a command or open a file, so a
  condition is met when the exchange shows it being met. A turn that fixes something and never
  observes the fix is sent back for not observing it, which is usually the right answer and is
  sometimes an extra turn spent proving what a person could already see.
- **A condition the transcript can never show does not converge.** "The code is clean" has no
  observation that satisfies it, so it spends all ten rounds and gives up. Nothing here can tell
  such a condition from one that is merely not met yet, and nothing warns about it in advance. A
  delegate's goal is warned about in the description of the call that sets it
  ([AGENT-12](tools/spawn-agent.md#AGENT-12)), and a person's `/goal` is not.
- **A wait costs a round of tools every deadline.** A `run` is killed at five minutes, or at ten if
  it asked for the longest deadline it may have, so waiting for something slower than that is
  `sleep` and another look, repeatedly, and each look is
  a request carrying the conversation. Cheaper than being sent back, and not free: a condition
  waiting on something hours away is not what a goal is for.
- **Every round re-sends the conversation.** Ten rounds of a long session cost more than ten
  ordinary turns, because each one carries everything the last one added.
