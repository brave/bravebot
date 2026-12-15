---
id: TEAMBOARD
title: team_board
status: normative
governs:
  - crates/agent/src/tools.rs
  - crates/agent/src/tools/offered.rs
  - crates/agent/src/tools/team_board.rs
  - crates/core/src/board.rs
documented-by:
  - none (gap: a page on running a team of delegates from a board is owed)
---

## Scope

Writing the task board a coordinating planner hands a team of delegates, with `swarm` on
([DELEGATE-36](../delegation.md#DELEGATE-36)). The call declares tasks and the order they depend on.
It starts nothing itself: the driver starts a task when its dependencies are finished by the
driver's own record ([DELEGATE-38](../delegation.md#DELEGATE-38)).

The tool, the gate in `Policy::before_team_board`, the driver's start of ready tasks, the saved board and the
messages between a team's delegates are built. What a board is,
what a team is and what a task's delegate reads are
[DELEGATE-37](../delegation.md#DELEGATE-37) to [DELEGATE-41](../delegation.md#DELEGATE-41). The tool
that starts one delegate with no board is [spawn-agent.md](spawn-agent.md), and the planner's own
list is [todo-write.md](todo-write.md), which starts nothing and records nothing for another run.

## Clauses

<a id="TEAMBOARD-1"></a>
### TEAMBOARD-1: `tasks[].kind` is routing and the field a person could approve; the rest is content

The call takes one argument, `tasks`, a list. Each task has `id`, `title`, `instruction`,
`dependencies` and `kind`.

- `kind` selects what the task's delegate holds, from the same fixed list `spawn_agent` takes
  ([AGENT-1](spawn-agent.md#AGENT-1)). It decides what the run reaches, so it is the routing field. A
  person could approve it alone: that a task's delegate may read, or read and run, or read and run
  and write. A name outside the list is refused and reaches no capability set. A task that gives
  none is a `reader`.
- `isolation` is optional and takes `checkout` or `checkout_with_changes`, the words `spawn_agent`'s
  `isolation` takes ([CHECKOUT-1](../checkouts.md#CHECKOUT-1)). The driver passes it to the same start
  `spawn_agent` uses, so the checkout is made, refused and bounded as it is there. It is routing in
  the way `kind` is: it decides where the delegate works and a person could approve it alone. A word
  outside the two, and an isolation on a `reader`, which writes nothing and which `spawn_agent` also
  refuses a checkout, are each refused with the whole board. A task that gives none works in the
  directory the planner works in.
- `id` and `dependencies` decide which task starts after which and which tasks may be named as the
  target of a message ([DELEGATE-42](../delegation.md#DELEGATE-42)). They name no path, host or
  capability, and the driver decides nothing about a destination from them. They are content.
- `title` and `instruction` are content. `instruction` is what the task's delegate is told, so the
  call is made only from a context that has met nothing untrusted ([TEAMBOARD-3](#TEAMBOARD-3)).

An `id` is ASCII letters, digits, `.`, `_` and `-`, begins with a letter or a digit and is at most 64
characters. A board holds at most 64 tasks, the ceiling on delegates running at once
([DELEGATE-7](../delegation.md#DELEGATE-7)). The call has no `status`, no `report` and no field the
driver sets ([DELEGATE-37](../delegation.md#DELEGATE-37)).

`verified-by: bravebot_core::policy::a_board_with_a_bad_kind_a_private_task_or_a_fault_is_refused_whole`
`verified-by: bravebot_core::board::a_cycle_an_unknown_a_repeated_and_a_bad_id_are_refused`
`verified-by: bravebot_core::policy::a_task_may_name_a_checkout_and_a_bad_one_or_a_readers_is_refused_whole`
`verified-by: bravebot_core::board::an_isolation_is_one_of_two_words_and_survives_a_save`
`verified-by: bravebot_agent::tools::tests::team_board::a_tasks_isolation_reaches_the_board_and_a_bad_one_is_refused_before_it_starts`

<a id="TEAMBOARD-2"></a>
### TEAMBOARD-2: a board with a cycle, an unknown or repeated id or a bad `kind` is refused whole

The call is refused, and no task starts, when two tasks share an `id`, a task depends on an id the
board does not declare or on itself, the dependencies form a cycle, `kind` names nothing, an `id` is
not of the form above, or the board holds more than 64 tasks ([DELEGATE-39](../delegation.md#DELEGATE-39)).
The refusal names the fault and the ids, which the planner wrote in a context that has met nothing
untrusted. A refused call asks nobody and reaches no capability.

`verified-by: bravebot_core::board::a_cycle_an_unknown_a_repeated_and_a_bad_id_are_refused`
`verified-by: bravebot_agent::tools::tests::team_board::a_board_with_a_cycle_an_unknown_dependency_a_repeated_id_or_a_bad_kind_is_refused`

<a id="TEAMBOARD-3"></a>
### TEAMBOARD-3: a context that has met untrusted content is refused

A call from a context that has met untrusted content is refused at dispatch, before any task is
recorded ([DELEGATE-2](../delegation.md#DELEGATE-2), [DELEGATE-37](../delegation.md#DELEGATE-37)). The
refusal says that the context has read content it cannot act on and names no content. The decision
reads the context's label and the call's name, and no argument.

**Why.** The instructions a board holds become the first message of delegates the driver starts.
A planner that had read a page could otherwise choose, from it, what a team is told.

`verified-by: bravebot_core::policy::a_run_that_has_met_something_untrusted_cannot_write_a_board`
`verified-by: bravebot_agent::tools::tests::team_board::a_board_is_refused_from_a_context_that_has_met_untrusted_content`

<a id="TEAMBOARD-4"></a>
### TEAMBOARD-4: with `swarm` off the tool is not offered, and a call to it by name is refused

`team_board` is in the list of tools offered only when `swarm` is on ([DELEGATE-36](../delegation.md#DELEGATE-36)).
With it off the list, the system prompt and every request hold no `team_board` entry and no mention of it. A call that
names it anyway is answered as an unknown tool name. A delegate's tool list is its parent's, so with
swarm on it holds `team_board`, and a delegate's call to it is answered as an unknown tool name:
`delegate_may_call` and the dispatch arm leave it out, so the planner of the turn is the only
context that writes a board.

`verified-by: bravebot_core::policy::a_board_is_refused_where_swarm_is_off_and_accepted_where_it_is_on`
`verified-by: bravebot_agent::tools::tests::team_board::a_call_to_team_board_with_swarm_off_or_from_a_delegate_is_an_unknown_tool`
`verified-by: bravebot_agent::team_board::team_board_is_offered_only_with_swarm_on_and_delegation_is_otherwise_unchanged`

<a id="TEAMBOARD-5"></a>
### TEAMBOARD-5: the result is the number of tasks and the ids that start at once

An accepted board answers with the count of tasks and the ids of the tasks with no dependency, which
the driver starts as the bounds allow ([DELEGATE-38](../delegation.md#DELEGATE-38)). Both are
driver values. The result carries no report, since none exists yet. The planner learns that a task has
finished from the delegate's report, which arrives labelled with the context that produced it
([DELEGATE-40](../delegation.md#DELEGATE-40)), and the driver's statuses are never read back from
text.

`verified-by: bravebot_agent::tools::tests::team_board::an_accepted_board_names_its_size_and_the_tasks_that_start_at_once`
