---
id: AGENT
title: spawn_agent
status: normative
governs:
  - crates/agent/src/tools.rs
  - crates/agent/src/tools/offered.rs
documented-by: docs/website/docs/reference/tools.md
---

## Scope

The call that starts a delegated agent. `kind`, `mcp_servers`, `budget`, `model` and `effort` are
routing; `task`, the text of `each` and `goal` are content, and the `kind`, `model`, `effort` and
`budget` of an `each` object are routing as the call's are. `references` is routing
([AGENT-13](#AGENT-13)). `model` selects from names a person
wrote before the turn ([AGENT-9](#AGENT-9)). The call answers as soon as the kernel has approved
it, and the report follows later. What a delegate is, what it may do and how long it may live is
[delegation.md](../delegation.md); this spec is the call surface.

[CHECKOUT-1](../checkouts.md#CHECKOUT-1) adds a routing field, `isolation`, whose value `checkout`
asks for a checkout of the delegate's own and whose value `checkout_with_changes` also carries the
working directory's uncommitted changes into it ([CHECKOUT-23](../checkouts.md#CHECKOUT-23)). A
definition `kind` names may ask for a checkout itself ([CHECKOUT-2](../checkouts.md#CHECKOUT-2)), and
its delegate then has one whether or not the call asks.

## Clauses

<a id="AGENT-1"></a>
### AGENT-1: `kind` selects from a fixed set, and is the field a person could approve

It decides what the run holds, which makes it routing, and it is a name out of a list the driver
wrote rather than anything the call describes. That is what a person could approve on its own:
that a delegate may read, or read and run, or read and run and write. A name matching nothing in
the list is refused and reaches no capability set.

The list offered to a run is narrowed by the capabilities that run holds: a run that cannot write
is not offered the kind that writes ([DELEGATE-32](../delegation.md#DELEGATE-32)). The offer is
advisory, and a name outside the resolved set is refused ([DELEGATE-3](../delegation.md#DELEGATE-3)).
An `each` entry that is an object may name its own `kind` ([AGENT-5](#AGENT-5)). It is looked up in
the same list and refused the same way, naming the entry's position, and nothing starts.

A delegate's first request starts with the same bytes as its parent's: the parent's exact tool list
and system message as at spawn time, without the kept-facts block, since a delegate gets no kept
facts ([RECALL-9](recall.md#RECALL-9)). A delegate's tool list is therefore not narrower than its
parent's. The list includes tools the delegate may not call. That is a tool its kind lacks the
capability for, a tool in `NEVER_DELEGATED`, `advisor`, `message_session` (except for a delegate of a swarm,
[DELEGATE-42](../delegation.md#DELEGATE-42)) and `propose_plan`,
`spawn_agent` past the depth limit ([DELEGATE-7](../delegation.md#DELEGATE-7), `maxDelegateDepth`), `lsp` in a checkout, and a tool outside its definition's tools
line. A call to one is refused by the driver at dispatch, before anyone is asked, with an error that
names the tool and says the kind may not call it. The delegate's kind, its definition's body, its
memory, its budget and the driver limits, with the list of tools it cannot call, are in its first
user message and not in its system message ([COMPACT-19](../compaction.md#COMPACT-19)).

`verified-by: bravebot_agent::turn::a_delegates_first_request_starts_with_its_parents_tools_and_system_message`
`verified-by: bravebot_agent::tools::tests::delegate_refusal::a_delegate_asking_for_a_tool_its_kind_lacks_is_refused_before_anyone_is_asked`
`verified-by: bravebot_agent::turn::a_delegates_kind_body_and_limits_come_after_the_shared_part`

The description says that a delegate started after the planner was shown private content cannot run
processors, and that a task needing a picture or a file looked at goes first or to the person. It
also says that a delegate cannot call `vet_content`, `ask_user`, `fetch_url` or `download_url`, so
work that needs one of them is done by the planner before it delegates or instead of delegating, and
that a reference which has to be read whole is read by the planner with `vet_content`
([DELEGATE-12](../delegation.md#DELEGATE-12), [VET-2](vet-content.md#VET-2)). Each of the four is
named only where the turn's list holds it, and the sentence is left out of a list that holds none of
them. A delegate's list is its parent's ([TOOL-6](tool-surface.md#TOOL-6)), so a delegate that
spawns sees the sentence where its parent's list holds the tools. The `kind` parameter's lines
do not repeat it: a kind is what a delegate may hold, and these four are left out of every kind. The
`reader` kind text does not promise processors without condition
([DELEGATE-8](../delegation.md#DELEGATE-8)).

The description says that a delegate is quarantined exactly as the planner is
([DELEGATE-1](../delegation.md#DELEGATE-1)), so delegating a run whose output the planner may not
read does not make that output readable. It points instead to `spawn_processor` for a bounded
question about the output and to a person vouching for the command. `spawn_processor` is named only
where the turn's list holds it, and the vouching advice names no tool
([TOOL-6](tool-surface.md#TOOL-6)). Its example of a build run by a delegate promises what failed
only for output the planner may read. A build example without that caveat reads as a way round the
quarantine, but the delegate is handed the same reference ([RUN-14](run.md#RUN-14)).

`verified-by: bravebot_core::policy::a_kind_nobody_enumerated_is_refused`
`verified-by: bravebot_core::delegate::a_kind_is_selected_from_the_enumerated_set_and_nothing_else`
`verified-by: bravebot_core::delegate::a_run_is_offered_the_kinds_its_own_capabilities_reach`
`verified-by: bravebot_agent::turn::a_checker_is_not_offered_the_worker_and_a_worker_it_starts_anyway_is_said_to_lack_writing`
`verified-by: bravebot_agent::tools::tests::tool_descriptions::the_planner_is_told_a_delegate_cannot_call_vet_content_ask_the_user_or_fetch`
`verified-by: bravebot_agent::tools::tests::tool_descriptions::the_planner_is_told_a_delegate_cannot_read_output_it_may_not_read_either`
`verified-by: bravebot_agent::turn::a_delegate_is_not_told_to_use_a_tool_it_is_not_offered`
`verified-by: bravebot_agent::tools::tests::delegate_offers::each_entry_with_unknown_kind_is_refused_naming_it_and_starts_none`
`verified-by: bravebot_agent::tools::tests::delegate_offers::a_plain_call_naming_an_unknown_kind_is_told_a_new_definition_is_offered_next_turn`
`verified-by: bravebot_core::policy::a_kind_kept_for_a_person_in_an_entry_or_the_call_is_refused_before_any_starts`
`verified-by: bravebot_agent::tools::tests::delegate_offers::each_entry_kind_enum_follows_the_offered_kinds`

<a id="AGENT-2"></a>
### AGENT-2: `task` is the spawning planner's instruction, and it may not be private

The task comes from a context holding nothing an attacker wrote. The delegate cannot see the
conversation it came from. A person can later type guidance for that delegate
([DELEGATE-52](../delegation.md#DELEGATE-52)). Besides the references the call hands
([AGENT-13](#AGENT-13)), the spawning planner's only further input to the delegate is advice sent with `job_output` and `send`, which the delegate reads as the planner's and
not the person's ([DELEGATE-71](../delegation.md#DELEGATE-71)). A compaction of the delegate's conversation sends the task
again after the summary ([COMPACT-19](../compaction.md#COMPACT-19)).

`verified-by: bravebot_core::policy::a_private_task_cannot_direct_a_delegate`
`verified-by: bravebot_core::policy::a_run_that_has_met_something_untrusted_cannot_delegate`

<a id="AGENT-3"></a>
### AGENT-3: the result is that a delegate started, and the report arrives on its own later

The call answers with the delegate's number as soon as the kernel has approved one, and the
planner has its round back. What the delegate says arrives as a message of its own, before the
planner is next asked what to do.

Where the kernel started the delegate without a capability its definition asked for, because the
run that started it does not hold the capability, the result names what it was started without in
one sentence of the driver's ([DELEGATE-33](../delegation.md#DELEGATE-33)). In a fan-out the
sentence is said once for the call where every delegate lacked the same, and names each kind with
what it lacked where the entries name kinds that lacked different things.

Not as the result of this call. A result answers a call once, and by the time a delegate has
anything to say the call it came from was answered rounds earlier. A call that waited for the
report would hold the turn still until the delegate finished, so a turn could have one delegate
working and no more.

When the planner ends a round with a delegate working, the turn by default asks it again as soon as
the first delegate ends, with that report, and does not hold the report for the others
([DELEGATE-17](../delegation.md#DELEGATE-17)). An optional whole number, `wake_after`, says how
many of this call's delegates have to end before the planner is asked again instead. Left out it
is 1. A figure at or above the number of delegates the call starts means all of them, and 0, a
negative number or anything but a number is refused with a sentence naming the field. It applies to
this call's delegates only. The field names no routing field and carries no untrusted content: it
is a count the planner wrote, which decides only when the planner is asked again, so nothing about
it is for a person to approve. The result of the call says when the planner will be asked again
from this call's count: when the report is in for one delegate, when the first report is in for a
count of 1, when that many have reported for a count between, and when all have reported for a
count at or above their number. The field's description and the result for a count at or above the
number say that a line from the user also wakes the turn only on the list of the turn the person
is watching, since a typed line never wakes a delegate's wait; a delegate's own call is told only
that another call's count does.

`verified-by: bravebot_agent::turn::two_delegates_work_at_the_same_time`
`verified-by: bravebot_agent::turn::the_planner_is_asked_again_when_the_first_delegate_ends_and_the_turn_then_waits_for_the_rest`
`verified-by: bravebot_agent::turn::a_batch_that_asked_to_wake_after_all_of_it_costs_the_planner_one_request_during_the_wait`
`verified-by: bravebot_agent::tools::tests::delegate_offers::the_start_message_says_when_the_planner_is_asked_again_from_the_calls_count`
`verified-by: bravebot_agent::tools::tests::delegate_offers::the_planner_is_offered_a_count_of_delegates_to_wake_after`
`verified-by: bravebot_agent::tools::tests::delegate_offers::a_wake_after_that_is_not_a_count_of_delegates_is_refused`
`verified-by: bravebot_agent::turn::two_delegates_ending_together_are_both_collected_by_one_wake_whatever_their_labels`
`verified-by: bravebot_agent::turn::a_call_asking_to_wake_after_all_its_delegates_is_not_asked_again_until_the_last_ends`
`verified-by: bravebot_agent::turn::a_call_waiting_for_all_of_its_delegates_counts_each_end_whatever_its_label`
`verified-by: bravebot_agent::turn::a_delegates_report_reaches_the_planner_that_asked_for_it`
`verified-by: bravebot_agent::tools::tests::delegate_offers::the_start_message_names_what_a_delegate_was_started_without`
`verified-by: bravebot_agent::turn::a_checker_is_not_offered_the_worker_and_a_worker_it_starts_anyway_is_said_to_lack_writing`
`verified-by: bravebot_agent::turn::a_fan_out_from_a_run_that_cannot_write_says_once_that_each_was_started_without_writing`

<a id="AGENT-4"></a>
### AGENT-4: what shape the report takes is not the tool's to decide

The delegate's answer is still labelled when it arrives, and presented like any other result.
The tool reads none of it: whether the planner is shown the words or a reference to them follows
from the label the delegate's own context earned.

`verified-by: bravebot_agent::turn::a_delegates_report_reaches_the_planner_that_asked_for_it`
`verified-by: bravebot_agent::turn::what_a_delegate_read_never_reaches_the_planner_that_asked`
`verified-by: bravebot_agent::turn::the_shape_a_report_takes_follows_the_label_of_the_delegate_that_wrote_it`

<a id="AGENT-5"></a>
### AGENT-5: one call may fan a task out, and every delegate it starts is gated on its own

`each` names one delegate per entry. Each is told the shared `task` followed by its own entry,
and is otherwise a delegate like any other: it passes the same gate, takes its own number, holds
its own copy of the command approvals a person has given, which come back to the session when it
ends ([delegation.md](../delegation.md)), and shares the one live file authority with its parent
and siblings ([trust-map.md](../trust-map.md)). A call naming more than eight, or naming
none, is refused and starts nothing. The text of `each` says that one call starts at most that
many and that a further call with the same `task` starts more, and takes the figure from the one
the refusal enforces.

An entry is a string, which is added to the shared `task` as above, or an object with only the keys
`task`, `kind`, `model`, `effort`, `budget` and `after`. An object's `task` is added to the shared `task` as a
string entry is. `after` is the position, counting from 1, of an earlier entry of the same list,
and makes the entry wait for that entry's delegate to finish
([DELEGATE-78](../delegation.md#DELEGATE-78)). A string entry waits for nothing.
A key an object leaves out takes the call's value: the call's `kind`, and the
call's `model`, `effort` and `budget` where the call names any. An entry's `model` and `effort`
replace, for that delegate, the call's string or the call's list element at the entry's position
([AGENT-9](#AGENT-9)), and its `budget` and `kind` are read as the call's are
([AGENT-7](#AGENT-7), [AGENT-1](#AGENT-1)). An object holds no other key: `goal`, `stop`, `temperature`,
`tools`, `mcp_servers` and `isolation` are refused like any unknown key, so an entry cannot add a
tool, a server, a checkout, a goal or a stop to what the call and the delegate's kind allow. Each
delegate an object starts passes the same gate as one started by a separate call, so nothing an
entry names is read more loosely than the call's own field would be. A refusal about an entry
(an entry that is neither a string nor an object, an unknown key, an unknown kind, a model outside
the set a call may name, a malformed or private budget, an `after` that is not the position of an
earlier entry) names the entry's position, counting from 1,
and is made before any delegate starts, so a call with one bad entry starts none. The checkout rule
is read for every entry before the first delegate starts, and every checkout needed by an entry
that starts with the call is made before any does.
The checkouts of the entries that start with the call are made then in the order of the entries,
and a waiting entry's checkout is made when it starts, so it holds what was written while the
entry waited. The reader, already-in-a-checkout and read-only-sandbox rules are read for every
entry before the first delegate starts, so a reader entry under the call's `isolation`, or an entry
whose definition asks for a checkout where the planner already works in one or the sandbox is
read-only, is refused naming the entry and starts none, however many entries came before it.
Whether a checkout can be made of the repository is only tried when an entry starts: an entry that
starts with the call is refused the same way, the checkouts already made for the call being
removed, and a waiting entry can be refused then. The limit of
eight delegates is the same whatever the entries are. Where the entries name different kinds, the
result lists the kinds, as a comma list with `and` before the last when there are three or more.

A call that meets the turn's ceiling on delegates
([DELEGATE-7](../delegation.md#DELEGATE-7)), or the time a person's limit in seconds leaves
([DELEGATE-29](../delegation.md#DELEGATE-29)), part-way starts the ones that fit and says how many
did not start, and why.

**Why.** A planner starting four delegates one call at a time writes four near-identical
paragraphs, and none of them starts until the last word of the last copy is written. The prose is
on the critical path and only the driver reads it.

**Why each is gated separately.** A fan-out is several runs. A gate that saw one of them would be
approving the rest on the strength of a sibling, and the entries are the part that differs.

**Why a ceiling at all.** Not authority: the planner can already have as many running one call at a time
as the turn's ceiling allows, and each passes the same gate either way. It is the cost of asking that changes, and a
field turning one sentence into an unbounded number of runs at once is worth a bound.

`verified-by: bravebot_agent::turn::one_call_can_fan_a_task_out_over_several_delegates`
`verified-by: bravebot_agent::turn::a_fan_out_past_the_ceiling_is_refused_and_starts_nothing`
`verified-by: bravebot_agent::turn::a_fan_out_that_meets_the_turns_ceiling_starts_what_fits_and_says_what_did_not`
`verified-by: bravebot_agent::turn::a_fan_out_that_meets_the_reserve_part_way_starts_what_fits_and_says_what_did_not`
`verified-by: bravebot_agent::turn::a_fan_out_that_names_no_delegate_is_refused_and_starts_nothing`
`verified-by: bravebot_agent::tools::tests::delegate_offers::the_each_field_says_one_call_starts_at_most_the_fan_out_limit`
`verified-by: bravebot_agent::tools::tests::delegate_offers::an_empty_each_is_refused_with_a_sentence_saying_it_was_empty`
`verified-by: bravebot_agent::tools::tests::delegate_offers::each_delegate_is_told_the_shared_task_followed_by_its_own_entry`
`verified-by: bravebot_agent::tools::tests::delegate_offers::each_entry_object_starts_delegates_of_different_kinds`
`verified-by: bravebot_agent::tools::tests::delegate_offers::each_entry_omitted_fields_take_the_calls_values`
`verified-by: bravebot_agent::tools::tests::delegate_offers::each_entry_string_is_added_to_the_task`
`verified-by: bravebot_agent::tools::tests::delegate_offers::each_entry_with_unknown_key_is_refused_naming_it_and_starts_none`
`verified-by: bravebot_agent::tools::tests::delegate_offers::each_entry_goal_and_stop_are_refused`
`verified-by: bravebot_agent::tools::tests::delegate_offers::each_entry_cannot_name_tools_servers_or_checkout`
`verified-by: bravebot_agent::tools::tests::delegate_offers::each_still_holds_at_most_the_fan_out_limit_with_objects`
`verified-by: bravebot_agent::tools::tests::delegate_offers::the_result_names_each_kind_when_entries_differ`
`verified-by: bravebot_agent::tools::tests::delegate_offers::the_result_lists_three_kinds_with_commas`
`verified-by: bravebot_agent::tools::tests::delegate_offers::a_reader_entry_refused_for_isolation_starts_no_delegate`
`verified-by: bravebot_agent::tools::tests::delegate_offers::a_checkout_that_cannot_be_made_for_a_later_entry_starts_no_delegate`
`verified-by: bravebot_agent::tools::tests::delegate_offers::a_checkout_made_for_an_entry_whose_delegate_did_not_start_is_removed`
`verified-by: bravebot_agent::tools::tests::delegate_offers::each_entry_temperature_is_refused`
`verified-by: bravebot_agent::tools::tests::delegate_offers::each_entry_of_another_type_is_refused_naming_it_and_starts_none`
`verified-by: bravebot_agent::tools::tests::delegate_offers::each_entry_with_a_task_that_is_not_text_is_refused_and_starts_none`
`verified-by: bravebot_agent::tools::tests::delegate_offers::each_entry_with_a_model_that_is_not_a_name_is_refused_and_starts_none`
`verified-by: bravebot_agent::tools::tests::delegate_offers::each_entry_effort_schema_matches_the_calls`
`verified-by: bravebot_agent::tools::tests::delegate_offers::an_entry_after_anything_but_an_earlier_entry_is_refused_and_starts_none`
`verified-by: bravebot_agent::tools::tests::delegate_offers::a_waiting_entry_is_not_started_or_checked_out_and_keeps_its_share`
`verified-by: bravebot_agent::turn::a_command_approved_always_in_one_delegate_stays_out_of_a_sibling`
`verified-by: bravebot_core::policy::what_a_person_vouched_for_running_inside_a_delegate_is_kept`
`verified-by: bravebot_core::policy::a_delegate_that_answered_nothing_takes_nothing_away`
`verified-by: bravebot_agent::turn::a_delegate_that_stopped_after_a_person_vouched_still_brings_the_answer_home`
`verified-by: bravebot_agent::turn::overlapping_delegate_writes_follow_effect_order_in_both_collection_orders`
`verified-by: bravebot_core::file_authority::completion_observes_ancestor_decisions_but_not_sibling_decisions`

<a id="AGENT-6"></a>
### AGENT-6: `mcp_servers` lists the servers a worker keeps, and can only take servers away

`mcp_servers` is optional: a list of server aliases, each written as it appears in the names of
the server's tools the planner is offered. A worker started by a call with a list holds the grant of
each listed server it would otherwise hold, and of no other server, so an empty list starts a worker
holding none. The list applies after the definition's own `mcpServers:` line
([DELEGATE-24](../delegation.md#DELEGATE-24)), so a server the definition leaves off stays off
whatever the call lists. A call without the field gives the worker what
[DELEGATE-4](../delegation.md#DELEGATE-4) gives it. A reader and a checker hold no server either way.
In a fan-out the list applies to every delegate the call starts. The trail names each grant the
list left out, and each listed server the delegate went without because its kind or definition
leaves it off.

A name the run holds no grant for is refused, nothing starts, and the refusal lists the servers the
run holds. The list must be public, and its names are compared with the run's grants only after
the integrity gate has passed, as `kind` is ([AGENT-1](#AGENT-1)).

**Why the call and not only a definition.** A definition is written before any session, so it
cannot know which servers a session will reach or what one task needs. The planner starting a
worker knows both. Without the field, a worker sent to fix a Rust bug holds the mail server its
parent holds for something else, and every call it makes to that server is one more prompt for the
person.

**Why refused rather than dropped.** A definition naming a server the session did not reach was
written before the session, so the name is dropped and said. The planner writes its list in the
turn, choosing from tools it is shown, so a name outside them is a mistake. Dropping it would start
a worker without a server the planner meant it to have.

**Why it widens nothing.** Each name selects from grants the run already holds, after every other
narrowing, so the most a list can do is leave the worker as it would have been
([DELEGATE-4](../delegation.md#DELEGATE-4)).

`verified-by: bravebot_core::policy::a_worker_spawned_keeping_no_server_holds_none`
`verified-by: bravebot_core::policy::a_worker_spawned_keeping_one_server_holds_only_that_one`
`verified-by: bravebot_core::policy::a_server_this_run_holds_no_grant_for_cannot_be_kept`
`verified-by: bravebot_core::policy::a_private_server_list_cannot_direct_a_delegate`
`verified-by: bravebot_core::policy::a_worker_delegate_holds_the_servers_its_parent_holds_and_no_other`
`verified-by: bravebot_agent::tools::tests::delegate_offers::a_server_list_that_is_not_a_list_of_names_is_refused`
`verified-by: bravebot_agent::mcp::a_worker_keeping_no_server_is_sent_its_parents_list`
`verified-by: bravebot_core::policy::a_fallen_run_is_refused_before_a_server_list_is_compared_with_its_grants`

<a id="AGENT-7"></a>
### AGENT-7: `budget` bounds each delegate's tokens, and can only lower the definition's

`budget` is optional: a count of tokens above zero, written as a number or in the words `/limit`
takes (`500k`, `2m`). Each delegate the call starts carries the least of this figure and its
definition's `budget:` ([DELEGATE-29](../delegation.md#DELEGATE-29)), and of what its parent may
share under its own, which is three quarters of what the parent has not spent, so a call without the
field leaves the definition's in force and a figure above the definition's changes nothing. In a
fan-out the figure applies to each delegate separately, and
one delegate's spend is not another's. A delegate that spends it loses its tools and answers with
what it has, and the planner is told so beside the report. What the delegate spent on checks of
content nobody vouched for and on processors is not counted toward it
([DELEGATE-29](../delegation.md#DELEGATE-29)).
Every request counts the whole conversation so far, so a figure buys a few dozen requests and not a
few dozen thousand tokens of reading. A delegate pays for the delegates it starts from its own
budget and gives them only part of what it has left, and the field's description says both.

A value that is not a count of tokens above zero is refused with what the field takes, and nothing
starts. The figure must be public and is read only after the integrity gate has passed, as `kind`
is ([AGENT-1](#AGENT-1)); a private figure is refused, as a private `mcp_servers` list is
([AGENT-6](#AGENT-6)). Credits are not accepted, since they cannot be attributed to one delegate.

An `each` entry that is an object may carry its own `budget` ([AGENT-5](#AGENT-5)), which replaces
the call's figure for that delegate and is bound the same way: it is the least of the entry's figure
and the definition's, so a figure above the definition's is not refused and only lowers, as in a
separate call. A malformed or private figure in an entry is refused naming the entry's position, and
nothing starts.

**Why the call may set it.** A figure that only lowers a bound leaves what the delegate may do as
it was, so there is nothing for it to widen. [DELEGATE-6](../delegation.md#DELEGATE-6) keeps the
round bound out of the call because a larger figure would be authority; a smaller one is not.

`verified-by: bravebot_agent::tools::tests::delegate_offers::a_budget_that_is_not_a_count_of_tokens_is_refused`
`verified-by: bravebot_agent::tools::tests::delegate_offers::the_budget_description_says_a_figure_buys_requests_and_not_tokens_of_reading`
`verified-by: bravebot_core::policy::a_call_budget_can_only_lower_the_definitions`
`verified-by: bravebot_core::policy::a_private_budget_cannot_direct_a_delegate`
`verified-by: bravebot_core::policy::each_delegate_of_a_fan_out_carries_the_figure`
`verified-by: bravebot_agent::turn::a_call_budget_stops_a_delegate_and_cannot_raise_the_definitions`
`verified-by: bravebot_agent::turn::a_delegate_that_fans_out_keeps_its_tools_after_its_children_spend_what_they_carry`
`verified-by: bravebot_agent::tools::tests::delegate_offers::each_entry_budget_above_the_definition_only_lowers`
`verified-by: bravebot_agent::tools::tests::delegate_offers::each_entry_with_bad_budget_is_refused_and_starts_none`

<a id="AGENT-8"></a>
### AGENT-8: the text of `kind` names the round limit of each kind it lists

Each line of the `kind` parameter's description ends with the number of rounds a delegate of that
kind makes before it loses its tools, and the description says once what a round is: one reply with
its tool calls. The number is [`Kind::rounds`](../delegation.md#DELEGATE-6) of the line's kind. A line
for a definition carries its kind's number, not the definition's own `rounds:` and not the kind's
ceiling. A person's `maxDelegateRounds` ([DELEGATE-59](../delegation.md#DELEGATE-59)) lowers the number to
the setting where it is smaller. A line for a definition that names an external worker carries no round
limit, since that delegate runs no rounds here ([WORKER-9](../external-workers.md#WORKER-9)).

**Why.** The planner writes the task and has no other way to learn how much work fits in a
delegate. A task sized to a figure it was never given ends with the delegate's tools removed part
way through.

**Why only the parameter text.** The tool's description names neither of the bounds on the tree
([DELEGATE-7](../delegation.md#DELEGATE-7)), and a delegate's own rounds are not one of them. The
most one call starts ([AGENT-5](#AGENT-5)) is a limit on a call and not a bound on the tree, and is
stated in the text of `each`. The lines of `kind` serve an entry's own `kind` as they serve the
call's ([AGENT-5](#AGENT-5)).

`verified-by: bravebot_agent::tools::tests::delegate_offers::each_kind_the_planner_may_pick_names_the_rounds_it_allows`
`verified-by: bravebot_agent::tools::tests::delegate_offers::a_definition_naming_a_worker_is_listed_with_no_round_limit`
`verified-by: bravebot_agent::tools::tests::delegate_offers::the_way_to_delegate_is_described_without_the_numbers_that_bound_it`
`verified-by: bravebot_agent::tools::tests::delegate_offers::the_each_field_says_one_call_starts_at_most_the_fan_out_limit`

<a id="AGENT-9"></a>
### AGENT-9: `model` and `effort` name what each delegate runs on, and are read only after the integrity gate

`model` and `effort` are optional, and each is a string or a list of strings. A call with `model`
runs each delegate it starts on that model in place of its definition's
([DELEGATE-22](../delegation.md#DELEGATE-22)), and a call with
`effort` runs each at that level in place of its definition's
([DELEGATE-27](../delegation.md#DELEGATE-27)). A call without the field leaves the definition's
value, or the turn's where the definition names none. In a fan-out a string applies to every
delegate the call starts. A list gives each delegate its own value, in the order of `each`, so one
call can start delegates on different models and at different levels. A list must have one
element per delegate. `inherit`, as the string or as an element, read case-insensitively, names
no model or level for its delegate, as it does in a definition, so that delegate keeps its
definition's value, or the turn's where the definition names none. In `["inherit", "high"]` the
first delegate keeps its definition's level and the second runs at `high`. The word is read in
the planner's own argument before the kernel is handed anything, so the kernel is handed no value
for that delegate and compares none. The schema offers `effort` the five levels the driver sends
and `inherit` in its string form, and a list of strings in its other form. A value that is not a
non-empty string, a list of a different length, and a list with an element that is not a non-empty
string are each refused with a sentence naming the field, and nothing starts. An `effort` word, or
element, that is none of the five levels, read case-insensitively, and is not `inherit` is refused
the same way, the sentence naming the five levels, before the kernel is handed anything. The word
is the planner's own argument, so the check reads no content. A definition's such word is reported
and its file still loads ([DELEGATE-27](../delegation.md#DELEGATE-27)), because a person wrote the
file before the turn and is told about it, and the planner that wrote a call's word is told at once
and can call again.

An `each` entry that is an object may carry its own `model` and `effort` ([AGENT-5](#AGENT-5)). Its
value replaces, for that delegate, the call's string or the call's list element at the entry's
position, and `inherit` keeps its meaning. A key the entry leaves out takes the call's value there.
The entry's value is labelled, checked and gated as the call's is, so a model outside the set a
person wrote is refused naming the entry's position, and nothing starts.

The driver does not choose a model or a level for a delegate. Each delegate runs on what the
call, its definition or the turn names, in that order, and nothing in the driver picks one from
the task.

Each value, and each element of a list, is labelled as the planner's argument and goes to the
kernel with its own delegate. It must be public and is read only after the integrity gate has
passed, as `budget` is
([AGENT-7](#AGENT-7)). A run that has met something untrusted is refused before the value is read,
so a model or level taken from a processor's output or from a file a delegate read never selects
what a delegate runs on.

**What a person approves.** A model is where a delegate's requests go and what they cost, so it is
routing ([ROUTE-7](../routing.md#ROUTE-7)). The field a person could approve alone is the set of
model names a call may select from, all written by a person before the turn: the tier words
`opus`, `sonnet` and `haiku`, the keys of `modelNames` in the person's settings, each model an AWS
account or a gateway in the person's configuration offers, and each model a loaded definition
names. A model an AWS account offers is named by the id a request sends. A model a gateway lists is
named as `<id>/<key>`, and as the bare key where a request naming that key goes to that gateway,
as [BACKEND-18](../backends.md#BACKEND-18) spells it.
The `provider` block and the Bedrock variables are read from the layers that may name them
([BACKEND-24](../backends.md#BACKEND-24)), so a checkout adds no name. `modelNames` is an object of name to model, such as
`{"astra": "astra-6.3", "cheap": "haiku"}`, read from the person's own file and the file
`--settings` names only ([BACKEND-24](../backends.md#BACKEND-24)): a project or local layer naming
it is not obeyed, and the managed file is not read for it, since a checkout's file would otherwise
choose where a call may send a delegate's requests. The kernel compares the declassified value,
trimmed, with that set and nothing else, before a place in the tree is taken, so selecting from it
is what `kind` does under [AGENT-1](#AGENT-1). A name outside the set is refused, the refusal
names the set, and nothing starts. The kernel compares every model the call names when it gates
each delegate, so a list that names one outside the set is refused at its first delegate and
starts none. The level is one of five words the driver wrote, and selects no destination.

A name in the set resolves as any named model does: a key of `modelNames` to the model it maps,
then a tier word to the model it stands for. The resolved model then passes every check a
definition's model passes under [DELEGATE-22](../delegation.md#DELEGATE-22): the managed layer's
refusal, a `<id>/<name>` with no `provider` block of that id, and a sign-in it needs. A delegate
answered by a different model says so, naming the call's name as it would a definition's. A
definition's `model:`, `--model`, `/advisor` and the `advisorModel`, `fallbackModel`,
`summaryModel`, `processorModel` and `planModel` settings resolve a key of `modelNames` the same
way. The `model` setting, the default model, is not read through `modelNames`, so the managed
layer's lists and the check for a `<id>/<name>` with no `provider` block judge it as the request
carries it.

`verified-by: bravebot_agent::tools::tests::delegate_offers::the_planner_is_offered_a_model_and_an_effort_for_its_delegates`
`verified-by: bravebot_agent::tools::tests::delegate_offers::a_model_or_effort_that_is_not_a_name_is_refused`
`verified-by: bravebot_agent::tools::tests::delegate_offers::an_effort_that_names_no_level_is_refused_before_anything_starts`
`verified-by: bravebot_agent::tools::tests::delegate_offers::every_delegate_of_a_call_runs_on_the_model_and_effort_it_named`
`verified-by: bravebot_config::lib::a_call_may_name_every_model_the_configuration_offers`
`verified-by: bravebot_config::lib::a_call_may_not_name_a_bare_key_that_reaches_another_service`
`verified-by: bravebot_agent::turn::a_call_naming_a_gateways_model_runs_on_that_gateway`
`verified-by: bravebot_agent::tools::tests::delegate_offers::one_call_runs_each_delegate_on_its_own_model_and_effort`
`verified-by: bravebot_agent::tools::tests::delegate_offers::a_list_of_models_or_efforts_must_name_one_for_each_delegate`
`verified-by: bravebot_core::policy::a_calls_model_and_effort_replace_the_definitions`
`verified-by: bravebot_core::policy::a_private_model_or_effort_cannot_direct_a_delegate`
`verified-by: bravebot_core::policy::a_fallen_run_is_refused_before_a_calls_model_is_read`
`verified-by: bravebot_agent::tools::tests::delegate_offers::a_calls_model_and_effort_replace_a_definitions_and_inherit_keeps_it`
`verified-by: bravebot_core::policy::a_call_may_name_only_a_model_a_person_wrote_in_advance`
`verified-by: bravebot_config::lib::a_mapped_model_name_resolves_to_its_model_and_may_be_named`
`verified-by: bravebot_config::settings::only_the_persons_files_map_model_names_and_only_to_words`
`verified-by: bravebot_agent::turn::a_calls_model_resolves_through_the_persons_names_and_passes_a_definitions_checks`
`verified-by: bravebot_agent::tools::tests::delegate_offers::a_list_with_one_name_a_call_may_not_give_starts_no_delegate`
`verified-by: bravebot_agent::tools::tests::delegate_offers::each_entry_with_model_outside_the_set_is_refused_and_starts_none`
`verified-by: bravebot_agent::tools::tests::delegate_offers::each_entry_model_replaces_the_calls_model_at_its_position`
`verified-by: bravebot_agent::tools::tests::delegate_offers::each_entry_effort_replaces_the_calls_effort_at_its_position`
`verified-by: bravebot_agent::turn::a_list_with_one_model_or_effort_a_call_may_not_name_starts_no_delegate`
`verified-by: bravebot_core::policy::a_calls_other_models_are_checked_with_its_first_delegate`
`verified-by: bravebot_config::lib::the_default_model_is_checked_as_it_is_sent_and_not_as_model_names_maps_it`
`verified-by: bravebot_ui_bridge::models::the_window_judges_the_configured_model_as_written_and_not_through_model_names`
`verified-by: bravebot_config::lib::the_advisor_setting_resolves_a_model_names_key_to_the_model_it_maps_to`
`verified-by: bravebot_cli::running::a_model_names_key_given_to_the_model_flag_is_sent_as_the_model_it_maps_to`

<a id="AGENT-10"></a>
### AGENT-10: `temperature` names the sampling temperature each delegate's requests ask for

`temperature` is optional. It is a number from 0 to 2, or a list of such numbers with one element
per delegate in the order of `each`. A figure written as a string is taken too. In a fan-out a
number applies to every delegate the call starts, and a list gives each its own. A call without
the field sends no temperature, so each service keeps its own default. No definition, setting or
other request names one. A value that is not a number from 0 to 2, and a list of a different
length or with such an element, are refused with a sentence naming the field and the range, and
nothing starts. The figure is the planner's own argument, so the check reads no content.

Each figure is labelled as the planner's argument and goes to the kernel with its own delegate, as
`effort` does under [AGENT-9](#AGENT-9). It must be public. The kernel compares every figure the
call names, with the function that compares a call's efforts, so a list holding a private one is
refused at its first delegate and starts none. It is read only after the integrity gate has
passed, so a figure taken from a processor's output or a file a delegate read never decides how a
delegate samples. The delegate's spec carries the figure, and every request the delegate makes
over the chat-completions protocol, which OpenRouter and the other OpenAI-compatible gateways
speak, sends it as `temperature`. The other protocols send none yet. It selects no destination
and no cost, so no person approves it.

`verified-by: bravebot_agent::tools::tests::delegate_offers::a_temperature_is_offered_as_a_number_and_checked_before_anything_starts`
`verified-by: bravebot_agent::tools::tests::delegate_offers::one_call_runs_each_delegate_at_its_own_temperature`
`verified-by: bravebot_core::policy::a_calls_temperature_reaches_the_spec_and_a_private_one_starts_none`
`verified-by: bravebot_aichat::protocol::a_temperature_is_sent_only_where_one_was_asked_for`
`verified-by: bravebot_agent::turn::a_calls_temperature_reaches_that_delegates_request_alone`
`verified-by: bravebot_agent::turn::a_calls_temperature_reaches_a_shaped_delegates_one_request`
`verified-by: bravebot_agent::turn::a_calls_temperature_reaches_that_delegates_compaction_request`

<a id="AGENT-11"></a>
### AGENT-11: `total_budget` caps what one call's delegates may spend between them

`total_budget` is optional and takes the figures `budget` takes ([AGENT-7](#AGENT-7)): a count of
tokens above zero, as a number or in `/limit`'s words. The driver divides it equally among the
delegates the call asks for, rounded down, and each carries the least of its definition's `budget:`,
the call's `budget`, its share, and what its parent has left under its own
([DELEGATE-69](../delegation.md#DELEGATE-69)). The cap only lowers: a call whose bounds add up to
more than it is not refused but lowered to the shares, and a bound already below the share is kept.
A total below the number of delegates leaves a share of zero and is refused, and nothing starts.

The call's result names the cap, the share each delegate carries and which entries of `each`, from
one, had their bound lowered by the share. A call with no `total_budget`, from a run holding no
budget of its own, is told in the same place the sum of the budgets its delegates were left with,
or that at least one has none and the sum is not bounded. Where an entry waits
([DELEGATE-78](../delegation.md#DELEGATE-78)), the result says this of the delegates started now,
and the notice of each entry started later says what that one may spend and whether the share
lowered it.

A value that is not a count of tokens above zero is refused naming `total_budget`, and nothing
starts. The figure must be public and is read only after the integrity gate has passed, as `budget`
is. Credits are not accepted. A delegate's own delegates stay inside what it has left.

**Why.** `budget` is per delegate, so without a cap on the whole call a fan-out of eight at `2m`
can spend sixteen million.

`verified-by: bravebot_agent::tools::tests::delegate_offers::a_total_budget_that_is_not_a_count_of_tokens_is_refused`
`verified-by: bravebot_agent::tools::tests::delegate_offers::the_planner_is_offered_a_total_budget_for_a_call`
`verified-by: bravebot_core::policy::a_total_budget_is_divided_among_the_delegates_of_the_call`
`verified-by: bravebot_core::policy::a_total_budget_below_the_number_of_delegates_starts_none`
`verified-by: bravebot_core::policy::a_total_budget_equal_to_the_number_of_delegates_gives_each_one_token`
`verified-by: bravebot_core::policy::a_private_total_budget_cannot_direct_a_delegate`
`verified-by: bravebot_core::policy::a_fallen_run_is_refused_before_a_calls_total_budget_is_read`
`verified-by: bravebot_agent::turn::a_total_budget_gives_each_delegate_of_a_fan_out_an_equal_share_and_says_so`
`verified-by: bravebot_agent::turn::a_call_with_no_total_budget_is_told_what_its_delegates_may_spend_between_them`
`verified-by: bravebot_agent::tools::tests::delegate_offers::a_run_holding_a_budget_is_not_told_what_its_delegates_may_spend_between_them`
`verified-by: bravebot_agent::tools::tests::delegate_offers::a_call_with_a_waiting_entry_is_told_the_budgets_of_the_entries_started_now`
`verified-by: bravebot_agent::turn::an_entry_started_later_tells_the_planner_its_budget`

<a id="AGENT-12"></a>
### AGENT-12: `goal` sets the condition each delegate is judged against, and is read only after the integrity gate

`goal` is optional: a string, a condition in a sentence or two, at most 4,000 characters, that the
delegate's own transcript can show ([DELEGATE-70](../delegation.md#DELEGATE-70)). Each delegate the
call starts carries it in place of its definition's `goal:`, and a call without the field leaves the
definition's in force. In a fan-out the one goal applies to every delegate the call starts. Each
time the delegate would answer, it is judged against the goal and sent back with the judge's reason
while it is not met, at most five times, and the report says how the goal ended. The judge sees only the
delegate's transcript and the driver's counts of commands run and writes made, so a condition no
transcript can show ("the code is clean") spends the send-backs and ends as given up, and the
field's description says so.

A value that is not a non-empty string of at most 4,000 characters is refused with what the field
takes, and nothing starts. The goal must be public and is read only after the integrity gate has
passed, as `kind` is ([AGENT-1](#AGENT-1)): a run that has met something untrusted is refused
before it is read, and a private goal is refused, as a private `task` is
([AGENT-2](#AGENT-2)). A goal for a delegate whose definition declares an answer shape is refused,
as is one for a delegate whose definition declares `validate:`
([DELEGATE-74](../delegation.md#DELEGATE-74)). Under `each` every entry's definition is compared
before any delegate starts.
A goal for a delegate that cannot be started is refused as the same call without it is. Every
refusal starts nothing and takes no number. No other tool takes a `goal` that sets the condition a
delegate is judged against (`team_board`'s `goal` is the shared goal of a launch), and a delegate's
own `goal` sets only the goal of the delegates it starts.

**Why the call may set it.** The condition changes when a delegate is let go and what it is sent
back with, and nothing it may do: no kind, tool, server, checkout, round bound or token budget
moves. The planner that writes the task is the one that knows what finished looks like, and the
field is a string the planner wrote, which a person could not approve usefully apart from the task.
The rounds and tokens it costs come inside the delegate's own bounds
([DELEGATE-6](../delegation.md#DELEGATE-6), [DELEGATE-29](../delegation.md#DELEGATE-29)).

`verified-by: bravebot_agent::tools::tests::delegate_offers::a_calls_goal_reaches_every_delegate_in_place_of_the_definitions`
`verified-by: bravebot_agent::tools::tests::delegate_offers::a_goal_that_is_not_a_condition_is_refused_and_starts_nothing`
`verified-by: bravebot_agent::tools::tests::delegate_offers::a_goal_for_an_answer_shaped_definition_is_refused_in_the_call`
`verified-by: bravebot_agent::tools::tests::delegate_offers::a_goal_for_a_kind_the_parent_may_not_start_is_refused_like_the_same_call_without_one`
`verified-by: bravebot_agent::tools::tests::delegate_offers::only_spawn_agent_offers_a_goal_and_it_is_optional`
`verified-by: bravebot_agent::tools::tests::delegate_offers::the_goal_description_warns_what_the_judge_can_see_and_what_it_costs`
`verified-by: bravebot_core::policy::a_calls_goal_replaces_the_definitions`
`verified-by: bravebot_core::policy::a_goal_changes_no_kind_tool_round_or_budget`
`verified-by: bravebot_core::policy::a_private_goal_or_one_after_untrusted_content_is_refused`
`verified-by: bravebot_core::policy::a_goal_for_a_delegate_that_cannot_be_started_is_refused_and_changes_nothing`
`verified-by: bravebot_core::policy::a_delegates_goal_is_its_parents_and_its_own_call_sets_only_its_childs`
`verified-by: bravebot_core::policy::a_goal_with_a_later_entry_whose_definition_validates_its_work_starts_none`

<a id="AGENT-13"></a>
### AGENT-13: `references` names the planner's own references for each delegate of the call to hold

`references` is optional: a list of reference ids, as in `["ref:0", "ref:3"]`. It selects which
quarantined content another planner holds, which makes it routing. It applies to the call, so every
delegate the call starts is handed all of them, and an entry of `each` cannot name its own. A value
that is not a list of strings is refused, as are the lists
[DELEGATE-79](../delegation.md#DELEGATE-79) says the kernel does not accept, and nothing starts.

The ids are accepted, and any unread file among them is read, before the delegate gate is asked. A
call the gate then refuses has still read the file, and the person is told so.

`verified-by: bravebot_agent::turn::a_delegate_reads_the_reference_it_was_handed_and_is_not_told_the_files_name`
`verified-by: bravebot_agent::turn::an_entry_that_waits_is_handed_the_references_of_its_call`
`verified-by: bravebot_agent::turn::a_call_that_cannot_hand_its_references_starts_no_delegate`
