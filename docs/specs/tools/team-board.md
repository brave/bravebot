---
id: TEAMBOARD
title: team_board
status: normative
governs:
  - crates/agent/src/tools.rs
  - crates/agent/src/tools/offered.rs
  - crates/agent/src/tools/team_board.rs
  - crates/core/src/board.rs
  - crates/core/src/policy.rs
documented-by:
  - docs/website/docs/using/interactive-mode.md
  - docs/website/docs/customize/configuration.md
---

## Scope

Reading and writing the task board a coordinating planner hands a team of delegates, with `swarm` on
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
characters. A board holds at most 64 tasks. The call sets no status, report or concurrency target.
Only the person can change the target. The turn's limit on running delegates still applies.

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

The driver refuses to replace a board with a running task or with waiting tasks on hold, even
after the session resumes.

`verified-by: bravebot_agent::tools::tests::team_board::a_new_board_is_refused_while_a_task_of_the_old_one_is_running`
`verified-by: bravebot_agent::team_board::targets::a_resumed_hold_refuses_replacement_until_explicit_release`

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
### TEAMBOARD-5: the result is the number of tasks and the ids ready at declaration

An accepted board answers with the count of tasks and the ids of the tasks with no dependency, which
the driver starts as the bounds allow ([DELEGATE-38](../delegation.md#DELEGATE-38)). Both are
driver values. The result carries no report, since none exists yet. The planner learns that a task has
finished from the delegate's report, which arrives labelled with the context that produced it
([DELEGATE-40](../delegation.md#DELEGATE-40)), and the driver's statuses are never read back from
text.

`verified-by: bravebot_agent::tools::tests::team_board::an_accepted_board_names_its_size_and_the_tasks_that_start_at_once`

<a id="TEAMBOARD-6"></a>
### TEAMBOARD-6: `expected_revision` appends tasks to the board while its delegates run, atomically and whole

A call that gives `expected_revision` adds its `tasks` after the tasks the board holds and replaces
nothing. It is made only by the planner of the turn, from a context that has met nothing untrusted,
with `swarm` on, as a board write is ([TEAMBOARD-3](#TEAMBOARD-3), [TEAMBOARD-4](#TEAMBOARD-4)),
and each task is read as a board's task is: `kind` and `isolation` are compared with the enumerated
sets, `title` and `instruction` must be public, and a `reader` takes no isolation
([TEAMBOARD-1](#TEAMBOARD-1)). An append is taken while tasks of the board run, which a call without
`expected_revision` is not ([DELEGATE-39](../delegation.md#DELEGATE-39)).

The board has a revision: 1 when it is written, one more for each append taken, and one more than the
board it replaces when a board is written again, so a revision never names two boards. It is saved
with the board and read back on a resume, where a record that holds tasks and no revision reads as 1
([DELEGATE-41](../delegation.md#DELEGATE-41)). The call names the revision it was written against,
and the driver compares two numbers.

The append is refused whole, nothing is added and no task of the batch starts, for a revision other
than the board's, an id that is malformed or that a task of the board or of the batch already has, a
dependency on an id neither declares, a task that depends on itself, a cycle, a kind or isolation
outside the sets, more than 64 tasks on the board in all, an append of no task, and a call made when
the turn holds no board. The new tasks may depend on tasks the board holds and on each other. Every
task the board held keeps its status, delegate and report. A new task starts as any task does, when
every task it depends on is `finished` by the driver's own record, within the bounds on delegates
([DELEGATE-38](../delegation.md#DELEGATE-38)).

The calls of one round are dispatched one after another, each against the board the one before it
left, so two appends written against one revision cannot both be taken: the first is, and the
second is refused as stale. The answer names the revision and the ids the driver will start, which
are driver values, and the refusal names the two revisions.

`verified-by: bravebot_core::board::an_append_keeps_every_existing_task_and_adds_the_new_ones_after_them`
`verified-by: bravebot_core::board::an_append_with_any_fault_is_refused_whole_and_changes_nothing`
`verified-by: bravebot_core::board::the_revision_survives_a_restore_and_an_old_record_reads_as_one`
`verified-by: bravebot_agent::tools::tests::team_board::an_append_is_taken_while_a_task_runs_and_a_replacement_is_not`
`verified-by: bravebot_agent::tools::tests::team_board::a_replacement_continues_the_revision_and_an_append_for_the_old_board_is_stale`
`verified-by: bravebot_agent::tools::tests::team_board::an_append_with_any_fault_is_refused_and_hands_the_turn_no_board`
`verified-by: bravebot_agent::team_board::an_appended_task_starts_once_when_ready_and_a_second_append_at_the_same_revision_is_refused`
`verified-by: bravebot_agent::conversation::an_append_keeps_the_teams_mail_and_a_new_board_starts_it_afresh`
`verified-by: bravebot_agent::conversation::a_record_with_a_board_and_no_revision_resumes_at_revision_one`

<a id="TEAMBOARD-7"></a>
### TEAMBOARD-7: `acceptance` names a producer, a reviewer and the tasks held back for a person's acceptance

The call may take `acceptance`, an object with `producer`, `reviewer` and `protected`, each a task id
and `protected` a list of them. `producer`, `reviewer` and each entry of `protected` decide which tasks
start and which wait for a person ([DELEGATE-50](../delegation.md#DELEGATE-50)). They name no path, host
or capability, so they are content, read as `id` and `dependencies` are, and refused with the board
from a context that has met untrusted content ([TEAMBOARD-3](#TEAMBOARD-3)).

The board is refused whole, and no task starts, when an id names no declared task, the producer and the
reviewer are one task, the reviewer does not depend on the producer, `protected` is empty, a protected
task does not depend on the reviewer, or the producer or the reviewer is protected. A board that dropped
a checkpoint it could not use would start the tasks it was written to hold back. An `acceptance` that is
not an object, or that lacks a field, is refused with the call. A call with no `acceptance` is
unchanged.

A call that gives `expected_revision` appends to the board the turn holds ([TEAMBOARD-6](#TEAMBOARD-6)),
which keeps the checkpoint the board has. An append that also gives `acceptance` is refused with the
call, and the board and its checkpoint are as they were.

The result of an accepted board says which tasks are held back and that a person's acceptance releases
them, in the driver's words.

`verified-by: bravebot_core::board::a_checkpoint_that_holds_back_nothing_or_names_nothing_real_refuses_the_board`
`verified-by: bravebot_agent::team_board::a_checkpoint_that_does_not_stand_refuses_the_board_and_starts_nothing`
`verified-by: bravebot_agent::team_board::a_person_accepting_the_pair_starts_the_held_back_task_and_is_shown_no_report`
`verified-by: bravebot_agent::tools::tests::team_board::an_append_that_names_an_acceptance_is_refused_and_the_board_keeps_its_checkpoint`

<a id="TEAMBOARD-8"></a>
### TEAMBOARD-8: a status read starts no work

The coordinating planner can call `team_board` with `action` set to `status` and a display
reason in `why`. The same swarm and context checks apply as for a write. The reply gives the
revision, target, completion count and each task ID and status, or explains that no board
exists. It contains no titles, instructions or reports. The read returns no replacement board,
changes no task or checkpoint and starts no delegate. Task IDs pass the same length and character
checks on creation, append and restore. The remaining fields are driver counts and fixed status
words. An empty board returns a fixed message. Refusals for malformed status requests and
context checks do not quote argument values. A request mixing this action with write
fields, or naming an unknown action, is refused.

To declare a board, omit both `action` and `expected_revision`. To append, omit `action`,
give the current revision and include at least one new task. An empty append is refused.
A missing board and an empty batch give distinct recovery instructions. Repeating a refused
call is bounded by [TURN-9](../turns.md#TURN-9).

`verified-by: bravebot_agent::tools::tests::team_board::status_is_read_only_and_only_releases_driver_facts_to_the_planner`
`verified-by: bravebot_agent::tools::tests::team_board::mixed_or_unknown_actions_cannot_write_and_failed_appends_explain_recovery`
