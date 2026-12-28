---
id: SCHED
title: schedule_next
status: normative
governs:
  - crates/agent/src/tools.rs
  - crates/agent/src/tools/offered.rs
documented-by: docs/website/docs/reference/tools.md
---

## Scope

Saying when this turn should be asked again. `delay_seconds` and `noop` are routing; `reason` is
content. The result is a confirmation naming the wait that will actually happen.

What a loop is, where its prompt comes from, and what ends one is [loop.md](../loop.md).

## Clauses

<a id="SCHED-1"></a>
### SCHED-1: the only thing this decides is a moment

There is no argument for what the next run asks. The prompt is the line the person typed, held by
the interface, and it is sent again unchanged.

**Why.** This is what makes the routing approvable on its own. "Ask me that again in twenty
minutes" can be read and agreed to without knowing what "that" is; a field naming the next prompt
would make the same call unreadable, and would let a turn write its own next instruction.

`verified-by: bravebot_agent::tools::tests::scheduling::nothing_on_this_tool_says_what_the_next_turn_asks`

<a id="SCHED-2"></a>
### SCHED-2: withdrawn, it is offered to a tick of a self-paced loop and to nothing else

Replaced by [SCHED-6](#SCHED-6), which offers it to every turn that will be asked again. The
rule it stated left a session asked to report a change with nothing to report it from: one turn
cannot both read a file now and see it change later, so a turn that could not arrange the later
look answered from a single read and left nothing watching. SCHED-1 is what the rule was protecting
and SCHED-1 is untouched: a turn may still choose only a moment, and never what the next one asks.

<a id="SCHED-3"></a>
### SCHED-3: the wait is held to its bounds before it is reported back

Between a second and an hour. The number the planner is told is the number it is getting, not the
number it asked for.

**Why.** A tool that echoed what it was given would have the next answer describing a schedule
that is not going to happen.

`verified-by: bravebot_agent::tools::tests::scheduling::a_wait_outside_the_bounds_is_reported_as_the_one_that_will_happen`

<a id="SCHED-4"></a>
### SCHED-4: a call missing a delay or a verdict is refused rather than filled in

`delay_seconds` and `noop` are both required, and nothing is scheduled without them. A tick of a
self-paced loop may instead send `stop: true`, which ends that loop and needs no `delay_seconds`;
`noop` is still required. `stop` is offered to that tick and to no other turn, and where a turn
that arranges a look sends it, it is not read and the call needs the same fields as any other.

**Why.** Whether a tick found anything is what the count of quiet ticks is built from, so a turn
that leaves it out is asking for a number to be invented on its behalf and shown to somebody as
an observation. `stop` is one routing boolean a person could approve alone ("end this loop"). It can
only end a loop the person started, never start, lengthen or change what runs, and the reason that
goes with it is content released only for display ([SCHED-5](#SCHED-5)).

`verified-by: bravebot_agent::tools::tests::scheduling::a_schedule_missing_what_it_needs_is_refused`
`verified-by: bravebot_agent::tools::tests::scheduling::a_finished_loop_is_ended_rather_than_given_another_wait`
`verified-by: bravebot_agent::tools::tests::scheduling::stop_from_a_turn_arranging_a_look_is_not_read`
`verified-by: bravebot_agent::turn::stop_from_a_turn_arranging_a_look_is_not_read_in_a_whole_turn`
`verified-by: bravebot_agent::tools::tests::scheduling::stop_is_offered_only_to_a_tick_of_a_self_paced_loop`

<a id="SCHED-5"></a>
### SCHED-5: what the turn says it is waiting on reaches a screen and stops there

`reason` is the planner's own words, carried at the integrity of the context they came from and
released for display like any other line a tool puts on the screen. Nothing waits on it, no later
turn reads it back, and it is not sent anywhere.

`verified-by: bravebot_agent::tools::tests::scheduling::what_the_turn_is_waiting_on_reaches_the_person_watching`
`verified-by: bravebot_agent::tools::tests::scheduling::the_reason_is_labelled_from_its_context_and_released_for_display_alone`

<a id="SCHED-6"></a>
### SCHED-6: a turn that will be asked again may arrange the next look

A turn nobody is looping, on a caller that will send its line again after a wait, is offered this,
and the wait it gives starts a loop over the line the person typed
([LOOP-14](../loop.md#LOOP-14)). A tick of a self-paced loop is offered it and sets the pace of the
next tick.

Four turns are offered nothing, and a call from any of them is answered the way any other name
nobody offered is: no such tool. A tick of a loop the person gave an interval for. A delegate. A
turn nothing will ask again, which is a surface that runs one turn and exits, a line the driver
wrote rather than the person, or a line the person typed under a goal they paused: the wait it
names is discarded when the turn ends. And a line the person typed while the session's own loop,
goal or standing watch is live: the session keeps one of the three at a time, so the wait this
turn names is discarded, and the one already live starts another turn. That turn is not one
nothing will ask again, and is not described as one. The desktop application keeps loops, a goal
and standing watches too, so a line typed there under any of them is this case. In a one-shot
`--goal` run the person's line is this case too, since the goal sends the work back while its
condition is unmet; each round it sends back is the driver's sentence, a turn nothing will ask
again.

Which caller that is, the caller says: a turn carries whether its line will be sent again and,
where it will not, whether the session's own loop, goal or watch starts the next turn. A caller
that says nothing is one whose line nothing sends again.

The confirmation says which of the two offered cases happened, because the answer the turn is
writing differs: a tick reports what this look found and leaves the rest to the next one, while a
turn that has just arranged the first later look is telling somebody a watch now exists and needs
nothing from them.

The two routes to be told when something changes say where the next look comes from, and say the
same thing this clause does about the turn they are offered to. The read whose change token is
compared says it in `read_file`'s description. The run whose output is watched is routed by one
sentence of `run`'s description to the built-in skill `watching` ([SKILL-22](../skills.md#SKILL-22),
[RUN-18](run.md#RUN-18)), whose body is the same in every turn and points back to `read_file`'s
description for which case this turn is. For a line typed under the session's loop, goal or watch
`read_file`'s description names which of the three starts the next turn and what that turn looks
at, says that this turn does not set the wait, and does not say that nothing will ask again.

**Why.** A request to be told when something changes cannot be answered inside one turn, and a rule
withholding the tool from every turn but a tick leaves the only honest answer a single read and a
suggestion that the person arrange the rest themselves. A tick the person timed is the one turn
with nothing to decide: the interval already says when it runs, so a wait asked for there would be
dropped, and a tool present but inert is one the planner has to be told to ignore. A turn nothing
will ask again has the same wait dropped for the opposite reason, and the confirmation is why it
matters more: the planner is told a later look is arranged and needs nothing from the person, and
it writes that to somebody who then believes a watch exists that nothing is keeping. A line the
person typed under the session's own loop, goal or watch has the wait dropped for a third reason:
the session runs one of the three at a time, and the one already live starts the next turn. A turn
told that nothing will ask again tells the person no later look is coming while the session's loop
is about to take one, and waits in the foreground in place of that look. So it is told which of the
three takes the next look and what that look covers. A goal the person paused sends nothing back
until it is resumed, so a line typed under one is a turn nothing will ask again.

`verified-by: bravebot_agent::tools::tests::scheduling::any_turn_may_arrange_the_next_look_and_is_told_which_case_it_is`
`verified-by: bravebot_agent::tools::tests::scheduling::a_tick_the_person_timed_is_offered_no_way_to_schedule_one`
`verified-by: bravebot_agent::tools::tests::scheduling::a_turn_that_cannot_keep_a_wait_is_offered_no_way_to_schedule_one`
`verified-by: bravebot_agent::tools::tests::scheduling::a_turn_outside_a_loop_is_told_the_next_look_is_already_arranged`
`verified-by: bravebot_agent::tools::tests::scheduling::a_call_from_a_turn_this_was_withheld_from_is_answered_as_an_unknown_name`
`verified-by: bravebot_agent::tools::tests::run_and_read_file_text::what_a_watch_request_is_told_about_the_next_look_matches_what_this_turn_can_arrange`
`verified-by: bravebot_agent::turn::a_turn_that_is_not_a_tick_can_arrange_the_next_look`
`verified-by: bravebot_agent::turn::a_turn_nothing_will_ask_again_cannot_arrange_a_later_look`
`verified-by: bravebot_agent::turn::a_tick_the_person_timed_cannot_reschedule_itself`
`verified-by: bravebot_agent::turn::a_tick_of_a_self_paced_loop_says_when_to_run_again`
`verified-by: bravebot_agent::tools::tests::delegate_offers::a_delegate_is_offered_no_task_list_and_no_way_to_ask`
`verified-by: bravebot_agent::tools::tests::delegate_offers::a_delegates_descriptions_do_not_name_schedule_next`
`verified-by: bravebot_cli::running::a_one_shot_run_offers_no_way_to_arrange_a_later_look`
`verified-by: bravebot_tui::app::tests::loops_and_goals::only_a_turn_whose_wait_would_be_kept_is_offered_a_later_look`
`verified-by: bravebot_tui::app::tests::loops_and_goals::the_task_a_turn_is_built_with_says_what_takes_the_next_look`
`verified-by: bravebot_agent::turn::what_takes_the_next_look_at_a_line_follows_one_order`
`verified-by: bravebot_agent::turn::an_addressed_turn_is_offered_no_later_look_and_no_watch`
`verified-by: bravebot_agent::tools::tests::run_and_read_file_text::no_further_look_is_reported_only_for_a_request_to_watch_or_be_told_of_a_change`
`verified-by: bravebot_ui_bridge::goal_tests::a_line_typed_under_a_goal_or_a_watch_is_told_which_one_takes_the_next_look`
`verified-by: bravebot_cli::running::the_first_round_of_a_goal_run_is_told_the_goal_takes_the_next_look`
`verified-by: bravebot_cli::goal_run::the_work_sent_back_keeps_the_run_and_drops_what_came_with_the_prompt`
`verified-by: bravebot_agent::turn::stop_from_a_turn_arranging_a_look_is_not_read_in_a_whole_turn`

<a id="SCHED-7"></a>
### SCHED-7: the description and the confirmation say the prompt cache bound, and the wait is not held to it

The prompt cache lifetime in force is the one [BACKEND-27](../backends.md#BACKEND-27) reads from
`promptCacheTtl`: five minutes where the setting is `5m` or absent, an hour where it is `1h`. The
bound is that lifetime less 30 seconds, so 270 seconds under `5m` or absent and 3570 under `1h`.
Both descriptions of the tool and the text of `delay_seconds` say the bound and say that a wait over
it makes the next run write the whole conversation to the cache again. Every confirmation of a wait
says the bound too, and the confirmation of a `stop` names none because no wait is made. One for a
wait over it adds that the next run writes the conversation again, and one for
a wait at or under it makes no such claim. The wait is held only as [SCHED-3](#SCHED-3) says: a wait
over the bound is kept as asked and reported as it will happen.

The bound comes from the person's setting through the deadlines the caller read and never from
message content, the planner's `reason` or anything a tool printed.

**Why.** A planner that is not told the lifetime picks a wait from what it is watching, and 420
seconds looks as cheap as 240. Past the lifetime the next request writes the whole conversation and
reads none of it, which is the dearest request a session makes, and a loop pays it every tick.
`job_output` already says its bound ([RUN-17](run.md#RUN-17)). The wait here is not held to the
bound because a long wait can be the right one, so the text lets the planner choose with the cost in
view.

`verified-by: bravebot_agent::tools::tests::scheduling::the_descriptions_quote_the_cache_bound_in_force_and_what_a_longer_wait_costs`
`verified-by: bravebot_agent::tools::tests::scheduling::the_confirmation_names_the_cache_bound_and_a_wait_over_it_is_kept_as_asked`

<a id="SCHED-8"></a>
### SCHED-8: a loop's measured evidence does not change what this tool decides

The per-tick record and saturation report of [LOOP-19](../loop.md#LOOP-19) read the counters the
driver kept for a turn. The module that makes them, `crates/agent/src/saturation.rs`, is not called
from the terminal client or the desktop bridge yet, so a running loop does not record or report
anything. Nothing they hold is passed to this tool, offered in its description or
used to choose its `delay_seconds`, `noop` or `stop`, and a loop whose ticks stopped changing
anything is still ended only by a `stop` the turn itself sent ([SCHED-4](#SCHED-4)) or by the
endings [LOOP-11](../loop.md#LOOP-11) lists.

**Why.** The planner chooses a moment and the driver does not choose from what a turn produced
([SCHED-1](#SCHED-1)). A stop rule fed by the evidence would put test output and patches in that
decision.

`verified-by: by-construction (nothing in the tick path or in this tool's code calls crates/agent/src/saturation.rs yet, and that module imports nothing from repeat.rs or tools.rs, so no figure it holds reaches this tool; the day a tick records evidence, a test must drive that path and compare the tick ends and this tool's results with and without it)`
