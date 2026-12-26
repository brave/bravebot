---
id: TEAMBOARD
title: team_board
status: normative
governs:
  - crates/agent/src/tools.rs
  - crates/agent/src/tools/offered.rs
  - crates/agent/src/tools/team_board.rs
  - crates/agent/src/tools/work_items.rs
  - crates/agent/src/tools/wait_for_message.rs
  - crates/core/src/board.rs
  - crates/core/src/work.rs
  - crates/core/src/policy.rs
documented-by:
  - docs/website/docs/using/interactive-mode.md
  - docs/website/docs/customize/configuration.md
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

The call takes one argument, `tasks`, a list, or the shared-goal form ([TEAMBOARD-8](#TEAMBOARD-8)). Each task has `id`, `title`, `instruction`,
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
- `pool` is optional and names one of the pools the person's settings declare
  ([DELEGATE-63](../delegation.md#DELEGATE-63)). It decides when a task may start and nothing else:
  it grants no capability, changes no dependency and lifts no bound. The gate compares it with the
  declared names, and a name outside them is refused with the whole board. It is offered in the
  tool's schema only where the settings declare a pool. A task that gives none takes no slot.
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
`verified-by: bravebot_core::policy::a_task_may_name_a_declared_pool_and_any_other_is_refused_whole`
`verified-by: bravebot_core::board::a_pool_is_a_name_and_survives_a_save`

<a id="TEAMBOARD-2"></a>
### TEAMBOARD-2: a board with a cycle, an unknown or repeated id or a bad `kind` is refused whole

The call is refused, and no task starts, when two tasks share an `id`, a task depends on an id the
board does not declare or on itself, the dependencies form a cycle, `kind` names nothing, an `id` is
not of the form above, a `pool` is not one the settings declare, or the board holds more than 64 tasks ([DELEGATE-39](../delegation.md#DELEGATE-39)).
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
### TEAMBOARD-8: a shared goal with a peer count and a kind is written as that many ordinary tasks

Instead of `tasks`, the call may give `goal`, `peer_count` and `kind`: a non-empty string, a whole
number from 1 to 64 and a `kind` from the list ([TEAMBOARD-1](#TEAMBOARD-1)). The tool writes
`peer_count` ordinary tasks, `peer-1` to `peer-N`, each of that `kind`, with no dependency and no
isolation, and the driver starts them as it starts any board's tasks ([DELEGATE-38](../delegation.md#DELEGATE-38)).
The board is then read as an explicit one is: the same gate ([TEAMBOARD-3](#TEAMBOARD-3),
[TEAMBOARD-4](#TEAMBOARD-4)), the same checks ([TEAMBOARD-2](#TEAMBOARD-2)), the same saved board.
The driver marks the board it writes as a shared-goal board and a `tasks` board as not one; the mark
is kept when tasks are appended and is saved with the board, and it decides whether the delegates are
offered `wait_for_message` ([DELEGATE-57](../delegation.md#DELEGATE-57)).

Each task's instruction holds that task's own id, the one `goal` and the roster of every peer's id, and
tells the delegate that nobody leads and nobody has assigned it a part, so it settles with the other
peers, by `message_session` ([DELEGATE-42](../delegation.md#DELEGATE-42)), what each takes. No peer is a
leader, no role is assigned and the parent relays nothing; the peers' messages reach one another by
the means every team's delegates have. A single peer has nobody to message, since a delegate may not
message itself, so its instruction tells it to do all of the goal. A peer may name several peers, or
`*` for all of them, in one send ([DELEGATE-56](../delegation.md#DELEGATE-56)). A kind whose definition leaves
`message_session` out of its `tools:` line is not widened: the instruction tells a peer that cannot
send to take the equal part its own place in the roster names and to say so in its report. The ids
are written by the tool, not by the planner, so they are stable across a save and a resume.

The call is refused whole, and no task starts, when `tasks` is given with any of the three, when
any of the three is missing or of the wrong type, when `peer_count` is not a whole number from 1 to 64
(it is checked before any task is built, never clamped), when `goal` is empty, when `kind` is outside
the list, or when `expected_revision` or `acceptance` is given: the form only starts a new board. The
refusal names the input. A call with `tasks` is the explicit form of TEAMBOARD-1.

`verified-by: bravebot_agent::tools::tests::team_board::a_shared_goal_launches_equal_peers_that_each_know_their_id_the_goal_and_the_roster`
`verified-by: bravebot_agent::tools::tests::team_board::a_lone_shared_goal_peer_does_it_all_and_a_peer_without_message_session_has_a_fallback`
`verified-by: bravebot_agent::tools::tests::team_board::a_shared_goal_that_mixes_forms_or_misses_an_input_is_refused_naming_the_input`
`verified-by: bravebot_agent::tools::tests::team_board::a_shared_goal_is_held_to_the_same_gates_as_an_explicit_board`
`verified-by: bravebot_agent::team_board::a_shared_goal_starts_equal_peers_that_each_see_their_id_the_goal_and_the_roster`
`verified-by: bravebot_agent::team_board::a_shared_goal_mixed_with_tasks_starts_no_delegate_and_leaves_no_board`

<a id="TEAMBOARD-9"></a>
### TEAMBOARD-9: a shared goal may opt in to an open-work list the peers propose to and claim from

The shared-goal form ([TEAMBOARD-8](#TEAMBOARD-8)) takes an optional boolean `open_work`. A string, a
number or `null` is refused, and so is any `open_work` on the `tasks` form, with the whole call and
naming the input; `false` or no value is a board with no list. With `true` the driver keeps one list
for the board, in the team's mail under the lock that guards the inboxes, and offers the board's
delegates, and no one else, a tool `work_items`. Without the opt-in, with `swarm` off or from a
planner, the tool is not offered and a call that names it is answered as an unknown tool.

`work_items` takes `action`, one of `list`, `propose`, `claim`, `release` and `complete`, with `title`
and `description` for a proposal and `item` for the others. The list holds at most 64 items, a title
of at most 120 characters and a description of at most 1000. The driver numbers the items, so no
peer picks an id. Each item is `open`, `claimed` by one task, or `done`.

- The owner of a claim is the calling delegate's own board task id, taken from the driver's record of
  the call and never from an argument, so no peer claims, releases or completes in another's name.
- Every change is made under the one lock. Of several peers claiming one item exactly one wins; each
  loser is told who holds it and the list is unchanged. Only the holder releases or completes a
  claimed item. A proposal over a bound, with no title, or on a full list is refused and changes
  nothing.
- A claim is released when its owner's task ends, by finishing, failing or being cancelled, and goes
  back to `open`. A `done` item stays done. No loop retries it: another peer claims it.
- Titles and descriptions are content. They are read from the call through the same gate a team
  message is, kept as untrusted. `list` answers in two parts: the counts, and each item's id, status
  and proposer, are text the driver composed and are trusted; each item's title and description are
  handed apart, labelled by every item's label, as a reference the peer opens and not as text in its
  context. The ids stay readable, so a peer claims by the id it was shown. A delegate
  that has read content nobody vouched for cannot propose, claim, release or complete. Nothing in an
  item, and no `message_session` text, creates, claims or completes one, starts a delegate or adds a
  route; the list names no path, host or capability.
- The list is saved with the board and restored with it. A record written without it loads
  as a board with no list. A restored claim held by a task that will not run again is released.

`verified-by: bravebot_core::work::the_driver_numbers_the_items_in_order`
`verified-by: bravebot_core::work::a_proposal_over_a_bound_or_without_a_title_changes_nothing`
`verified-by: bravebot_core::work::a_second_claim_names_the_owner_and_changes_nothing`
`verified-by: bravebot_core::work::only_the_owner_releases_or_completes_and_completing_needs_the_claim`
`verified-by: bravebot_core::work::releasing_an_owners_claims_leaves_done_work_and_other_peers_alone`
`verified-by: bravebot_core::work::restored_claims_of_tasks_that_will_not_run_again_are_released`
`verified-by: bravebot_agent::tools::tests::team_board::the_open_work_flag_belongs_to_the_shared_goal_form`
`verified-by: bravebot_agent::tools::tests::work_items::a_peer_proposes_an_item_and_the_others_see_it_open_without_a_new_route`
`verified-by: bravebot_agent::tools::tests::work_items::of_several_peers_claiming_one_item_exactly_one_wins_and_the_losers_change_nothing`
`verified-by: bravebot_agent::tools::tests::work_items::a_claim_goes_back_to_the_list_when_its_owner_ends`
`verified-by: bravebot_agent::tools::tests::work_items::only_the_holder_of_an_item_releases_or_completes_it`
`verified-by: bravebot_agent::tools::tests::work_items::a_proposal_over_a_bound_is_refused_and_leaves_the_list_unchanged`
`verified-by: bravebot_agent::tools::tests::work_items::a_board_without_the_opt_in_refuses_the_tool_and_offers_it_to_no_one`
`verified-by: bravebot_agent::tools::tests::work_items::a_context_that_has_met_untrusted_content_cannot_change_the_list`
`verified-by: bravebot_agent::tools::tests::work_items::a_message_cannot_create_claim_or_complete_an_item`
`verified-by: bravebot_agent::tools::tests::work_items::an_unknown_action_or_a_missing_argument_is_refused_and_changes_nothing`
`verified-by: bravebot_agent::tools::tests::work_items::a_listed_item_is_untrusted_while_its_proposers_own_context_stays_trusted`
`verified-by: bravebot_agent::team_board::a_peer_reads_the_ids_of_the_list_and_claims_by_one_and_is_handed_the_words_apart`
`verified-by: bravebot_agent::conversation::the_open_work_list_survives_a_save_and_an_older_record_has_none`
`verified-by: bravebot_agent::team_board::a_shared_goal_that_opts_in_gives_its_peers_a_list_whose_claims_end_with_their_owners`
`verified-by: bravebot_agent::team_board::a_shared_goal_that_does_not_opt_in_offers_no_list`

<a id="TEAMBOARD-10"></a>
### TEAMBOARD-10: a shared goal may declare named groups of its peers

The shared-goal form ([TEAMBOARD-8](#TEAMBOARD-8)) takes an optional `groups`, a list of objects with
`name` and `members`. A `name` is written as a task id is ([TEAMBOARD-1](#TEAMBOARD-1)) and is at
most `MOST_GROUP_NAME_CHARACTERS` (32) characters. `members` names `peer-1` to `peer-N` of the board
and holds at least 2 and at most `MOST_GROUP_MEMBERS` (32) distinct ids. A board holds at most
`MOST_GROUPS` (8) groups, no two with one name. A bad name, a repeated name, an unknown or repeated
member, a group of fewer than 2 or more than the cap, and more groups than the cap are each refused
with the whole call, and no task starts. `groups` on the `tasks` form, on a call to append, or with
the shared form missing one of its three inputs is refused naming the input. No value is a board
with no groups.

The groups are the planner's, written from a context that has met nothing untrusted, and are
saved with the board in a field with a serde default, so a record written without them loads with none
and a record whose group names a task the board lacks restores no group. Members send to a group
with `message_session` and wait with `wait_for_message` ([DELEGATE-57](../delegation.md#DELEGATE-57)).
A group is an audience for messages only: it grants no route, path or capability and does not
isolate files, so peers on one checkout can still read and write each other's files.

`verified-by: bravebot_core::board::groups_are_kept_as_declared_and_a_board_has_none_by_default`
`verified-by: bravebot_core::board::groups_are_checked_against_the_board_and_the_caps`
`verified-by: bravebot_core::board::an_append_keeps_the_groups_and_adds_no_member`
`verified-by: bravebot_agent::tools::tests::groups::the_shared_goal_form_declares_groups_over_its_peers`
`verified-by: bravebot_agent::tools::tests::groups::a_groups_argument_is_refused_on_the_tasks_form_and_for_anything_the_board_does_not_hold`
`verified-by: bravebot_agent::conversation::the_groups_survive_a_save_and_an_older_record_has_none`

<a id="TEAMBOARD-11"></a>
### TEAMBOARD-11: the description tells the planner that the delegates of a board of either form may message each other

The description of `team_board` is fixed driver text. For a board of either form it states that the
delegates of the board may call `message_session` unless their definition's `tools:` line leaves it
out ([DELEGATE-42](../delegation.md#DELEGATE-42)); that the target may be any task on the board, not
only a dependency; that `to` takes a list of task ids or `*` ([DELEGATE-56](../delegation.md#DELEGATE-56)),
and `group` names a group the board declared, on a shared-goal board
([DELEGATE-57](../delegation.md#DELEGATE-57)); that the text reaches the recipient at the start of its
next request as advice and not as the person's words ([DELEGATE-44](../delegation.md#DELEGATE-44)); that
it is not a vote, a command or a release of a held task and starts no task
([DELEGATE-45](../delegation.md#DELEGATE-45)); and that only the delegates of a shared-goal board are
also offered `wait_for_message`. The last sentence is kept so a planner that builds a
board of explicit tasks does not plan around a wait its delegates do not have. The description
does not say that a subset or broadcast channel is missing, since `to`, `*` and `group` are
those channels. It is built only where `swarm` is on and a kind can be started
([TEAMBOARD-4](#TEAMBOARD-4)), so a planner without the tool reads none of it.

`verified-by: bravebot_agent::tools::tests::team_board::the_team_board_description_tells_the_planner_what_a_boards_delegates_may_send_each_other`
`verified-by: bravebot_agent::team_board::the_team_board_description_with_its_message_sentence_is_sent_only_with_swarm_on`

<a id="TEAMBOARD-12"></a>
### TEAMBOARD-12: a board may declare the typed fields its delegates may send, in the shape grammar, and only the board declares them

A board of either form may carry `fields`, an object of field names, each a shape in the grammar a
person's result shape is written in ([SERVERS-33](../mcp-servers.md#SERVERS-33)): a value from a
closed list, a number or integer in a range, a boolean, an id of a declared alphabet and length, or a
short list of these. A value the grammar cannot read refuses the board whole, naming the field. The
declaration is content of the board call, made only from a context that has met nothing untrusted
([TEAMBOARD-3](#TEAMBOARD-3)), and it is saved and restored with the board. An append
([TEAMBOARD-6](#TEAMBOARD-6)) keeps the fields the board was declared with and cannot change them.

The declared fields are the only typed fields a delegate of the board may put in a message, and the
only content a delegate whose context has met untrusted content may send besides reference ids
([DELEGATE-43](../delegation.md#DELEGATE-43)). A delegate cannot declare a field, and a message cannot
widen one. A board that declares no field gives such a delegate reference ids alone.

The description of `message_session` a delegate of the board is offered names each declared field
and its shape, from the driver's canonical text of the shape.

A saved record can be edited. A text of the fields that the shape grammar cannot read restores no
field, on the board or in the mailbox.

`verified-by: bravebot_agent::tools::tests::team_board::a_boards_typed_fields_are_read_in_the_shape_grammar`
`verified-by: bravebot_agent::conversation::the_typed_fields_survive_a_save_and_an_older_record_has_none`
`verified-by: bravebot_agent::tools::tests::team_board::a_board_with_a_field_the_shape_grammar_cannot_read_is_refused_whole`
`verified-by: bravebot_agent::tools::tests::team_board::an_append_keeps_the_fields_the_board_was_declared_with`
`verified-by: bravebot_agent::tools::tests::team_board::a_delegate_is_offered_the_fields_its_board_declares_and_no_other`
`verified-by: bravebot_agent::tools::tests::team_board::a_board_may_declare_list_and_number_fields_and_a_refusal_names_the_bad_field`
`verified-by: bravebot_agent::tools::tests::team_board::a_board_declaring_fields_from_a_context_that_has_met_untrusted_content_is_refused`
`verified-by: bravebot_agent::tools::tests::team_board::a_fallen_senders_refs_only_message_is_delivered_and_any_text_is_refused`
`verified-by: bravebot_agent::tools::tests::team_board::typed_fields_that_fit_are_delivered_in_the_template_and_a_misfit_refuses_the_whole_send`
`verified-by: bravebot_agent::tools::tests::team_board::a_claim_and_a_finding_are_typed_fields_a_board_can_declare_and_a_fallen_sender_can_send`
