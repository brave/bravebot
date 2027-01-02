---
id: DELEGATE
title: Delegated agents
status: normative
governs:
  - crates/core/src/delegate.rs
  - crates/core/src/board.rs
  - crates/core/src/board/snapshot.rs
  - crates/agent/src/conversation.rs
  - crates/agent/src/turn.rs
  - crates/agent/src/turn/round_steps.rs
  - crates/agent/src/turn/task.rs
  - crates/core/src/message.rs
  - crates/core/src/policy.rs
  - crates/agent/src/messages.rs
  - crates/agent/src/tools/team_board.rs
  - crates/agent/src/team_acceptance.rs
  - crates/agent/src/tools/message.rs
  - crates/agent/src/agents.rs
  - crates/agent/src/delegate.rs
  - crates/agent/src/report.rs
  - crates/agent/src/timing.rs
  - crates/agent/src/shared.rs
  - crates/agent/src/scratch.rs
  - crates/config/src/settings.rs
  - crates/config/src/lib.rs
guards:
  - symbol: Policy::before_delegate
  - symbol: Policy::before_delegate_within
  - symbol: Policy::adopt_from_delegate
  - symbol: Policy::sink
  - symbol: Task::delegated
documented-by:
  - docs/website/docs/how-it-works.md
  - docs/website/docs/reference/tools.md
---

## Scope

A second planner, spawned by the first, with its own context and a narrower set of capabilities.
What fixes it before it exists, what it may do, what crosses back, and what does not. What a
processor is, and why that one holds nothing at all, is [processors.md](processors.md).

## Why it exists

A planner that runs the build reads the whole log. A planner that asks a delegate to run the
build is told what failed. The work happens either way and only one of them spends the
conversation on it, so a long task in a large tree stops being a race between finishing and
filling the context.

Nothing here is about trusting a second model more than the first. It is about where the reading
lands.

## What a delegate is

<a id="DELEGATE-1"></a>
### DELEGATE-1: a delegate is a planner, not a processor with tools

| | |
|---|---|
| Tools | its parent's list, as built when the delegate was spawned ([DELEGATE-35](#DELEGATE-35)); what it may call is what its capabilities reach, and a way to delegate only above the bottom of the tree. A call outside that is refused at dispatch |
| Memory | none of its parent's exchange: it begins with the task it was given and the references it was handed ([DELEGATE-79](#DELEGATE-79)), and, where its definition keeps a memory, with where that memory is, which it reads itself ([MEMORY-4](definition-memory.md#MEMORY-4)) |
| Conversation | a loop of its own, bounded; one request with no tools and no servers where its definition declares an answer shape ([DELEGATE-66](#DELEGATE-66)) |
| Reads | whatever its capabilities and the paths a person vouched for allow |
| Writes | files, each shown to a person first, and slots in a quarantine of its own |

A processor holds nothing at all because a processor with one tool would be a second planner with
untrusted content in its context. A delegate is the other half of that sentence: it holds
capabilities and it holds no untrusted content. Content it may not read is quarantined and it is
handed a reference, exactly as its parent would be, so there is no point in the run where
untrusted bytes and a capability are in the same context.

The planner is told this where it would otherwise delegate to get past a quarantine: the
`spawn_agent` description and a quarantined run result say that a delegate is quarantined exactly
as the planner is, so delegating a run whose output the planner may not read does not make that
output readable ([AGENT-1](tools/spawn-agent.md#AGENT-1), [RUN-14](tools/run.md#RUN-14)).

`verified-by: bravebot_agent::tools::tests::delegate_offers::a_delegate_is_offered_only_the_tools_its_capabilities_reach`
`verified-by: bravebot_agent::turn::what_a_delegate_could_not_read_is_quarantined_from_it_too`

<a id="DELEGATE-2"></a>
### DELEGATE-2: a run that has met something untrusted cannot delegate

The spawning run composes the task. A person may type guidance later
([DELEGATE-52](#DELEGATE-52)). A run whose own context has met untrusted bytes composes
tasks that are a function of them.
Delegating from one is refused outright rather than narrowed.

Private content is refused too, on either the task or the kind: the user's data may not become
another planner's prompt. That refusal reads the task's own label, and a task the planner writes is
read as routing, as a path is. So a task written after the planner was shown private content is not
refused. The delegate starts out holding what its parent held instead ([DELEGATE-8](#DELEGATE-8)).

**Why.** This is the clause the rest rests on. Without it, delegation is a way for untrusted
content to reach a planner's context by the long way round, and every other rule here would be
describing something that had already failed.

`verified-by: bravebot_core::policy::a_run_that_has_met_something_untrusted_cannot_delegate`
`verified-by: bravebot_core::policy::a_private_task_cannot_direct_a_delegate`
`verified-by: bravebot_core::policy::a_private_kind_cannot_direct_a_delegate_beside_a_public_task`

## What is fixed before it runs

<a id="DELEGATE-3"></a>
### DELEGATE-3: a kind is selected from a set the driver resolved

The planner names a kind and cannot describe one. A name is compared against a set the driver
fixed before the turn and matches or does not; a name matching nothing is refused, and there is no
spelling of it that reaches a capability set nobody wrote down.

The set holds the three kinds, which are this program's own, and whatever definitions
[DELEGATE-19](#DELEGATE-19) resolved from files. It is fixed before the turn and never added to
while one runs, and the refusal names what it holds, so a planner is told what it may actually
select rather than the three that were compiled in.

A definition file written during a turn is not in the set, since the set is fixed before the turn.
The refusal says so: it ends with the sentence that such a file is offered from the next turn
([INSTR-14](instructions.md#INSTR-14) holds the same for a file read in a turn). The sentence is
fixed and holds nothing the planner named.

**What comparing a name decides, and why that is sound.** A name has to be compared against the
set to select anything at all, and comparing it decides nothing an attacker steers because this
run has met nothing an attacker wrote ([DELEGATE-2](#DELEGATE-2)). That covers the name the planner
said. The *set* it is compared against is covered by [DELEGATE-20](#DELEGATE-20): once the
enumeration can come from a file, the enumeration is the thing an attacker would want to write, so
[LABEL-5](labels.md#LABEL-5)'s rule that a decision may be taken only from trusted content applies
to it and not only to the selection.

`verified-by: bravebot_core::delegate::a_kind_is_selected_from_the_enumerated_set_and_nothing_else`
`verified-by: bravebot_core::delegate::every_advertised_name_resolves_to_the_kind_it_names`
`verified-by: bravebot_core::delegate::a_name_no_definition_carries_selects_nothing`
`verified-by: bravebot_core::delegate::the_three_kinds_are_in_every_set`
`verified-by: bravebot_core::policy::a_kind_nobody_enumerated_is_refused`
`verified-by: bravebot_core::policy::a_refusal_names_the_definitions_this_session_resolved`
`verified-by: bravebot_core::policy::a_refusal_of_an_unknown_kind_says_a_definition_written_now_is_offered_next_turn`
`verified-by: bravebot_agent::tools::tests::team_board::a_board_task_of_an_unknown_kind_is_told_a_new_definition_is_offered_next_turn`
`verified-by: bravebot_agent::tools::tests::delegate_offers::the_kinds_the_planner_is_offered_are_the_ones_this_session_resolved`

<a id="DELEGATE-4"></a>
### DELEGATE-4: a delegate holds its kind's capabilities, narrowed by its parent's

The intersection, computed before the delegate exists and never widened afterwards. Delegation
redistributes authority and never creates it, so a delegate can hold nothing the run that spawned
it did not already hold, and a kind asking for more gets a delegate without it.

The three kinds are ordered, so choosing a wider one never costs a narrower one's reach:

| Kind | Holds | For |
|---|---|---|
| `reader` | reading | finding something out |
| `checker` | reading, running programs, asking a language server | finding out whether something works |
| `worker` | reading, running programs, asking a language server, writing files, calling each MCP server its parent may | finishing a sub-task |

A language server goes with running programs and never without it, because starting one runs the
project's build tooling ([LSP-9](tools/lsp.md#LSP-9)).

[CHECKOUT-3](checkouts.md#CHECKOUT-3) lets a checker or a worker work in
a checkout of its own, and refuses one to a reader.

A reader and a checker hold no MCP server's grant ([SERVERS-9](mcp-servers.md#SERVERS-9)). What a
server's tool does is the server's to say, so a call to one may write or run anything, and a worker
is the one kind already let write and run. No kind names a server, since which servers a session
reached is not known until it starts, so a worker holds a server's grant only where its parent
does. Its definition ([DELEGATE-24](#DELEGATE-24)) and the call that starts it
([AGENT-6](tools/spawn-agent.md#AGENT-6)) may narrow which of those it keeps.

Every kind additionally reaches the network, because a planner is a model call and the request out
is egress like any other. No tool of this program's that a delegate may call reaches it, so what
it buys is the ability to ask the endpoint on that delegate's behalf. A kind without it is a kind
that cannot think.

A delegate's tool list is its parent's ([DELEGATE-35](#DELEGATE-35)), so a tool a kind may not call
is listed. What a kind may call is decided at dispatch from the capabilities the delegate holds,
not from the list: a call to a tool the kind does not hold, or one that is never delegated, is
refused before any tool arm runs and before anyone is asked ([DELEGATE-35](#DELEGATE-35)).

A `kind` an `each` entry names ([AGENT-5](tools/spawn-agent.md#AGENT-5)) passes this gate as a separate call naming it would.

A delegate naming a tool that reaches the network anyway is refused the same way. The network
capability is held, so no capability gate refuses that call, which is why the names a delegate may
not call are written out as a refusal at dispatch. The planner is told in the `spawn_agent`
description that a delegate cannot call `fetch_url` or `download_url`
([AGENT-1](tools/spawn-agent.md#AGENT-1)). The description does not name `web_search`, which a
planner is offered only where a key source is configured, a variable `webSearch.env` names that holds
text or a key file ([WEBSEARCH-4](tools/web-search.md#WEBSEARCH-4)); a delegate that is told to call
it is refused at dispatch ([WEBSEARCH-8](tools/web-search.md#WEBSEARCH-8)).

`verified-by: bravebot_core::policy::a_delegate_holds_no_more_than_the_run_that_spawned_it`
`verified-by: bravebot_core::delegate::the_kinds_are_ordered_by_what_they_hold`
`verified-by: bravebot_core::delegate::a_kind_holds_a_language_server_exactly_where_it_may_run_programs`
`verified-by: bravebot_core::delegate::naming_lsp_without_run_holds_no_language_server`
`verified-by: bravebot_agent::lsp::a_checker_and_a_worker_are_offered_lsp_and_a_reader_is_not`
`verified-by: bravebot_core::delegate::every_kind_can_reach_the_endpoint_and_nothing_else_remote`
`verified-by: bravebot_agent::tools::tests::delegate_offers::no_kind_is_offered_a_tool_that_reaches_the_network`
`verified-by: bravebot_agent::turn::a_delegate_naming_fetch_url_reaches_no_host`
`verified-by: bravebot_agent::web_search::a_delegate_naming_web_search_is_refused_at_dispatch_and_sends_nothing`
`verified-by: bravebot_agent::tools::tests::tool_descriptions::the_planner_is_told_a_delegate_cannot_call_vet_content_ask_the_user_or_fetch`
`verified-by: bravebot_agent::turn::a_delegate_naming_download_url_is_refused_at_dispatch_and_writes_nothing`
`verified-by: bravebot_agent::delegate::no_kind_is_told_it_may_reach_the_network`
`verified-by: bravebot_core::delegate::only_a_worker_holds_the_servers_of_the_run_it_is_carved_from`
`verified-by: bravebot_core::delegate::a_worker_holds_no_server_its_parent_does_not`
`verified-by: bravebot_core::policy::a_worker_delegate_holds_the_servers_its_parent_holds_and_no_other`
`verified-by: bravebot_agent::mcp::a_reader_or_a_checker_delegate_holds_no_server_and_reaches_none`
`verified-by: bravebot_agent::mcp::a_worker_is_offered_only_the_servers_its_parent_holds`

<a id="DELEGATE-31"></a>
### DELEGATE-31: a run that holds no writing is refused a write at once, and told where its content goes

A reader and a checker may not call a tool that writes a file, although the tool is listed
([DELEGATE-35](#DELEGATE-35)), and a call that names `write_file` or
`edit_file` is refused before anything else is done with it: the path is not read, the body
is not scanned for credentials, no change is displayed, nobody is asked and no grant is issued. The
same holds for a worker or a definition whose held set leaves writing out
([DELEGATE-5](#DELEGATE-5)). The refusal says that this kind of delegate writes nothing and that
its content belongs in its report to the run that started it, and tells it not to retry. It names
no capability. A worker whose held set includes writing but whose `tools:` line leaves the tool out
is not refused by this clause: it is refused as any tool outside the line is, with one
`delegate_tools` denial and no question ([DELEGATE-35](#DELEGATE-35)).

The trail records the refusal once, as a denial under the capability principle, in the place the
refusals of a write in a mode that refuses writes and in a read-only sandbox are recorded: before
the credential scan, the display, the approval and the endpoint grant, none of which the call
reaches.

A run that holds writing has its write scanned, shown and put to a person as
[WRITE-3](tools/write-file.md#WRITE-3) and [EDIT-3](tools/edit-file.md#EDIT-3) say.

**Why.** A capability check placed after the question asks a person to approve a write that cannot
land, and in a mode that asks nothing the trail shows a scan, a display and an approval before the
denial. A refusal that says only that a capability is not granted gives the delegate no way
forward, so it retries.

**What the check reads.** The capabilities the run was started with, which the driver fixed before
the run ([DELEGATE-4](#DELEGATE-4)). It reads nothing the run met, so no decision is taken from
untrusted bytes ([LABEL-5](labels.md#LABEL-5)).

`verified-by: bravebot_agent::turn::a_reader_or_checker_delegate_naming_a_write_tool_is_refused_before_anyone_is_asked`
`verified-by: bravebot_agent::tools::tests::delegate_refusal::a_delegate_naming_any_tool_it_may_not_call_is_refused_by_dispatch_with_one_denial`

`the_main_session_and_an_addressed_worker_still_write_after_the_capability_check` and
`a_delegates_write_is_approved_on_its_own` in `crates/agent/tests/turn.rs` are the controls for a
run that holds writing.

A delegate holds a server's grant as its parent does and no more, and a result the person's
declaration releases ([SERVERS-32](mcp-servers.md#SERVERS-32),
[SERVERS-33](mcp-servers.md#SERVERS-33)) is released to it from that grant alone. A delegate
holding no grant for the server has no result, and a delegate has no `vet_content` to read one
that stayed a reference ([DELEGATE-24](#DELEGATE-24), [MCP-16](mcp.md#MCP-16)).

`verified-by: bravebot_agent::mcp::a_run_holding_no_grant_for_a_trusted_server_cannot_call_it_and_gets_no_trusted_result`

<a id="DELEGATE-5"></a>
### DELEGATE-5: the prompt belongs to the definition, and the planner writes no word of it

What a delegate is told about itself is a constant. The planner supplies the task and nothing
else, so there is no sentence it can write that changes what a delegate is rather than what it is
doing.

The constant may come from a definition rather than from this program, and that is the whole of
what a definition's body is. It is admissible for one reason: a definition is trusted
configuration or it does not load ([DELEGATE-20](#DELEGATE-20)). The clause that stops a *planner*
authoring a delegate's self-description is untouched.

The driver's own words bracket the body and are never replaceable by it: the guidance every
planner here gets comes before it, and what the delegate cannot do comes after. A body that could
displace the second would be a checked-in file telling a delegate it may do what its kind cannot,
which is [DELEGATE-4](#DELEGATE-4)'s sentence read backwards.

The words are in the delegate's first user message, not in its system message, whose bytes are its
parent's ([DELEGATE-35](#DELEGATE-35)). The order in that message is the kind sentence, the
may-delegate sentence, the budget sentence, the sentence that a delegate cannot fetch a URL, the
sentence that the delegate is not the agent of any definition, skill or role the parent's system
text describes, the definition body, the memory sentence, the limits of the kind, and the list of
the tools the delegate cannot call last, then the task, the entry and the checkout notice. The
limits and the list come after the body so that a body cannot displace them.

[MEMORY-4](definition-memory.md#MEMORY-4) adds a sentence of the driver's after the body: where the
definition's memory is and what the trust map says of it. No word of the memory itself goes in,
since a planner can write one.

**What it cannot do is chosen from what it holds, not from its kind.** The two stopped agreeing
the moment either could be narrowed: a `worker` spawned by a run that cannot write, or one whose
definition named only read tools, holds no write. Told its kind's paragraph it would plan around
a write it may not call and could not make, which is the opposite of what saying this is for.

**And composed from that set rather than picked from the kind nearest to it.** A held set is not a
point on the ladder of kinds: writing without running is a set a definition naming one write tool
produces and no kind has, and the nearest kind to it holds both. So reading, running and writing
are asked about separately, and what a delegate is told it can do is what it is offered.

`verified-by: bravebot_agent::delegate::each_kind_is_told_what_it_cannot_do`
`verified-by: bravebot_agent::delegate::every_kind_is_told_the_guidance_the_planner_is_told`
`verified-by: bravebot_agent::delegate::a_body_cannot_displace_what_a_kind_cannot_do`
`verified-by: bravebot_agent::delegate::the_guidance_every_planner_gets_comes_before_a_definitions_body`
`verified-by: bravebot_agent::delegate::a_definition_with_no_body_leaves_the_prompt_as_it_was`
`verified-by: bravebot_agent::delegate::a_narrowed_delegate_is_told_what_it_holds_rather_than_what_its_kind_holds`
`verified-by: bravebot_agent::turn::a_definition_names_the_delegate_a_turn_runs_and_says_what_it_is_for`
`verified-by: bravebot_agent::delegate::a_delegate_holding_writing_and_not_running_is_told_it_cannot_run_a_program`
`verified-by: bravebot_agent::delegate::what_a_delegate_is_told_it_can_do_is_what_it_is_offered`
`verified-by: bravebot_agent::delegate::a_delegate_holding_no_reading_is_not_told_it_may_read`
`verified-by: bravebot_agent::turn::a_delegates_kind_body_and_limits_come_after_the_shared_part`

<a id="DELEGATE-6"></a>
### DELEGATE-6: a delegate is bounded, by its definition beneath its kind's ceiling

Every kind carries a round limit: 60 for a `reader`, 80 for a `checker` and 120 for a `worker`. A
definition may name its own with `rounds:`, a whole number above zero, and its delegate runs to
that number instead. Each kind also carries a ceiling no definition passes: 120 for a `reader`
and 160 for a `checker`, twice their own, and 200 for a `worker`, the bound on a turn nobody is
watching. These are the figures with no setting. A person may lower every limit and ceiling with
`maxDelegateRounds` ([DELEGATE-59](#DELEGATE-59)), which holds each to the smaller of its own figure
and the setting. The call sets no round bound at all. On the limiting round the delegate loses its
tools rather than its run, and answers with what it has. [DELEGATE-29](#DELEGATE-29) adds a bound in
tokens. A goal ([DELEGATE-70](#DELEGATE-70)) adds no round: the rounds a delegate makes after it is
sent back for its goal are counted as any round is and come inside this bound, never past it.

A round is one reply of the delegate with its tool calls, however many calls it holds, and the
limit counts rounds. A delegate is told this in three places, and each is a constant or one of the
two counts the driver holds:

- Its prompt says its rounds are bounded, what a round is, and that a warning comes before the
  last of them. It names no figure, since a definition's `rounds:` may differ from its kind's.
- A delegate with a limit of more than one round is warned once, in the request after the round at
  which ten rounds remain, or at which one fewer than its limit remains where the limit is
  smaller. The warning gives the count left and the limit, says that after the last round it has no
  tools, and asks it to leave the working tree consistent (complete or abort a rebase, merge or
  cherry-pick in progress, commit or discard its edits) and to answer with what it did, what is
  left and the state it left the tree in. A delegate that has no tools left for another reason
  ([DELEGATE-25](#DELEGATE-25), [DELEGATE-29](#DELEGATE-29)) is not sent it. A delegate with a
  token budget is warned of that too, as [DELEGATE-29](#DELEGATE-29) says, and one near both is
  sent both.
- The notice on the limiting round says the delegate has used all its rounds.

Only a delegate is warned. A run that is not a delegate and carries a round limit
([TURN-2](turns.md#TURN-2)) is not.

A definition asking for more than its kind's ceiling is loaded with the ceiling, and the turn
says so, naming the definition, the number it asked for and the number it is given. An empty
`rounds:` line names no number, as an empty `model:` line names no model
([DELEGATE-22](#DELEGATE-22)), so its delegate runs to its kind's own. One whose value is not a
whole number above zero is a definition that does not load, and the notice names its file, as [DELEGATE-20](#DELEGATE-20) does for any
file that claims to be a definition and is not.

**Not a safety property.** A gate refuses on the last round what it refuses on the first. It
bounds futility, and it applies here because nobody is coming to stop a delegate: the person is
watching the turn, and a turn that has started several has no more idea than they do which of
them is making progress.

**Why a definition may choose it.** Whoever wrote down what a delegate is for knows how long that
takes better than its kind does: a staged migration needs more rounds than a lookup, and a lookup
still going at sixty has gone wrong. The number comes from a file somebody vouched for
([DELEGATE-20](#DELEGATE-20)), the same endorsement its body and its model rest on, and the
planner's call, which nobody vouched for, still sets nothing.

**Why a ceiling.** A delegate is a run nobody is watching, which is why each kind is bounded at
all, and a number with no ceiling would hand that bound to the file at whatever figure it wrote.
Twice a kind's own leaves room for a long sub-task, and no kind passes the bound an unwatched turn
carries ([TURN-2](turns.md#TURN-2)), since a delegate is one: a `worker`'s ceiling is that bound.

**Why hold the number rather than refuse the file.** A number past the ceiling says the task is
long, which the ceiling can honour as far as it goes, and refusing the file would lose the
delegate over a figure. It is said, because an author not told would read their number as the
one in force. A value that is no number has nothing in it to hold, so its file does not load.
Zero goes with it: the bound is checked after a round, so zero would run as one.

`verified-by: bravebot_core::delegate::every_kind_carries_a_bound`
`verified-by: bravebot_core::delegate::each_kinds_bound_and_ceiling_are_the_figures_a_person_is_told`
`verified-by: bravebot_core::delegate::a_definition_may_ask_its_kind_for_more_rounds_than_its_own`
`verified-by: bravebot_core::delegate::a_definition_naming_no_rounds_keeps_its_kinds_own`
`verified-by: bravebot_core::delegate::a_definition_may_set_its_own_bound_beneath_its_kinds_ceiling`
`verified-by: bravebot_core::delegate::a_definition_asking_past_its_kinds_ceiling_is_held_to_it`
`verified-by: bravebot_core::policy::a_kind_is_delegated_with_its_own_bound`
`verified-by: bravebot_core::policy::a_definition_is_delegated_with_the_bound_it_names`
`verified-by: bravebot_agent::agents::a_definition_reads_the_rounds_it_names`
`verified-by: bravebot_agent::agents::a_rounds_line_that_is_not_a_count_is_not_a_definition`
`verified-by: bravebot_agent::agents::a_definition_asking_past_its_kinds_ceiling_says_what_it_is_given`
`verified-by: bravebot_agent::turn::no_kind_lets_a_definition_run_longer_than_an_unwatched_turn`
`verified-by: bravebot_agent::delegate::every_kind_is_told_its_rounds_are_bounded_without_a_figure`
`verified-by: bravebot_agent::turn::a_delegate_is_warned_once_before_its_last_rounds_and_then_loses_its_tools`
`verified-by: bravebot_agent::turn::a_delegate_with_one_round_is_not_warned_ahead`
`verified-by: bravebot_agent::turn::a_delegate_is_warned_when_ten_rounds_remain_or_one_fewer_than_a_small_limit`
`verified-by: bravebot_agent::turn::a_bounded_turn_that_is_not_a_delegate_is_not_warned_ahead`
`verified-by: bravebot_agent::turn::a_delegate_stopped_by_a_person_is_not_warned_ahead_in_the_same_round`
`verified-by: bravebot_agent::turn::a_delegate_that_spent_its_token_budget_is_not_warned_ahead_in_the_same_round`

<a id="DELEGATE-26"></a>
### DELEGATE-26: a delegate that reached its bound says so beside its report

A delegate held to [DELEGATE-6](#DELEGATE-6)'s bound answers with what it has, which reads like a
finished answer. So the driver adds one sentence of its own, naming the bound and saying the work
may not be finished: to the planner's message, and to the person's note beside it.

The sentence sits beside the report rather than inside it, so the planner is told the same thing
whether it is shown the words or handed a reference to them
([AGENT-4](tools/spawn-agent.md#AGENT-4), [DELEGATE-8](#DELEGATE-8)). Nothing is derived from the
report.

A delegate that spent its whole budget and then did not answer at all is told of in the same terms.
There is no report to sit beside, so the sentence says the limit was spent and that the same task
will not get further; the person's note gains the bound the same way, in the catalog's words and
with the catalog's plural for the count ([LOCALE-5](localization.md#LOCALE-5)). Every other
sentence of the person's note, for a delegate that answered and one that did not (how it ended,
the token budget, what it ran and wrote, what became of its checkout, and the punctuation that
joins the parts), is read from the catalog in the same way, and the planner's sentences beside them
stay in the source. What the failure was stays the
fixed category, said to the planner only for a limit, an outage, a silence or a stopped reply as below
([BACKEND-37](backends.md#BACKEND-37)): the bound is two counts this driver holds, not a reason
read off a service's answer.

A delegate with a goal ([DELEGATE-70](#DELEGATE-70)) has the outcome of its goal said in the same
place and by the same means, beside the bound sentence where the bound also ended it.

**Why this case and not only the answering one.** It is the common way the bound is reached rather
than a corner of it. A delegate held to a tight bound loses its tools and is asked to answer; where
it asks for a tool instead, there is no answer to carry and the run ends as a failure. The planner
is then told only that the delegate did not finish, which reads as bad luck, so it spawns the same
delegate on the same task and the budget goes on repeats of a run that cannot end differently.

**A limit, an outage, a silence or a stopped reply is named, because a repeat meets it again.** A
delegate that ended rate-limited or unavailable is told of with its category and with the sentence
that starting the same delegate again meets the same limit, beside the bound sentence where the
bound was also spent. A delegate that ended transport or incomplete is told of with its category,
with the statement that the service sent no refusal, with the sentence that starting the same
delegate again on the same task may meet the same silence or stop the same way, and with the
instruction to split the task so that each delegate makes smaller replies or writes. The statement
that no refusal came is made because a planner left without a cause has written that a declined or
refused call might be it, and a transport or incomplete ending carries no refusal. The sentence does
not say that starting again will succeed or that the task need not change. A planner told only that
the delegate did not finish takes it for bad luck and starts the same delegate again, which makes
the same requests into the same ending. A transport ending also says which part of the request
ended: the connection could not be made or failed, the reply did not begin within the time it was
given, or the reply went quiet for longer than the gap allowed. One that ended on the connection is
not told to split the task, because smaller replies do not help a connection that failed. An
incomplete ending whose reply began and then went quiet past the gap says so. The person's note
names the same cause beside the category, with one catalog message for each cause so that no
message name is computed ([LOCALE-2](localization.md#LOCALE-2)). The planner's sentence is written by this driver for each of the four
categories from the closed name the trail records ([TRACE-8](trace.md#TRACE-8)), and for each cause
from the closed name the network layer chose from the kind of error the transport raised, so nothing the
service answered is carried ([BACKEND-37](backends.md#BACKEND-37)). A stop is told as which stop it
was: the person stopped the delegate, or the turn was stopped, which stops every delegate in it. The
second is not said to be the person's, since the turn's stop is also made by a client that cancels
the turn on its own and by the closing of a session. A delegate the person stopped whose
last request then failed is told that the person stopped it, then the failure's sentence
above where its category has one. A lost thread is told as the
driver having lost the delegate's thread with no record of how it ended or what it did. Each of
these is a fixed sentence chosen from the `Finish` variant, the closed category name, and whether the
person's stop of that one delegate was honoured ([DELEGATE-25](#DELEGATE-25)), and never from the
error's text. A limit the person gave the run ([TURN-14](turns.md#TURN-14)) ends no delegate: a
delegate's own task carries no run limit, and a run that reaches its limit waits for its delegates
to end before it returns. None of them says
whether starting the delegate again gets further, since a run that was stopped can end differently
when started again. Every other category is still told only as that the delegate did not finish
([BACKEND-37](backends.md#BACKEND-37)), except a delegate whose answer did not fit its declared shape,
which is told the one fixed sentence of [DELEGATE-65](#DELEGATE-65). What the delegate had read or
written before it failed is not handed back: the planner is told the counts of commands and writes
and nothing of their content, because only the report crosses back and a delegate that failed
has none ([DELEGATE-9](#DELEGATE-9)).

**Why the driver says it rather than the delegate.** DELEGATE-6 has the delegate told on its
limiting round to say what stopped it, and that is model text: a delegate may spend its last round
on something else, and a quarantined report reaches the planner as a reference holding no words at
all. What the driver says arrives either way.

**What the comparison reads.** Two counts the driver already holds, the rounds the run made and the
bound its spec fixed before it started. Neither comes from a report, so this takes no decision from
untrusted bytes ([LABEL-5](labels.md#LABEL-5)).

`verified-by: bravebot_agent::turn::a_delegate_held_to_its_bound_says_so_to_the_planner_and_the_person`
`verified-by: bravebot_agent::turn::a_delegate_that_answered_early_says_nothing_about_a_limit`
`verified-by: bravebot_agent::turn::a_quarantined_report_carries_the_same_sentence_about_the_bound`
`verified-by: bravebot_agent::turn::a_delegate_that_spent_its_bound_and_failed_says_the_bound_was_spent`
`verified-by: bravebot_agent::turn::a_delegate_that_failed_leaves_its_fixed_cause_in_the_trail_and_none_of_the_reply`
`verified-by: bravebot_agent::turn::a_delegate_that_ended_on_a_limit_an_outage_a_silence_or_a_stopped_reply_is_told_to_the_planner`
`verified-by: bravebot_agent::turn::delegate_end::the_planner_is_told_the_category_only_where_a_repeat_ends_the_same_way`
`verified-by: bravebot_agent::turn::delegate_end::the_planner_is_told_which_part_of_a_request_a_delegate_s_transport_failure_ended`
`verified-by: bravebot_agent::turn::delegate_end::the_planner_is_told_which_stop_ended_a_delegate_or_that_its_thread_was_lost`
`verified-by: bravebot_agent::turn::the_planner_is_told_which_stop_ended_a_delegate_that_did_not_report`
`verified-by: bravebot_agent::turn::a_collected_delegate_whose_thread_was_lost_is_told_to_the_planner_as_lost`
`verified-by: bravebot_agent::turn::a_delegate_stopped_with_the_turn_is_told_as_that_in_the_next_turns_first_request`
`verified-by: bravebot_agent::turn::a_delegate_joined_as_a_stopped_turn_ends_is_told_as_stopped_with_the_turn_in_the_next_turn`
`verified-by: bravebot_agent::turn::delegate_end::how_a_delegate_ended_carries_the_cause_of_a_transport_failure`
`verified-by: bravebot_agent::turn::delegate_end::the_note_for_a_delegate_that_did_not_finish_is_said_in_the_chosen_catalog`
`verified-by: bravebot_agent::turn::delegate_end::the_rest_of_a_delegate_s_note_is_said_in_the_chosen_catalog`
`verified-by: bravebot_agent::turn::a_run_that_reaches_a_limit_waits_for_a_delegate_still_working`

<a id="DELEGATE-29"></a>
### DELEGATE-29: a delegate may also be bounded in tokens, by its definition or its call, and the call can only lower it

A definition may name a token budget with `budget:`, written as `/limit` takes a figure for tokens
(`500000`, `500k`, `2m`). The `spawn_agent` call may name one as well
([AGENT-7](tools/spawn-agent.md#AGENT-7)), and so may an entry of its `each`, which passes the same
gate as a separate call and so also only lowers. A delegate carries the least of the figures that
apply, so a call can lower a definition's budget and cannot raise it. An absent or empty `budget:`
line names none, as an empty `rounds:` line names no number, and a delegate with no budget is
bounded by its rounds alone. A value that is not a count of tokens above zero, a count of credits
included, is a definition that does not load, and the notice names its file, as for `rounds:`
([DELEGATE-6](#DELEGATE-6)). A later definition of a name meets the budget of the one it replaces
and keeps the lower, so a project file can lower a person's own budget and cannot remove it.

The budget is spent when the tokens the delegate's backend reported, those of the delegates it
collected included, reach it. The tokens of the judge of the delegate's goal
([DELEGATE-70](#DELEGATE-70)) are counted in both totals, since the judge reads only what the
delegate itself read, so a goal cannot spend more than the budget allows. The tokens of a check over
content nobody vouched for and of a processor are not counted: what a check or a processor writes depends on the content it read,
which the delegate cannot, so its size must not decide what the delegate is told or when it loses
its tools. They are still part of what the turn spent ([RUN-22](tools/run.md#RUN-22)). The driver
keeps a second total. Check and processor usage is never added to it, and the budget is compared
with that total. A tool decides which usage is a check's or a processor's, and the reply is not
read to decide it. A processor request that failed after its service reported usage is a
processor's usage as well. The delegate then loses its tools for its next request and answers
with what it has, as it does on its limiting round ([DELEGATE-6](#DELEGATE-6)), and its goal, if it
has one, ends as budget spent without a judge being asked again ([DELEGATE-70](#DELEGATE-70)). It is not asked
the session limit's question
([TURN-8](turns.md#TURN-8)): that question goes to a person, and a delegate has none. What an
advisor spends is counted in both totals, because the advisor is asked from the planner's own
context and reads nothing the planner may not read.

**The warning ahead of it.** A delegate with a budget is warned once, in the request after the
first round at which its total is within a fifth of the budget, or leaves fewer tokens than two
requests at its current context size cost, since every request counts the whole context again. The
total is the one above, the context size is the figure its backend last reported, and the budget is
the delegate's own, so the comparison reads three numbers and no reply or tool result. The warning
gives the tokens spent and the budget, says that every request counts the whole conversation again
and that it may have only a few more requests before it has no tools, and asks what the rounds
warning asks
([DELEGATE-6](#DELEGATE-6)): leave the working tree consistent, and answer with what it did, what is
left and the state it left the tree in. It is made after the delegates the round started are
collected, so what a child spent counts toward it. It is not sent to a delegate that has no tools
left, so the round at which the budget is spent has the notice above and not this one, and a run a
person started is not sent it, whatever limit it carries ([TURN-14](turns.md#TURN-14)). The
delegate's prompt says its tokens are bounded and that a warning comes before they are spent, only
when it has a budget and without a figure. A delegate that has a budget and may delegate is also
told that the tokens of the delegates it starts count against its own budget and that each is given
only part of what it has left, also without a figure. The `budget` of `spawn_agent` says each request counts
the whole conversation, so a figure buys a few dozen requests, and that a delegate pays for the
delegates it starts from its own budget
([AGENT-7](tools/spawn-agent.md#AGENT-7)).

The driver says so beside the report, as [DELEGATE-26](#DELEGATE-26) does for rounds. The planner's
message and the person's note name the budget and say the work may not be finished, and a delegate
that spent its budget and then did not answer is told of in the same terms as one that spent its
rounds, with the sentence that the same task will not get further. The planner is told the budget
and not the tokens spent, because the delegate's own requests choose the spent count, as they
choose the minutes in [DELEGATE-9](#DELEGATE-9). The trail names the budget a
delegate carries when it starts, and says at its end whether the token budget, the round limit or
both ended it.

**A delegate under delegate.** A child is given the least of its own figures and the tokens its
parent may share under its own budget when the child starts. The parent keeps a quarter of what it
has not spent: the delegates it started and has not collected may carry between them at most three
quarters of its budget less what it has spent, rounded down, a share the driver fixes and does not
read from the call. The delegates of one fan-out divide what that leaves between them, so together
they carry no more than the parent may share. Delegates started by separate calls of one round, or
by later rounds before the earlier are collected, divide it the same way: the share is taken from
the parent's budget less what it has spent, and the budgets of the delegates it started and has not
collected are then taken off it, since what those spend reaches the total only when they are
collected (#5411). So after its children are collected a parent that has not spent its own part
still has a quarter of its unspent budget for its edits and its report. A parent whose share is
nothing starts no delegate, whether it has spent its budget or has one token left, and the refusal
takes no number. What a child spends, its
checks and processors excluded, is added to its parent's budgeted total when the parent collects
its report, and all of it to the parent's spend, so a parent cannot spend more than its budget by
handing work down. A child still running when its parent's budget is reached keeps
running to its own figure, which is at most what the parent could share.

**The time a run has left.** A run a person bounded by seconds ([TURN-14](turns.md#TURN-14)) keeps
30 seconds for itself, a constant of the driver, so it can integrate what its delegates found, run
the checks it was asked for and report. The gate is given the time left at each delegate of a call,
read again for each one, so a fan-out that outlasts its time is refused part-way: the delegates that
fit start, and the rest are reported as not started, as for a full tree. With 30 seconds left or
fewer, and with the limit already passed, the gate refuses with a sentence the driver wrote, which
names no figure from the call, starts no worker and takes no number. A refusal for time comes after
the integrity gate of [DELEGATE-2](#DELEGATE-2), which an untrusted context meets first, and the
delegate rounds of [DELEGATE-6](#DELEGATE-6) are unchanged. A delegate is started with the instant
its parent was held to, so the delegates it starts are checked against the same limit, and it does
not end at it. A run with no limit in seconds is never refused for time. The tool's description
names no figure.

**Known limits.** Tokens are known only after a request completes, so a delegate may pass its
budget by one request. A backend that reports no usage is counted from the words of its replies
([TURN-5](turns.md#TURN-5)), and a budget is compared with that count. Credits are a session-wide
counter and cannot be attributed to one delegate while its siblings run, so a budget is in tokens
only. The tokens a delegate's checks and processors spend are not bounded by its budget either, so
a delegate whose work is mostly checks or processor calls spends more than its budget names. They
are in the turn's spend, which the person's own limits read ([TURN-8](turns.md#TURN-8)). The
reserve is a figure chosen and not measured, and a late delegate is refused even where it could have
started and finished, so a run bounded by seconds delegates less than one that is not. A delegate
that started with more than the reserve left is not stopped when its parent's limit passes. The
quarter of its unspent budget that a delegate keeps from its children is chosen in the same way: a
delegate that needs more than a quarter for its own edits and report runs short, and one that needs
less is given its children fewer tokens than they could have used.

**Why a call may set it though the call sets no round bound.** [DELEGATE-6](#DELEGATE-6) keeps
the round bound out of the planner's call because a number that lengthens a bound is authority a
file somebody vouched for gave. A figure that can only lower a bound gives the planner none: the
most it can do is stop its own delegate sooner, and the delegate's capabilities and what it may
reach are exactly what they were.

**What the comparison reads.** Two counts the driver holds, the tokens its backends reported for
requests that are neither checks nor processors and a figure from a vouched definition or a public
call field, and, for time, a clock reading, the instant the turn began, the person's figure from the
flag and the constant reserve. It reads no reply or tool result, so no decision is taken from
untrusted bytes ([LABEL-5](labels.md#LABEL-5)). Nothing from the task text, a delegate's output, a
tool result or a command's deadline enters it.

`verified-by: bravebot_core::delegate::a_later_definition_meets_the_budget_of_the_one_it_replaces`
`verified-by: bravebot_core::policy::a_call_budget_can_only_lower_the_definitions`
`verified-by: bravebot_core::policy::a_call_budget_bounds_a_definition_that_names_none`
`verified-by: bravebot_core::policy::a_private_budget_cannot_direct_a_delegate`
`verified-by: bravebot_core::policy::each_delegate_of_a_fan_out_carries_the_figure`
`verified-by: bravebot_core::policy::a_child_is_never_given_more_than_its_parent_has_left`
`verified-by: bravebot_core::policy::a_run_with_no_budget_left_starts_no_delegate`
`verified-by: bravebot_core::policy::a_run_with_no_time_to_integrate_starts_no_delegate`
`verified-by: bravebot_core::policy::time_left_does_not_open_an_untrusted_run_to_delegation`
`verified-by: bravebot_agent::turn::a_run_inside_the_integration_reserve_starts_no_delegate`
`verified-by: bravebot_agent::turn::a_run_with_time_over_the_reserve_starts_its_delegate`
`verified-by: bravebot_agent::turn::a_fan_out_that_meets_the_reserve_part_way_starts_what_fits_and_says_what_did_not`
`verified-by: bravebot_agent::turn::a_delegate_inside_the_reserve_of_its_turn_starts_no_delegate_of_its_own`
`verified-by: bravebot_agent::outcome::a_check_is_part_of_the_cost_and_not_of_the_budgeted_figure`
`verified-by: bravebot_agent::outcome::a_processor_is_part_of_the_cost_and_not_of_the_budgeted_figure`
`verified-by: bravebot_agent::turn::a_processors_document_size_does_not_change_what_a_delegate_is_told`
`verified-by: bravebot_agent::turn::the_tokens_of_a_processor_that_marked_no_document_do_not_change_what_a_delegate_is_told`
`verified-by: bravebot_agent::turn::the_tokens_of_a_processor_that_chose_do_not_change_what_a_delegate_is_told`
`verified-by: bravebot_agent::turn::the_tokens_of_a_processor_request_that_failed_do_not_change_what_a_delegate_is_told`
`verified-by: bravebot_agent::turn::a_processors_tokens_do_not_end_a_delegate_that_called_it`
`verified-by: bravebot_agent::turn::a_delegates_own_rounds_still_spend_its_budget_beside_a_processor`
`verified-by: bravebot_agent::turn::a_checks_tokens_do_not_warn_a_delegate_that_read_its_command_output`
`verified-by: bravebot_agent::turn::a_checks_tokens_do_not_warn_a_delegate_whose_run_read_its_own_output`
`verified-by: bravebot_agent::turn::the_tools_a_delegate_is_left_after_a_round_do_not_depend_on_a_check`
`verified-by: bravebot_agent::turn::a_checks_tokens_do_not_end_a_delegate_that_read_an_unvouched_file`
`verified-by: bravebot_agent::turn::a_delegates_own_rounds_still_spend_its_budget_beside_a_check`
`verified-by: bravebot_agent::turn::a_delegates_check_does_not_shrink_the_budget_it_hands_its_child`
`verified-by: bravebot_agent::turn::a_fan_out_divides_what_its_parent_has_left_between_its_delegates`
`verified-by: bravebot_agent::turn::delegates_started_by_separate_calls_of_one_round_do_not_carry_more_than_their_parent_had`
`verified-by: bravebot_core::policy::a_delegates_end_names_the_budget_it_spent`
`verified-by: bravebot_agent::agents::a_definition_reads_the_token_budget_it_names`
`verified-by: bravebot_agent::agents::a_budget_line_that_is_not_a_count_of_tokens_is_not_a_definition`
`verified-by: bravebot_agent::turn::a_delegate_that_spent_its_token_budget_loses_its_tools_and_says_so`
`verified-by: bravebot_agent::turn::a_delegate_under_its_token_budget_is_unaffected_by_it`
`verified-by: bravebot_agent::turn::a_backend_reporting_no_usage_does_not_trip_the_token_budget`
`verified-by: bravebot_agent::turn::a_delegate_that_spent_its_token_budget_and_failed_says_the_budget_was_spent`
`verified-by: bravebot_agent::turn::a_quarantined_report_carries_the_sentence_about_a_spent_token_budget`
`verified-by: bravebot_agent::turn::a_delegate_is_warned_once_when_four_fifths_of_its_token_budget_are_spent`
`verified-by: bravebot_agent::turn::a_delegate_whose_context_leaves_under_two_requests_is_warned_before_four_fifths`
`verified-by: bravebot_agent::turn::a_delegate_that_spent_its_token_budget_is_not_also_warned_of_nearing_it`
`verified-by: bravebot_agent::turn::a_delegate_near_its_rounds_and_its_tokens_is_warned_of_both`
`verified-by: bravebot_agent::turn::a_backend_reporting_no_usage_does_not_warn_of_the_token_budget`
`verified-by: bravebot_agent::turn::a_turn_near_its_own_token_limit_is_not_warned_as_a_delegate_is`
`verified-by: bravebot_agent::turn::a_delegate_whose_childs_spend_takes_it_near_its_token_budget_is_warned`
`verified-by: bravebot_agent::delegate::only_a_delegate_with_a_token_budget_is_told_of_it_and_without_a_figure`
`verified-by: bravebot_agent::turn::a_child_carries_what_its_parent_has_left_and_its_spend_counts_against_the_parent`
`verified-by: bravebot_agent::turn::a_fan_out_with_fewer_tokens_left_than_delegates_starts_none`
`verified-by: bravebot_agent::turn::a_delegate_that_fans_out_keeps_its_tools_after_its_children_spend_what_they_carry`
`verified-by: bravebot_agent::turn::round_steps::the_delegates_of_a_delegate_share_three_quarters_of_what_it_has_left`

<a id="DELEGATE-7"></a>
### DELEGATE-7: a delegate may delegate, to the turn's depth figure and under one ceiling on the delegates running at once

A delegate is told it may delegate when it sits above the bottom of the tree, and `spawn_agent` is listed to it
as to its parent ([DELEGATE-35](#DELEGATE-35)). It may start delegates of its own, and those theirs, down to
three levels below the turn, or as many as `maxDelegateDepth` names ([DELEGATE-58](#DELEGATE-58)). Two bounds hold the tree, and both are the kernel's:

- **Depth.** A delegate at the turn's depth figure (three unless `maxDelegateDepth` sets it,
  [DELEGATE-58](#DELEGATE-58)) levels below the turn has `spawn_agent` in its list, as its parent's list
  holds it, and is told it cannot delegate. A call to it there is refused at dispatch, before any tool
  arm and before anyone is asked, reading only the depth limit and the tool name
  ([DELEGATE-35](#DELEGATE-35)). Two refusals rather than one, because a bound resting on the tool
  list alone rests on the model reading it.
- **One ceiling for the whole tree.** At most 64 delegates run at once in one turn, counted across
  every level and every branch, not per node. A delegate holds a place from the moment it is
  approved until it ends, and a place that comes back is the next delegate's, so a turn may start
  any number of delegates one after another. A delegate ends when its run does, by any route: it
  reports, it fails, a person stops it, it stops at its round bound or its token budget, or its
  thread dies. A refused request takes no place, and the trail records a refused one only as
  refused. A place that comes back does not bring its number back: a delegate's number is its path
  from the turn, counted by the run that started it ([DELEGATE-13](#DELEGATE-13)), so no two
  delegates of a turn share one. A fan-out ([AGENT-5](tools/spawn-agent.md#AGENT-5)) that meets the
  ceiling part-way starts the ones that fit, and the run that asked is told how many did not start
  and why.

The depth, the rounds of a delegate and the messages between a team's tasks are settings too
([DELEGATE-58](#DELEGATE-58) to [DELEGATE-62](#DELEGATE-62)). The 64 is the default of the `maxRunningDelegates` setting: a whole number above zero in a settings
file, where the nearest file that names it wins. Zero, a negative or fractional number, a number in
quotes or any other value leaves 64. The kernel reads the figure the session's configuration carries
when a turn starts, and a run that is a delegate draws on the tree of the turn that started it and
cannot start another with a bound of its own. Nothing a delegate or the planner reads or writes sets
the figure.

A definition can take the tool away as well. One that names its `tools:`
([DELEGATE-19](#DELEGATE-19)) and leaves `spawn_agent` out is told it cannot
delegate, and is refused by the kernel if it calls it, at whatever depth it sits; the tool stays in
its list, which is its parent's. One that
names no tools keeps it, as it keeps the rest of its kind's set.

The tool's description names neither bound. Delegates read it too, and a model told how many it
has left spends them. The refusal a request meets at the ceiling names the figure, since that is
when the run that asked can act on it.

The text of the tool's `kind` parameter does say which definitions cannot delegate: the line of one
whose own file takes delegating away (it names its `tools:` without `spawn_agent`, or names an
empty list of delegates it may start) ends with "Its delegates cannot start delegates of their
own." That is a fact about the definition and not a bound on the tree, so the planner can give such
a delegate work that is its own and split a fan-out across several delegates itself.

That reasoning concerns the depth and the ceiling on running delegates, which are bounds on the
tree. It does not extend to the rounds one delegate may make: the text of the tool's `kind`
parameter names each kind's own round limit ([DELEGATE-6](#DELEGATE-6)), so that the planner can
size a task to it, and the tool's description stays without a number. The text of the `each`
parameter likewise states the most one call starts ([AGENT-5](tools/spawn-agent.md#AGENT-5)), which
is a limit on a call and not on the tree.

Every level is gated as the first is. [DELEGATE-2](#DELEGATE-2) refuses a run whose own context
has met something untrusted, at whatever depth it sits, and [DELEGATE-4](#DELEGATE-4) narrows
each delegate by the run that spawned it, so a nested delegate holds nothing its parent did not.

**Why nesting.** A delegate handed a task that needs five files read reads them one after another
in its own context, which is the cost delegation exists to avoid, paid again one level down.

**Why these bounds.** A ceiling per node makes the bound on the tree the product of the ceilings,
a number nobody chose. One count shared by the whole tree is chosen directly, however the tree
is arranged. Rounds do not multiply with depth either: a nested delegate keeps its own
definition's bound ([DELEGATE-6](#DELEGATE-6)), so the rounds the delegates running at once spend
are at most 64 of the kinds' round bounds, or as many as the setting names, at any depth. The
depth keeps each number short enough to read: a delegate's number is its path from the turn
([DELEGATE-13](#DELEGATE-13)).

**Why running and not started.** A count of delegates started refuses a later delegate of a nested
fan-out once the turn has started that many, however few of them are running, and the ones that
ended are the ones that made the room. A count of delegates running bounds what the figure is for:
how many delegates' inference requests the turn has in flight at once.

**What bounds a turn's total delegated work.** No bound on the number of delegates a turn starts
in all stays. Each delegate's own bounds in rounds and tokens ([DELEGATE-6](#DELEGATE-6),
[DELEGATE-29](#DELEGATE-29)) bound that delegate and not the turn. An interactive turn carries no
round limit ([TURN-2](turns.md#TURN-2)), so what bounds it is a person's stop and, where one is
set, the session's spend limit, which only the terminal session sets
([TURN-8](turns.md#TURN-8)). A one-shot `-p` run and a manifest run carry a round limit of 200
([TURN-2](turns.md#TURN-2)), which bounds the calls the turn's own planner makes to start delegates and not the
delegates those start. A person's limit in seconds ([TURN-14](turns.md#TURN-14)) bounds when the
turn starts another one, at the gate of [DELEGATE-29](#DELEGATE-29), and not how many it starts.

**Why a definition's list decides it.** A child is narrowed by its parent's capabilities, not by
the tools its parent's file named. A definition naming `read_file` alone would otherwise start a
reader holding every tool a reader has, and the narrowing a person wrote would last one level.

`verified-by: bravebot_agent::tools::tests::delegate_offers::a_delegate_is_offered_a_way_to_delegate_only_above_the_bottom_of_the_tree`
`verified-by: bravebot_agent::tools::tests::delegate_offers::the_way_to_delegate_is_described_without_the_numbers_that_bound_it`
`verified-by: bravebot_agent::tools::tests::delegate_offers::each_kind_the_planner_may_pick_names_the_rounds_it_allows`
`verified-by: bravebot_agent::tools::tests::delegate_offers::a_definition_that_cannot_delegate_is_offered_as_one`
`verified-by: bravebot_core::policy::a_definition_that_names_its_tools_without_spawn_agent_cannot_delegate`
`verified-by: bravebot_core::policy::a_delegate_refused_at_the_ceiling_is_recorded_only_as_refused`
`verified-by: bravebot_agent::delegate::a_delegate_is_told_whether_it_may_delegate_by_where_it_sits`
`verified-by: bravebot_core::policy::a_delegate_at_the_bottom_of_the_tree_cannot_delegate`
`verified-by: bravebot_core::policy::the_turns_depth_figure_is_how_far_down_a_delegate_may_sit`
`verified-by: bravebot_core::policy::a_turns_tree_holds_at_most_its_bound_however_it_is_arranged`
`verified-by: bravebot_core::policy::a_refused_delegate_takes_no_place_in_the_tree`
`verified-by: bravebot_core::policy::a_refused_request_still_takes_no_place_once_places_return`
`verified-by: bravebot_core::policy::a_place_a_finished_delegate_returned_is_taken_by_the_next_one`
`verified-by: bravebot_core::policy::a_delegate_cannot_give_itself_a_tree_with_a_bound_of_its_own`
`verified-by: bravebot_core::policy::a_turn_whose_settings_name_no_bound_has_sixty_four_delegates_running`
`verified-by: bravebot_core::delegate::a_tree_holds_at_most_its_bound_across_every_handle`
`verified-by: bravebot_core::policy::the_number_a_run_sends_is_its_minted_path_and_a_finished_delegates_is_not_reused`
`verified-by: bravebot_core::delegate::a_place_goes_back_when_the_last_copy_of_its_spec_does`
`verified-by: bravebot_core::delegate::a_place_goes_back_when_the_delegates_thread_panics`
`verified-by: bravebot_agent::turn::a_delegate_can_spawn_its_own_delegate_and_the_trail_names_it`
`verified-by: bravebot_agent::turn::a_fan_out_that_meets_the_turns_ceiling_starts_what_fits_and_says_what_did_not`
`verified-by: bravebot_agent::turn::a_place_a_finished_delegate_returned_is_taken_by_the_next_one_the_turn_starts`
`verified-by: bravebot_agent::turn::a_delegate_that_failed_gives_its_place_back`
`verified-by: bravebot_agent::turn::a_nested_delegate_draws_on_the_ceiling_of_the_turn_it_belongs_to`
`verified-by: bravebot_config::settings::a_settings_file_names_how_many_delegates_a_turn_may_have_running`
`verified-by: bravebot_config::lib::the_bound_on_running_delegates_reaches_the_configuration`

## What comes back

<a id="DELEGATE-8"></a>
### DELEGATE-8: the report is model output, labelled by the context that produced it

A delegate's answer is labelled at the integrity of its own context and presented to its parent
through the same gate every other result passes. Ordinarily that context has met nothing
untrusted and the words are shown; where it has, the answer is quarantined and the parent is
handed a reference to it.

Nothing is relabelled, and nothing is trusted on a delegate's say-so. The label is the one its
own context earned.

Confidentiality goes both ways ([LABEL-8](labels.md#LABEL-8)). A delegate starts out holding
whatever private content its parent's context held, so what it writes is private from its first
round. A parent shown a private report holds it from then on.

Today no run a person starts hands the planner a reference to a delegate's report, because a
delegate starts from a trusted conversation and nothing it does lowers that. A test can start the
delegates of a turn from a context that has met something untrusted
(`Task::with_delegates_that_have_met`, a constant the caller chose and never read from anything a
delegate saw), and then the planner is told the reference and none of the words, and the person is
shown a preview marked as kept from the planner.

A delegate that starts out holding private content can start a processor as one that holds none
can ([PROC-4](processors.md#PROC-4)). It is offered `spawn_processor` and told it may hand files to
processors where its list holds the tool, and what it writes is private, so the answer it gets is
([PROC-3](processors.md#PROC-3)).

`verified-by: bravebot_agent::turn::a_delegates_report_reaches_the_planner_that_asked_for_it`
`verified-by: bravebot_agent::turn::a_planner_given_a_private_report_from_a_delegate_holds_it`
`verified-by: bravebot_core::policy::a_delegate_starts_out_holding_what_its_parent_held`
`verified-by: bravebot_agent::delegate::a_delegate_is_told_it_may_use_processors_only_where_it_may`
`verified-by: bravebot_agent::delegate::the_processors_state_follows_the_tool_list`
`verified-by: bravebot_agent::tools::tests::tool_descriptions::no_description_says_that_private_content_closes_processors`
`verified-by: bravebot_agent::turn::a_delegate_started_under_private_content_is_offered_processors_like_any_other`
`verified-by: bravebot_agent::turn::what_a_delegate_reported_reaches_the_person_watching`
`verified-by: bravebot_agent::turn::a_report_the_planner_was_handed_a_reference_to_is_kept_from_it_and_drawn_marked`
`verified-by: bravebot_agent::turn::what_collect_delegates_draws_for_the_person_follows_what_the_planner_was_given`
`verified-by: bravebot_agent::turn::a_delegate_whose_own_context_met_something_untrusted_reports_a_kept_result_through_a_turn`

<a id="DELEGATE-9"></a>
### DELEGATE-9: nothing but the report crosses back

The exchange, the tool results, the narration and the quarantine all end with the delegate. A
reference minted inside one names nothing afterwards, and none of it can be asked for later.

[CHECKOUT-18](checkouts.md#CHECKOUT-18) has the driver say one more thing beside the report, from
its own record: where a delegate's checkout is and the commit it holds, or that it was removed, and
for a kept one the paths written in it whose names the delegate typed. A write through a reference
is counted, so the name a reference held stays with the delegate.

The driver's own record of whether a delegate changed a file and whether it ran a program comes
back too, and a parent whose workspace the delegate worked in counts both as its own for
[TURN-4](turns.md#TURN-4)'s question and closing line.

The driver's own record of how long the delegate ran, how many rounds it made and how it ended goes
to the trail and to the person's note ([trace.md](trace.md)). Once it has ended, the planner is told none of the
rounds made, and the time only in whole minutes. While it is still working, a planner that asks is
told the rounds begun so far, with the other counts of [DELEGATE-67](#DELEGATE-67). It is told only: the sentence naming the round
bound or the token budget a delegate reached ([DELEGATE-26](#DELEGATE-26),
[DELEGATE-29](#DELEGATE-29)); that the person or the planner stopped the delegate before it
reported ([DELEGATE-67](#DELEGATE-67)); that a
delegate that did not finish did not finish, and for a rate-limited, unavailable, transport or
incomplete ending the driver's own sentence for that category and no other word of the cause
([backends.md](backends.md)); for a delegate whose answer did not fit its declared shape, the one
fixed sentence of [DELEGATE-65](#DELEGATE-65) and no byte of the answer; for a stopped delegate, which stop ended it, and for one whose thread
was lost, that the driver lost it ([DELEGATE-26](#DELEGATE-26)); for a delegate that ran in a checkout, the checkout's id and either
that it was removed because nothing was done in it, or its commit and path, with the advice to
apply the files of a kept one ([checkouts.md](checkouts.md)); how many commands it ran and writes it
made, whether a program ran after its last write (or that it made no writes), and the plain paths it
wrote, at most ten with how many more, never whether anything passed ([GROUND-2](grounding.md#GROUND-2), [CHECKOUT-18](checkouts.md#CHECKOUT-18));
how its goal ended, how many times it was sent back, and for a
goal it gave up the judge's last reason, quoted and said to be the judge's words and not the
driver's ([DELEGATE-70](#DELEGATE-70)); that its scratch directory was removed, where the driver made
one for it alone ([DELEGATE-34](#DELEGATE-34)); and how long the delegate ran and how long the turn has run
since the prompt, each in whole minutes.

The two durations are said at the end of the notice for every ending that has them: an answer, a
bound, a stop and a failure. They are `It ran for N minutes.` and `The turn has run for N minutes
since the prompt.` in fixed words in the source, not the catalog, so a translation cannot change
what the model is told. A duration under a minute is `under a minute`, one minute is `1 minute`,
and a fraction of a minute is dropped, never rounded up. A delegate whose thread was lost has no
duration, so the first sentence is left out and the second is said. The notice is a message in
the conversation, so the minutes change no earlier message, the system prompt or the tool list
([DELEGATE-35](#DELEGATE-35)). The preamble's date line, the `spawn_agent` tool description and
the person's note carry no minutes. The notice names its own figures, and a description that told
the planner what to do with them would be part of the shared prefix. The trail shows how long the
delegate ran.

**What the figures read.** Each is the driver's own reading of a monotonic clock: the delegate's
run, measured around its thread, and the turn's, from the instant the turn began. Neither reads a
report, a path, a command or an error, and nothing in the driver branches on either. The planner
may use them to estimate how long more delegates will take. A delegate that read something
untrusted chooses how long it runs, so it picks the minutes the planner sees; whole minutes are the
least precise figure that still serves an estimate.

**Why.** This is the feature rather than a restriction on it. A delegate whose reading reached
its parent's context would have moved the log rather than absorbed it.

`verified-by: bravebot_agent::turn::what_a_delegate_read_never_reaches_the_planner_that_asked`
`verified-by: bravebot_agent::turn::a_program_a_delegate_ran_in_the_workspace_counts_as_the_turns_own`
`verified-by: bravebot_agent::turn::a_delegates_time_reaches_the_planner_in_whole_minutes_and_its_rounds_and_cause_do_not`
`verified-by: bravebot_agent::turn::the_planner_is_told_the_delegates_minutes_apart_from_the_turns`
`verified-by: bravebot_agent::turn::delegate_end::a_duration_is_said_in_whole_minutes_rounded_down`
`verified-by: bravebot_agent::turn::delegate_end::the_time_sentences_hold_the_delegates_minutes_only_where_it_has_a_duration`
`verified-by: bravebot_agent::turn::a_delegate_that_ended_on_a_limit_an_outage_a_silence_or_a_stopped_reply_is_told_to_the_planner`
`verified-by: bravebot_agent::turn::delegate_end::the_planner_is_told_which_stop_ended_a_delegate_or_that_its_thread_was_lost`
`verified-by: bravebot_agent::turn::the_planner_is_told_which_stop_ended_a_delegate_that_did_not_report`
`verified-by: bravebot_agent::turn::a_delegate_held_to_its_bound_says_so_to_the_planner_and_the_person`
`verified-by: bravebot_agent::turn::a_quarantined_report_carries_the_same_sentence_about_the_bound`
`verified-by: bravebot_agent::turn::a_delegates_report_is_put_beside_how_many_commands_it_ran_and_writes_it_made`
`verified-by: bravebot_agent::turn::a_delegate_given_a_checkout_writes_there_and_not_in_the_working_directory`
`verified-by: bravebot_agent::turn::a_checkout_nothing_was_done_in_is_removed_when_its_delegate_ends`
`verified-by: bravebot_agent::turn::a_worker_that_ran_a_program_after_its_last_write_is_told_so_and_its_file_is_named`
`verified-by: bravebot_agent::turn::a_worker_that_made_no_writes_is_told_so_and_not_that_no_program_ran_after_one`
`verified-by: bravebot_agent::turn::a_worker_that_wrote_twelve_files_is_told_ten_names_and_two_more`
`verified-by: bravebot_agent::turn::a_worker_in_a_checkout_and_one_in_the_parents_workspace_are_told_the_same_sentences`
`verified-by: bravebot_agent::turn::a_delegate_that_spent_its_token_budget_loses_its_tools_and_says_so`
`verified-by: bravebot_agent::turn::a_delegate_that_spent_its_token_budget_and_failed_says_the_budget_was_spent`
`verified-by: bravebot_agent::turn::a_kept_checkout_is_named_with_the_paths_written_in_it`
`verified-by: bravebot_agent::turn::a_reference_a_delegate_minted_names_nothing_to_the_planner_afterwards`
`verified-by: bravebot_agent::turn::a_file_a_delegate_changed_in_the_workspace_is_reported_by_the_turn_as_never_built`
`verified-by: bravebot_agent::turn::a_delegate_that_ran_two_commands_is_reported_with_both_and_its_parent_adds_them_to_its_own`
`verified-by: bravebot_agent::turn::a_delegate_that_wrote_three_files_is_reported_with_three_writes_and_its_parent_adds_them_to_its_own`

<a id="DELEGATE-10"></a>
### DELEGATE-10: a delegate's effects are gated on their own

Every write, every run and every call to a server's tool passes the same gates with its own
single-use endorsement, so a person sees the path and the diff, or the tool and its arguments,
whoever proposed them. An approval given inside a delegate cannot be replayed by its parent, and
one the parent already holds does not carry in. A rule, and an answer that stops asking for one
server's tool in one project ([SERVERS-7](mcp-servers.md#SERVERS-7)), decide a delegate's call as
they decide the turn's, since each is a standing decision about the person's machine rather than an
approval of one call. A call to a server declared to ask every call is refused to a delegate with
nobody asked, since the person set that server to be asked about at every call and a delegate's task
came from a planner ([SERVERS-21](mcp-servers.md#SERVERS-21)). A server a delegate calls may send a
request for input while the call waits. It is answered `cancel` with nobody asked, for the same
reason, and the person is told in a notice ([SERVERS-28](mcp-servers.md#SERVERS-28)). A capability
class a delegate's definition names only makes its call stricter than the turn's, refusing it or
asking about it ([SERVERS-34](mcp-servers.md#SERVERS-34)).

Delegation saves context. It never saves an approval.

`verified-by: bravebot_agent::turn::a_delegates_write_is_approved_on_its_own`
`verified-by: bravebot_agent::turn::a_delegates_run_is_put_to_the_person_and_runs_only_on_a_yes`
`verified-by: bravebot_agent::turn::a_yes_to_a_run_is_not_carried_between_a_parent_and_its_worker`
`verified-by: bravebot_agent::turn::a_yes_to_a_write_is_not_carried_between_a_parent_and_its_worker`
`verified-by: bravebot_agent::mcp::a_workers_call_to_a_servers_tool_is_put_to_the_person`
`verified-by: bravebot_agent::mcp::a_workers_call_to_a_server_asked_every_call_is_refused_unasked`
`verified-by: bravebot_agent::mcp::a_rule_decides_a_workers_call_to_a_servers_tool_as_the_turns_own`
`verified-by: bravebot_agent::mcp::a_standing_answer_for_a_servers_tool_decides_a_workers_call_unasked`
`verified-by: bravebot_agent::mcp::an_approval_given_to_a_turn_or_a_worker_decides_no_other_call`
`verified-by: bravebot_agent::turn::a_write_a_delegate_asked_for_and_the_person_refused_leaves_no_file`
`verified-by: bravebot_agent::turn::a_delegate_stopped_after_one_approved_write_asks_for_and_writes_nothing_more`

<a id="DELEGATE-11"></a>
### DELEGATE-11: what a person vouched for outlives the delegate

The paths and the commands a person answered about come back to the session. They are standing
decisions about their own machine, and the record of them belongs to the session rather than to
whichever run happened to be going when they made it: a delegate told once that the build may run
must not leave the next one asking again.

File decisions are shared while the delegates run. A completed effect or a person's answer is
visible before collection, and collection never applies a child's file snapshot over the live
record. Untouched siblings therefore erase nothing, and collection order cannot choose which
write wins. [trust-map.md](trust-map.md) governs capture and effect ordering.

Exact command approvals still cross back as differences from the seeded command list. Neither
one-use grants nor prompt history cross back, and no command grant is widened.

`verified-by: bravebot_agent::turn::overlapping_delegate_writes_follow_effect_order_in_both_collection_orders`

**Whether or not it finished.** A delegate that stopped on a failed model call has no report
for the parent to take, and it hands the record back anyway. A person answered
inside it, and an answer is a standing decision about their own machine rather than a part of the
work that failed. A record coming back only from a run that reported would leave the next one
asking about the build this one was already told it could run. A run that stopped before it
settled anything hands back the copy it was seeded with, which takes nothing away. A delegate
whose thread died holds no record to hand back, and that is the one case an answer does not
survive it.

Nothing else about a delegate's policy survives it.

`verified-by: bravebot_core::policy::what_a_person_vouched_for_inside_a_delegate_is_kept`
`verified-by: bravebot_core::policy::what_a_person_vouched_for_running_inside_a_delegate_is_kept`
`verified-by: bravebot_core::policy::what_each_of_two_delegates_vouched_for_survives_the_other`
`verified-by: bravebot_core::policy::a_delegate_that_answered_nothing_takes_nothing_away`
`verified-by: bravebot_agent::turn::a_delegate_that_stopped_after_a_person_vouched_still_brings_the_answer_home`

<a id="DELEGATE-12"></a>
### DELEGATE-12: a delegate puts no question of its own to a person

It may not call a tool that asks one, a tool that asks for reach to a path
([SANDBOX-28](sandboxing.md#SANDBOX-28)) or the task list, although they are in its list, which is its
parent's ([DELEGATE-35](#DELEGATE-35)). A call to any of them is refused at dispatch, before any tool arm
and before anyone is asked. Its task came from a planner rather than from the
person, so a question about it asks somebody to arbitrate something they never set up, and the
list on the screen belongs to the turn they are actually watching.

Two refusals rather than one, because a model naming a tool it may not call is ordinary, and
a rule resting on the tool list alone rests on the model reading it.

What it could not settle goes in the report, and the parent asks.

The planner is told this when it writes the task: the `spawn_agent` description says a delegate
cannot call `ask_user`, `vet_content`, `fetch_url` or `download_url`, and that work needing one is
done by the planner before it delegates or instead of delegating
([AGENT-1](tools/spawn-agent.md#AGENT-1)). Without it, a task that says to call one of them sends
the delegate to a name it may not call.

It needs no way to ask for reach to a path where its parent's turn is in bypass: the mode it is
lent reaches a path outside the workspace for its file tools, its redirections and its `run`
directory ([PATHREQ-7](tools/request-path.md#PATHREQ-7)), and its programs are given what a
request would be granted ([SANDBOX-28](sandboxing.md#SANDBOX-28)), within the restrictions it was
started with ([MODE-9](permission-modes.md#MODE-9)). Under `strict` and on Windows, where programs
ask for each path, a delegate's program that writes outside the session's directories still fails.

A delegate may use no `read` on `search` or `list_files`. That argument releases a result through
`vet_content`'s path, and a delegate may not call `vet_content` because a release would put bytes
into a context nobody at the keyboard is watching ([VET-2](tools/vet-content.md#VET-2),
[VET-6](tools/vet-content.md#VET-6)). It reads a file a quarantined walk found through `read_file`
instead, naming a listing entry's reference as `path_ref` or a path it types. That read offers to
vouch for a file nobody vouched for ([TRUST-8](trust-map.md#TRUST-8)). The offer is the policy's
and not a question of the delegate's own, and it is answered against the mode the delegate was lent
([MODE-9](permission-modes.md#MODE-9)), which in bypass vouches without asking anybody. The
delegate's quarantined listing and search say so where it holds `read_file`
([LIST-2](tools/list-files.md#LIST-2), [SEARCH-2](tools/search.md#SEARCH-2)) and the offer can
be answered, by a person or by the mode. They say nothing of it where nobody can be asked and the
mode does not answer the offer ([CLI-1](cli.md#CLI-1)), since there the offer is refused. An
unattended run in bypass has nobody to ask, and its mode still answers the offer.

`verified-by: bravebot_agent::tools::tests::delegate_offers::a_delegate_is_offered_no_task_list_and_no_way_to_ask`
`verified-by: bravebot_agent::delegate::no_kind_is_told_it_may_ask_a_person`
`verified-by: bravebot_agent::turn::a_delegate_naming_ask_user_or_todo_write_reaches_neither_the_person_nor_the_screen`
`verified-by: bravebot_agent::tools::tests::tool_descriptions::the_planner_is_told_a_delegate_cannot_call_vet_content_ask_the_user_or_fetch`
`verified-by: bravebot_agent::turn::a_delegate_is_told_read_file_offers_to_vouch_for_a_file_its_walk_found`
`verified-by: bravebot_agent::turn::a_delegate_whose_offer_to_vouch_nobody_answers_is_not_told_read_file_offers_one`
`verified-by: bravebot_agent::turn::a_delegate_of_an_attended_run_that_asks_is_told_read_file_offers_to_vouch`
`verified-by: bravebot_agent::turn::a_delegate_of_an_unattended_run_in_bypass_is_told_read_file_offers_to_vouch`
`verified-by: bravebot_agent::permission_mode::an_offer_to_vouch_can_be_answered_where_somebody_is_asked_or_the_mode_answers_it`
`verified-by: bravebot_agent::turn::under_bypass_a_delegates_read_of_a_file_outside_the_workspace_is_vouched_and_shown`

<a id="DELEGATE-13"></a>
### DELEGATE-13: one trail records both runs

A delegate's gates report into the same audit trail as the turn that spawned it, named so the two
can be told apart. A nested run recording somewhere else would leave a hole in the record exactly
over the part of the turn nobody watched.

The name is the delegate's number, minted by the kernel when it approves the delegate. A request
the kernel refuses takes no number. The number is its path from the turn: `d1.2` is the second
delegate that `d1` started. A record says which
run took the decision it holds, and the turn's own records are left unnamed. A nested delegate's
records reach the trail through every run above it and carry its own number, not the number of
a run they passed through.

A server declared to be sent the number of the run ([SERVERS-31](mcp-servers.md#SERVERS-31)) is
sent this same number in each call: the path for a delegate and the word `turn` for the turn's own
planner, which has no number in the trail. The trail's record of the run is therefore the record
of what a server was told, and no field is added for it.

The entry that records a delegate's start names the model and effort level its spec holds, where
the call ([AGENT-9](tools/spawn-agent.md#AGENT-9)) or its definition
([DELEGATE-22](#DELEGATE-22), [DELEGATE-27](#DELEGATE-27)) named one, as `on model opus at effort
high`, and names neither where neither did. The driver writes the words from the spec, so the
entry holds no content.

`verified-by: bravebot_agent::turn::one_trail_records_the_delegate_and_the_turn_that_spawned_it`
`verified-by: bravebot_core::delegate::a_description_names_what_it_holds_but_never_the_task`
`verified-by: bravebot_core::delegate::a_description_names_the_model_and_effort_the_spec_holds`
`verified-by: bravebot_core::event::a_record_says_which_run_took_the_decision`
`verified-by: bravebot_session::audit::a_delegates_records_are_named_and_the_turns_own_are_not`
`verified-by: bravebot_session::audit::the_written_record_names_the_delegate_that_took_the_decision`
`verified-by: bravebot_session::audit::the_number_a_server_is_sent_for_a_run_is_the_name_the_trail_records_it_under`
`verified-by: bravebot_core::delegate::a_delegates_number_is_its_path_from_the_turn`
`verified-by: bravebot_core::policy::a_delegate_numbers_its_own_delegates_beneath_it`
`verified-by: bravebot_core::policy::a_refusal_between_two_delegates_leaves_their_numbers_adjacent`
`verified-by: bravebot_agent::shared::a_nested_delegates_records_name_it_rather_than_the_delegate_above_it`
`verified-by: bravebot_agent::shared::a_handle_relays_only_its_own_descendants_and_only_once`
`verified-by: bravebot_agent::turn::a_delegate_can_spawn_its_own_delegate_and_the_trail_names_it`

<a id="DELEGATE-14"></a>
### DELEGATE-14: each delegate is numbered, and every report about one says which

The kernel numbers each in the order the run above it spawned them
([DELEGATE-13](#DELEGATE-13)), and the driver says, before each report, whose work it describes:
one delegate, or the turn itself. Nothing works it out from the report.

A number rather than a position in the sequence. Reports arrive in the order the work happened,
which is not the order it was asked for, and two delegates of the same kind produce lines that
read identically.

The line beside the number names the definition rather than its kind, since "a reader" stops
telling anybody anything the moment two definitions are readers. That name is content from a file
somebody vouched for, which is the one reason it may be printed: a name nobody vouched for never
entered the set it was selected from ([DELEGATE-20](#DELEGATE-20)).

**Why the driver says it.** A report is prose a model had a hand in. An interface reading one to
decide which run it belonged to would be taking that decision from model output, which is the
thing this repository refuses everywhere else. Whose work a line is is a fact the driver already
holds.

`verified-by: bravebot_agent::turn::each_delegate_a_turn_spawns_is_numbered_and_its_work_reported_under_that_number`
`verified-by: bravebot_agent::turn::a_delegates_work_is_bracketed_by_the_announcements_the_interface_reads`
`verified-by: bravebot_agent::turn::a_definition_names_the_delegate_a_turn_runs_and_says_what_it_is_for`
`verified-by: bravebot_core::delegate::a_description_names_the_definition_and_the_kind_behind_it`
`verified-by: bravebot_agent::shared::a_nested_delegates_lines_are_reported_as_its_own`

<a id="DELEGATE-15"></a>
### DELEGATE-15: delegates run alongside the turn and alongside each other

Starting one does not stop the turn. The call answers as soon as the kernel has approved the
delegate, the planner has its round back, and the work goes on behind it. A turn may have as
many going at once as [DELEGATE-7](#DELEGATE-7)'s ceiling allows, and what one is doing has no
bearing on what another may do.

Each holds its own conversation, quarantine, capabilities, routing grants and prompt history. A
compaction of a delegate's conversation sends its task again after the summary
([COMPACT-19](compaction.md#COMPACT-19)).
They share live file authority because their effects touch the same filesystem. A capture boundary
spans the decision it protects and not a whole operation: a listing or search walks the tree outside
it and takes it per label or per file read ([TRUST-4](trust-map.md#TRUST-4)), so a large one does
not hold up another run's capture until it finishes. Each delegate is seeded with the parent's one
file authority and its own record of waits, so waiting for a file is charged to the run that
waited ([DELEGATE-18](#DELEGATE-18)).
Reservations are per path, so writes to other paths proceed.

Because the authority is shared, a `run` line one delegate starts moves the count of lines every
other run's stamp holds. That count voids only an answer a person gave while the line started; a write
the permission mode answered, or a rule allowed without a question, is not refused because a sibling
started a line ([TRUST-4](trust-map.md#TRUST-4)).

[checkouts.md](checkouts.md) gives a delegate a checkout of its own where its spawn or its
definition asks, so that two workers stop building each other's edits. Its writes still go through the
one live file authority, under the checkout's paths.

**Why.** A turn that asked three questions waits on the slowest and not on the sum. Running them
one at a time would also make the reading order the asking order, so a build would have to finish
before a search it has nothing to do with could begin.

`verified-by: bravebot_agent::turn::two_delegates_work_at_the_same_time`
`verified-by: bravebot_agent::turn::each_delegate_a_turn_spawns_is_numbered_and_its_work_reported_under_that_number`
`verified-by: bravebot_agent::turn::a_run_line_a_sibling_starts_does_not_void_a_delegates_unasked_write`

<a id="DELEGATE-16"></a>
### DELEGATE-16: one person is asked one question at a time, and one trail records them all

However many runs are going, the confirmer, the reporter and the audit trail are each single and
each is taken for one call at a time. A delegate wanting a write approved while somebody is
reading another delegate's diff waits for them to finish reading it.

Only a question that reaches the person waits. A question the permission mode answers without one
([MODE-9](permission-modes.md#MODE-9): a bypass or accept-edits approval, a plan-mode or
read-only refusal) is answered when it is asked, without taking the confirmer, and is recorded as the
mode's answer with the mode's name ([TRACE-7](trace.md#TRACE-7)). The mode is read at that moment
and not when the confirmer was lent, so a mode chosen while another run's question is open decides
the questions after it ([MODE-8](permission-modes.md#MODE-8)), and a question already queued is
decided under the mode in force when its turn comes. A delegate the person has stopped
([DELEGATE-25](#DELEGATE-25)) is refused before the mode is read, in every mode. A confirmer that
answers nothing in advance is asked for every question, which is the safe default.

**Why.** The alternative is two questions on one screen, which is a person answering neither
properly, and two trails, which is a record with a hole in it exactly over the part of the turn
nobody watched. A question nobody is asked has no screen to share, and queueing it behind a
person's open question would hold a delegate idle for as long as the person takes to answer
something unrelated to it.

`verified-by: bravebot_agent::turn::a_delegates_write_is_approved_on_its_own`
`verified-by: bravebot_agent::turn::one_trail_records_the_delegate_and_the_turn_that_spawned_it`
`verified-by: bravebot_agent::turn::a_delegates_read_bypass_answers_is_not_held_behind_the_turns_open_question`
`verified-by: bravebot_agent::shared::a_read_bypassing_approves_is_not_held_behind_another_delegates_open_question`
`verified-by: bravebot_agent::shared::what_a_mode_answers_unasked_is_not_held_behind_an_open_question`
`verified-by: bravebot_agent::shared::a_question_the_mode_does_not_answer_still_waits_for_the_open_one`
`verified-by: bravebot_agent::shared::the_mode_in_force_when_a_question_is_decided_answers_it`
`verified-by: bravebot_agent::turn::a_delegates_answers_by_the_mode_are_recorded_with_the_modes_name`
`verified-by: bravebot_agent::turn::a_run_line_a_sibling_starts_does_not_void_a_delegates_unasked_write`
`verified-by: bravebot_agent::shared::the_mode_view_reaches_only_a_confirmer_lent_with_one_and_passes_to_nested_handles`
`verified-by: bravebot_agent::shared::two_delegates_reporting_at_once_are_taken_one_call_at_a_time`
`verified-by: bravebot_agent::shared::two_delegates_recording_at_once_are_taken_one_call_at_a_time`

<a id="DELEGATE-17"></a>
### DELEGATE-17: a delegate does not outlive the turn that spawned it

A turn does not answer while something it started is still working. Where the planner answers
first, the turn waits until enough of a `spawn_agent` call's delegates have ended, a line the
person typed is waiting, or the turn is stopped. Enough is the call's `wake_after`, 1 where the call
left it out, and all of the call's delegates where it is at or above their number; each call holds
its own count, and the first call to reach its count wakes the turn. It then puts the reports of
every delegate that has ended, of any call, in front of the planner, and the
planner answers again while the others keep working, knowing what came back. A planner with
nothing to do with one report ends its round again naming what is outstanding, and the turn waits
again until a call reaches its count, a line is waiting, or the turn is stopped. The turn does not
end until the last one has. A turn that has run out of tool calls waits for every delegate, and
answers without being asked again.

What wakes the turn is a count and a flag the driver holds: how many of each call's delegates have
ended against the count that call set, and whether a line is waiting to be read. A delegate's end
is counted for its call whether its report was taken by that call's wake or another's. It does not
depend on what a report says, so a report held
out as a reference wakes the turn exactly as one in words does. A delegate ending wakes the turn at
most once, because its report is taken when it wakes the turn and it is not outstanding after that. A
line wakes the turn once, and a line the turn does not take does not wake the waits after it. A
delegate is never woken by a typed line, which was aimed at the turn the person is watching
([INPUT-10](terminal-input.md#INPUT-10)). Stopping the turn waits for every delegate to end, as
the turn that has run out of tool calls does. A wake is not a round: the rounds a limit counts are
the ones that asked for tool calls, so a planner answering a wake with a line naming what is
outstanding spends none of them ([TURN-14](turns.md#TURN-14)). Each of those lines stays in the
transcript, including one that repeats the line before it.

Answering is how a planner waits when a delegate is all that is left, so the result of
`spawn_agent` and the refusal `job_output` gives for a delegate's number both say so: end the round
with one line naming what is outstanding, and the turn waits and asks again. The answer given
while a delegate works is reported to the interface as text between calls, as the text that comes
with a tool call is, so it stays in the transcript when the next round starts. Only the answer that
ends the turn is the reply. While the turn waits for a delegate the interface is told which one,
and the terminal client names it beside the spinner. Every delegate the turn has not yet taken
back is named, since the end of any of them can be the one that brings its call to its count. A
delegate that has ended stays named until a wake takes its report, so under a `wake_after` above 1
the row keeps naming the delegates of the call that have ended until the call reaches its count.
The count `wake_after` sets is the planner's own
argument and names no routing field, carries no untrusted content and decides only when the planner
is asked again, so it is not an argument for a person to approve
([AGENT-3](tools/spawn-agent.md#AGENT-3)).

[background-sessions.md](background-sessions.md) proposes a session whose process outlives the
terminal, which nothing yet builds. It changes nothing here: the turn in such a session still does
not answer while a delegate is working, and what outlives the terminal is the session, not a
delegate.

**Why.** A person told the turn is over reasonably believes nothing of theirs is being read or
written any more. A delegate still running is still doing both, and can still put a write in
front of them for a turn they were told had finished.

`verified-by: bravebot_agent::turn::a_turn_does_not_answer_while_a_delegate_is_still_working`
`verified-by: bravebot_agent::turn::the_planner_is_asked_again_when_the_first_delegate_ends_and_the_turn_then_waits_for_the_rest`
`verified-by: bravebot_agent::turn::two_delegates_work_at_the_same_time`
`verified-by: bravebot_agent::turn::a_turn_out_of_tool_calls_waits_for_its_delegate_and_is_not_asked_again`
`verified-by: bravebot_agent::turn::a_line_typed_while_the_delegates_work_reaches_the_planner_before_any_of_them_ends`
`verified-by: bravebot_agent::turn::two_delegates_ending_together_are_both_collected_by_one_wake_whatever_their_labels`
`verified-by: bravebot_agent::turn::a_call_asking_to_wake_after_all_its_delegates_is_not_asked_again_until_the_last_ends`
`verified-by: bravebot_agent::turn::a_batch_that_asked_to_wake_after_all_of_it_costs_the_planner_one_request_during_the_wait`
`verified-by: bravebot_agent::turn::a_call_asking_to_wake_after_two_of_three_is_asked_again_at_the_second_end_and_not_the_first`
`verified-by: bravebot_agent::turn::a_wait_for_all_of_a_calls_delegates_is_not_a_round_against_the_rounds_limit`
`verified-by: bravebot_agent::turn::a_turn_out_of_tool_calls_waits_for_a_whole_batch_and_is_not_asked_again`
`verified-by: bravebot_agent::tools::tests::delegate_offers::the_start_message_says_when_the_planner_is_asked_again_from_the_calls_count`
`verified-by: bravebot_agent::turn::a_typed_line_wakes_a_turn_waiting_for_all_of_a_calls_delegates`
`verified-by: bravebot_agent::turn::a_call_waiting_for_all_of_its_delegates_counts_each_end_whatever_its_label`
`verified-by: bravebot_agent::turn::a_typed_line_wakes_a_persons_wait_once_and_a_delegates_never`
`verified-by: bravebot_agent::turn::a_wake_is_not_a_round_against_the_rounds_limit`
`verified-by: bravebot_agent::turn::each_waiting_answer_stays_in_the_transcript_even_when_it_repeats`
`verified-by: bravebot_agent::turn::a_stop_during_the_wait_ends_the_turn_after_its_delegates_and_leaves_a_later_line`
`verified-by: bravebot_agent::turn::a_stop_ends_a_wait_for_all_of_a_calls_delegates`
`verified-by: bravebot_tui::state::tests::a_turn_waiting_on_several_delegates_names_each_until_it_reports`
`verified-by: bravebot_tui::state::tests::a_turn_waiting_on_a_delegate_names_it_until_its_report_is_in`
`verified-by: bravebot_tui::state::tests::a_new_round_ends_the_wait_the_indicator_names`
`verified-by: bravebot_agent::turn::a_request_no_marker_rule_can_answer_is_told_so_and_not_hung_up_on`

<a id="DELEGATE-18"></a>
### DELEGATE-18: inference wait counts elapsed time once

A parent's inference time includes the union of delegate model request intervals, clipped to the
parent's actual join windows. All intervals use the same monotonic clock. Overlapping requests
count once, and sequential collections cannot charge the same instant twice. For a wait from 100
to 200, requests spanning `[80, 150)` and `[120, 180)` contribute 80, the interval `[100, 180)`.

A request completed before a join adds no inference time to that join. Background work during a parent's
own request, tool, approval or overhead time adds none either. Gaps between delegate requests and
other non-inference parts of a join remain overhead. Delegate tool and approval durations do not
become parent tool or stalled time. These rules also apply when collecting failed or cancelled
delegates, and when a parent collects outstanding delegates while ending a failed or cancelled turn.

Request intervals span whole planner, processor, vetting and compaction calls, including failed
calls. Planner calls include retries and retry waits. Durations are rounded once when the turn
reports milliseconds. Tokens, cache usage and request counts describe all work performed;
elapsed time does not change their additive accounting.
A nested delegate's request intervals reach every run above it, so each parent's waits are
measured against the requests of everything beneath it and not only its own delegates'.

Time a delegate spent blocked entering the file-authority boundary is counted the same way, as the
parent's `file_wait_ms` ([SESSION-12](sessions.md#SESSION-12)). Each delegate hands back the spans
it was blocked for when it ends, as pairs of instants and, where the capture named one, which of the
four tools [SESSION-12](sessions.md#SESSION-12) splits that figure by. The parent charges the union
of those spans clipped to its join windows, so thirty delegates blocked at once on one holder count
the elapsed time once. Where a blocked span overlaps a request interval, the request is charged and
the span is not: a delegate whose planner call ran while another of its calls waited was waiting on
the model. A request handed back at a later join can cover a span an earlier join already charged to
`file_wait_ms`; that span stays charged there and is not charged to inference as well, so the two
figures never come to more than the time the delegates were waiting. A parent's own calls are not
charged this way: their blocked spans are taken off the call that waited. The joins happen between a
parent's rounds and not inside a call, so a span handed back by a delegate never falls inside the
window of a parent's call and is not counted there as well.

The by-tool split of one join's charge to `file_wait_ms` is read from that join's own window and the
spans it was just handed, not from the running totals the paragraph above keeps across every join: a
span an earlier join already charged keeps the tool it was credited to then. It is credited in the
same fixed order [SESSION-12](sessions.md#SESSION-12) names, each tool only for what an earlier one
in the order does not already cover, and capped at the join's own charge to `file_wait_ms`, so the
four can fall short of that charge (an untagged span, or a late request narrowing an earlier join's
charge, leaves the gap uncredited to any tool) but never add up to more than it.

**Why.** Adding concurrent request durations would report time the parent did not spend waiting.
A delegate's final duration alone cannot say which part fell inside a wait. Retaining intervals
also lets a later collection account for its requests during earlier joins without charging them
again.

`verified-by: bravebot_agent::timing::delegate_requests_cover_only_their_union_inside_a_wait`
`verified-by: bravebot_agent::timing::delegates_blocked_together_charge_the_union_once_and_a_request_wins`
`verified-by: bravebot_agent::timing::a_late_request_over_an_earlier_blocked_span_is_not_charged_twice`
`verified-by: bravebot_agent::shared::a_nested_delegates_requests_reach_every_delegate_above_it`
`verified-by: bravebot_agent::timing::successive_collections_charge_each_covered_instant_once`
`verified-by: bravebot_agent::timing::a_join_takes_the_start_of_the_wait_once_and_the_next_join_starts_at_itself`
`verified-by: bravebot_agent::timing::ending_a_wait_after_a_join_took_it_saves_no_second_window`
`verified-by: bravebot_agent::timing::a_wait_closed_without_a_join_keeps_its_window_for_a_later_collection`
`verified-by: bravebot_agent::turn::overlapping_delegate_requests_charge_one_elapsed_wait`
`verified-by: bravebot_agent::turn::failed_parent_keeps_overlapping_delegate_retry_waits`
`verified-by: bravebot_agent::turn::reporting_between_delegate_joins_is_not_inference_wait`
`verified-by: bravebot_agent::turn::completed_delegate_requests_do_not_charge_background_time`
`verified-by: bravebot_agent::turn::delegate_collection_keeps_success_and_failure_wait_time`
`verified-by: bravebot_agent::turn::failed_parent_keeps_delegate_wait_time`
`verified-by: bravebot_agent::turn::cancelled_parent_keeps_delegate_wait_time`
`verified-by: bravebot_agent::turn::cancellation_cleanup_does_not_charge_completed_delegate_requests`
`verified-by: bravebot_agent::turn::cancelled_cleanup_retains_inflight_delegate_inference`
`verified-by: bravebot_agent::turn::delegate_read_output_vetting_covers_parent_wait`
`verified-by: bravebot_agent::turn::stopped_parents_collect_outstanding_delegate_usage_once`
`verified-by: bravebot_agent::turn::delegate_processor_compaction_and_vetting_requests_cover_parent_waits`
`verified-by: bravebot_agent::timing::collected_credits_file_wait_to_the_tool_a_blocked_span_names`
`verified-by: bravebot_agent::timing::collected_splits_file_wait_between_two_tools_blocked_in_disjoint_spans`
`verified-by: bravebot_agent::timing::collected_credits_an_overlapping_instant_to_one_tool_in_the_fixed_order`
`verified-by: bravebot_agent::turn::a_multi_delegate_runs_file_wait_is_broken_down_by_which_tool_each_delegate_blocked_in`

<a id="DELEGATE-35"></a>
### DELEGATE-35: a delegate's request starts with its parent's bytes, and the first of a call sends first

A service's prompt cache matches a request from its first byte, in the order tools, system prompt,
messages, and the first byte that differs ends the match. So a delegate's request starts with the
same bytes as its parent's: the parent's exact built tool list as at spawn time, and the parent's
exact system message as at spawn time, minus the kept-facts block. A delegate never gets that
block ([RECALL-9](recall.md#RECALL-9)), and where no fact was injected the bytes are identical.
Two delegates of one call therefore share that prefix with each other and with the parent.

What differs between a delegate and its parent goes in the delegate's first user message, in this
order: the kind sentence, the may-delegate sentence, the budget sentence (where the delegate has a
token budget), the sentence that the delegate cannot fetch a URL, the sentence that it is not the
agent of any definition, skill or role that the parent's system text describes, the definition body
(with its trusted-file provenance), the memory sentence, the driver limits of its kind, and last
the plain list of the tools the delegate cannot call. The limits and the list come after the body so
that a body cannot displace them ([DELEGATE-5](#DELEGATE-5)). The task, the entry `each` gave
it and a checkout's commit and path follow. The checkout's sentence is in the same message as the
task, so a compaction that sends the task again sends the kind, the body, the limits and the
checkout sentence too ([COMPACT-19](compaction.md#COMPACT-19)). The working directory line of the
system prompt says that the first message names the checkout, and does not give the path.

A delegate run with no inherited system prompt is given a fallback system prompt built by
`prompt_for_beside` in `crates/agent/src/delegate.rs`. That fallback keeps its own order and is not
the order above. The order above is the one a delegate that inherits its parent's system prompt is
sent, and `brief_for` builds it.

A delegate whose definition declares an `answer` shape is the exception to this clause. It is sent
no tool list and not the parent's system message, and its own prefix is the same on every call of
its definition ([DELEGATE-66](#DELEGATE-66)).

A delegate whose definition's `tools:` line names `need_input` is the other exception. Where its
parent was offered `job_output`, its tool list is the parent's with `need_input` appended
([DELEGATE-72](#DELEGATE-72)), so its prefix matches the parent's only up to the end of the parent's
tools: the cache cost is that the system message and messages after the tool list are not shared
with the parent or with delegates of other definitions. Where the parent was not offered
`job_output`, nothing is appended. Every inheriting delegate's list has a `need_input` the parent's
list held taken out first, so a delegate of a definition that does not name it, started by a
delegate that was offered it, is sent the parent's list without that tool, and its prefix shares
nothing with the parent's after the tool that was removed. Apart from these two changes, a delegate
of a definition that does not name it is sent the parent's list unchanged.
`bravebot_agent::turn::an_inherited_list_gains_need_input_only_for_a_definition_that_names_it` shows
the list gains it for that definition alone.

The tool list is the parent's, so it holds tools the delegate's kind may not call. What a delegate
may call is decided at dispatch, not by the list, as the next paragraphs say. Apart from
`need_input` as the paragraph above says, nothing is added to or removed from a list to make two
lists alike, and a nested delegate or a delegate of another
definition gets its parent's list as built when it was spawned. The definition's `tools:` line
([DELEGATE-19](#DELEGATE-19)) is enforced by refusal and does not narrow the list.

**The refusal.** The driver refuses a call to a tool the kind does not allow at dispatch, before
any tool arm, before the write-mode and approval steps and before anyone is asked. The names
refused are: a tool the delegate's held capability set does not reach; a name in `NEVER_DELEGATED`
(16 names); `advisor`, `message_session` (except for a delegate of a swarm, which may send text
to a task on its own board, [DELEGATE-42](#DELEGATE-42)) and `propose_plan`; `spawn_agent` where the delegate may
not delegate ([DELEGATE-7](#DELEGATE-7)); `lsp` in a checkout; and a name outside the definition's
`tools:` line. The refusal text names the tool, says the kind may not call it, and says it can
call the other tools it was given. The trail records one denial. A refused call asks nobody and
reaches no arm, so no effect is reached ([ROUTE-5](routing.md#ROUTE-5)).

A name no tool has, built in or on a server this run reaches, is not among those refused above: it
is answered `error: no such tool '<name>'`, the same answer a planner's own call to it would get.
Dispatch checks the name against the table of names it matches on before this refusal is computed,
so a name outside that table is not refused: it is answered as unknown, and the trail records no
`delegate_tools` denial.

`load_tool` is in the parent's list, and whether a delegate may call it depends on what the
delegate holds: it may where its own tool offer has deferred tools to load, and not otherwise. The
driver decides this once, from the delegate's own offer, and uses the answer both to leave
`load_tool` out of the list of tools the delegate cannot call and to let the call through at
dispatch. A delegate with nothing deferred is told it cannot call `load_tool` and is refused if it
does.

**What the refusal reads.** The delegate's held capability set, the `NEVER_DELEGATED` constant,
`gating_capability(name)`, whether the delegate may delegate (the depth limit), whether the
workspace is a checkout, the definition's `tools:` line, the command line's tool limit
(`bravebot_core::tool_set::allows(name)`) and the tool name. All but the name are
fixed by the driver before the run, and the name selects a row and is compared with constants
only. It reads no path, no argument and no result. For `write_file` and `edit_file` it also reads
whether the held capability set contains the file-write capability, which is a driver-held input
fixed at approval ([DELEGATE-4](#DELEGATE-4)) and not a byte any file, page or model wrote.

**Review against the rule.** Under the four shapes of
`docs/development/reviewing-for-the-rule.md`:

1. No branch on untrusted bytes. No `if` or `match` condition in the check derives from a byte a
   file, a page or a model wrote. The inputs are the ones listed above, and the file-write
   capability the check reads for the two write tools is a driver-held input among them.
2. The same branch is not moved into the kernel. The check sits beside the existing unknown-name
   and [DELEGATE-31](#DELEGATE-31) arms and takes the same driver inputs, so it relocates no
   decision.
3. No `declassify`. The refusal text names the tool and the kind, which are driver values.
4. No hand-built `Labelled`. The first message is driver text. The definition body keeps the
   trusted-file provenance it has today, and the model-written task keeps its own.

Inherited system text is not a grant. A grant is the delegate's held capability set, fixed at
approval ([DELEGATE-4](#DELEGATE-4)). The addressed definition, the skill mode, the front-end
sentence and the instruction rules in the parent's system text are text. Text can make a model
attempt a call, and the check decides every call from the held set and ignores what the system text
says. A tool the kind may not use is visible in the list and never callable.
[ROUTE-7](routing.md#ROUTE-7) is unaffected: no tool is added and no routing field changes.

Where one call starts more than one delegate, the first of them sends its first request at once and
each of the others waits, before its first request, until that request has returned, the first
delegate has ended, the turn or a person has stopped it ([DELEGATE-25](#DELEGATE-25)), or 60 seconds
have passed. Each then sends its own, which reads the prefix the first request wrote instead of
writing it again. Only the first request waits. The wait adds the time of one request to each
delegate's run after the first. The prefix is the parent's, so the parent's own earlier
requests may already have written it and the wait may be unneeded. It stays until a bench
measurement shows whether it is.

**What the wait reads.** A flag the driver sets when the first delegate's request returns or its
run ends, the two stops and a clock. Nothing a delegate read and nothing a model wrote decides it
([LABEL-5](labels.md#LABEL-5)).

**Known limits.** A checkout's delegate and one in the working directory differ in their first
user message and not in the shared prefix, so the shared prefix does not differ for them.
Delegates started by separate calls do not wait for each other. A delegate spawned after the
parent's tool list or system message changed (for example a server that connected or a fact
injected) is sent the parent's bytes as at its own spawn time, which may differ from an earlier
delegate's. Each delegate takes its own copy when it is spawned and nothing sends an earlier
copy again or brings it up to date. `a_delegate_spawned_in_a_later_round_is_sent_the_parents_system_message_as_it_then_stands`
pins this.

A nested `AGENTS.md` follows the same rule as the system message: a delegate carries the nested file
the parent's next request holds, so one read in an earlier turn is carried and one read in the round
that spawned the delegate is not, because a file read in a turn takes effect from the next turn
([INSTR-14](instructions.md#INSTR-14)). The delegate's prefix therefore matches the parent's next
request in both cases.
`a_delegates_system_message_is_the_planners_next_one_with_a_nested_file_read_now_or_before` pins this.

A turn that spawned a delegate and read its result leaves the parent's conversation as the next turn
of the session sends it: the next turn's first request holds the messages of the earlier turn's last
request unchanged and adds to them, so the cache entry the earlier turn wrote is read.
`a_second_turns_first_request_extends_the_first_turns_last_request_after_a_delegate_round_trip`
pins this on the gateway stand-in. It does not measure the tokens an Anthropic or Bedrock cache writes
in a bench scenario.

A goal run's planner requests keep the same property across the rounds the judge sends back: each
planner request holds the messages of the one before it unchanged and adds to them.
`each_planner_request_of_a_goal_run_extends_the_one_before_it` pins this on the gateway stand-in, and
it does not measure the tokens a bench scenario writes.

**The write tools.** The dispatch refusal skips `write_file` and `edit_file` only for a delegate that
holds no file-write capability. Those two keep the [DELEGATE-31](#DELEGATE-31) refusal there, which
says that kind of delegate writes nothing and records its own denial. A delegate that holds
file-write and whose definition's `tools:` line leaves one of them out is refused by the dispatch
refusal above, with the same text as any other tool outside the line, one `delegate_tools` denial
and no question, and nothing is written.

**What is not measured.** The `--json-stream` `usage` event ([CLI-24](cli.md#CLI-24)) holds each
request's own cache read and write and the time since the previous request, and
`contrib/token-bench/bench.py` keeps them in a row's
`requests_detail` where its stdout holds the events. The time is the gap from the end of the latest
earlier request, the parent's or a delegate's, to the start of this one. It is a diagnostic of the
spacing between requests. It does not hold how long the earlier request ran, and it does not say
that the earlier request read or wrote the entry a later request missed, so a delegate that starts
as soon as a long parent request ends reports a small value. A
delegate's first request starts with the parent's bytes, and its cache write is told from the
parent's by the byte-count test
`a_delegates_first_request_starts_with_its_parents_tools_and_system_message` and by the `request`
object whose `delegate_depth` is set. The test
`the_delegates_of_one_call_write_one_prefix_between_them_and_less_than_the_parents` measures one
thing: on the gateway stand-in, the delegates of one call write one prefix between them, and that
prefix is no larger than the parent's. It does not show what the shared prefix saves in tokens on
Anthropic or Bedrock, which needs a bench run with a credential for each.

The delegates of one call wait for the first delegate's first request, because otherwise each extra
delegate writes a new system prompt again. A delegate's or the parent's first request can still miss
the tools entry, and the cause of that miss is not known. Whether the wait is needed on other routes
and models is not settled, and separate calls whose delegates start together are not covered. The
measured figures are in [the token-bench README](../../contrib/token-bench/README.md#known-limits).

**The known limits stay.** Delegates of separate calls that run one after the other need no wait:
the earlier call's first request has returned, so a later delegate reads the prefix it wrote for as
long as the entry lives. A delegate of a later call does not wait for an earlier call's delegates,
even while the first request of one of them is out. Separate calls whose delegates start together
each write, since the wait covers one call's delegates only. That case stays a limit until a
measurement shows it is common.

`verified-by: bravebot_agent::turn::a_delegates_first_request_starts_with_its_parents_tools_and_system_message`
`verified-by: bravebot_agent::turn::a_delegates_system_message_is_the_planners_next_one_with_a_nested_file_read_now_or_before`
`verified-by: bravebot_aichat::client::a_delegates_first_anthropic_request_starts_with_its_parents_tools_and_system_bytes`
`verified-by: bravebot_bedrock::lib::a_delegates_first_bedrock_request_starts_with_its_parents_tools_and_system_bytes`
`verified-by: bravebot_agent::turn::a_delegates_model_request_is_reported_with_the_delegate_that_made_it`
`verified-by: bravebot_agent::tools::tests::delegate_refusal::a_delegate_asking_for_a_tool_its_kind_lacks_is_refused_before_anyone_is_asked`
`verified-by: bravebot_agent::tools::tests::delegate_refusal::a_delegate_naming_any_tool_it_may_not_call_is_refused_by_dispatch_with_one_denial`
`verified-by: bravebot_agent::tools::tests::delegate_refusal::a_name_no_tool_has_is_told_so_rather_than_refused_as_one_a_kind_may_not_call`
`verified-by: bravebot_agent::delegate_tool_limit::a_delegate_may_not_call_a_tool_the_command_line_took_away`
`verified-by: bravebot_agent::turn::a_delegates_inherited_system_message_is_its_parents_without_the_kept_facts_block`
`verified-by: bravebot_agent::turn::a_delegates_kind_body_and_limits_come_after_the_shared_part`
`verified-by: bravebot_agent::turn::a_delegates_requests_after_a_compaction_still_hold_its_kind_body_and_limits`
`verified-by: bravebot_agent::turn::delegates_of_one_call_send_the_same_tools_and_system_prompt`
`verified-by: bravebot_agent::turn::delegates_in_checkouts_of_one_call_are_told_their_checkout_in_the_first_message`
`verified-by: bravebot_agent::delegate::the_others_of_a_call_wait_for_the_first_request_and_no_longer`
`verified-by: bravebot_agent::turn::the_others_of_a_call_ask_nothing_while_the_first_delegates_first_request_is_out`
`verified-by: bravebot_agent::turn::delegates_of_separate_calls_send_their_first_requests_without_waiting_on_each_other`
`verified-by: bravebot_agent::turn::a_nested_delegates_first_request_starts_with_its_own_parents_bytes_and_a_tools_line_only_refuses`
`verified-by: bravebot_agent::turn::a_delegate_spawned_in_a_later_round_is_sent_the_parents_system_message_as_it_then_stands`
`verified-by: bravebot_agent::turn::a_second_turns_first_request_extends_the_first_turns_last_request_after_a_delegate_round_trip`
`verified-by: bravebot_cli::running::each_planner_request_of_a_goal_run_extends_the_one_before_it`
`verified-by: bravebot_agent::turn::the_delegates_of_one_call_write_one_prefix_between_them_and_less_than_the_parents`

## Definitions

<a id="DELEGATE-19"></a>
### DELEGATE-19: a definition names a kind, and never describes one

A definition is a file saying what a kind of delegate is *for*. `kind:` is required and resolves
through the enumerated three, so what a file chooses is which of them this delegate is. A file
naming a kind that resolves to nothing is not a definition and does not load.

A definition may not take a kind's own name. `reader`, `checker` and `worker` are in every set
and mean what they have always meant, because a file free to claim one could rename the narrowest
kind to the widest, and the planner picking the narrowest thing that can do the job would be
picking from a list whose order had stopped being true.

A definition of the person's own may also hold `answer:`, the shape its delegate's answer must fit.
It narrows too: such a delegate holds no tools and no servers and is sent one request
([DELEGATE-65](#DELEGATE-65), [DELEGATE-66](#DELEGATE-66)).

A definition may then name `tools:`, and that is a narrowing and only a narrowing. What it selects
is intersected with its kind's reach and with the parent's own set, so the intersection
[DELEGATE-4](#DELEGATE-4) takes gains a third term and keeps its direction: a definition naming a
tool its kind does not reach is a definition loaded without it, and the trail says what was
dropped. `spawn_agent` is one of the tools a list may leave out, and a delegate whose list leaves it
out cannot delegate ([DELEGATE-7](#DELEGATE-7)).

The line holds at dispatch as well as in the list the delegate is given. A call to a tool the line
leaves out is refused as [DELEGATE-35](#DELEGATE-35) says, naming the tool and saying the kind may
not call it, and runs nothing, including a tool that shares
a capability with one the line names (`list_files` beside `read_file`). A tool a server provides and
`load_tool` are not names a line can hold, so the line does not refuse them.

A name that is not a tool selects **nothing**, and is reported dropped like any other. `*` is such
a name rather than a way to ask for all of them, and so is every name in another agent's
vocabulary. A definition ported from one, whose whole list is names nothing here has, starts a
delegate with no tools and the trail says which names it was: a fallback to the weakest capability
would instead leave it holding something for a list of names none of which is a tool it gets, and
silence would leave somebody with a delegate that answered having done nothing.

Two things survive every narrowing. Reaching the network, because a planner is a model call and
one that cannot make a request cannot think, and no tool a delegate is offered reaches it. And
reading, because a write is a read of the file followed by a write of it, so a definition naming
`edit_file` alone and holding no read would be a delegate whose one tool is refused on every call.
Neither is a widening: every kind holds both already.

The narrowing is taken in the kernel rather than where the file was read. Which capabilities a
delegate holds is a decision, and a loader that took it would have moved one out of the kernel,
which [layering.md](layering.md) forbids.

**Why a file may not name the capability set.** Comparable tools let one: a definition's `tools:`
*is* what the agent holds, and a file is free to assert a shell where nothing granted one. That
cannot be had here. [DELEGATE-4](#DELEGATE-4) says delegation redistributes authority and never
creates it, and a checked-in file granting a capability would make the file the author of
authority rather than the person who vouched for it.

Keys other than the ones this reads are ignored rather than refused, per
[SKILL-1](skills.md#SKILL-1), so a definition written for another agent loads here. That is a
deliberate divergence from the strict schemas those tools use, and it is what lets one checked-in
directory serve several of them.

Ignored is not silent. A key a definition declares that nothing here reads is carried with the
definition, and `bravebot doctor` names it, one line per definition, as it names a skill's
([SKILL-16](skills.md#SKILL-16)). Where the key is a restriction another agent reads on its
subagent, `disallowedTools` or `permissionMode` in any of the spellings that differ from them only
in case, hyphens and underscores, the turn says so when the definition is discovered: the key is
named and never its value, the delegate is not restricted by it, and the definition's `tools:` line
and its kind are what decide what the delegate may call. The definition still loads. A restriction
that is dropped without a word leaves its author with a delegate they believe cannot run programs
or write files.

`verified-by: bravebot_agent::agents::a_definition_carries_a_name_a_description_a_kind_and_a_body`
`verified-by: bravebot_agent::agents::a_kind_nobody_enumerated_is_not_a_definition`
`verified-by: bravebot_agent::agents::a_definition_needs_a_kind_and_a_description`
`verified-by: bravebot_agent::agents::an_asterisk_is_a_name_and_never_the_whole_list`
`verified-by: bravebot_agent::agents::a_key_nothing_here_reads_is_ignored_rather_than_refused`
`verified-by: bravebot_agent::agents::a_restriction_written_for_another_agent_is_named_as_not_applied`
`verified-by: bravebot_agent::agents::one_restriction_nothing_applies_is_named_alone`
`verified-by: bravebot_agent::agents::a_respelt_restriction_is_found_and_an_unrelated_key_is_not`
`verified-by: bravebot_agent::agents::the_notice_repeats_a_key_and_never_its_value`
`verified-by: bravebot_agent::turn::a_turn_tells_the_reporter_once_that_a_definitions_restriction_keys_are_not_applied`
`verified-by: bravebot_agent::turn::a_delegates_turn_does_not_repeat_the_restriction_notice_of_the_turn_that_started_it`
`verified-by: bravebot_agent::agents::every_key_this_reads_is_read`
`verified-by: bravebot_cli::running::doctor_names_the_keys_a_definition_declares_that_nothing_reads`
`verified-by: bravebot_core::delegate::a_definition_can_only_narrow_what_its_kind_holds`
`verified-by: bravebot_core::delegate::naming_tools_drops_the_capabilities_no_named_tool_reaches`
`verified-by: bravebot_agent::delegate_sandbox_lists::a_delegate_cannot_call_a_tool_its_tools_line_leaves_out_though_one_it_shares_a_capability_with_is_named`
`verified-by: bravebot_agent::delegate_sandbox_lists::a_delegate_whose_line_names_read_file_is_refused_every_other_tool_of_its_group_by_name`
`verified-by: bravebot_agent::delegate_sandbox_lists::a_delegate_whose_line_names_run_is_refused_read_output_and_job_output_by_name`
`verified-by: bravebot_agent::mcp::a_delegate_whose_tools_line_names_no_server_tool_still_calls_the_server_it_names`
`verified-by: bravebot_agent::turn::a_run_of_reads_ends_at_a_read_the_tools_line_leaves_out`
`verified-by: bravebot_core::delegate::a_definition_narrowed_to_one_tool_can_still_reach_the_endpoint`
`verified-by: bravebot_core::delegate::a_definition_that_names_no_tools_holds_its_kinds_own_set`
`verified-by: bravebot_core::delegate::a_name_that_is_not_a_tool_selects_no_capability`
`verified-by: bravebot_core::delegate::a_tools_line_written_for_another_agent_is_reported_name_by_name`
`verified-by: bravebot_core::delegate::a_definition_that_names_only_a_write_tool_can_still_read`
`verified-by: bravebot_core::delegate::a_definition_cannot_take_a_kinds_own_name`
`verified-by: bravebot_agent::agents::a_definition_cannot_take_a_kinds_own_name`
`verified-by: bravebot_core::policy::a_definition_is_delegated_as_the_kind_it_names`
`verified-by: bravebot_core::policy::a_definition_naming_a_tool_its_kind_lacks_is_delegated_without_it`
`verified-by: bravebot_core::policy::a_definition_cannot_widen_past_the_run_that_spawned_it`
`verified-by: bravebot_agent::tools::tests::delegate_offers::a_definition_confines_a_delegate_to_the_tools_it_named`
`verified-by: bravebot_agent::tools::tests::the_tool_table::the_capability_that_gates_a_tool_here_is_the_one_the_kernel_reads`

<a id="DELEGATE-20"></a>
### DELEGATE-20: a definition is resolved from trusted sources before the turn, or it is dropped

Three roots, resolved afresh every turn where skills are, least specific first so the project has
the last word ([INSTR-1](instructions.md#INSTR-1), [INSTR-4](instructions.md#INSTR-4)):
`~/.bravebot/plugins/<name>/agents/<name>.md` of each installed, enabled plugin, trusted by
provenance and the least specific, replaced by any other source of the same name
([PLUGIN-12](plugins.md#PLUGIN-12)),
`~/.bravebot/agents/<name>.md`, trusted by provenance, and
`<workspace>/.bravebot/agents/<name>.md`, trusted only if the trust map says so.

This is [SKILL-3](skills.md#SKILL-3) through [SKILL-6](skills.md#SKILL-6) and it transfers whole,
because a definition is the same shape as a skill and a larger version of the same cost: a skill's
body is guidance a turn may follow, and a definition's body is the whole of what a second planner
is told it is.

- The workspace directory is checked for trust **before it is enumerated at all**, because a file
  name is content too.
- A source that fails `read_trusted_content` is **dropped entirely, never quarantined**. A
  reference in place of an instruction is no use to anybody: an instruction is either followed or
  absent.
- What was skipped is **counted, never named**, because a file in an untrusted project can be
  named to read like an instruction and a notice would put that on the person's screen.
- A file with no `name` is not a definition and is skipped in silence, so a note kept beside the
  definitions is not an error. A file *with* a name that fails to be a definition is reported, and
  its origin is named, because by then the source it came from was one somebody vouched for.

Two files in one directory resolve by file name, so which of them is live is the same on every
machine.

The definitions `--agents` gives on the command line are a fourth source, the person's own words
and read once for the invocation. It has the last word over the three. An entry is held to the
person's own and the project's files as the paragraph below holds a later definition, and replaces a
plugin's definition of the name, which is not taken and so does not narrow it
([ADDRESS-16](addressing-a-definition.md#ADDRESS-16)).

**A later definition of the same name replaces the one before it and never widens it.** It has the
last word about what the name is *for*, taking over the description, the body, the model, the
skills ([DELEGATE-23](#DELEGATE-23)) and the rounds ([DELEGATE-6](#DELEGATE-6)), and none at all
about what it may do. The three fields that decide that are met with the one it replaced:

- It is loaded as the **narrower of the two kinds**, so a project cannot turn a `reader` a person
  wrote in their own directory into a `worker`.
- Its **`tools:` line is met name by name** with the one it replaced, an absent line being that
  kind's whole set and so the wider of the two. A list narrows and only narrows
  ([DELEGATE-19](#DELEGATE-19)), so the narrowing a person wrote cannot be handed back, and two
  lists with no name in common leave a delegate with none, exactly as a list naming another
  agent's vocabulary does.
- The **servers it selects are met alias by alias** with the ones the definition it replaced
  selected ([DELEGATE-24](#DELEGATE-24)), so a project cannot hand a worker a person confined to
  one server the rest of them.

Met on the fields rather than on the capability set they come to, because two tools one capability
reaches are two different things a delegate may do, and a meet taken on capabilities alone would
hand back every other tool that capability reaches.

The rounds are taken over rather than met, because a bound is not authority: a gate refuses on
the last round what it refuses on the first. They are held to the ceiling of the kind the
replacement is loaded as, so a project writing a `worker`'s number under the name of a `reader` a
person wrote gets a `reader`'s ceiling, and is told so ([DELEGATE-6](#DELEGATE-6)).

The `memory:` key is taken over as the body is, because a memory changes what a run knows and
never what it may do. [MEMORY-2](definition-memory.md#MEMORY-2) specifies that key.

The `isolation:` key is met as the kind is: either definition asking gives a checkout, so a later
one can add it and cannot take it away, and one given a checkout it did not ask for is told so.
[CHECKOUT-2](checkouts.md#CHECKOUT-2) specifies that key.

DELEGATE-19 says a checked-in file granting a capability would make the file the author of
authority rather than the person who vouched for it, and a wider `kind:` for a name that person
already defined is that grant written another way. The vouch that let the project's file be read at
all is a decision about the checkout, taken once and with the longest path prefix winning, rather
than a decision about this name.

The rule is the same wherever the two files sit, including two in one directory. Which root a
definition came from is not something the kernel knows, and giving it that would be an arrangement
of files that gets around the rule; the cost is that a person's own two files of one name narrow
each other, which is a configuration where one was already silently winning and where the notice
below now says so.

**What the replacement asked for and did not get is named, with the file that cut it down.** The
kind it wrote where it is loaded as a narrower one, and the tools and the servers it is confined to
where its own line did not stand. That is [PERM-14](permissions.md#PERM-14)'s reason for naming a
dropped `allow` rule, and it reads the same way in this direction: a narrowing nobody is told about
leaves whoever wrote either file believing what they wrote is in force. Both files may be named, because by here
each came from a source somebody vouched for, which is what separates this from the count above.

`verified-by: bravebot_agent::agents::a_definition_nobody_vouched_for_is_counted_and_never_named`
`verified-by: bravebot_agent::agents::a_definition_in_a_vouched_for_project_is_selectable`
`verified-by: bravebot_agent::agents::a_definition_in_the_users_own_directory_is_selectable`
`verified-by: bravebot_agent::agents::the_three_kinds_are_selectable_wherever_a_session_runs`
`verified-by: bravebot_agent::agents::a_workspace_definition_shadows_a_home_one_of_the_same_name`
`verified-by: bravebot_agent::agents::two_definitions_in_one_directory_resolve_by_file_name`
`verified-by: bravebot_agent::agents::a_file_that_claims_to_be_a_definition_and_is_not_says_so`
`verified-by: bravebot_agent::agents::a_project_cannot_widen_the_kind_a_persons_own_definition_named`
`verified-by: bravebot_agent::agents::a_project_cannot_hand_back_a_tool_a_persons_own_definition_took_away`
`verified-by: bravebot_core::delegate::a_later_definition_replaces_one_of_the_same_name`
`verified-by: bravebot_core::delegate::a_later_definition_cannot_widen_the_kind_the_one_it_replaces_named`
`verified-by: bravebot_core::delegate::a_later_definition_cannot_undo_the_tools_the_one_it_replaces_named`
`verified-by: bravebot_core::delegate::a_later_definition_cannot_widen_a_tool_list_within_one_capability`
`verified-by: bravebot_core::delegate::tool_lists_with_nothing_in_common_meet_at_nothing`
`verified-by: bravebot_core::delegate::a_narrowing_carries_through_a_third_definition_of_the_same_name`
`verified-by: bravebot_core::delegate::a_later_definition_takes_over_the_skills_the_one_it_replaces_named`
`verified-by: bravebot_core::delegate::a_later_definition_takes_over_the_rounds_under_the_kind_it_is_loaded_as`
`verified-by: bravebot_agent::agents::a_project_replacement_is_held_to_the_ceiling_of_the_kind_it_is_loaded_as`
`verified-by: bravebot_core::delegate::a_later_definition_cannot_hand_back_a_server_the_one_it_replaces_left_off`
`verified-by: bravebot_agent::agents::a_project_cannot_hand_back_a_server_a_persons_own_definition_left_off`
`verified-by: bravebot_agent::agents::a_server_narrowing_is_said_in_the_number_it_leaves`
`verified-by: bravebot_core::delegate::a_later_definition_can_give_a_checkout_and_cannot_take_one_away`

<a id="DELEGATE-21"></a>
### DELEGATE-21: a definition's name may not open with `-` or carry a colon

A name opening with `-` reads as a command-line switch wherever it is printed beside other words.
A colon separates a namespace from a name everywhere one is written, so it is reserved even though
nothing here namespaces anything yet, and it is reserved against the characters that normalise to
one as well: a fullwidth colon folds to `:`, and a name that could be spelled two ways is a name
two definitions can claim.

A file whose name fails this is a definition that does not load, and the notice says which file
it was, exactly as [DELEGATE-20](#DELEGATE-20) says for any other file that claims to be a
definition and is not: by then the source it came from is one somebody vouched for, and what is
named is its path rather than the name it asked for. A file from a directory nobody vouched for is
never reached at all, and is counted with the rest.

There is no length limit and no character class for a definition that keeps no memory. Its name is
compared, never resolved against anything, so what it may hold is [SKILL-8](skills.md#SKILL-8)'s
question and not this one. The name of a definition that keeps a memory also names a file, and
[MEMORY-3](definition-memory.md#MEMORY-3) holds it to a slug.

`verified-by: bravebot_agent::agents::a_name_that_is_or_folds_to_a_colon_is_refused`
`verified-by: bravebot_agent::agents::a_refused_name_is_reported_by_the_files_path_and_never_by_the_name`

<a id="DELEGATE-22"></a>
### DELEGATE-22: a definition may name the model its delegate runs on

`model:` is optional. A definition naming one runs its delegate on that model, resolved the way any
named model is, so a key of `modelNames` means the model it maps to, a tier alias such as `haiku`
means that tier's configured model, and anything else is sent as written. A definition naming none,
or naming `inherit`, runs on the model of the turn that spawned it. A `spawn_agent` call's `model`
comes before the definition's ([AGENT-9](tools/spawn-agent.md#AGENT-9)), and a call naming none or
`inherit` leaves the definition's model.

The name is configuration, not content. A definition loads only from a source somebody vouched for
([DELEGATE-20](#DELEGATE-20)), so the file is the endorsement for the request field the name lands
in, as a person's pick in `/model` is for the parent's.

A model that needs a sign-in this machine has not made is not swapped for the turn's. The delegate
does not run, and the person is told which definition asked for which model. A model that searches
the web before it replies, reached over chat completions ([LABEL-8](labels.md#LABEL-8)), is refused
the same way, and the notice says that it searches the web. A model written `<id>/<name>` for a
service bravebot recognises, where no `provider` block has that id
([BACKEND-3](backends.md#BACKEND-3)), is refused the same way before any request is sent, and the
notice says that no provider block named `<id>` is configured, where to add one, and that
`bravebot doctor` shows the configuration. The check runs where the definition's model is first
resolved against a configuration: when the definition is addressed, when `/agent` names it in the
terminal, and when a delegate is spawned from it. Reading a definition's file has no configuration
to ask, so it does not run there.

A delegate answered by a model other than the one its definition named says so, naming the
definition and the model it asked for. It is compared the way a session's own model is: against the
name that was sent, and not where the name is a handle the reply resolves, as a Bedrock profile is.
The retired automatic names are rewritten to the default before they are sent, so a definition
naming one is compared as the default is: answered by a different model, it is reported. The name that answered is left out, since a notice is the driver's own words,
and what the comparison decides is whether a sentence is shown, which reaches no planner.

**Why `inherit` names none.** It is how other agents' definitions say so, and one ported from them
would otherwise send the word as a model name.

**Why refuse rather than fall back.** A definition naming a cheap model is often a cost boundary,
and running it on the turn's model would spend past that boundary without anybody choosing to. A
sign-in is no alternative either: a delegate runs on a worker thread with nowhere to show one.

**Why the substitution is said.** The endpoint substitutes rather than refuses a name it will not
serve, a misspelt one or a premium one this run holds no key for, so without it a
definition could ask for one model and have every delegate it starts answered by another.

`verified-by: bravebot_agent::agents::a_definition_reads_a_model_name`
`verified-by: bravebot_agent::agents::an_empty_model_name_in_a_definition_is_ignored`
`verified-by: bravebot_agent::agents::a_definition_naming_inherit_names_no_model`
`verified-by: bravebot_core::delegate::a_definition_may_name_a_model_and_the_spec_carries_it`
`verified-by: bravebot_agent::turn::a_delegate_uses_the_model_its_definition_selected`
`verified-by: bravebot_agent::turn::a_delegate_whose_model_searches_the_web_sends_nothing_and_says_why`
`verified-by: bravebot_agent::turn::an_addressed_definition_whose_model_searches_the_web_sends_nothing_and_says_why`
`verified-by: bravebot_agent::turn::a_delegate_whose_model_needs_a_sign_in_does_not_run_and_says_so`
`verified-by: bravebot_agent::turn::a_delegate_whose_model_names_a_service_with_no_block_does_not_run_and_says_so`
`verified-by: bravebot_agent::turn::an_addressed_definition_naming_a_service_with_no_block_sends_nothing_and_names_it`
`verified-by: bravebot_agent::turn::a_delegate_answered_by_a_model_other_than_its_definitions_says_so`
`verified-by: bravebot_agent::turn::a_calls_model_resolves_through_the_persons_names_and_passes_a_definitions_checks`
`verified-by: bravebot_agent::turn::a_delegate_on_an_alias_the_reply_resolves_reports_no_substitution`
`verified-by: bravebot_agent::tools::tests::delegate_offers::a_calls_model_and_effort_replace_a_definitions_and_inherit_keeps_it`

<a id="DELEGATE-23"></a>
### DELEGATE-23: a definition may name the skills its delegate is offered

`skills:` is optional and is read as `tools:` is, on one line or as a list. A definition naming
none leaves its delegate the same default any turn gets ([SKILL-18](skills.md#SKILL-18)): a
built-in is listed in the prompt, and every other skill the turn found is neither listed nor
excluded, so the delegate reaches it with `search_skills` and loads it by name like the turn that
spawned it would. A definition naming some curates its delegate's catalogue the way
[SKILL-18](skills.md#SKILL-18) says: the ones of those the turn found are listed in the prompt
directly, and the rest are neither listed nor loadable by it, not even through `search_skills`.
An empty line names none, and its delegate is offered no skill, built-in included.

A name selects out of what the turn found and adds nothing to it, so a skill the turn could not
load, whether from a directory nobody vouched for or from nowhere, is one no definition can offer.
A name nothing found selects nothing, and the turn says so with the rest of what it says about what
it found, naming the definition and the name.

**Why a replacement takes the list over.** A skill is guidance, and loading one is gated by what a
delegate holds whichever skills it is listed. Which of them it is told about changes what it is
told and not what it may do, so the list goes with the body rather than with the kind and the
tools ([DELEGATE-20](#DELEGATE-20)).

**Why say a name nothing found.** It is the reason [DELEGATE-19](#DELEGATE-19) reports a tool name
that is not a tool: without it a misspelt name reads to whoever wrote it as a skill the delegate
has.

`verified-by: bravebot_agent::agents::a_definition_reads_the_skills_it_names`
`verified-by: bravebot_agent::agents::a_skill_named_twice_and_found_nowhere_is_said_once`
`verified-by: bravebot_core::delegate::a_definition_may_name_skills_and_the_spec_carries_them`
`verified-by: bravebot_agent::turn::a_definition_offers_its_delegate_only_the_skills_it_names`
`verified-by: bravebot_agent::skills::a_curated_catalogues_search_does_not_reach_a_skill_outside_its_list`

<a id="DELEGATE-24"></a>
### DELEGATE-24: a definition may name the MCP servers its worker holds

`mcpServers:` is optional and is read as `tools:` is, on one line or as a list, each name the alias
a person gave a server. A worker whose definition names some holds the grant of each of those its
parent holds and of no other server, so the rest are neither offered to it nor callable by it. An
empty line names none, and its worker holds no server. A definition writing neither this line nor
`tools:` holds every server its parent holds ([DELEGATE-4](#DELEGATE-4)). One writing `tools:` and
not this line holds none, because a `tools:` line names this program's tools and no server's, so a
definition confined to a few tools and one server names both.

A name selects out of what the parent holds and adds nothing to it. A server this session did not
reach, or one whose grant the run no longer holds, is one no definition can hand a delegate, and a
reader or a checker naming a server still holds none. Where a spawned delegate named a server it
does not get, the trail says which names it was and why. A name no server this session reached
goes by is said with the rest of what the turn says about what it found, naming the definition and
the name.

A turn addressed to a worker naming its servers holds those of the session's grants and no other
([ADDRESS-7](addressing-a-definition.md#ADDRESS-7)), and is put the lists of those servers alone. A
list the run could not use is not put to the person for it, and waits for a turn that holds that
server's grant.

A worker that holds a server whose declaration releases the text of its results
([SERVERS-32](mcp-servers.md#SERVERS-32), [SERVERS-33](mcp-servers.md#SERVERS-33)) is shown a
released result as the turn is, because the release is minted for the run that makes the call. A
worker that holds no grant for the server cannot call it and has no result.

**Why a replacement meets the line.** A server's grant is authority, where a skill is guidance, so
the line goes with the kind and the tools rather than with the body: a later definition of the same
name holds only the servers both it and the one it replaced select, and is told what it named and
did not get ([DELEGATE-20](#DELEGATE-20)).

**Why the key is `mcpServers`.** It is the key other agents' definitions write, so one ported from
them keeps the narrowing it was written with. Those files may also declare a server inline under
it, and a server is declared in one file of the person's own and nowhere else
([SERVERS-1](mcp-servers.md#SERVERS-1)). A line holding a colon, which no alias does, is taken
for such a declaration: it selects no server, and the turn says the definition declared one and
repeats nothing of the line, since the entry may hold an argv and a variable's value.

A definition may also name a capability class with `mcpClass:`, which only narrows which tools
of those servers its delegate may call or has them asked about, so it never gives a delegate more
than the turn has ([SERVERS-34](mcp-servers.md#SERVERS-34)).

`verified-by: bravebot_agent::agents::a_definition_reads_the_servers_it_names`
`verified-by: bravebot_agent::agents::a_server_declared_inline_selects_none_and_repeats_nothing_of_the_line`
`verified-by: bravebot_agent::agents::a_server_named_twice_and_reached_nowhere_is_said_once`
`verified-by: bravebot_agent::mcp::a_server_a_definition_names_and_the_session_did_not_reach_is_said`
`verified-by: bravebot_core::delegate::a_worker_naming_servers_holds_only_those_of_them_its_parent_holds`
`verified-by: bravebot_core::delegate::a_reader_or_a_checker_naming_servers_holds_none`
`verified-by: bravebot_core::delegate::a_worker_naming_its_tools_and_no_server_holds_none`
`verified-by: bravebot_core::delegate::a_servers_line_selects_servers_whatever_the_tools_line_says`
`verified-by: bravebot_core::policy::a_definition_naming_servers_is_delegated_with_only_those_its_parent_holds`
`verified-by: bravebot_core::policy::an_addressed_worker_naming_its_servers_keeps_only_those`
`verified-by: bravebot_core::policy::an_addressed_reader_naming_servers_holds_none_and_the_trail_says_why`
`verified-by: bravebot_agent::mcp::a_worker_whose_definition_names_one_server_is_sent_its_parents_list`
`verified-by: bravebot_agent::mcp::an_addressed_worker_naming_one_server_is_put_its_list_alone`
`verified-by: bravebot_agent::mcp::a_delegate_holding_a_trusted_server_sees_its_result_as_the_turn_does`
`verified-by: bravebot_agent::mcp::a_run_holding_no_grant_for_a_trusted_server_cannot_call_it_and_gets_no_trusted_result`

<a id="DELEGATE-25"></a>
### DELEGATE-25: a person may stop one delegate, and the turn and the others go on

Each delegate is started with a token of its own, and the interface is handed it in the
announcement that the delegate started. A person asking one delegate to stop sets that token and
no other, and not the turn's: the turn, every other delegate and the box are untouched
([WATCH-9](watching.md#WATCH-9) names the key).

The delegate reads it at the end of a round, as it reads its limit ([DELEGATE-6](#DELEGATE-6)).
The calls the planner already asked for in that round run, and the next request carries no tools,
so the delegate answers with what it has. A worker's delegate has no round: its program is ended
and none of its answer is returned ([WORKER-11](external-workers.md#WORKER-11)). A question it has
put to the person and not had answered, or one still queued behind another delegate's
([DELEGATE-16](#DELEGATE-16)), is declined and not shown to them. A delegate that has answered by
then is not reported as stopped, since the press changed nothing about how it ended.

Where the delegate acted on it, the driver says so in its own words before the report, as
[DELEGATE-14](#DELEGATE-14) has it say whose work a report is: that the person stopped delegate
`dN`. A delegate that acted on it and then ended without a report is told of as stopped by the
person, whether its run then came back stopped or failed; a failure's own sentence follows where its
category has one ([DELEGATE-26](#DELEGATE-26)). The
report keeps the label its own context earned ([DELEGATE-8](#DELEGATE-8)), the vouched
record still comes home ([DELEGATE-11](#DELEGATE-11)), and nothing is decided from the report's
bytes. The press is a person's input and is neither read from nor written into any content.

**Why.** Ctrl-C ends the turn and every delegate in it, so without a stop of its own one delegate
going the wrong way costs the work of the ones going the right way. The stop is a bound on the same
futility as the round limit and takes the same way out, which keeps what the delegate found.

**What the planner is told.** The planner can set the token of one delegate it started, with
`job_output` and `kill` ([DELEGATE-67](#DELEGATE-67)). Its description of `spawn_agent` and the
result of a call that started a delegate carry one fixed sentence of the driver's: it can stop a
delegate with `job_output` and `kill`, a person can stop just that one with `x` in its view while
the turn and the other delegates go on, and when it is asked to drop a delegate's work it stops only
that one and does not suggest ending the session (#5409). The sentence names no delegate and holds
no content, so nothing about it is decided from bytes. A planner not told the routes has no way to
know one delegate can be stopped alone, and the only stop it can name is ending the session, which
ends every other delegate too.

`verified-by: bravebot_core::cancel::asking_one_delegate_to_stop_reaches_no_other`
`verified-by: bravebot_core::cancel::a_clone_of_a_delegates_stop_reaches_the_same_delegate`
`verified-by: bravebot_agent::turn::stopping_one_delegate_leaves_the_other_and_the_turn_going`
`verified-by: bravebot_agent::turn::a_stop_the_delegate_never_acted_on_is_not_reported_as_one`
`verified-by: bravebot_agent::turn::the_result_of_starting_a_delegate_tells_the_planner_a_person_can_stop_it`
`verified-by: bravebot_agent::turn::the_result_of_starting_several_delegates_tells_the_planner_a_person_can_stop_one`
`verified-by: bravebot_agent::tools::tests::delegate_offers::the_planner_is_told_it_and_a_person_can_stop_one_delegate`
`verified-by: bravebot_agent::shared::a_stopped_delegates_question_is_declined_and_a_siblings_is_asked`
`verified-by: bravebot_agent::shared::a_question_waiting_for_the_person_is_declined_when_its_delegate_is_stopped_meanwhile`
`verified-by: bravebot_agent::shared::a_stopped_delegate_is_refused_what_the_mode_would_have_approved`
`verified-by: bravebot_agent::turn::delegate_end::which_stop_it_was_follows_the_delegate_s_own_stop`
`verified-by: bravebot_agent::turn::delegate_end::the_planner_is_told_which_stop_ended_a_delegate_or_that_its_thread_was_lost`
`verified-by: bravebot_agent::turn::the_planner_is_told_which_stop_ended_a_delegate_that_did_not_report`

<a id="DELEGATE-27"></a>
### DELEGATE-27: a definition may name the effort its delegate asks for

`effort:` is optional and holds one of the five words `/effort` takes, read case-insensitively. A
definition naming one has its delegate's requests carry that level. A definition naming none, or
writing an empty line, has its delegate ask for the level the turn that spawned it runs at, so a
level chosen for a session reaches the delegates started in it. A `spawn_agent` call's `effort`
comes before the definition's ([AGENT-9](tools/spawn-agent.md#AGENT-9)), and a call naming none
or `inherit` leaves the definition's level, then the turn's.

A word naming none of the five levels is reported, naming the file and the word, and the definition
still loads with no level of its own. An unrecognised word is never sent as a level. A
`spawn_agent` call's word naming none of them is refused and starts nothing
([AGENT-9](tools/spawn-agent.md#AGENT-9)). The two differ because a person wrote the file before
the turn and is told about it at load, while the planner that wrote a call can call again.

The level is configuration, not content, on the same footing as the model beside it
([DELEGATE-22](#DELEGATE-22)): a definition loads only from a source somebody vouched for
([DELEGATE-20](#DELEGATE-20)), so the file is the endorsement for the request field the word lands
in. It grants no capability, and a delegate holds what its kind holds whatever level it asks for.

A later definition of the same name takes the key over, as it takes over the model, the skills and
the rounds ([DELEGATE-20](#DELEGATE-20)), because how hard a model is asked to think changes what a
run costs and never what it may do.

A model that answers a level it does not read is the backend's to handle, as it is for the level a
turn asks for: a service that refuses the field has that refusal learned and the request made again
without it. A front end does more before asking: it drops the level where the gateway's own listing says the
session's model reads none. That is keyed on the session's model and is not applied here, so a
definition on a model that reads no level still carries one into the request. Naming the level is this clause;
what a service does with one is not.

**Why report rather than refuse.** A definition with no usable level is still selectable, and
dropping it would cost the delegate over a word that decides nothing about what it may reach. The
model is the other way round ([DELEGATE-22](#DELEGATE-22)) because a model names a cost boundary and
a service to send the conversation to.

`verified-by: bravebot_agent::agents::a_definition_reads_the_effort_level_it_names`
`verified-by: bravebot_agent::agents::an_effort_word_naming_no_level_leaves_the_definition_loading_without_one`
`verified-by: bravebot_agent::agents::an_effort_word_naming_no_level_is_reported_and_the_definition_still_loads`
`verified-by: bravebot_agent::agents::an_effort_of_inherit_names_the_spawning_turns_level_and_is_not_reported`
`verified-by: bravebot_core::delegate::a_definition_may_name_an_effort_and_the_spec_carries_it`
`verified-by: bravebot_agent::turn::a_delegate_asks_for_the_effort_its_definition_named`
`verified-by: bravebot_core::delegate::a_later_definition_takes_over_the_effort_the_one_it_replaces_named`
`verified-by: bravebot_agent::tools::tests::delegate_offers::a_calls_model_and_effort_replace_a_definitions_and_inherit_keeps_it`

<a id="DELEGATE-28"></a>
### DELEGATE-28: a definition may limit the files its delegate writes

`writes:` is optional and holds path patterns, as a list or a comma-separated line, written as the
`Edit(...)` rules in settings are ([PERM-3](permissions.md#PERM-3)). A delegate under a definition
naming some is refused a write to any file the patterns do not cover, before a person is asked, so a
docs agent cannot edit source whatever it is told to do. The refusal says the definition's limit is
the reason, because a planner told only that a write was refused tries the same call again.

The limit only narrows. It is checked beside the deny rules and never in place of them: a file
inside it that a deny rule covers is still refused, and a file it covers is still put to the person
as any write is. A path is judged under the name it was given and under the file it reaches through
a link or another spelling ([PERM-7](permissions.md#PERM-7)), and a path with a `..` segment is
outside every limit though it matches a pattern as written.

A later definition of the same name never lifts a limit ([DELEGATE-20](#DELEGATE-20)): the
delegate is held to every list any source wrote, and the one who wrote the later file is told which
files its delegate may write. A delegate that starts a delegate of its own passes its limit down, so
a limited worker cannot write through a worker with none.

A line with no pattern limits its delegate to writing no file, as an empty `tools:` line leaves it
no tool, and falling back to every file is the one outcome the author did not write. A pattern that
cannot be read is reported, naming the file and the pattern, and covers nothing; the patterns beside
it are kept. A pattern needing the home directory or the directory of a settings file (`~/`, a
leading `/`) cannot be read, since a definition has neither to resolve it against. A name with no
slash matches in any directory, as it does in a rule ([PERM-4](permissions.md#PERM-4)).

A file written by a tool call and one written by a redirection (`> file`) are held to the limit
alike. The limit is judged again immediately before the run opens a redirection's file, so a link
or a hard link that an earlier part of the delegate's own line left at a name inside its files, to a
file outside them, is refused and the line stops there ([CMDLINE-5](tools/command-line.md#CMDLINE-5)).
A file with another name outside the limit is refused as the file is, and where the search for its
other names gave up while a limit is in force the write is refused, as is a write whose name lands
on a name that is not UTF-8, which no limit can cover. A program the delegate runs is not, since
what it opens is its own business, so a definition
that must keep source out of reach leaves `run` out of its `tools:` line and names no `validate:`
line, whose command the driver runs whatever that line says ([DELEGATE-75](#DELEGATE-75)). A turn the person
addresses to a definition with `/agent` is their own and is not held to the line
([ADDRESS-7](addressing-a-definition.md#ADDRESS-7) narrows it by the tools the definition names). A delegate's
memory notes are files like any other: a limit that does not name `.bravebot/memory/**` refuses
them.

Like the tools beside it, the line is configuration a vouched-for source wrote
([DELEGATE-20](#DELEGATE-20)), not content, and it grants nothing: a delegate holds what its kind
holds ([DELEGATE-4](#DELEGATE-4)), and a limit takes some of it away.

`verified-by: bravebot_core::permissions::an_edit_limit_contains_its_patterns_and_no_climbing_out`
`verified-by: bravebot_core::permissions::an_empty_edit_limit_contains_no_path`
`verified-by: bravebot_core::permissions::an_edit_limit_reports_the_patterns_it_cannot_read`
`verified-by: bravebot_core::permissions::an_edit_limit_follows_the_hosts_case_folding`
`verified-by: bravebot_core::delegate::a_later_definition_cannot_take_a_write_limit_away`
`verified-by: bravebot_core::policy::a_delegate_may_write_only_inside_its_definitions_writes`
`verified-by: bravebot_core::policy::a_writes_line_cannot_allow_what_a_deny_rule_refuses`
`verified-by: bravebot_agent::turn::a_limited_delegate_cannot_redirect_through_a_link_its_own_line_made_out_of_its_files`
`verified-by: bravebot_agent::turn::a_limited_delegate_cannot_redirect_through_a_hard_link_its_own_line_made_out_of_its_files`
`verified-by: bravebot_agent::turn::a_limited_delegate_does_not_redirect_into_a_file_with_a_second_name_when_the_names_cannot_be_listed`
`verified-by: bravebot_agent::tools::tests::confinement::a_write_limit_refuses_a_landing_that_is_not_text`
`verified-by: bravebot_core::policy::an_unreadable_writes_pattern_leaves_no_write_path`
`verified-by: bravebot_core::policy::a_delegate_started_by_a_limited_one_is_limited_too`
`verified-by: bravebot_agent::agents::a_definition_reads_the_writes_it_names`
`verified-by: bravebot_agent::agents::a_writes_pattern_that_cannot_be_read_is_reported_and_the_definition_still_loads`
`verified-by: bravebot_agent::agents::a_project_cannot_hand_back_a_write_limit_a_persons_own_definition_set`
`verified-by: bravebot_agent::turn::a_delegate_cannot_write_outside_the_files_its_definition_names`
`verified-by: bravebot_agent::turn::a_delegate_cannot_write_through_a_link_out_of_the_files_its_definition_names`
`verified-by: bravebot_agent::turn::a_delegate_cannot_write_through_a_link_outside_its_files_to_one_inside`
`verified-by: bravebot_agent::tools::tests::confinement::a_write_limit_refuses_an_absolute_name_that_spells_the_root_in_the_other_unicode_form`
`verified-by: bravebot_agent::turn::a_limited_delegates_redirection_is_held_to_its_definitions_files`

<a id="DELEGATE-30"></a>
### DELEGATE-30: a definition may name the delegates its delegate may start

`spawns:` is optional and is read as `tools:` is, on one line or as a list, each name a definition
or one of the three kinds. A delegate under a definition naming some selects, when it calls
`spawn_agent`, out of the set the driver resolved ([DELEGATE-3](#DELEGATE-3)) less every name the
list leaves out. The kinds `spawn_agent` offers and the kinds its refusal lists are that smaller
set, so a model is not told of a delegate it cannot pick, and a name the list left out is refused
before a place in the tree is taken ([DELEGATE-7](#DELEGATE-7)). A definition naming none keeps
the whole set. An empty line names none: its delegate is told it cannot
delegate, and a call to `spawn_agent` is refused at dispatch ([DELEGATE-35](#DELEGATE-35)); the
tool stays in its list, which is its parent's. A line whose every name selects
nothing leaves the delegate in the same state, so the tool is never usable with an empty set of
kinds.

A name selects out of the set and adds nothing to it, and a name nothing in the set goes by
selects nothing. So does the name of a definition whose `mode:` line keeps it for a person
([ADDRESS-14](addressing-a-definition.md#ADDRESS-14)): no planner starts it, and `spawn_agent`
neither offers it nor lists it in a refusal. The turn says so with the rest of what it says about
what it found, naming the definition and the name, as it does for a skill
([DELEGATE-23](#DELEGATE-23)).

**It only narrows, at every depth.** The list is carried to the delegates that delegate starts and
to theirs, met with each one's own, so a delegate a coordinator was allowed to start holds no more
of the set than the coordinator did, whatever its own file says. A later definition of the same
name is met with the one it replaced, as `tools:` is ([DELEGATE-20](#DELEGATE-20)): it can shorten
the list a person wrote and cannot lengthen it, and one writing no `spawns:` line keeps the list.

**Who it applies to.** A turn a person addresses to a definition
([ADDRESS-1](addressing-a-definition.md#ADDRESS-1)) is held to its list as a delegate is, since it
runs the definition as a turn of the person's own and `spawn_agent` is among what it holds. Where
the list leaves no delegate to start, the turn is offered no `spawn_agent`, as a delegate in that
state is refused a call to it, so the tool is never offered with an empty set of kinds.

**Why the comparison is sound.** The names are compared against a set the driver fixed before the
turn, from files a person vouched for ([DELEGATE-20](#DELEGATE-20)), exactly as the planner's name
is ([DELEGATE-3](#DELEGATE-3)). Nothing an attacker wrote is on either side, and the list can take
the set down and never add to it, so it grants nothing ([DELEGATE-19](#DELEGATE-19)).

`verified-by: bravebot_agent::agents::a_definition_reads_the_delegates_it_may_start`
`verified-by: bravebot_agent::agents::a_spawns_name_nothing_resolved_is_said_once`
`verified-by: bravebot_agent::agents::a_spawns_name_only_a_person_may_start_is_said`
`verified-by: bravebot_core::delegate::selecting_by_name_keeps_only_the_names_and_adds_none`
`verified-by: bravebot_core::delegate::a_later_definition_cannot_widen_the_spawn_list_of_the_one_it_replaces`
`verified-by: bravebot_core::policy::a_delegate_listing_reader_is_refused_a_worker_and_offered_only_reader`
`verified-by: bravebot_core::policy::a_grandchild_cannot_start_what_an_ancestors_list_left_out`
`verified-by: bravebot_core::policy::an_empty_spawns_list_starts_nothing`
`verified-by: bravebot_core::policy::a_definition_naming_no_spawns_starts_anything_the_run_may`
`verified-by: bravebot_core::policy::an_addressed_definition_starts_only_the_delegates_it_lists`
`verified-by: bravebot_core::policy::an_addressed_definition_with_no_delegate_to_start_is_not_kept_spawn_agent`
`verified-by: bravebot_agent::turn::an_addressed_definition_is_offered_spawn_agent_only_with_delegates_it_may_start`
`verified-by: bravebot_agent::turn::a_definition_lets_its_delegate_start_only_the_delegates_it_names`
`verified-by: bravebot_agent::turn::a_delegate_whose_spawns_names_resolve_to_nothing_is_not_offered_spawn_agent`

<a id="DELEGATE-32"></a>
### DELEGATE-32: a run is offered the kinds its own capabilities reach

The kinds `spawn_agent` lists to a run are the ones whose capabilities that run holds itself. A
checker is not offered the `worker`, because it could only start one narrowed to what the checker
holds, and a run that cannot write is not offered a kind described as one that writes. This holds
for a delegate at every depth and for the planner of a turn whose capabilities exclude a kind's.

A definition is judged by the kind it names, as [DELEGATE-4](#DELEGATE-4) fixes its capabilities.
MCP grants are not compared, since a worker holds a server only where its parent does. The
`reader` is always offered. Where the entries left are none, as when a `spawns:` line names only
kinds the run does not reach, the entries are offered as written, because the tool is never
offered with an empty set of kinds ([DELEGATE-30](#DELEGATE-30)) and the kernel narrows whatever
is started. The offered kinds are the `spawns:` list intersected with the kinds the run's
capabilities reach.

The list is advisory. A call naming a kind that was not offered is answered by the same rules as
any other call: [DELEGATE-3](#DELEGATE-3) refuses a name outside the resolved set and names what the set
holds, and [DELEGATE-4](#DELEGATE-4) starts a kind the run reaches only in part, narrowed. The set
resolved before the turn is never added to.

**What the comparison reads.** The capability set the run holds and the capabilities of a kind
name. Both are driver state, so no decision is taken from untrusted bytes
([LABEL-5](labels.md#LABEL-5)).

`verified-by: bravebot_core::delegate::a_run_is_offered_the_kinds_its_own_capabilities_reach`
`verified-by: bravebot_core::policy::a_delegate_records_what_it_was_started_without`
`verified-by: bravebot_agent::tools::tests::delegate_offers::a_delegate_is_offered_a_way_to_delegate_only_above_the_bottom_of_the_tree`
`verified-by: bravebot_agent::turn::a_turn_whose_run_cannot_write_is_not_offered_the_worker`
`verified-by: bravebot_agent::turn::a_spawns_list_is_intersected_with_the_kinds_the_run_reaches`
`verified-by: bravebot_agent::turn::a_worker_started_by_a_checker_is_offered_no_worker_and_each_depth_is_told_what_was_dropped`
`verified-by: bravebot_agent::turn::a_checker_is_not_offered_the_worker_and_a_worker_it_starts_anyway_is_said_to_lack_writing`

<a id="DELEGATE-33"></a>
### DELEGATE-33: the start message names the capabilities the delegate was started without

When the kernel starts a delegate whose definition asks for a capability the run starting it does
not hold ([DELEGATE-4](#DELEGATE-4)), the message that tells the planner the delegate has started
carries one sentence of the driver's naming what it was started without and that the run that
started it does not hold it. Where nothing was taken away the message has no such sentence. In a
fan-out ([AGENT-5](tools/spawn-agent.md#AGENT-5)) the entries may name different kinds, so what
each delegate was started without is kept for its kind and not merged across the call. Where every
delegate started lacked the same set, the sentence is the same for each and says so once. Where the
kinds lacked different sets, the message names each kind that lacked something and what it lacked,
one sentence per kind in the order the kinds started ("The worker delegate was started without
writing files, ..."), and says nothing of a kind that lacked nothing. It never says "Each" of a
call in which one started delegate lacked less than another, so a reader started beside a worker
from a run that cannot write is not said to lack writing.

The sentence is built from capability values the kernel compared when it approved the delegate and
carried to the message on the delegate's spec. The trail records the same narrowing for a
person ([TRACE-1](trace.md#TRACE-1)). No word of the sentence comes from a delegate, a definition
file or the planner.

The refusal of a call that needs a capability the delegate was started without carries the same
fact where the capability gate refuses it: it says the capability was not granted, that the delegate was started without it, and that
the run that started it does not hold it. A call to a tool the kind does not hold is refused first at dispatch
([DELEGATE-35](#DELEGATE-35)), before the capability gate is reached, so it names the tool and says the kind may not call it. It is chosen by comparing the refused capability with
the list on the delegate's spec, which is driver state, so no byte a delegate or a file wrote
decides it. A capability the delegate was never asked to hold, and a run that is not a delegate,
are refused in the plain words.

**Why.** The kernel knows when it starts a delegate that the delegate cannot write. Leaving the
planner to learn it from a refused `write_file` spends a delegate and a round on a fact the driver
held at the start.

`verified-by: bravebot_agent::tools::tests::delegate_offers::the_start_message_names_what_a_delegate_was_started_without`
`verified-by: bravebot_agent::tools::tests::delegate_offers::the_start_message_names_each_kind_only_where_what_they_lacked_differs`
`verified-by: bravebot_agent::tools::tests::delegate_offers::a_reader_and_a_worker_from_a_run_that_cannot_write_say_only_the_worker_lacked_writing`
`verified-by: bravebot_core::policy::a_delegate_records_what_it_was_started_without`
`verified-by: bravebot_core::policy::a_refusal_names_why_a_delegate_was_started_without_the_capability`
`verified-by: bravebot_agent::turn::a_checker_is_not_offered_the_worker_and_a_worker_it_starts_anyway_is_said_to_lack_writing`
`verified-by: bravebot_agent::turn::a_fan_out_from_a_run_that_cannot_write_says_once_that_each_was_started_without_writing`
`verified-by: bravebot_agent::turn::a_worker_started_by_a_checker_is_offered_no_worker_and_each_depth_is_told_what_was_dropped`

<a id="DELEGATE-34"></a>
### DELEGATE-34: each delegate is given a scratch directory of its own, and it ends with the delegate

Where the session has a scratch directory ([trust-map.md](trust-map.md)), the kernel makes a
directory for each delegate inside it as the delegate starts, named from the number the kernel gave
the delegate ([DELEGATE-14](#DELEGATE-14)), and removes it when the delegate ends, whether it
answered, failed, was stopped by the person or reached its bound. It is removed after a panic in the
delegate's thread too wherever panics unwind, which is every build but a release one: a release
build aborts on a panic, so the process ends with the directory still there and it goes with the
session's directory at the next start ([TRUST-15](trust-map.md#TRUST-15)). The delegate is told that
directory in its own conversation, and the programs it runs are given it as `BRAVEBOT_SCRATCH_DIR`.
A delegate that a delegate starts, and a delegate in a checkout ([checkouts.md](checkouts.md)), are
given theirs the same way, in the session's directory and beside the others. Where a delegate's
directory cannot be made, the delegate keeps the session's and is told that other delegates write
there as well. A session with no scratch directory gives its delegates none.

Where the delegate had a directory of its own, its end notice says the directory has been removed
and that anything the next step needs must be in the report text or in a file in the project. The
planner's sentence is `Its scratch directory has been removed, so anything the next step needs must
be in the report text or in a file in the project.` in fixed words in the source, and the person's
note says `its scratch directory was removed` from the catalog. It is said after what the delegate
did and before the durations, for every ending that has a record: answered, failed, stopped by the
person or reached its bound ([GROUND-2](grounding.md#GROUND-2)). It is decided by whether the
kernel made a directory for this delegate, a fact the thread that made it records, and it holds no
path and no byte of a report. A delegate that kept the session's directory, a session with no
scratch directory, and a delegate whose thread died are told nothing of a removal. The delegate's own
conversation says the same of its directory, so what it leaves for a successor goes in its final
answer or in a file in the project.

The name is the number and the path is placed in the delegate's own conversation, so no word the
planner, a definition or a delegate wrote is part of it, and the path is not given to the planner.
What a delegate wrote in its directory reaches the planner only as
anything else a delegate did does ([DELEGATE-9](#DELEGATE-9)): in its report, or in a file a person
was shown.

**Why.** Delegates of one call run together. A directory shared by all of them is a directory in
which two write one name, and a delegate that reads its file back reports the other's text as its
own, which the planner then acts on. A planner cannot see that from a report. A directory for each
removes the shared name, and ending with the delegate keeps one delegate's files from being found by
the next. A planner that tells a delegate to leave a file there for a later one would otherwise read
a path that is gone, so the notice says so. It does not hide a sibling's directory: reach is the session's whole directory
([trust-map.md](trust-map.md)), and the path of a sibling is a path a delegate can write, so what
the directory prevents is a collision of names and not a delegate that goes looking.

`verified-by: bravebot_agent::turn::each_delegate_of_one_call_is_given_its_own_scratch_directory`
`verified-by: bravebot_agent::turn::eight_delegates_of_one_call_each_read_back_the_text_they_wrote_to_body_md`
`verified-by: bravebot_agent::turn::a_delegate_in_a_checkout_is_given_its_own_scratch_directory_in_the_sessions`
`verified-by: bravebot_agent::turn::a_delegate_of_a_delegate_is_given_a_scratch_directory_of_its_own`
`verified-by: bravebot_agent::turn::a_delegate_that_failed_leaves_no_scratch_directory_behind`
`verified-by: bravebot_agent::turn::a_delegate_a_person_stopped_leaves_no_scratch_directory_behind`
`verified-by: bravebot_agent::turn::a_delegate_held_to_its_bound_leaves_no_scratch_directory_behind`
`verified-by: bravebot_agent::turn::a_delegate_whose_directory_cannot_be_made_is_given_the_sessions_and_told_it_is_shared`
`verified-by: bravebot_agent::turn::a_delegate_of_a_session_with_no_scratch_directory_is_told_nothing_of_one_and_still_starts`
`verified-by: bravebot_agent::turn::the_planner_and_the_person_are_told_that_an_answering_delegates_scratch_directory_is_gone`
`verified-by: bravebot_agent::turn::the_planner_and_the_person_are_told_that_a_failed_delegates_scratch_directory_is_gone`
`verified-by: bravebot_agent::turn::the_planner_is_told_that_a_stopped_delegates_scratch_directory_is_gone`
`verified-by: bravebot_agent::turn::the_planner_is_told_that_a_delegate_held_to_its_bounds_scratch_directory_is_gone`
`verified-by: bravebot_agent::turn::a_delegate_with_its_own_scratch_directory_is_said_to_have_lost_it_however_it_ended`
`verified-by: bravebot_agent::turn::delegate_end::a_delegate_s_own_scratch_directory_is_said_to_be_gone_and_only_then`
`verified-by: bravebot_agent::turn::delegate_end::the_rest_of_a_delegate_s_note_is_said_in_the_chosen_catalog`
`verified-by: bravebot_agent::scratch::a_delegate_is_given_a_directory_named_for_its_number_that_goes_when_it_ends`
`verified-by: bravebot_agent::scratch::delegates_and_a_nested_delegate_are_each_given_a_directory_of_their_own`

## A named team

<a id="DELEGATE-36"></a>
### DELEGATE-36: `swarm` is a boolean setting, off by default, that only the person's own files set

`swarm` turns on a team of delegates that share a task board and may send each other text. It is
off unless a settings file says `true`. A string, a number, `null`, a list and a `swarm` key inside
another block leave it off. With it off nothing in delegation changes.

The driver reads it once, when a turn starts, and carries it in the turn's tree with the bound on
running delegates and the other figures a person may set for the tree ([DELEGATE-7](#DELEGATE-7),
[DELEGATE-58](#DELEGATE-58) to [DELEGATE-62](#DELEGATE-62)). A delegate draws on its turn's figures and
cannot set its own, and nothing a delegate or the planner reads or writes changes them.

Only the person's home settings file and the file named with `--settings` are read for it. A
settings file in a clone arrives with the clone and is content, as a hook
([HOOK-1](hooks.md#HOOK-1)) and a server declaration ([SERVERS-1](mcp-servers.md#SERVERS-1)) in one
are, so a project or local layer naming `swarm` is not obeyed and is reported.

Decision D2: the setting is user scope only, for that reason.

The board, the `team_board` tool and the messages between the delegates of a swarm are the clauses
that follow, [DELEGATE-37](#DELEGATE-37) to [DELEGATE-63](#DELEGATE-63). They are built: the board
in `crates/core/src/board.rs`, the tool in `crates/agent/src/tools/team_board.rs`, and the messages in
`crates/agent/src/messages.rs` and `crates/agent/src/tools/message.rs`. A clause that no test pins
reads `verified-by: none` and is listed in [../../unverified-clauses.txt](../../unverified-clauses.txt).

A **board** is the list of tasks a coordinating planner declares for one goal. A **task** has an id,
a title, an instruction, the ids of the tasks it depends on, a kind and an optional isolation. A task is **finished** when the
driver has recorded that its delegate ended with a report and had not used the whole of a bound
([DELEGATE-38](#DELEGATE-38)). The **team** is the delegates the driver
started from one board. The clauses below apply only with `swarm` on ([DELEGATE-36](#DELEGATE-36)).
With it off the `team_board` tool is not offered and `message_session` is refused to a delegate as
[MSG-12](session-messages.md#MSG-12) says.

Decision D4: the board lives in the session record and nowhere else. It is written there as it
changes and read back when the session is resumed ([DELEGATE-41](#DELEGATE-41)). There is no file of
its own for a goal. A person who wants a board kept past a session keeps the session.

Decision D5: this version starts a task's delegate in the planner's directory or, where the task
names an `isolation`, in a checkout of its own as `spawn_agent` does ([TEAMBOARD-1](tools/team-board.md#TEAMBOARD-1)).

`verified-by: bravebot_config::settings::only_a_boolean_true_turns_swarm_on`
`verified-by: bravebot_config::settings::a_checkout_layer_or_the_managed_file_cannot_turn_swarm_on`
`verified-by: bravebot_config::lib::swarm_reaches_the_configuration_off_unless_the_persons_file_says_on`

<a id="DELEGATE-37"></a>
### DELEGATE-37: the board is written by `team_board`, only from a context that has met nothing untrusted, and its statuses are the driver's

The planner writes the board with the `team_board` tool ([team-board.md](tools/team-board.md)). The
call is refused when the context has met untrusted content ([DELEGATE-2](#DELEGATE-2)), as a call to
`spawn_agent` is, so the ids, titles, instructions and dependencies are text a context that read
nothing untrusted wrote. Only the planner of the turn the person is watching writes a board: a
delegate's tool list is its parent's, so with `swarm` on it holds `team_board`, and dispatch answers
a delegate's call to it as an unknown name
([TEAMBOARD-4](tools/team-board.md#TEAMBOARD-4)).

Each task has one status from a closed set: `waiting`, `running`, `finished`, `failed` and
`stopped`. Only the driver sets a status, from what it observed: it starts a delegate, the delegate
ended with a report, ended with an error, or a person or a bound stopped it. No tool argument, task
text, report or message names a status, and a board the planner writes carries none.

**Why.** A board is the plan the driver acts on. If a context that had read a web page could write
it, the page would choose which delegates start and what they are told. A status the planner or a
delegate could write would let text decide which task starts next ([LABEL-5](labels.md#LABEL-5)).

`verified-by: bravebot_core::policy::a_run_that_has_met_something_untrusted_cannot_write_a_board`
`verified-by: bravebot_agent::tools::tests::team_board::a_call_to_team_board_with_swarm_off_or_from_a_delegate_is_an_unknown_tool`
`verified-by: bravebot_core::board::a_task_starts_from_the_drivers_statuses_and_not_from_what_a_report_says`

<a id="DELEGATE-38"></a>
### DELEGATE-38: the driver starts ready tasks within the board target and the turn's limits

A waiting task is ready when every task it depends on has the status `finished`. A task with no
dependency is ready when the board is written. The driver starts ready tasks in board order as
`spawn_agent` would start a delegate of the kind the task names. The same limits apply to the
number of running delegates and the depth ([DELEGATE-7](#DELEGATE-7)), the budget a delegate may
be given ([DELEGATE-29](#DELEGATE-29)) and the held set the kind gets ([DELEGATE-4](#DELEGATE-4)).
A task whose dependency has the status
`failed` or `stopped` stays `waiting`. A task names no model or effort level, so its delegate runs
on its definition's, or the turn's where the definition names none, as a `spawn_agent` call without
the two fields does ([AGENT-9](tools/spawn-agent.md#AGENT-9)).

Each board has its own target for running tasks, initially 64. Only the person may change it, to a
whole number from 0 to 64. Before each start the driver checks that fewer tasks than the target
are running on that board. Lowering it cancels nothing. Ready tasks keep their places until both
the board and the turn have room. Raising it while the driver waits for delegates lets ready tasks
start without waiting for a delegate to end. The same eligibility, approval and budget checks apply.

At zero the driver holds all new starts. A retry is neither offered nor accepted while the hold
lasts ([DELEGATE-53](#DELEGATE-53)). Running tasks finish normally. Once
they end, waiting tasks alone neither keep the turn open nor cause polling. Only a positive target
releases the hold. Between turns, setting a positive target with ready work starts a turn that runs
eligible tasks and asks the planner for a report without tools.

The only temporary refusal from the start gate is the turn's ceiling on running delegates
([DELEGATE-7](#DELEGATE-7)). The gate says whether a refusal is that one, as a value it returns and
not from the words of the refusal. For any other refusal, such as the checkout a task asks for under
the sandbox mode `read-only` ([CHECKOUT-5](checkouts.md#CHECKOUT-5)), the driver sets the task
`failed`, so it is not tried again automatically and no task that depends on it starts. It then tries the tasks
listed after it and tells the planner, in the sentence the refusal gave, which task was not started.
A task that does not depend on the refused one starts as it would have.

A delegate that returns a report after using the whole of a bound its spec fixed, every round it was
allowed or the token budget it was given ([DELEGATE-6](#DELEGATE-6), [DELEGATE-29](#DELEGATE-29)), is
recorded `stopped` and not `finished`, because its report says it may not be finished. The driver
compares two counts it holds with the two bounds and does not read the report, so a task that depends
on it does not start on work that may be half done.

A delegate that has a goal ([DELEGATE-70](#DELEGATE-70)) whose outcome is anything but met is
recorded `stopped` as well, and not `finished`, so a task that depends on it does not start on work
the judge did not accept. So is one that had a goal and has no outcome, because it was stopped
before its goal was judged or was answered from a replay. A delegate whose goal was met is recorded
`finished`. The driver reads the outcome it reached and whether there was a goal, and not the
report.

The order of starts depends on the declared dependencies, the driver's statuses and the bounds. It
does not depend on what a report or a message says: a report that claims the work succeeded starts no
task, and a report that claims it failed stops none ([LABEL-5](labels.md#LABEL-5)).

**What the start reads.** The board's dependency lists, the statuses the driver set, the count of
running tasks on the board, the board target, the count of running delegates in the turn and the
turn's bounds. A change of target uses the same checks. The decision reads no report or message.

`verified-by: bravebot_agent::team_board::targets::lowering_from_eight_to_two_waits_for_seven_finishes_before_the_next_start`
`verified-by: bravebot_agent::team_board::targets::a_zero_target_drains_active_tasks_and_ends_with_ready_work`
`verified-by: bravebot_agent::team_board::targets::raising_wakes_the_scheduler_within_the_turn_ceiling_and_only_on_this_board`
`verified-by: bravebot_agent::team_board::targets::release_still_asks_for_a_write_and_honours_the_remaining_round`

`verified-by: bravebot_core::board::a_task_starts_from_the_drivers_statuses_and_not_from_what_a_report_says`
`verified-by: bravebot_core::board::a_task_waits_for_every_dependency_to_be_finished`
`verified-by: bravebot_agent::team_board::a_dependent_task_starts_after_its_dependency_with_its_report_under_the_label_it_was_given`
`verified-by: bravebot_agent::team_board::a_task_whose_dependency_failed_is_never_started`
`verified-by: bravebot_agent::team_board::a_board_start_waits_at_the_ceiling_on_running_delegates_and_starts_the_rest_as_slots_free`
`verified-by: bravebot_agent::team_board::a_board_start_with_room_for_every_task_is_refused_nothing`
`verified-by: bravebot_agent::team_board::a_task_refused_for_good_does_not_hold_back_the_independent_tasks_listed_after_it`
`verified-by: bravebot_agent::turn::a_delegate_that_used_its_whole_bound_leaves_its_task_stopped_and_its_dependent_waiting`
`verified-by: bravebot_agent::turn::a_delegate_the_person_stopped_leaves_its_task_stopped_and_its_dependent_waiting`
`verified-by: bravebot_agent::turn::a_delegate_whose_goal_was_not_met_leaves_its_task_stopped_and_one_that_met_it_finished`

<a id="DELEGATE-73"></a>
### DELEGATE-73: the trail records how each dependency of a task ended, in the driver's facts only

When a task another task depends on ends `finished`, `failed` or `stopped`, the driver writes one
record of the kind `dependency_progress` for each task that declares the dependency. A task with no
dependent writes none. A retry that ends again writes new records, and no record is changed or
removed. Restoring a board when a session is resumed writes none.

A record holds the dependent's task id, the dependency's task id, the status the dependency ended
with, the attempt that ended counted from one, and the fixed `source` `driver`. A dependency the
driver could not start at all has the attempt `0`. It holds no title, instruction, report, message
or command output, and no text a planner or a delegate wrote other than the two ids, which the board
accepted only as ids ([DELEGATE-39](#DELEGATE-39)).

The record is informational. No status, start, retry, routing, permission or timing depends on it,
and no model is sent it ([DELEGATE-38](#DELEGATE-38)). It is written to the audit file with the
rest of
the turn's records ([TRACE-4](trace.md#TRACE-4)), is kept when a resumed session reads its trail,
and is shown by the terminal, the window and the JSON stream ([CLI-12](cli.md#CLI-12),
[CLI-24](cli.md#CLI-24)). A stored record whose ids are not task ids, or whose status is not one a
task ends with, is not read back.

**Why.** With only the starts recorded ([DELEGATE-47](#DELEGATE-47)), a person reading the trail
cannot tell why a dependent started or stayed waiting. Delegate text is kept out: the trail holds
no content ([TRACE-2](trace.md#TRACE-2)).

`verified-by: bravebot_core::board::an_ended_task_gives_one_record_to_each_task_that_depends_on_it`
`verified-by: bravebot_agent::team_board::a_finished_dependency_is_recorded_in_the_boards_own_words`
`verified-by: bravebot_agent::team_board::a_task_whose_dependency_failed_is_never_started`
`verified-by: bravebot_agent::team_board::a_task_refused_for_good_does_not_hold_back_the_independent_tasks_listed_after_it`
`verified-by: bravebot_agent::turn::a_delegate_the_person_stopped_leaves_its_task_stopped_and_its_dependent_waiting`
`verified-by: bravebot_session::audit::a_stored_dependency_record_is_labelled_and_holds_only_the_boards_own_words`
`verified-by: bravebot_cli::json::a_settled_dependency_is_streamed_and_listed_in_the_result_object`

<a id="DELEGATE-39"></a>
### DELEGATE-39: a board with a cycle, an unknown id or a repeated id is refused when it is written

A board is refused whole, before any task starts, when two tasks have the same id, when a task
depends on an id the board does not declare, when a task depends on itself, or when the dependencies
form a cycle. The refusal names the kind of fault and the ids involved, which are values the
planner wrote in a context that has met nothing untrusted. A board written again replaces the one
before it only when the earlier board has no running tasks and no waiting tasks on hold. Tasks are
added to a board that is running by an append, which replaces nothing
([TEAMBOARD-6](tools/team-board.md#TEAMBOARD-6), [DELEGATE-49](#DELEGATE-49)).

`verified-by: bravebot_agent::team_board::targets::a_resumed_hold_refuses_replacement_until_explicit_release`

**Why.** A cycle would leave tasks that never start, and a dependency on an unknown id would start a
task early or never. Both are found when the board is written, where nothing has run.

`verified-by: bravebot_core::board::a_cycle_an_unknown_a_repeated_and_a_bad_id_are_refused`
`verified-by: bravebot_core::policy::a_board_with_a_bad_kind_a_private_task_or_a_fault_is_refused_whole`
`verified-by: bravebot_agent::tools::tests::team_board::a_board_with_a_cycle_an_unknown_dependency_a_repeated_id_or_a_bad_kind_is_refused`
`verified-by: bravebot_agent::tools::tests::team_board::a_new_board_is_refused_while_a_task_of_the_old_one_is_running`

<a id="DELEGATE-40"></a>
### DELEGATE-40: a task's delegate reads its own instruction and its dependencies' reports, each labelled, and writes one report

A delegate started from a task is told that task's instruction and, after it, the report of each task
it depends on. Each report keeps the label of the context that produced it ([DELEGATE-8](#DELEGATE-8)),
and the delegate is told that label, so a report from a delegate that read untrusted content reaches
the next delegate as untrusted content and not as the planner's words. Nothing else of a dependency
crosses ([DELEGATE-9](#DELEGATE-9)): its conversation, its files and its references stay with it.

The delegate writes one report when it ends, as any delegate does ([DELEGATE-8](#DELEGATE-8)). The
driver stores that report on the board against the task, with its label.

`verified-by: bravebot_agent::team_board::a_dependent_task_starts_after_its_dependency_with_its_report_under_the_label_it_was_given`

<a id="DELEGATE-41"></a>
### DELEGATE-41: the board is saved in the session record and restored when the session is resumed

The board, with each task's status and the report and label of a finished one, is written to the
session record ([SESSION-1](sessions.md#SESSION-1)) as it changes. A session that is resumed reads the
board back. A task the record shows as `running` when the session ended is restored as `waiting`,
because its delegate does not survive the session, and the driver starts it again by
[DELEGATE-38](#DELEGATE-38). The saved reports keep the words they had. A record is a file and
cannot prove the label a report had, so a report read back from it is labelled untrusted and public,
and a task that depends on it is given a reference and not the words ([DELEGATE-40](#DELEGATE-40)).
Saving the board again writes the words back as they were read.

A report is written only where its label is trusted and public, since the record is a file and
the driver releases nothing into it. A task that finished with any other label is written
`finished` with no report. It is restored `finished`, because its delegate ended, and the driver
does not start it again: a resume that started it would run the whole board again after every
session, whatever the next prompt says. A task that depends on it starts by
[DELEGATE-38](#DELEGATE-38) and is told, in a sentence the driver wrote and labelled trusted and
public, that the report was not kept. The sentence holds no word of the report.

The board's revision
([TEAMBOARD-6](tools/team-board.md#TEAMBOARD-6)) is saved with it and read back, so an append written
against a revision before a resume is judged against the same revision after it. The count of
messages the board has accepted is saved and read back with it ([DELEGATE-54](#DELEGATE-54)).

The first task row of each saved board carries `board_target` for the whole board. A missing
field means 64. A saved zero keeps the board on hold across resume, including any task restored
from `running` to `waiting`.

`verified-by: bravebot_agent::team_board::targets::a_resumed_hold_refuses_replacement_until_explicit_release`

Each task keeps its prior outcomes in order and its remaining rounds and token budget.
Zero means exhausted. A record with no prior outcomes or remaining limits restores with no prior outcomes and no bound on remaining rounds or tokens. A history
with more than 63 prior outcomes or any outcome other than `failed` or `stopped` invalidates
the board. A task restored without a report that would otherwise wait with no allowance
left stays stopped. A retry that the record shows as `running` was started again before its
run was charged, so what it spent is not in the record. It is restored `stopped` with no
rounds left and is not given back the allowance it had before that run. A first attempt shown
as `running` has no earlier run to charge, restores as `waiting` and starts again. A task
recorded `stopped` keeps the allowance the record holds. A selection never survives a restore.

`verified-by: bravebot_core::board::an_interrupted_retry_does_not_regain_its_pre_run_allowance`

`verified-by: bravebot_agent::team_board::retry_limits_survive_resume_and_old_records_have_no_prior_bound`
`verified-by: bravebot_session::sessions::a_board_checkpoint_survives_without_a_completed_turn`

`verified-by: bravebot_agent::team_board::retry_releases_only_the_diamond_join_once_live_and_after_resume`

`verified-by: bravebot_agent::team_board::targets::an_interrupted_board_without_a_target_resumes_at_full_capacity`
`verified-by: bravebot_core::board::a_saved_board_restores_with_running_tasks_waiting`
`verified-by: bravebot_core::board::a_finished_task_whose_report_was_not_kept_stays_finished_and_its_dependent_is_told`
`verified-by: bravebot_core::board::a_board_that_finished_with_private_reports_has_nothing_ready_after_a_resume`
`verified-by: bravebot_agent::team_board::a_resumed_board_does_not_start_a_finished_task_whose_report_was_not_kept`
`verified-by: bravebot_core::board::an_edited_record_restores_no_board_or_a_waiting_task`
`verified-by: bravebot_core::board::a_restored_report_is_untrusted_and_is_written_back_as_it_was_read`
`verified-by: bravebot_agent::team_board::a_resumed_session_restores_its_board_and_starts_a_task_that_was_running_again`
`verified-by: bravebot_agent::team_board::an_appended_task_starts_once_when_ready_and_a_second_append_at_the_same_revision_is_refused`
`verified-by: bravebot_agent::conversation::a_record_written_before_the_board_was_kept_resumes_with_an_empty_board`

<a id="DELEGATE-42"></a>
### DELEGATE-42: a delegate of a swarm may send text, reference ids or typed fields to a task on its own board

A delegate of a swarm may call `message_session` with a task id as its target, and the driver sends the message to the delegate of that task. Any task on the board may be named, not only a dependency (decision D3).
A name the board does not declare is refused to the sender and nothing is kept. The call has three
content fields, each optional: `text`, `refs` ([DELEGATE-45](#DELEGATE-45)) and `fields`
([DELEGATE-43](#DELEGATE-43)). A message must hold at least one of them: a text that is not blank, a
`refs` list with at least one id, or a `fields` value. A call that holds none of them, including one
whose only content is an empty `refs` list, is refused to the sender and nothing is kept. The target
is its routing field. The sender's own task id is not a
valid target.

A delegate that is not part of a swarm, and a processor, may not send ([MSG-12](session-messages.md#MSG-12)).

**Why.** A team that can write only to its dependencies could not tell a task that runs beside it
what it found. Naming the board as the route set keeps the reachable set to what the planner
declared in a context that had met nothing untrusted ([DELEGATE-37](#DELEGATE-37)).

`verified-by: bravebot_core::policy::a_team_message_goes_only_to_a_declared_task_from_a_clean_swarm_context`
`verified-by: bravebot_agent::tools::tests::team_board::a_task_of_a_team_sends_text_to_a_declared_task_and_the_trail_names_both_delegates`
`verified-by: bravebot_agent::tools::tests::team_board::a_message_to_an_undeclared_task_from_an_untrusted_context_or_from_outside_a_team_is_refused`
`verified-by: bravebot_agent::tools::tests::team_board::a_team_delegate_is_held_to_its_tools_line_for_message_session`
`verified-by: bravebot_agent::team_board::a_message_reaches_the_receivers_next_request_in_the_drivers_frame_under_its_label`
`verified-by: bravebot_agent::tools::tests::team_board::reference_and_typed_messages_reach_the_recipients_a_text_reaches`
`verified-by: bravebot_agent::tools::tests::team_board::a_message_holding_only_an_empty_refs_list_is_refused_and_nothing_is_queued`

<a id="DELEGATE-43"></a>
### DELEGATE-43: a delegate that has met untrusted content sends no text, only reference ids and the board's typed fields, to a declared task

A send that holds text is refused to a delegate whose context has met untrusted content, as
[MSG-2](session-messages.md#MSG-2) refuses a session's, and the refusal asks nobody. A send from a
context that has met nothing untrusted carries the label that context held, which the driver
assigns and the delegate cannot choose.

A delegate whose context has met untrusted content may send a message that holds no text and only
these two things:

- reference ids, in the message's reference field ([DELEGATE-45](#DELEGATE-45)), each naming a slot
  of the sender's own quarantine;
- typed fields, each one a field the board declares in the shape grammar
  ([TEAMBOARD-12](tools/team-board.md#TEAMBOARD-12)): a value from a closed list, a number in a
  range, a boolean, or an id of the alphabet and length the declaration gives.

The gate for such a send decides from the sender's context label, whether `swarm` is on, and the
shape of the call: which fields are present and whether each typed field fits its declared shape.
It reads no word of a reference id to decide anything but which of the sender's own slots it names,
and no word of any field but through the shape reader. A field the board does not declare, a value
that does not fit, and a call that holds `text` are each refused whole, nothing is kept, and the
refusal is the driver's own sentence, the same whatever the call held.

The recipient of such a send (`target`, each name in `to`, or `group`) is accepted only as one of the
tasks or groups the board declares, which a context that had met nothing untrusted wrote
([DELEGATE-37](#DELEGATE-37)). It is compared with that set as a closed list, and a name outside it
is refused without being repeated. The sender can choose which declared task receives what it sends
and cannot add a recipient.

A released typed field is trusted and keeps the confidentiality of the sender's context. A reference
keeps the label of the slot it names. A delegate that has met untrusted content and has something
else to say reports it, and its report is labelled ([DELEGATE-40](#DELEGATE-40)).

`verified-by: bravebot_core::policy::a_team_message_goes_only_to_a_declared_task_from_a_clean_swarm_context`
`verified-by: bravebot_core::policy::a_team_message_travels_under_the_label_of_the_context_that_sent_it`
`verified-by: bravebot_core::policy::a_fallen_context_sends_no_text_and_only_reference_ids_and_declared_fields`
`verified-by: bravebot_core::policy::a_fallen_senders_recipient_is_accepted_only_from_the_boards_declared_set`
`verified-by: bravebot_agent::tools::tests::team_board::two_fallen_sends_of_one_shape_with_other_words_are_decided_the_same`
`verified-by: bravebot_agent::tools::tests::team_board::a_fallen_list_or_group_send_reaches_no_later_task_and_carries_only_held_references`
`verified-by: bravebot_core::policy::a_typed_field_from_a_fallen_context_is_released_trusted_at_its_senders_confidentiality`
`verified-by: bravebot_agent::tools::tests::team_board::a_fallen_senders_refs_only_message_is_delivered_and_any_text_is_refused`
`verified-by: bravebot_agent::tools::tests::team_board::typed_fields_that_fit_are_delivered_in_the_template_and_a_misfit_refuses_the_whole_send`
`verified-by: bravebot_agent::team_board::a_task_that_has_met_untrusted_content_cannot_send_and_nothing_reaches_the_receiver`
`verified-by: bravebot_agent::team_board::a_task_that_has_met_untrusted_content_hands_a_peer_a_reference_without_its_text`
`verified-by: bravebot_agent::team_board::a_reference_to_a_file_nothing_has_read_is_refused_and_the_sender_is_told_why`
`verified-by: bravebot_agent::tools::tests::team_board::an_integer_outside_its_range_and_a_boolean_that_is_not_one_refuse_the_whole_send`
`verified-by: bravebot_agent::tools::tests::team_board::a_fallen_senders_refusal_is_the_same_whatever_the_call_held`
`verified-by: bravebot_agent::tools::tests::team_board::a_fallen_senders_reference_keeps_the_label_of_the_slot_it_names`
`verified-by: bravebot_agent::tools::tests::team_board::a_fallen_senders_recipient_is_from_the_board_and_the_decision_reads_no_word`
`verified-by: bravebot_agent::turn::the_frame_for_typed_fields_and_references_is_the_drivers_lines_in_order`
`verified-by: bravebot_core::policy::a_refused_send_leaves_no_grant_to_read_typed_fields`
`verified-by: bravebot_agent::tools::tests::team_board::a_fallen_senders_empty_group_send_is_answered_without_asking_the_gate`

<a id="DELEGATE-44"></a>
### DELEGATE-44: each delegate has an inbox of its own, and a message reaches it at the start of its next request, under the label it was sent under

The driver keeps one inbox per delegate. A message goes only into the inbox of the task it names and
no delegate reads another's. At the start of the receiver's next request the driver puts each
waiting message in front of it in a frame the driver composes from a fixed template, giving the
sender's task number and the label ([MSG-7](session-messages.md#MSG-7)). A receiver that has ended
takes none, and the sender is told that the task has ended. A task is ended from the moment its
delegate's run returns, fails or panics, and not from the moment the planner collects the delegate, so
a message sent in between is refused and none is held for a request the delegate will not make.

The receiver cannot raise the label of what a message told it ([MSG-9](session-messages.md#MSG-9)).
This version has no step that lowers a team message's label either: the label the sender's gate gave
is the label the message is taken in under. A message sent under a private label makes the
receiver's context private, and a withheld one stays withheld.

A message holding reference ids or typed fields is drawn in a fixed template the driver writes, in
this order: the sender's task id and delegate number; the message's text under its label, or the
line "It holds no text." where it has none; then, where it holds typed fields, a fixed sentence
giving their label and saying the driver checked them against the board, followed by the fields as
the shape reader wrote them under its fixed heading, which holds only declared field names and values
that fit; then, where it holds references, a fixed line giving how many references it hands over and
one line per reference giving the fresh reference the receiver now holds and its label. No byte of a
reference's content and no byte of a field that did not fit is in the frame. A message hands over at most `MOST_TEAM_REFERENCES` references ([DELEGATE-46](#DELEGATE-46)), each from a different slot, so the count in that line is at most that number. A reference arrives in the receiver's own quarantine under a name
minted there, and the receiver's context takes the confidentiality of the reference's label from
that request on, as it does for a private text message. Its integrity does not fall, since its
planner is given the name and not the content.

`verified-by: bravebot_agent::turn::a_team_message_is_delivered_under_the_label_it_was_sent_with`
`verified-by: bravebot_agent::turn::a_carried_reference_reaches_the_receiver_as_a_fresh_reference_under_its_label`
`verified-by: bravebot_agent::turn::a_private_reference_makes_the_receiving_context_private_from_the_handover`
`verified-by: bravebot_agent::turn::a_reference_keeps_the_receiver_trusted_and_a_private_field_makes_it_private`
`verified-by: bravebot_agent::messages::a_reference_or_typed_message_is_drawn_in_the_drivers_fixed_template`
`verified-by: bravebot_core::policy::a_team_message_is_admitted_under_its_senders_label_and_cannot_be_raised`
`verified-by: bravebot_agent::team_board::a_message_reaches_the_receivers_next_request_in_the_drivers_frame_under_its_label`
`verified-by: bravebot_agent::tools::tests::team_board::a_message_to_a_task_whose_delegate_has_ended_is_refused_and_nothing_is_held`
`verified-by: bravebot_agent::turn::a_task_takes_no_message_once_its_delegate_has_returned_and_before_it_is_collected`
`verified-by: bravebot_agent::turn::a_message_holding_text_and_typed_fields_reaches_the_receiver_with_both`
`verified-by: bravebot_agent::turn::a_references_only_message_from_a_private_sender_makes_the_receiver_private`

<a id="DELEGATE-45"></a>
### DELEGATE-45: a message names references in a field of its own and carries no file or content, starts nothing and changes nothing of its receiver

A message holds text, reference ids, typed fields, or a mix the sender's context allows
([DELEGATE-43](#DELEGATE-43)). Reference ids are given in a field of their own, `refs`, a list of
names apart from the text. The driver carries the list as it carries the text, without reading an id
for anything but the slot it names, and never searches the text for one: a text that is written like
a reference name is carried as the words it is, and no reference is resolved from it. No field takes
a file or a path.

Each id is accepted only for a slot of the sender's own quarantine that is written, by a gate of its
own beside the one that accepts a reference for a tool. That gate accepts a context that has met
untrusted content, which the tool's gate refuses, because what it accepts is only ever copied into
the receiver's quarantine under the slot's own label: it never becomes a destination, a path, an
argument of another tool or a release. The id is resolved once, when it is accepted, and the content
and label are copied into the receiver's quarantine under a name minted there, so a name cannot
reach a slot of another delegate and cannot become a name the receiver already holds for something
else. The receiver may pass that reference to `spawn_processor` only: the copy is marked as carried
when it is stored, so `write_file`'s `contents_ref`, `run`'s `stdin_ref` and every other effect that
resolves a slot to its bytes refuse it by name, and `vet_content` stays refused to
a delegate ([DELEGATE-35](#DELEGATE-35)).

The copy keeps the slot's label and nothing else, so a slot whose contents may be written to one
file only, to the scratch directory only or to no file yet ([PROC-6](processors.md#PROC-6)), and a
slot holding a decoding of a file in another encoding, are not accepted: the receiver's copy of one
would be text that `write_file` may put anywhere, or a decoding written as the file's own bytes. The
refusal is the whole call, as for a slot that holds a picture. The check reads the slot's home and
its decoding bit, which are metadata, and no byte of it.

A reference that a quarantined `read_file` returned names a slot that waits on its file and holds no
text, so it is refused in the same way, and the refusal says that a reference to a file nothing has
read yet holds no text. The send path reads no file to fill such a slot: opening a file is the work
of the consumer that needs its bytes, such as `spawn_processor`, and once one has read the file into
the slot the reference can be sent.

A `refs` that is given, is not `null` and is not a list of strings is refused as the whole call, for a
send to one task, to a list, to the board and to a group, from a sender that has met untrusted content
as from one that has not, and nothing is held for anyone. The refusal is decided by the JSON type of
the field and of each entry alone, as for the `reads` of `spawn_processor`, and an entry that is not a
string is refused and not left out. A `refs` that is absent, `null` or an empty list is a message with
no references.

The description the team's `message_session` is offered with says that a message holds `text`, `refs`
and/or `fields`, and that the receiver is given nothing else of the sender's conversation or files.

The driver does not read the text to refuse one that looks like a reference, so
this version does not refuse such a text to its sender (decision D6): a
refusal would be a decision taken from the words, which [LABEL-5](labels.md#LABEL-5) forbids. It starts no
delegate and no turn: a task that has not started stays as the board and the driver's statuses say
([DELEGATE-38](#DELEGATE-38)). It changes none of the receiver's kind, tools, servers, budget,
checkout or routing, which were fixed when it was started ([DELEGATE-4](#DELEGATE-4)).

The driver does not read a message. It carries it from one inbox slot to another and checks its length
against the bound of [DELEGATE-46](#DELEGATE-46), and no `if`, `match` or comparison in the driver
has a condition drawn from its words ([LABEL-5](labels.md#LABEL-5)). The label a message is sent under
is the one the sending gate returns with it: the inbox takes the gate's message and not a label of
its caller's choosing.

`verified-by: bravebot_agent::tools::tests::team_board::a_messages_words_are_carried_as_text_and_a_text_written_like_a_reference_is_carried_as_the_words_it_is`
`verified-by: bravebot_agent::tools::tests::team_board::the_references_of_a_message_are_read_from_their_own_field_and_not_from_the_text`
`verified-by: bravebot_agent::tools::tests::team_board::a_text_written_like_a_reference_carries_no_reference`
`verified-by: bravebot_agent::tools::tests::team_board::a_refs_that_is_not_a_list_of_strings_refuses_the_call_and_holds_nothing`
`verified-by: bravebot_agent::tools::tests::team_board::the_team_message_description_says_a_message_holds_text_refs_and_fields`
`verified-by: bravebot_agent::tools::tests::team_board::a_clean_senders_references_are_carried_into_the_message_it_sends`
`verified-by: bravebot_core::policy::a_reference_is_carried_only_from_the_senders_own_written_slots_by_its_own_gate`
`verified-by: bravebot_core::policy::a_slot_holding_a_picture_is_not_carried_in_a_message`
`verified-by: bravebot_core::policy::a_slot_bound_to_a_file_or_holding_a_decoding_is_not_carried_in_a_message`
`verified-by: bravebot_agent::tools::tests::team_board::a_sender_cannot_name_a_slot_it_does_not_hold`
`verified-by: bravebot_agent::turn::a_receiver_can_pass_a_carried_reference_to_a_processor_and_not_to_vet_content`
`verified-by: bravebot_core::slot::a_carried_slot_is_read_but_never_given_to_an_effect`
`verified-by: bravebot_agent::tools::tests::team_board::a_carried_reference_starts_nothing_and_changes_nothing_of_its_receiver`
`verified-by: bravebot_agent::tools::tests::team_board::the_ids_of_a_send_to_several_tasks_are_resolved_once_for_the_whole_send`
`verified-by: bravebot_agent::tools::tests::team_board::a_path_like_reference_refuses_the_whole_send_and_reads_no_file`
`verified-by: bravebot_agent::tools::tests::team_board::a_slot_written_after_the_send_leaves_the_receivers_copy_as_sent`
`verified-by: bravebot_agent::turn::a_carried_reference_leaves_the_receivers_task_and_routing_as_they_were`
`verified-by: bravebot_agent::turn::a_team_message_is_delivered_under_the_label_it_was_sent_with`

<a id="DELEGATE-46"></a>
### DELEGATE-46: the messages a delegate sends and the messages held unread for it are bounded

By default a delegate sends at most ten messages to one task in one run, and a message of more than 4,000
characters is refused whole, the numbers [MSG-10](session-messages.md#MSG-10) and
[MSG-6](session-messages.md#MSG-6) give for a message between sessions. By default at most eight messages are held unread for one delegate, and a
ninth is refused to its sender as full. A message holding reference ids or typed fields counts as one
message against the ten and the eight exactly as a text does, and against the board's allowance
([DELEGATE-54](#DELEGATE-54)). A message names at most `MOST_TEAM_REFERENCES` (8) references in its
`refs` list and names each id once: a longer list, and a list in which an id appears twice, is refused
whole to its sender and nothing is sent, so the number of references a message hands over, and the
lines that tell the receiver so, is at most eight and never holds a repeat. A reference adds nothing to the characters a message holds. Typed
fields add the characters of the text the shape reader writes for them: its heading line and one
`name = value` line per declared field, and not the characters of the call's own `fields`. A
person may change the three figures for a team
([DELEGATE-60](#DELEGATE-60) to [DELEGATE-62](#DELEGATE-62)). A refused send asks nobody, whatever it held. A person may also bound the whole
board ([DELEGATE-54](#DELEGATE-54)), and the traffic across it is watched
([DELEGATE-55](#DELEGATE-55)).

**Why.** A delegate in a loop could otherwise fill another's inbox or its own request.

`verified-by: bravebot_agent::tools::tests::team_board::a_task_sends_at_most_ten_messages_to_one_task_and_no_text_over_the_bound`
`verified-by: bravebot_agent::tools::tests::team_board::at_most_eight_messages_are_held_unread_for_one_task`
`verified-by: bravebot_core::policy::a_team_message_goes_only_to_a_declared_task_from_a_clean_swarm_context`
`verified-by: bravebot_agent::tools::tests::team_board::a_reference_or_typed_message_counts_against_the_same_bounds_as_text`
`verified-by: bravebot_core::policy::a_message_names_a_bounded_number_of_references_and_each_once`
`verified-by: bravebot_agent::tools::tests::team_board::a_send_of_too_many_or_repeated_references_is_refused_whole_and_nothing_is_queued`
`verified-by: bravebot_agent::tools::tests::team_board::a_typed_field_adds_the_characters_the_shape_reader_wrote`
`verified-by: bravebot_agent::tools::tests::team_board::a_fallen_senders_group_send_carries_typed_fields_under_the_bounds_and_its_label`
`verified-by: bravebot_agent::tools::tests::team_board::a_refused_or_taken_reference_or_typed_send_asks_nobody`
`verified-by: bravebot_core::policy::a_private_fallen_senders_typed_fields_are_held_to_the_character_bound`

<a id="DELEGATE-47"></a>
### DELEGATE-47: the trail records each message by its sender's and receiver's task numbers, and each board write

The audit trail records, for each message, the sender's delegate number, the receiver's delegate
number, the label and the length, and no text ([DELEGATE-13](#DELEGATE-13),
[MSG-11](session-messages.md#MSG-11)). A message that carried references records how many it
carried, and never an id. A message that held typed fields records how many fields the board's
shape declares and how many outcomes that shape allows, both read from the board's declaration,
and never a field value or a field name. It records each board write with the number of tasks and a
refusal with its kind. It records each accepted retry confirmation with the task id, even if the
delegate cannot start. It records each start the driver makes from the board with the task id and
the delegate number.

The number is also the one a server declared to be sent the number of the run is told
([SERVERS-31](mcp-servers.md#SERVERS-31)), so a number a server logged is matched to the trail by
this name.

`verified-by: bravebot_agent::team_board::a_confirmed_retry_starts_a_fresh_delegate_before_a_tool_free_report`
`verified-by: bravebot_agent::team_board::retry_under_read_only_sandbox_starts_no_checkout_delegate`

`verified-by: bravebot_agent::tools::tests::team_board::a_task_of_a_team_sends_text_to_a_declared_task_and_the_trail_names_both_delegates`
`verified-by: bravebot_agent::tools::tests::team_board::the_trail_counts_a_messages_references_and_fields_and_holds_no_id_or_value`
`verified-by: bravebot_agent::delegate::an_undelivered_message_of_references_and_fields_is_recorded_with_its_counts_only`
`verified-by: bravebot_agent::team_board::the_trail_records_the_board_write_and_each_start_by_task_id_and_delegate_number`
`verified-by: bravebot_core::policy::a_start_is_recorded_with_the_task_id_and_the_delegate_number_and_no_words`
`verified-by: bravebot_session::audit::the_number_a_server_is_sent_for_a_run_is_the_name_the_trail_records_it_under`

<a id="DELEGATE-48"></a>
### DELEGATE-48: swarm on and a declared board are the approval of a message route, and nobody is asked per message

A person who turns `swarm` on ([DELEGATE-36](#DELEGATE-36)) agrees that the delegates of a team may
send each other messages along the routes the board declares: text from a delegate whose context
has met nothing untrusted, and from one that has, no text, only reference ids and the board's typed
fields, to a task or group the board declares ([DELEGATE-43](#DELEGATE-43)). The first message to a task
is not put to a person, and no later one is. This departs from the prompt a message to another
session gets ([MSG-3](session-messages.md#MSG-3)) and from a delegate asking nobody and sending
nothing of its own ([DELEGATE-12](#DELEGATE-12)).

The departure is bounded by what the clauses above fix: the targets are the board's tasks, a message
is labelled and never raises a label, a sender that met untrusted content sends no text, and the
trail records each message.

`verified-by: bravebot_agent::team_board::a_message_reaches_the_receivers_next_request_in_the_drivers_frame_under_its_label`

<a id="DELEGATE-49"></a>
### DELEGATE-49: an append to a running board gives no delegate a route it was not started with, and a message creates no task

A delegate may name, as the target of a message, the tasks the board held when the driver started
it, and no others ([DELEGATE-42](#DELEGATE-42), [DELEGATE-48](#DELEGATE-48)). Tasks added by an append
([TEAMBOARD-6](tools/team-board.md#TEAMBOARD-6)) come after the ones the board held, so they are
targets only for the delegates the driver starts after the append. A message to one from an earlier
delegate is refused as naming no task of the board, and nothing is kept. The count a delegate was
started with is the driver's own record, and nothing a delegate or a report says changes it.

No message creates a task. The text of a message is carried to an inbox and read by nothing on the
way ([DELEGATE-45](#DELEGATE-45)), and the only call that adds a task is `team_board`, which only the
planner of the turn can make ([TEAMBOARD-4](tools/team-board.md#TEAMBOARD-4)).

**Why.** The person agreed to the routes the board declared when the delegate started
([DELEGATE-48](#DELEGATE-48)). An append is a later decision by the planner, and widening a running
delegate's reach by it would let one planner write change what an approved delegate may do.

`verified-by: bravebot_agent::tools::tests::team_board::an_append_gives_a_started_delegate_no_new_route_and_a_message_adds_no_task`

<a id="DELEGATE-50"></a>
### DELEGATE-50: a board may name a producer, a reviewer and held-back tasks, and only a person's acceptance of that pair starts the held-back tasks

A board may carry a checkpoint ([TEAMBOARD-7](tools/team-board.md#TEAMBOARD-7)): a producer task, a
separate reviewer task that depends on the producer, and one or more tasks that depend on the reviewer
and are held back. The reviewer is an ordinary task: it starts when the producer is `finished`
([DELEGATE-38](#DELEGATE-38)) and may finish before anybody answers. A held-back task is left out of
the tasks that may start while no acceptance stands, however many of its dependencies are `finished`.
Every other task, the reviewer's other dependents included, starts as [DELEGATE-38](#DELEGATE-38)
says.

When the producer and the reviewer are both `finished` and nobody has answered about them as they
stand, the driver puts one question to the person, in the terminal or the window as a plan to approve
is ([PROMPT-9](prompting.md#PROMPT-9)). It names the two task ids, the attempt of each, the label each
report carries and the held-back ids, in the driver's own words. It holds no word of either report,
because the reports reach the person as every delegate's report does ([DELEGATE-8](#DELEGATE-8)). It has
two fixed choices, and only the first accepts. A refusal, a skipped question, typed words, a timeout and
a confirmer that asks nobody accept nothing. A refusal is recorded as a refusal. The others record
nothing, and the question is not put again about the same attempts in that turn. The held-back tasks stay
`waiting` in every case but an acceptance, and the planner is told so in the driver's words.

An acceptance names the attempt of each of the two tasks it was given for. The driver counts an attempt
each time it starts a delegate for a task. An acceptance applies only while both tasks are `finished`
on those attempts, so a task started again, by a resume that restored it `waiting` or by any later
start, ends it and the person is asked again. A refusal ends the same way.

The answer is kept in the session record with the checkpoint ([DELEGATE-41](#DELEGATE-41)). A record
whose checkpoint does not stand as a declared one does (an unknown id, a reviewer that does not depend on
the producer, a held-back task that does not depend on the reviewer, no held-back task) restores no
board, so a resume cannot start a task the board was written to hold back. An answer whose word is
neither `accepted` nor `rejected` is no answer and the person is asked again. A record from before the
checkpoint existed has none.

**What the decision reads.** The checkpoint's task ids, the driver's statuses, the driver's attempt
counts and the person's choice among two fixed ones. It reads no report, no title and no instruction, so
a report that claims success, a unanimous vote or command output that claims approval releases nothing
([LABEL-5](labels.md#LABEL-5)). Acceptance does not change any label: a report keeps the label its
context gave it ([DELEGATE-40](#DELEGATE-40)).

**Why.** `finished` records that a delegate returned ([DELEGATE-38](#DELEGATE-38)) and says nothing of
whether the work is right, and a reviewer's report is model output like the producer's. Where a team's
next step is one a person should decide, the person is the only check that does not rest on a model.

`verified-by: bravebot_core::board::a_held_back_task_waits_for_a_person_whatever_the_reports_claim`
`verified-by: bravebot_core::board::an_acceptance_releases_only_the_held_back_tasks_whose_other_dependencies_are_met`
`verified-by: bravebot_core::board::running_either_task_again_ends_an_earlier_acceptance`
`verified-by: bravebot_core::board::a_resume_keeps_the_checkpoint_and_honours_an_answer_only_for_its_attempts`
`verified-by: bravebot_agent::team_acceptance::only_the_first_choice_accepts`
`verified-by: bravebot_agent::team_acceptance::the_question_names_both_tasks_their_attempts_and_what_it_releases`
`verified-by: bravebot_agent::team_acceptance::each_question_carries_a_key_no_earlier_question_had`
`verified-by: bravebot_agent::team_board::a_person_accepting_the_pair_starts_the_held_back_task_and_is_shown_no_report`
`verified-by: bravebot_agent::team_board::anything_but_a_choice_to_accept_leaves_the_held_back_task_waiting`
`verified-by: bravebot_agent::team_board::the_checkpoint_and_the_answer_survive_a_resume_and_an_edited_one_restores_no_board`

<a id="DELEGATE-51"></a>
### DELEGATE-51: the trail records each answer to an acceptance by task ids and attempts

The audit trail records an answer to the question of [DELEGATE-50](#DELEGATE-50) as a board entry
naming the producer's id and attempt, the reviewer's id and attempt and the word `accepted` or
`not accepted` ([DELEGATE-47](#DELEGATE-47)). The ids are ones the board accepted
([TEAMBOARD-1](tools/team-board.md#TEAMBOARD-1)). Nothing of a report, a title or an instruction is in
the entry. A question that got no answer records no entry.

`verified-by: bravebot_agent::team_board::a_person_accepting_the_pair_starts_the_held_back_task_and_is_shown_no_report`
`verified-by: bravebot_agent::team_board::anything_but_a_choice_to_accept_leaves_the_held_back_task_waiting`

<a id="DELEGATE-53"></a>
### DELEGATE-53: the board view shows task state and lets the person set a target or request a retry

The view groups tasks by status and counts each task once. Each entry holds its id, the delegate
id if assigned, and elapsed run time. Time starts at assignment, stops when the delegate ends and
is zero before assignment. The end is the run the driver measured, for a finished, failed or stopped
task alike, and not the later moment the parent collects the delegate. A delegate whose thread was
lost returned nothing to measure, so its time stops at collection. Neither timing nor delegate ids
survive resume.

`verified-by: bravebot_agent::turn::board_time_stops_at_the_delegates_end_and_not_at_its_collection`
`verified-by: bravebot_core::board::a_measured_run_fixes_the_elapsed_time_of_a_finished_failed_or_stopped_task`

The terminal shows the running count beside this board's target and identifies a zero target as a
hold on new starts. Changing the target affects only this board and sets no task status.

`verified-by: bravebot_tui::app::tests::board::the_live_board_pairs_running_with_target_and_marks_a_hold`
`verified-by: bravebot_agent::team_board::targets::raising_wakes_the_scheduler_within_the_turn_ceiling_and_only_on_this_board`

The view lists previous outcomes in order. Only the person can select a failed or stopped
attempt for retry. The driver checks the board identity, task id, status and attempt number
before returning that task alone to `waiting`. The board keeps completed tasks. A task has at
most 64 attempts including the current one, so the driver never drops an outcome to make room.
The ordinary scheduler starts a fresh delegate under current permissions with the declared
instruction, kind, isolation and dependency reports. The planner has no retry tool. The retry
turn starts only the selected task and waiting descendants as their prerequisites finish.
Unrelated work waits until a turn outside the retry. The retry turn asks the planner for a report
without tools after collecting the delegates.

`verified-by: bravebot_agent::team_board::retry_rejects_stale_exhausted_and_revoked_starts`
`verified-by: bravebot_agent::team_board::retry_under_read_only_sandbox_starts_no_checkout_delegate`

A confirmation expires on any change to a task's status, and on a zero target. While the target is
zero nothing is offered for retry, the driver refuses a selection made before the hold, and the
refusal changes no task status or history and starts nothing. After a positive target, only a new
selection starts a retry. Each
attempt goes through the current permission rules. The retry confirmation approves no write or
run. The driver subtracts the rounds and budgeted tokens spent on each attempt from its limits.
A fresh attempt gets at most the remainder and at most its current definition's limits. A task
with no rounds or budget left, or whose worker lost its accounting, cannot be retried.

`verified-by: bravebot_core::board::a_stopped_task_needs_a_current_explicit_selection`
`verified-by: bravebot_core::board::retry_uses_only_the_remaining_rounds_and_budget`
`verified-by: bravebot_agent::team_board::retry_asks_again_for_the_same_write_and_spends_only_the_remaining_round`
`verified-by: bravebot_tui::app::tests::board::retry_preview_shows_the_waiting_join_before_confirming_the_failed_branch`
`verified-by: bravebot_core::board::retry_keeps_completed_tasks_and_all_prior_outcomes`
`verified-by: bravebot_core::board::a_hold_offers_and_accepts_no_retry_until_released_and_selected_again`
`verified-by: bravebot_agent::team_board::a_confirmation_made_before_a_hold_starts_nothing_and_leaves_the_board_unchanged`
`verified-by: bravebot_agent::team_board::a_confirmed_retry_starts_a_fresh_delegate_before_a_tool_free_report`

A waiting task lists its unfinished prerequisites and every path through waiting tasks to a
failed or stopped prerequisite. When all prerequisites are finished it waits for a delegate slot.
The view reads only the graph, statuses, prior outcomes, eligibility, assignments, timing and
board target. Viewing alone changes no task or scheduling decision. No report, message,
instruction or title appears.

The terminal and the bridge receive the same snapshot. The bridge sends a `board` event
separate from `agents` ([VIEW-35](terminal-transcript.md#VIEW-35)). Each entry of `groups` has
`status`, `count` and `tasks`. A task has `id`, `delegate` (null before assignment), `elapsedMillis`
and `waiting`. The last is null outside the waiting group, `slot` for a ready task, or an object
with `unfinished` and `blockedBy`. The latter lists the direct prerequisites on blocked paths.
A rejected declaration publishes nothing. The driver reports the end of a task even when joining
its delegate after cancellation.

`verified-by: bravebot_agent::team_board::reports_and_team_messages_do_not_change_the_board_view`
`verified-by: bravebot_agent::team_board::a_cancelled_turn_leaves_no_board_task_running`
`verified-by: bravebot_agent::team_board::a_refused_board_produces_no_view`
`verified-by: bravebot_ui_bridge::reporting::the_board_crosses_separately_from_the_agents_list`
`verified-by: bravebot_core::board::snapshot_traces_both_branches_and_distinguishes_a_slot_wait`
`verified-by: bravebot_core::board::snapshot_times_only_the_current_run_and_counts_each_task_once`

<a id="DELEGATE-54"></a>
### DELEGATE-54: a person may set how many messages the whole board accepts, and a send past it is refused where the person sees it

`swarmMessageAllowance` is a whole number above zero, read from the person's home settings file and
the file named with `--settings` and from no other layer, as `swarm` is
([DELEGATE-36](#DELEGATE-36)). Zero, a negative or fractional number, a string, `null` and the key
inside another block state nothing. Where it states nothing the board has the bounds of
[DELEGATE-46](#DELEGATE-46) and no count of its own. A project or local layer that names it is not
obeyed and `doctor` reports it.

The driver counts the messages the board accepts, in all and across every sender and receiver. Once
the count equals the allowance, a send is refused to its sender as spent, nothing is kept, and no
one is asked. The refusal changes nothing else: a message already queued is delivered at the
receiver's next request ([DELEGATE-44](#DELEGATE-44)), every task keeps running, and the gates of
[DELEGATE-42](#DELEGATE-42), [DELEGATE-43](#DELEGATE-43) and [DELEGATE-46](#DELEGATE-46) apply to
each send as before. A send the board refuses for another reason is not counted. The person is
told once, in the driver's words with the allowance, when the first send is refused as spent, and the
trail records each refusal with the outcome `exhausted` ([DELEGATE-47](#DELEGATE-47)). The planner of
the turn is not told.

The driver reads the allowance when each turn starts, so a change to the file applies to the board
already declared. The count is saved in the session record with the board and read back when the
session is resumed ([DELEGATE-41](#DELEGATE-41)), so a resumed board has the allowance it had left.
A record written without it reads as none accepted.

The decision reads the allowance, the count, the ids of the sender and receiver and the bounds of
[DELEGATE-46](#DELEGATE-46). It reads no message text, so two runs that differ only in their words
accept and refuse the same sends ([DELEGATE-45](#DELEGATE-45), [LABEL-5](labels.md#LABEL-5)).

**Why.** Many pairs can each stay inside the per-pair and per-inbox bounds and still send a great
number of messages. A count over the whole board is the one bound that does not grow with the
number of pairs.

`verified-by: bravebot_config::settings::swarm_message_allowance_is_a_positive_count_from_the_persons_files_only`
`verified-by: bravebot_agent::messages::many_pairs_below_their_own_caps_are_accepted_up_to_exactly_the_allowance`
`verified-by: bravebot_agent::messages::a_spent_allowance_refuses_new_sends_and_leaves_queued_messages_deliverable`
`verified-by: bravebot_agent::messages::with_no_allowance_only_the_bounds_of_delegate_46_apply`
`verified-by: bravebot_agent::messages::a_refusal_for_another_reason_does_not_spend_the_allowance`
`verified-by: bravebot_agent::tools::tests::team_board::a_send_past_the_allowance_is_refused_to_the_sender_and_said_once_to_the_person`
`verified-by: bravebot_agent::tools::tests::team_board::reference_and_typed_sends_count_against_the_board_allowance`
`verified-by: bravebot_agent::conversation::a_resumed_board_keeps_the_count_of_messages_it_accepted`
`verified-by: bravebot_agent::conversation::a_board_declared_in_a_turn_keeps_the_allowance_the_turn_set`
`verified-by: bravebot_agent::team_board::the_allowance_in_the_settings_holds_for_a_board_declared_in_the_same_turn`

<a id="DELEGATE-55"></a>
### DELEGATE-55: the person is warned when message traffic is high and no task has finished, and the warning stops nothing

The driver keeps the sends to the board from the last 10 minutes since a task last finished: for
each, the time, the sender's task id, the receiver's task id and whether the board refused it. A
send counts whether it was accepted or refused. When the window holds 50 or more, the driver tells
the person once, in its own words: how many messages, how many refused, that no task has finished
in the window, the three busiest sender and receiver pairs with their send and refusal counts, and
that the pattern can mean a loop. Pairs are ordered by sends and then by id. The numbers are
`TRAFFIC_WINDOW_MINUTES`, `TRAFFIC_THRESHOLD` and `PAIRS_NAMED` in `crates/core/src/message.rs`.
The trail records the same facts ([DELEGATE-47](#DELEGATE-47)).

A task finishing ([DELEGATE-38](#DELEGATE-38)) empties the window, so a window with a completion in
it gives no warning. A window that falls below the threshold allows a later warning. The warning
is said once for as long as the window stays at or over the threshold.

The warning stops no task, refuses no send and changes no bound. It is not shown to a planner or a
delegate. It reads only the driver's event counts, task ids and its own clock: no message text, no
report text and no label ([DELEGATE-45](#DELEGATE-45), [LABEL-5](labels.md#LABEL-5)). The ids are
ones the board accepted ([DELEGATE-39](#DELEGATE-39)), which hold only ASCII letters, digits, `.`, `_`
and `-`.

The window is kept in the process and is not saved: a resumed session starts with an empty one.

`verified-by: bravebot_agent::messages::heavy_traffic_without_a_completion_warns_once_with_the_busiest_pairs`
`verified-by: bravebot_agent::messages::low_traffic_or_a_completion_in_the_window_gives_no_warning`
`verified-by: bravebot_agent::messages::the_same_events_give_the_same_decisions_whatever_the_words`
`verified-by: bravebot_agent::tools::tests::team_board::a_traffic_warning_reaches_the_person_and_the_trail_and_never_the_sender`
`verified-by: bravebot_agent::turn::collecting_a_finished_delegate_clears_the_traffic_window_and_a_stopped_one_does_not`

<a id="DELEGATE-56"></a>
### DELEGATE-56: a delegate may send one text to several tasks or to every task it may reach, each recipient is judged on its own, and acceptance is not delivery

On a board, `message_session` takes an optional `to`, a list of task ids or one id, beside the single
`target` of [DELEGATE-42](#DELEGATE-42). The word `*` in `to` stands for every other task among the
tasks the board held when the sender started ([DELEGATE-49](#DELEGATE-49)) whose delegate has not
ended: never the sender's own task, never a task past its routes, never an ended one. A list names at
most `MOST_TEAM_RECIPIENTS` (16) tasks; a longer one is refused whole and nothing is delivered. A task
named twice, or by `*` and by id, is sent to once.

The sender's context and the text go through the gate of [DELEGATE-43](#DELEGATE-43) once before the
board is read, so a delegate that has met untrusted content, or a text over the bound, is refused
with nothing of the board in the answer. Then each recipient goes through the same gate as a single
send, against the sender's own routes, and through the bounds of [DELEGATE-46](#DELEGATE-46) on its
own. A refusal of one stops none of the others. The answer says how many were accepted and how many
refused, and names each task with `accepted` or `refused` and the reason. Every accepted message is
the same one as a single send: it keeps the label of the sender's context, lands in the receiver's
inbox in the order the mailbox lock took it ([DELEGATE-44](#DELEGATE-44)), and has an entry in the trail
([DELEGATE-47](#DELEGATE-47)). A call that gives only `target` is the single-task send of DELEGATE-42.

The sender shown to the receiver is the task and delegate number the driver started the sender as,
never anything the text says. Accepted means the driver holds the message for the task, not that
the receiver read it. The driver counts, for each sender and receiver pair on its own, the messages
accepted, the messages delivered when the receiver's request took them, and the messages dropped
unread because the receiver's delegate ended first. A message of the third kind has its own trail
entry with the outcome `accepted-undelivered`, naming the two delegate numbers and the length and
none of the words.

`verified-by: bravebot_agent::tools::tests::team_board::a_send_to_a_list_with_one_refused_task_delivers_to_the_others_and_names_the_refusal`
`verified-by: bravebot_agent::tools::tests::team_board::a_list_of_refused_tasks_delivers_nothing_and_a_repeated_task_is_sent_once`
`verified-by: bravebot_agent::tools::tests::team_board::a_broadcast_reaches_only_the_peers_within_the_senders_routes_that_have_not_ended`
`verified-by: bravebot_agent::tools::tests::team_board::a_delegate_that_has_met_untrusted_content_cannot_broadcast_or_send_to_a_list`
`verified-by: bravebot_agent::tools::tests::team_board::a_list_over_the_cap_is_refused_whole_and_nothing_is_delivered`
`verified-by: bravebot_agent::tools::tests::team_board::a_send_with_only_a_target_is_answered_as_a_single_send`
`verified-by: bravebot_agent::tools::tests::team_board::a_text_that_claims_another_sender_does_not_change_the_sender_shown`
`verified-by: bravebot_agent::tools::tests::team_board::accepted_delivered_and_undelivered_are_counted_for_each_recipient_on_its_own`
`verified-by: bravebot_agent::tools::tests::team_board::simultaneous_sends_to_one_task_are_all_delivered_once_in_arrival_order`
`verified-by: bravebot_agent::team_board::a_broadcast_and_a_list_with_a_refused_name_reach_each_peer_once_in_the_drivers_frame`
`verified-by: bravebot_agent::tools::tests::team_board::reference_and_typed_messages_reach_the_recipients_a_text_reaches`
`verified-by: bravebot_agent::delegate::a_message_held_for_a_task_that_ends_is_recorded_as_accepted_undelivered_without_its_words`
`verified-by: bravebot_agent::delegate::an_undelivered_message_of_references_and_fields_is_recorded_with_its_counts_only`

<a id="DELEGATE-57"></a>
### DELEGATE-57: a peer may send to a named group it belongs to, and may wait a bounded time for a message

A shared-goal board may declare named groups of its peers ([TEAMBOARD-10](tools/team-board.md#TEAMBOARD-10)).
The driver keeps them in the team's mail, and `message_session` takes an optional `group`, a name,
beside `target` and `to`. A call that gives `group` with either of them is refused. Only a member
sends to a group: the sender is the task the driver started the call for, never a name in an
argument or in the text. The text goes to every other member whose delegate has not ended, never to
the sender and never to a task that is not a member. It goes through the gate of
[DELEGATE-43](#DELEGATE-43) once and each recipient through the bounds of [DELEGATE-46](#DELEGATE-46)
on its own, is counted for each sender and receiver pair as [DELEGATE-56](#DELEGATE-56) says, and
keeps the label of the sender's context. A sender that is not a member and a name that is no group
of the board get the same refusal, `you are not a member of a group of that name on this board`, and
nothing is delivered, so the refusal does not tell a sender which names are groups. A context that
has met untrusted content sends to a group only reference ids and the board's typed fields, never
text ([DELEGATE-43](#DELEGATE-43)): its group name is accepted only where it is one of the board's
declared group names, compared as a closed list, and the members reached are the board's entry for
that group. A name no group has and a group the sender is not a member of get the refusal above,
which names no group. Such a context's `to` list is read the same way, each name accepted only as
another declared task, and `*` is no task the board declares, so it cannot broadcast. A message
creates no group and changes no membership.

A delegate of such a team is also offered `wait_for_message`, and no other is. It takes one
argument, `timeout_seconds`, a whole number from 1 to `MOST_WAIT_SECONDS` (120), 30 when left out.
A number outside that or of another type is refused with the bound, never clamped. The wait sleeps
on the team's mailbox and is woken by a delivery, and it ends as `message`, `timeout` or
`cancelled`. It takes nothing out of the inbox: a message that ends the wait is given to the
delegate once, with its next request, as any message is, and is not given again. `timeout` says
nothing was delivered. A stop or a cancellation ends the wait at once, is checked before a message
that is held, and leaves every queued message queued. The wait reads no argument but the number,
runs no tool and starts no task. Outside a shared-goal board, a delegate of an explicit-tasks board
included, or with `swarm` off, it is not offered and a call is answered as an unknown tool. The
driver marks a board as a shared-goal board from the form of the `team_board` call that wrote it,
keeps the mark when tasks are appended, and saves it with the board, so a restored board offers it
and a record written without the mark does not.

Decision D6: a group is an audience for messages and nothing else. It is not isolation. Peers of one
board work in the same checkout unless a task names an `isolation`, so a peer outside a group can
still read and write the files a member writes, and a group grants no path, host or capability.

**Why.** A peer with a part of the goal needs to tell some of its peers without making every other
peer read it, and needs to wait for an answer without polling. A bounded wait that takes nothing
from the inbox cannot lose or repeat a message.

`verified-by: bravebot_agent::tools::tests::groups::a_task_outside_a_group_cannot_send_to_it_and_nothing_is_delivered`
`verified-by: bravebot_agent::tools::tests::groups::a_member_reaches_only_the_other_members_that_have_not_ended`
`verified-by: bravebot_agent::tools::tests::groups::a_group_is_the_only_audience_of_a_send_and_a_fallen_context_sends_it_no_text`
`verified-by: bravebot_agent::tools::tests::team_board::a_fallen_senders_group_send_carries_typed_fields_under_the_bounds_and_its_label`
`verified-by: bravebot_agent::tools::tests::team_board::a_fallen_senders_group_send_reaches_only_the_declared_members`
`verified-by: bravebot_agent::tools::tests::team_board::a_fallen_senders_list_reaches_only_declared_peers_and_counts_against_the_bounds`
`verified-by: bravebot_agent::tools::tests::team_board::a_fallen_list_or_group_send_reaches_no_later_task_and_carries_only_held_references`
`verified-by: bravebot_core::policy::a_fallen_senders_group_is_accepted_only_from_the_boards_declared_groups`
`verified-by: bravebot_agent::tools::tests::groups::a_message_cannot_create_a_group_or_change_its_members`
`verified-by: bravebot_agent::tools::tests::groups::groups_and_the_wait_are_refused_outside_a_team_board`
`verified-by: bravebot_agent::tools::tests::groups::the_wait_is_offered_and_allowed_to_a_team_task_that_its_definition_names`
`verified-by: bravebot_agent::tools::tests::groups::the_wait_belongs_to_the_delegates_of_a_shared_goal_board_and_no_other`
`verified-by: bravebot_agent::team_board::only_a_board_written_as_a_shared_goal_offers_its_delegates_the_wait`
`verified-by: bravebot_agent::team_board::a_stop_of_a_peer_ends_its_wait_for_a_message_at_once`
`verified-by: bravebot_agent::conversation::the_shared_goal_mark_survives_a_save_and_an_older_record_has_none`
`verified-by: bravebot_core::board::a_board_is_a_shared_goal_board_only_where_the_driver_marked_it`
`verified-by: bravebot_agent::tools::tests::groups::a_wait_with_a_message_held_ends_at_once_and_the_message_is_delivered_once`
`verified-by: bravebot_agent::tools::tests::groups::a_message_that_arrives_from_another_thread_ends_the_wait`
`verified-by: bravebot_agent::tools::tests::groups::a_wait_that_runs_out_says_timeout_and_delivers_nothing`
`verified-by: bravebot_agent::tools::tests::groups::a_stop_ends_the_wait_at_once_and_leaves_the_queued_message_deliverable`
`verified-by: bravebot_agent::tools::tests::groups::the_mailbox_wait_reports_cancellation_before_a_held_message_and_a_timeout_before_nothing`
`verified-by: bravebot_agent::tools::tests::groups::a_wait_changes_no_group`
`verified-by: bravebot_agent::team_board::a_group_send_reaches_the_other_member_once_and_a_nonmember_is_refused`

<a id="DELEGATE-58"></a>
### DELEGATE-58: a person may set how many levels of delegates a turn may have, up to eight

`maxDelegateDepth` is a whole number from one to eight, read from the person's home settings file
and the file named with `--settings` and from no other layer, as `swarm` is
([DELEGATE-36](#DELEGATE-36)). The nearest of those files that names it wins. Zero, a negative or
fractional number, a string, `null`, a number above eight and the key inside another block leave
the default of three. A project or local layer that names it is not obeyed and `doctor` reports it.

The driver reads it when a turn starts and carries it in the turn's tree, so every delegate of the
turn is held to the same depth ([DELEGATE-7](#DELEGATE-7)). A delegate, or the planner, cannot set
or raise it.

**Why eight.** A delegate's number is its path from the turn, and the path is stored in a fixed
number of places. Past that a loop of delegates starting delegates is bounded by nothing but the
ceiling on running ones. Eight is deep enough for any staged task and keeps the largest tree a
setting can ask for short enough to read.

`verified-by: bravebot_config::settings::the_delegation_bounds_have_the_defaults_and_maxima_the_spec_names`
`verified-by: bravebot_config::settings::each_delegation_bound_is_a_count_up_to_its_maximum`
`verified-by: bravebot_config::settings::a_checkout_naming_a_delegation_bound_is_not_obeyed`
`verified-by: bravebot_config::lib::the_delegation_bounds_reach_the_configuration_with_their_defaults`
`verified-by: bravebot_core::policy::the_turns_depth_figure_is_how_far_down_a_delegate_may_sit`
`verified-by: bravebot_core::policy::a_delegate_cannot_raise_the_turns_depth_figure`
`verified-by: bravebot_core::delegate::an_id_holds_a_path_as_deep_as_the_most_depth_and_no_deeper`
`verified-by: bravebot_core::delegate::a_trees_depth_figure_defaults_to_three_and_is_held_to_the_most_depth`
`verified-by: bravebot_agent::turn::a_lowered_max_delegate_depth_is_where_a_delegate_is_told_it_cannot_delegate`
`verified-by: bravebot_cli::doctor::a_checkout_naming_a_delegation_bound_is_reported_with_the_key_and_the_file`

<a id="DELEGATE-59"></a>
### DELEGATE-59: a person may lower how many rounds a delegate may run

`maxDelegateRounds` is a whole number from one to 200, read and refused as
[DELEGATE-58](#DELEGATE-58) says, with a default of 200. It holds every kind's round limit and ceiling
and a definition's `rounds:` to the smaller of their own figure and the setting
([DELEGATE-6](#DELEGATE-6)). At 200 nothing changes, so the setting can only lower a bound. It does
not change the bound `--max-rounds` gives a run nor the planner's own bound, and a delegate cannot
set or raise it.

**Why no more than 200.** A delegate is a run nobody watches, and 200 is the bound on an unwatched
turn. A larger figure would let a loop of rounds run past the bound that protects the tree.

`verified-by: bravebot_config::settings::each_delegation_bound_is_a_count_up_to_its_maximum`
`verified-by: bravebot_core::policy::the_turns_rounds_figure_holds_every_delegate_and_a_delegate_reads_it`
`verified-by: bravebot_agent::agents::a_lowered_rounds_ceiling_is_the_one_a_definition_is_told_it_was_held_to`
`verified-by: bravebot_agent::turn::a_lowered_max_delegate_rounds_is_the_bound_a_delegate_carries`
`verified-by: bravebot_agent::agents::a_lowered_max_delegate_rounds_is_what_a_definition_is_told_it_is_held_to`

<a id="DELEGATE-60"></a>
### DELEGATE-60: a person may set how many messages one task of a team may send to one other task in one run, up to 100

`swarmMessagesPerTask` is a whole number from one to 100, read and refused as
[DELEGATE-58](#DELEGATE-58) says, with a default of ten ([DELEGATE-46](#DELEGATE-46)). The driver
reads it when a turn starts. The refusal a sender is given names the figure in force. A delegate
cannot set or raise it.

The bound counts the messages from one sender to one target. A sender at the bound to one task can
still send to another task.

**Why no more than 100.** A delegate in a loop could otherwise fill another's inbox or its own
request, and a larger figure removes the protection the bound is for.

`verified-by: bravebot_config::settings::each_delegation_bound_is_a_count_up_to_its_maximum`
`verified-by: bravebot_agent::messages::the_per_task_bound_in_force_is_the_figure_the_turn_set`
`verified-by: bravebot_agent::tools::tests::team_board::the_refusals_name_the_per_task_and_held_unread_figures_in_force`
`verified-by: bravebot_agent::team_board::the_message_bounds_in_the_settings_hold_for_the_tasks_the_turn_starts`

<a id="DELEGATE-61"></a>
### DELEGATE-61: a person may set how many messages one task of a team may hold unread, up to 64

`swarmMessagesHeldUnread` is a whole number from one to 64, read and refused as
[DELEGATE-58](#DELEGATE-58) says, with a default of eight ([DELEGATE-46](#DELEGATE-46)). Past the
figure a send is refused to its sender as full. A delegate cannot set or raise it.

**Why no more than 64.** Each unread message is put in front of the receiving delegate's next
request, so the figure bounds what one sender in a loop can put there.

`verified-by: bravebot_config::settings::each_delegation_bound_is_a_count_up_to_its_maximum`
`verified-by: bravebot_agent::messages::the_held_unread_bound_in_force_is_the_figure_the_turn_set`
`verified-by: bravebot_agent::tools::tests::team_board::at_most_eight_messages_are_held_unread_for_one_task`

<a id="DELEGATE-62"></a>
### DELEGATE-62: a person may set how many characters a team's message may hold, up to 16,000

`swarmMessageCharacters` is a whole number from one to 16,000, read and refused as
[DELEGATE-58](#DELEGATE-58) says, with a default of 4,000. A team message longer than the figure is
refused whole. The figure applies to messages between the tasks of a team only; the 4,000 characters a
message between sessions may hold ([MSG-6](session-messages.md#MSG-6)) stays. The decision reads
only the count of characters. A delegate cannot set or raise the figure.

**Why no more than 16,000.** The text is put into another planner's request, so the figure bounds
what a delegate in a loop can add to it each time.

`verified-by: bravebot_config::settings::each_delegation_bound_is_a_count_up_to_its_maximum`
`verified-by: bravebot_core::policy::the_turns_figure_bounds_a_team_message_and_a_delegate_reads_it`
`verified-by: bravebot_agent::tools::tests::team_board::a_task_sends_at_most_ten_messages_to_one_task_and_no_text_over_the_bound`

<a id="DELEGATE-63"></a>
### DELEGATE-63: a task may name a pool of slots the person declared, and the driver starts it only while the pool has a slot free for it, across every board in the process

The `resourcePools` setting is an object of pool name to a whole number above zero, for example
`{"build": 2, "simulator": 1}`. Only the person's home settings file and the file named with
`--settings` are read for it, for the reason [DELEGATE-36](#DELEGATE-36) gives for `swarm`: a
settings file in a clone is content, so a project or local layer naming it is not obeyed and is
reported. An entry whose count is not a whole number above zero is not a pool.

A task of a board may name one pool in `pool`, from the names the settings declare. The gate reads
it as it reads `kind` ([TEAMBOARD-1](tools/team-board.md#TEAMBOARD-1)) and refuses the whole board,
before any task starts, when the name is not one the settings declare. A task that names none takes
no slot. A pool is scheduling only. It grants no capability, changes no dependency, and does not
lift the ceiling on running delegates ([DELEGATE-7](#DELEGATE-7)) or any bound of
[DELEGATE-38](#DELEGATE-38), which a task that holds a slot meets as any task does. Waiting for a
slot occupies no running delegate's place.

A task takes its place in its pool's queue when the driver first finds it ready, which is when the
board says every dependency is finished. Every board in the host process shares each pool's slots,
and the pool serves its waiters in the order they became ready, whichever board they are on. A
task is started only while it holds a slot. A task that waits does not hold back the ready tasks
after it that take no slot or take one of another pool. The planner is told once, in a sentence the
driver writes from the task id, the pool name and the count of slots in use, that a task waits and
which pool is full, and the trail records the wait with the same two names.

The slot is held by the delegate's own thread and given back as that thread ends, by any route:
the delegate reports, fails, is stopped by a person or a bound, or its thread dies. Nothing gives a
slot back by a call, so no route to an end can be the one that forgot to, and a slot is not given
back twice. A task that waits when its turn ends, or is stopped, leaves the queue and never starts.
A task set aside for good gives up its place. A board restored from a session record
([DELEGATE-41](#DELEGATE-41)) takes new places: a task that was `running` is `waiting`, and every
ready task with a pool queues behind what the pool already holds. A pool name read from a record is
checked as the gate checks it, and a name the settings no longer declare sets the task `failed`.
The turn that has a task waiting for a slot does not end while the task waits, except that a board
held at a target of 0 ([DELEGATE-38](#DELEGATE-38)) starts nothing: its tasks give up their places,
and its waiting tasks alone neither keep the turn open nor cause polling, as without pools. They
queue again when the hold is lifted.

**What the queue reads.** The task ids and pool names of boards the gate accepted, the counts the
person's settings gave, and a counter the driver increments. No report, message, title or
instruction.

**Why.** A bound on delegates says how many run at once and nothing about what they run against.
Two boards each building at the same time, or each driving the one simulator, need a limit the
person states once and every board keeps. The queue lives in the process because the resource does.
A limit that lived in a board would be a limit per board, which the person did not ask for.

`verified-by: bravebot_config::settings::only_the_persons_files_name_resource_pools_and_only_by_positive_counts`
`verified-by: bravebot_config::lib::resource_pools_reach_the_configuration_as_positive_counts`
`verified-by: bravebot_core::policy::a_task_may_name_a_declared_pool_and_any_other_is_refused_whole`
`verified-by: bravebot_core::policy::a_delegate_cannot_change_the_pools_its_turn_declared`
`verified-by: bravebot_core::board::a_pool_is_a_name_and_survives_a_save`
`verified-by: bravebot_agent::pools::slots_go_to_waiters_in_the_order_they_queued`
`verified-by: bravebot_agent::pools::a_waiter_that_is_dropped_never_holds_a_slot_and_pools_are_apart`
`verified-by: bravebot_agent::pools::capacity_is_not_leaked_by_tickets_that_came_and_went`
`verified-by: bravebot_agent::pools::a_slot_is_given_back_when_the_thread_holding_it_panics`
`verified-by: bravebot_agent::pools::a_turn_gives_up_the_place_of_a_task_that_is_no_longer_waiting`
`verified-by: bravebot_agent::pools::a_slot_given_after_the_start_pass_is_seen_once`
`verified-by: bravebot_agent::pools::a_task_id_reused_for_another_pool_takes_a_new_place`
`verified-by: bravebot_agent::team_board::a_board_held_at_a_target_of_zero_gives_up_its_places_in_a_pool`
`verified-by: bravebot_agent::team_board::a_replacement_board_reusing_a_waiting_tasks_id_for_a_task_with_no_pool_gives_the_place_up`
`verified-by: bravebot_agent::team_board::a_retried_task_of_a_full_pool_starts_when_the_other_holder_gives_the_slot_up`
`verified-by: bravebot_agent::tools::tests::team_board::a_pool_that_is_not_a_string_is_refused_before_a_board_is_declared`
`verified-by: bravebot_agent::tools::tests::team_board::a_tasks_pool_is_offered_only_with_declared_pools_and_only_by_their_names`
`verified-by: bravebot_agent::team_board::a_task_waits_for_a_slot_held_by_another_board_and_the_unpooled_task_starts_meanwhile`
`verified-by: bravebot_agent::team_board::a_waiting_task_whose_turn_is_stopped_never_starts_and_leaves_the_queue`
`verified-by: bravebot_agent::team_board::a_slot_comes_back_when_its_delegate_finishes_and_when_it_fails`
`verified-by: bravebot_agent::team_board::a_restored_task_naming_a_pool_the_settings_no_longer_declare_is_failed`
`verified-by: bravebot_agent::team_board::a_restored_board_waits_for_a_free_slot_before_it_starts_a_task`
`verified-by: bravebot_agent::team_board::a_board_naming_an_undeclared_pool_is_refused_before_any_task_starts`
`verified-by: bravebot_agent::team_board::a_pool_does_not_lift_the_ceiling_on_delegates_or_a_dependency`
`verified-by: bravebot_agent::conversation::a_tasks_pool_survives_a_save_and_an_older_record_has_none`

<a id="DELEGATE-64"></a>
### DELEGATE-64: a swarm run writes a private record of each delegate's context labels, requests and answers, and a run can be replayed from it with no model call for a delegate

A run held to an organization writes a record too ([DELEGATE-83](#DELEGATE-83)).

**The record.** A swarm run ([DELEGATE-36](#DELEGATE-36)) writes one file,
`<state directory>/swarm-runs/<unix seconds>-<16 hex>.jsonl`, as the run proceeds. A run that is
neither a swarm run nor held to an organization writes none, and an incognito session writes none
([INCOG-3](incognito.md#INCOG-3)),
which does not make the directory either. The file is private: mode 0600 in a directory of mode 0700
([STATE-1](state-directory.md#STATE-1)). Every delegate of the run, at any depth, appends to the
one file through one shared writer. Each line is one JSON object with `"v":1`. A key or a kind is
only ever added within version 1. Every line has `at_ms`, the whole milliseconds from the start of
the turn that ran the swarm to the moment the line was written, from a monotonic clock, so two
lines can be subtracted and a figure can be cut at a time. The one exception is `workers`, whose
`at_ms` is the moment the count rose. The line is written at the delegate's next request, so its
`at_ms` can be lower than that of lines above it, and `at_ms` does not rise from one line to the
next across the whole file. The kinds are:

- `organization`: `organization`, the name the person typed, once, as the first line of the record
  of a run held to an organization ([DELEGATE-83](#DELEGATE-83)).
- `workers`: `workers`, the most delegates the driver has seen running at once so far, counted from
  the start of a delegate's thread to its end, nested delegates included. A line is written when
  that number has risen since the last such line, at the time it rose, so the run's worker count
  is the largest `workers` and its `at_ms` says when that size was reached. The number is the
  driver's own count and holds no byte a model wrote.
- `delegate`: `delegate` (its number), `definition`, `model` and `effort`, once before the
  delegate's first request. The least `at_ms` of these is the run's setup time: the time from the
  start of the turn to the first delegate.
- `context`: `delegate`, `round`, `label` and `messages`, before each request. The label is the
  meet of the labels of everything put in the delegate's context so far. The conversation keeps no
  label for each message, so the running meet is what the record can hold.
- `request`: `delegate`, `round`, `purpose`, `outcome` (`answered` or `failed`), `tokens`,
  `input_tokens` and `output_tokens`, as the request's own usage stated them, and for a round reply
  also `provider` and `model`. A line holds token counts only where the service gave both the
  prompt and the completion count or the counts it gave fix both. Two readers accept less than
  both counts: a Gemini reply that ended or is whole and holds the prompt count reads a missing
  completion count as an omitted zero, and an image reply that holds a total with one of the two
  counts derives the other. A request whose service stated no usage has none of `tokens`,
  `input_tokens` and `output_tokens`, so a line never holds a zero or an estimate in place of a
  count the service did not give. A sum of requests is stated only where every request in it was
  stated, so a retried attempt that stated usage added to a final reply that stated none is
  unstated. The planner's requests are in the file only for a run held to an organization
  ([DELEGATE-83](#DELEGATE-83)). `purpose` is a fixed
  word: `planner` for a delegate's round reply, and for any other request the delegate's context
  paid for, `compaction`, `processor`, `check`, `server`, `advisor`, `image` or `goal` (the judge of a delegate's goal, DELEGATE-70). A line with no
  `purpose` is a round reply. A line is written when the request was counted, so for a delegate
  whose `request` lines all hold counts, the sum of `tokens` over the `request` lines whose `at_ms`
  is no later than a time is the delegate's usage up to it. A delegate with a `request` line that
  holds no counts has no usage figure, because the account adds an estimate for that request that
  the line does not hold. A delegate's own child's totals, which the parent adds to its account,
  are written in the child's lines only, and a request is written once, by the delegate whose
  context paid for it.
  Only a round reply is paired with an `answer` line.
- `answer`: `delegate`, `round`, `label`, `text`, `tool_calls`, `reference` and `calls`.

The `context`, `request` and `answer` lines of one reply carry the same `round`, counted from 0 for
each delegate, so a reader that joins them by delegate and round pairs each request with its own
answer.

A replay does not read `at_ms`: the time a recorded run took is not replayed, and the replayed
run writes its own times.

**What the record never holds.** The text and the tool calls of an answer (as JSON text) are
stored only when the answer's label is trusted. Otherwise the line holds the label, the count of
calls and the quarantine reference, and no content, as [DELEGATE-47](#DELEGATE-47) does for a
message and [TRACE-2](trace.md#TRACE-2) requires of the trail. The driver reads the label and does
not branch on the bytes. The choice of what an answer line keeps is `kept_of` in `bravebot-core`,
which has a Verus contract: the words and the calls are kept exactly where the integrity is
trusted, and the reference exactly where it is not. A write that fails is traced once and never
fails the run.

**Replay.** The environment variable `BRAVEBOT_SWARM_REPLAY`, set to the path of a record, makes
the delegates of the run take their answers from it. The planner still calls its model. No model
request is sent for a delegate. No judge of a delegate's goal is asked either: a replayed delegate with a goal is sent back, with no judge request, no spend and a fixed sentence of the driver's as the user turn, while answers are still recorded for it, and finishes with its last recorded answer, reporting no goal outcome ([DELEGATE-70](#DELEGATE-70)). Answers are taken in order, for each delegate number. The
replayed answer is adopted as model output, so the kernel labels it as it labels any reply, and
the stored label is only an upper bound: the result carries the meet of the two, never a better
label than either ([LABEL-7](labels.md#LABEL-7)). An untrusted recorded answer has no words in the
record and replays as an empty answer with its label. A delegate with no further recorded answer
ends with a refusal. The file named must be a regular file whose canonical path is inside
`<state directory>/swarm-runs`, the directory the record's own writer makes private
([STATE-1](state-directory.md#STATE-1)). A path anywhere else, a link out of that directory, a
directory, a pipe or a file that cannot be read is refused: each delegate ends with a message that
says the record named by `BRAVEBOT_SWARM_REPLAY` could not be used, and no model request is sent.
The file is opened without waiting, so a pipe with no writer is refused and not waited on.
The replay is taken together with the run's own record, so it is not applied where that record is
not made: in an incognito session, where `swarm` is off and the run is held to no organization,
and where the state directory cannot hold the file. A held run with `swarm` off writes its record
and takes no replay. The delegates of such a run call their model as they do without the variable.
The trust assumption is that whoever can write the state directory is the person, so a
file there is state a run wrote. The replayed text takes the label the kernel computes from the
delegate's own context, bounded above by the stored label. The file is read as data and is never
read as a person's instruction ([LABEL-5](labels.md#LABEL-5)). Bytes that are not UTF-8 are read
lossily, so one damaged line does not empty the replay. A recorded tool call with no name makes its
answer unreadable, so it replays as an empty answer under the worst label. A replayed run writes a
new record of its own.

No setting, flag or permission mode is added. The variable is read from the environment of the
process and from no file, tool result or prompt.

**Why.** A person comparing two runs of the same team, or testing a change to the launcher against
fixed delegate output, needs to know what each delegate was sent and answered, and what it cost.
Keeping the words only of trusted answers keeps the file within the rule that untrusted bytes
reach no record the planner or the trail reads as content.

`verified-by: bravebot_agent::swarm_record::a_run_that_is_not_a_swarm_run_writes_no_record`
`verified-by: bravebot_agent::home::a_replay_value_that_is_not_utf8_is_kept_as_it_is`
`verified-by: bravebot_agent::swarm_record::a_failed_request_line_is_not_paired_with_the_answer_after_it`
`verified-by: bravebot_agent::swarm_record::the_lines_of_one_reply_carry_the_same_round`
`verified-by: bravebot_agent::swarm_record::a_run_whose_record_cannot_be_made_finishes_and_says_so_once`
`verified-by: bravebot_agent::swarm_record_incognito::an_incognito_swarm_run_writes_no_record`
`verified-by: bravebot_agent::swarm_record::a_swarm_run_records_each_delegate_request_and_answer_and_keeps_no_untrusted_words`
`verified-by: bravebot_agent::swarm_record::a_recorded_run_replays_its_answers_with_no_model_call`
`verified-by: bravebot_agent::swarm_record::a_shaped_delegate_in_a_swarm_run_is_recorded_and_replayed_with_no_request`
`verified-by: bravebot_agent::swarm_record::a_replayed_answer_never_carries_a_better_label`
`verified-by: bravebot_agent::swarm_record::an_untrusted_answer_replays_empty_with_its_label`
`verified-by: bravebot_agent::swarm_record::a_replay_with_no_recorded_answer_for_a_delegate_is_refused`
`verified-by: bravebot_agent::swarm_record::a_replay_record_outside_the_state_directory_is_refused`
`verified-by: bravebot_agent::swarm_record::a_held_run_with_swarm_off_takes_no_replay`
`verified-by: bravebot_agent::turn::a_replay_with_no_answer_left_is_refused_with_the_replay_exhausted_message`
`verified-by: bravebot_agent::turn::a_replay_with_an_unusable_record_is_refused_with_the_unusable_message`
`verified-by: bravebot_agent::swarm_record::only_a_regular_file_under_the_swarm_runs_directory_is_a_usable_record`
`verified-by: bravebot_agent::swarm_record::an_answer_holding_a_call_with_no_name_is_read_as_unreadable`
`verified-by: bravebot_agent::swarm_record::a_trusted_answer_with_a_tool_call_comes_back_from_the_record_with_its_call_and_counts`
`verified-by: bravebot_agent::swarm_record::an_untrusted_or_unreadable_answer_is_read_back_empty_and_answers_keep_their_order`
`verified-by: bravebot_core::swarm_record::a_trusted_answer_is_escaped_so_one_answer_is_one_line`
`verified-by: bravebot_core::swarm_record::an_untrusted_answer_has_no_text_and_keeps_its_label_and_reference`
`verified-by: bravebot_core::swarm_record::a_trusted_answer_keeps_its_words_and_the_label_it_was_given`
`verified-by: bravebot_agent::swarm_record::a_swarm_run_records_its_workers_and_when_each_line_was_written`
`verified-by: bravebot_agent::swarm_record::the_peak_is_the_most_running_at_once_and_each_rise_is_written_once`
`verified-by: bravebot_core::swarm_record::every_line_carries_the_time_it_was_written_at`
`verified-by: bravebot_core::swarm_record::a_request_line_holds_each_count_it_was_given`
`verified-by: bravebot_core::swarm_record::a_spend_line_holds_its_purpose_word_and_each_count`
`verified-by: bravebot_agent::swarm_record::a_spend_line_is_not_paired_with_the_answer_after_it`
`verified-by: bravebot_agent::swarm_record::a_delegates_compaction_is_a_request_line_of_the_record`
`verified-by: bravebot_agent::swarm_record::a_delegates_processor_call_is_a_request_line_of_the_record`
`verified-by: bravebot_agent::swarm_record::a_delegates_check_of_a_runs_output_is_a_request_line_of_the_record`
`verified-by: bravebot_agent::swarm_record::a_delegates_check_of_a_finished_jobs_output_is_a_request_line_of_the_record`
`verified-by: bravebot_agent::swarm_record::a_delegates_failed_compaction_is_a_failed_request_line_of_the_record`
`verified-by: bravebot_agent::swarm_record::a_countless_request_line_replays_its_answer_as_unstated`
`verified-by: bravebot_core::swarm_record::a_request_the_service_stated_no_usage_for_holds_no_count`
`verified-by: bravebot_aichat::protocol::a_response_states_usage_only_where_it_holds_both_counts`
`verified-by: bravebot_aichat::protocol::a_stream_with_no_usage_chunk_states_no_usage`
`verified-by: bravebot_aichat::protocol::a_sum_is_stated_only_where_each_request_in_it_was`
`verified-by: bravebot_aichat::protocol::a_request_that_stated_nothing_makes_the_sum_of_requests_unstated`
`verified-by: bravebot_aichat::call::a_bill_is_stated_only_where_the_retried_and_the_final_attempts_both_were`
`verified-by: bravebot_aichat::anthropic::protocol::a_usage_report_states_usage_only_where_it_holds_both_counts`
`verified-by: bravebot_aichat::anthropic::a_stream_states_usage_only_where_the_service_gave_the_output_count`
`verified-by: bravebot_aichat::generate_content::protocol::a_usage_report_states_usage_only_where_it_holds_a_prompt_count`
`verified-by: bravebot_aichat::generate_content::a_stream_states_usage_only_where_the_service_gave_the_whole_bill`
`verified-by: bravebot_aichat::responses::protocol::a_usage_report_states_usage_only_where_it_holds_both_counts`
`verified-by: bravebot_aichat::responses::a_stream_states_usage_only_where_the_service_gave_both_counts`
`verified-by: bravebot_aichat::images::extract_usage_states_usage_only_where_both_counts_are_stated_or_derived`
`verified-by: bravebot_agent::mcp::a_cost_made_no_request_unless_a_check_completed`
`verified-by: bravebot_agent::swarm_record::a_request_line_with_no_purpose_is_paired_with_its_answer`
`verified-by: bravebot_agent::swarm_record::a_delegates_compaction_whose_service_stated_no_usage_is_a_line_with_no_counts`
`verified-by: bravebot_agent::swarm_record::a_swarm_turn_that_starts_no_delegate_writes_no_record`
`verified-by: bravebot_agent::swarm_record::a_delegate_holding_a_server_that_checked_nothing_writes_no_server_line`

<a id="DELEGATE-65"></a>
### DELEGATE-65: a definition of the person's own may declare the shape of its delegate's answer, and an answer is released through that shape only, as the driver's own text of what fit

A definition file may hold the key `answer`, whose value is one shape in the grammar of
[SERVERS-33](mcp-servers.md#SERVERS-33): an object of field names, each an enum, a number or integer
in a range, a boolean, an id, or a short list of these. The driver keeps the canonical text of the
shape on the definition. A value the grammar cannot read keeps no shape: the definition still loads,
as it did while `answer` was a key nothing read, and a notice names the file and says it loaded with
no answer shape.
A shape is read only from a definition in `~/.bravebot/agents`. A definition from a plugin or from
the project's `.bravebot/agents` that declares one is not loaded, and the notice says the shape is
read only from the person's own directory. A later definition of the same name that declares no
shape keeps the shape the person wrote. The second source of a shape is the command line's
`--answer-shape name=path` ([CLI-45](cli.md#CLI-45)), which sets the shape on the definition of that
name after every definition file is read and replaces any `answer` line its file declares.

The session mints a grant of the kind `delegate_answer`, spent on `definition` and bound to the
definition's name, from the declaration alone. `Policy::read_a_delegate_answer` spends it, hands the
answer's text, the shape and the name to the shape reader `bravebot_mcp::shape::read_under`, and
branches on nothing but whether the reader returned a text ([LABEL-5](labels.md#LABEL-5)). The text
released is the reader's, written from the shape's words and the driver's digits. It is trusted, and
keeps the confidentiality of the context the answer was written in, so an answer from a private
context stays private. An answer that does not fit releases nothing of itself, and the trail names
the definition and the labels and nothing of the answer.

The trail entry for the call also names how many outcomes the shape allows: the product, over the
shape's fields, of the values each field can be written as, counted from the shape alone by
`Shape::outcomes` in `crates/config/src/shape.rs`. It is the same number whether the answer fit or
not, and it is an upper bound on what one answer tells the caller (log2 of it, in bits). No branch
reads it yet. A later change that weighs a release by it is
[#3498](https://github.com/brave/bravebot/issues/3498) and is not built.

The answer is labelled from the context it was written in ([LABEL-8](labels.md#LABEL-8)), so the
answer of a delegate whose context met untrusted content is untrusted. Such an answer that does not
fit stays at that label and is not shown. One that fits is released only by this gate, trusted, at
the confidentiality the context had, and as the reader's text and nothing else of the answer.

A delegate whose answer does not fit gives its caller one fixed sentence,
`ANSWER_REFUSED_SENTENCE` in `crates/agent/src/turn/result.rs`, after "The delegate dN did not
finish.", and the person the note `delegate-answer-refused` from the catalog. Both are the same for
every answer that does not fit, whatever it held, since the refusal travels as
`TurnError::AnswerRefused`, which carries nothing. The delegate's end is recorded
([TRACE-8](trace.md#TRACE-8)) with the fixed cause `answer-refused`, one entry per refused answer, so
the trail counts refused answers apart from every other failure and holds no byte of any of them.

The turn that asks a delegate for such an answer is [DELEGATE-66](#DELEGATE-66).

`verified-by: bravebot_core::policy::a_delegate_answer_is_read_by_its_shape_only_through_the_grant_for_its_definition`
`verified-by: bravebot_core::policy::a_delegate_answer_keeps_the_confidentiality_of_the_context_it_was_written_in`
`verified-by: bravebot_core::policy::the_trail_entry_for_a_delegate_answer_records_the_outcomes_its_shape_allows`
`verified-by: bravebot_config::shape::the_outcomes_of_a_shape_are_the_product_of_its_fields`
`verified-by: bravebot_agent::delegate::a_delegate_that_met_untrusted_content_gets_only_the_readers_text_back_and_stays_private`
`verified-by: bravebot_agent::turn::two_answers_that_do_not_fit_give_the_caller_one_fixed_sentence_and_are_each_counted`
`verified-by: bravebot_agent::agents::an_answer_line_is_read_as_the_canonical_text_of_its_shape`
`verified-by: bravebot_agent::agents::an_answer_line_that_is_not_a_shape_loads_the_definition_with_no_shape_and_a_notice`
`verified-by: bravebot_agent::agents::an_answer_shape_from_a_file_that_is_not_the_persons_is_refused`
`verified-by: bravebot_agent::agents::a_project_definition_that_declares_an_answer_shape_is_not_discovered`
`verified-by: bravebot_agent::plugin_sources::a_plugin_definition_that_declares_an_answer_shape_is_refused`
`verified-by: bravebot_agent::delegate::an_answer_that_fits_its_definitions_shape_is_released_as_the_readers_text`
`verified-by: bravebot_agent::delegate::an_answer_that_reads_as_an_instruction_releases_nothing_of_itself`
`verified-by: bravebot_agent::delegate::a_definition_without_a_shape_releases_no_answer_by_one`
`verified-by: bravebot_agent::turn::a_shaped_delegate_of_a_private_planner_answers_private`
`verified-by: bravebot_core::delegate::a_later_definition_cannot_take_an_answer_shape_away`

<a id="DELEGATE-66"></a>
### DELEGATE-66: a delegate whose definition declares an answer shape is sent one request with no tools and no servers, and its prefix is the same on every call

A delegate whose definition declares an `answer` shape ([DELEGATE-65](#DELEGATE-65)) does not run
the planner loop. `answer_once` in `crates/agent/src/delegate.rs` sends it one model request and
makes no round after it, so a reply that asks for a tool is not answered. The request has no tool
list and offers no MCP server's tools. Its policy holds only the capability the send needs. The
request is sent through the same backend client as any other request, so where the model is served
by a gateway that sets a requests-per-minute limit, the request counts against that limit (#5093).
The decision to take this path is made from the shape, which comes from the person's definition
file or from the command line's `--answer-shape` ([CLI-45](cli.md#CLI-45)), and from nothing the
delegate read.

The request has two messages. The system message is a fixed driver sentence, the definition's
body and the shape, built from the definition alone, so every call of one definition sends the
same bytes there and the service's prompt cache matches them. The task follows in the user
message. The parent's tool list and system message are not sent, because a request with no tools
shares no prefix with the parent's.

The reply is labelled from the delegate's context by `adopt_model_output` and is read only through
`read_typed_answer`, which makes the one label decision of the call ([DELEGATE-65](#DELEGATE-65)).
An answer that fits reaches the caller as the reader's text. An answer that does not fit ends the
delegate with an error and none of its text reaches the caller. The request asks for no response
format: the shape is read after the reply, and a service's JSON mode is not relied on.

Starting such a delegate passes the same gate as any other. A delegate that holds such a
definition among its kinds may start one, and each start takes a place under the turn's ceiling on
the delegates running at once ([DELEGATE-7](#DELEGATE-7)), so a start past that ceiling is refused
as the tree being full. No question is put to the person for the start, as none is for any other
kind.

The one request is sent as a planner loop's request is in four ways. It presents the premium key
from the source the turn lent the delegate, so it is counted with the turn's. The person's stop of
this delegate ([DELEGATE-25](#DELEGATE-25)) and of the turn both end it while it waits, and the
delegate is then recorded as stopped. A request that fails is recorded under the same category as a
planner loop's, so the caller is told an outage or a rate limit in the sentence
[DELEGATE-26](#DELEGATE-26) gives it. Where the definition names a model and the service answers
with another, the person is told, as [DELEGATE-22](#DELEGATE-22) says. The request runs no tool
calls, so it is recorded as 0 rounds, as a planner loop's delegate that answers its first request
is. A definition whose round limit is 1 therefore does not mark a fitting answer as one that spent
its limit.

The request is a delegate's request of a swarm run ([DELEGATE-64](#DELEGATE-64)), so it writes the
`delegate`, `context`, `request` and `answer` lines of round 0 to the run's record, with no
tool calls in the answer line. Where `BRAVEBOT_SWARM_REPLAY` names a record, the reply is the
next recorded answer for this delegate and no model request is sent.

`verified-by: bravebot_agent::turn::a_delegate_with_an_answer_shape_sends_one_request`
`verified-by: bravebot_agent::mcp::a_delegate_with_an_answer_shape_is_offered_no_tools`
`verified-by: bravebot_agent::turn::a_fitting_answer_reaches_the_caller_as_the_gates_text`
`verified-by: bravebot_agent::turn::an_answer_that_does_not_fit_does_not_reach_the_caller`
`verified-by: bravebot_agent::turn::two_calls_of_one_shaped_definition_share_their_prefix`
`verified-by: bravebot_agent::turn::a_delegate_may_start_a_shaped_delegate_and_it_counts_against_the_ceiling`
`verified-by: bravebot_agent::turn::a_shaped_delegate_starts_with_nobody_asked`
`verified-by: bravebot_agent::turn::a_shaped_delegate_spends_the_wallet_the_turn_lent_it`
`verified-by: bravebot_agent::turn::a_shaped_delegate_whose_answer_is_refused_reports_what_its_request_cost`
`verified-by: bravebot_agent::turn::stopping_a_shaped_delegate_ends_its_request_and_is_recorded_as_stopped`
`verified-by: bravebot_agent::delegate::the_stop_watcher_of_a_shaped_delegate_ends_when_its_request_panics`
`verified-by: bravebot_agent::turn::a_shaped_delegate_that_met_an_outage_or_a_limit_tells_the_caller_its_category`
`verified-by: bravebot_agent::turn::a_shaped_delegate_answered_by_another_model_says_so`
`verified-by: bravebot_agent::turn::a_fitting_answer_of_a_shaped_delegate_with_a_round_limit_of_one_is_recorded_as_answered`
`verified-by: bravebot_agent::swarm_record::a_shaped_delegate_in_a_swarm_run_is_recorded_and_replayed_with_no_request`

## Guidance from a person

<a id="DELEGATE-52"></a>
### DELEGATE-52: a typed correction goes to one running delegate at its next round

A person can type a line for the delegate they are watching ([WATCH-9](watching.md#WATCH-9)).
Only that run holds it, separate from interjections, team mail and messages between sessions.
At most eight unread lines wait. A ninth is refused whole. A draft holds at most 4,000 characters
and the interface signals when it cannot take another character.

At the next round boundary the driver takes the waiting lines once, in order, each as a user
message identifying the person as its source. The driver makes no decision from their words.
They change no task, kind, tools, MCP servers, budget, checkout, approvals or routing.
The delegate still has nobody to ask, apart from the planner a delegate offered `need_input` may
put a question to ([DELEGATE-72](#DELEGATE-72)). Its report still passes through [DELEGATE-8](#DELEGATE-8).

The run closes its inbox before collection, including on failure or cancellation. A later send
returns the line to its sender. Unread lines come back to the person with that delegate's result,
separate from its report and never sent to the spawning planner. The trail records the delegate
number, trusted public label, character count and delivery or return for each accepted line,
without its words.

**Why.** A correction can save work already done. A final answer can arrive while the person
is typing or while a correction waits, so they need to know which lines went unread.

`verified-by: bravebot_core::cancel::guidance_is_bounded_and_refused_whole_when_full`
`verified-by: bravebot_agent::turn::guidance_reaches_only_the_addressed_delegate_once_as_user_input`
`verified-by: bravebot_agent::turn::guidance_stays_unread_and_is_returned_when_the_run_ends_before_its_request`
`verified-by: bravebot_agent::turn::a_task_takes_no_message_once_its_delegate_has_returned_and_before_it_is_collected`
`verified-by: bravebot_agent::delegate::unread_guidance_returns_once_without_words_in_the_trail`
`verified-by: bravebot_tui::render::tests::unread_guidance_returns_with_the_report_and_late_sends_are_refused`

<a id="DELEGATE-67"></a>
### DELEGATE-67: a planner may ask how far a running delegate has got, and may stop it

`job_output` naming a delegate that is still working answers with the driver's counts and no word
of the delegate's: how many whole minutes it has run, how many rounds of tool calls it has begun,
how many calls ran a program, how many changed a file, and the built-in tool it is inside, where
it is inside one. The tool's description says only that the answer holds the driver's counts of how
far the delegate has got, to keep the tool list under its size bound; the list of counts is the
answer's. The answer says that the counts do not show whether the delegate is stuck or
nearly done, that what it found arrives in its report, and how to end it early. A delegate whose
report has been collected, and a number nothing started, are answered as
[RUN-14](tools/run.md) says.

`job_output` with `kill` true on a running delegate asks that delegate to stop, with the same token
a person's stop sets ([DELEGATE-25](#DELEGATE-25)): the delegate finishes the round it is in, loses
its tools and answers with what it has, and the turn and every other delegate go on. A worker's
delegate is instead ended at once and returns none of its answer
([WORKER-11](external-workers.md#WORKER-11)). The delegate is told that the planner that started it
stopped it, and the driver says so beside its report as [DELEGATE-25](#DELEGATE-25) says for a
person. A delegate already asked to stop is left as it was,
so whoever asked first is the one named. The trail records the planner's ask as a `delegate_stop`
entry naming the delegate and how long it had run, once, and only for the ask that took effect.

**What the counts read.** Counters the delegate's own turn writes as it goes: the rounds begun, the
counts [GROUND-1](grounding.md#GROUND-1) keeps, a name from the driver's own list of built-in
tools, and the monotonic clock. None is a byte a delegate read or wrote, so the planner is shown
nothing a delegate chose beyond how far it has got ([DELEGATE-9](#DELEGATE-9)). A tool that is not
in the driver's list is not named.

**What the stop reads.** The planner's own tool name and arguments, and whether the name is a
number the kernel minted for a delegate that has not ended. No path, result or report is read, so
no decision is taken from untrusted bytes ([LABEL-5](labels.md#LABEL-5)). A stop widens nothing: it
takes tools away from a delegate the planner already started.

**Why.** A planner with no count of a running delegate's progress has nothing to answer "how long
will it take?" from, and without a way to end work it knows is moot it can only wait for the
delegate or end the whole turn, which ends every other delegate too.

`verified-by: bravebot_agent::turn::a_planner_can_see_how_far_a_delegate_has_got_and_stop_it`
`verified-by: bravebot_agent::turn::a_planner_is_told_the_rounds_and_writes_a_delegate_has_made`
`verified-by: bravebot_agent::turn::a_planner_is_told_the_tool_a_delegate_is_inside`
`verified-by: bravebot_agent::turn::delegate_end::the_planner_is_told_which_stop_ended_a_delegate_or_that_its_thread_was_lost`
`verified-by: bravebot_core::cancel::a_stop_names_whoever_asked_first`
`verified-by: bravebot_core::cancel::the_counts_a_delegate_notes_reach_a_clone_and_no_other_delegate`
`verified-by: bravebot_agent::external_worker::a_running_worker_takes_no_message_and_a_stop_returns_no_answer`

<a id="DELEGATE-68"></a>
### DELEGATE-68: a planner that may delegate is told to start in its own context

The system prompt of a turn offered `spawn_agent` tells the planner to do small work itself and to
delegate only for independent parts, or where finding something out costs more context than its
answer is worth. That paragraph comes before the instruction to spawn before doing the work, and
the instruction applies to work of that kind.
A delegate above the bottom of the tree is told the same, in the system prompt and in the brief it
reads when it shares its parent's system prompt, for every kind. A delegate at the bottom has no
`spawn_agent` and is told neither.

The text is a constant of the driver. It names no tool the turn is not offered
([TOOL-6](tools/tool-surface.md#TOOL-6)), no size and no threshold, and it is no gate:
[DELEGATE-2](#DELEGATE-2), [AGENT-1](tools/spawn-agent.md#AGENT-1) and the routing of what a
delegate returns do not depend on it, and nothing in the driver reads a delegate's words to decide
whether to start another.

**Why.** Each delegate costs the planner a request to start it and one to wait for it, and the
delegate its own requests, each carrying the conversation so far. A single small read handed to a
delegate returns the same answer for more requests.

**Known costs.** The paragraph is advice to a model. A planner may still delegate small work, and
the tests pin the text the planner and a delegate are sent, not what a model chooses. The planner
paragraph is about ten tokens longer on each planner request.

`verified-by: bravebot_agent::turn::prompts::the_planner_is_told_to_start_in_its_own_context_before_it_is_told_to_delegate`
`verified-by: bravebot_agent::turn::prompts::planning_and_for_a_person_name_only_offered_tools`
`verified-by: bravebot_agent::turn::the_planner_is_sent_the_single_context_guidance_ahead_of_the_instruction_to_spawn`
`verified-by: bravebot_agent::delegate::a_delegate_above_the_bottom_is_told_to_start_in_its_own_context`

<a id="DELEGATE-69"></a>
### DELEGATE-69: a call may cap what its delegates spend between them, and is told what they may

A `spawn_agent` call may carry `total_budget`, a figure of tokens for the whole call
([AGENT-11](tools/spawn-agent.md#AGENT-11)). The kernel divides it by the number of delegates the
call asks for, rounded down, and gates each delegate with that share as it gates the call's
`budget`: the delegate carries the least of its definition's figure, the call's per-delegate
figure, the share, and its parent's share of what the parent has left
([DELEGATE-29](#DELEGATE-29), unchanged). The share only lowers a bound, so a delegate whose
bounds are already below it keeps them. A total that divides to zero refuses the delegate, as a
parent with nothing left does, and nothing starts. The figure must be public and is read only
after the integrity gate has passed, as a private `budget` is refused.

The driver says in the call's result what it did: the cap, the share, and the entries of `each`,
counted from one, whose bound the share lowered, or, for a call with no `each`, that it lowered
the delegate's. Where the run holds no budget of its own and the
call names no `total_budget`, the result says what the delegates may spend between them, the sum of
the figures the kernel left them with, or that one has none and the sum is not bounded. The sum is
read from the delegates' budgets after the gate, and nothing a delegate wrote.

**Why.** [DELEGATE-29](#DELEGATE-29) bounds each delegate and a parent's remainder, but a run with
no budget of its own has no bound on one fan-out, so a planner asking for eight delegates at `2m`
has asked for sixteen million without being told.

`verified-by: bravebot_core::policy::a_total_budget_is_divided_among_the_delegates_of_the_call`
`verified-by: bravebot_core::policy::a_total_budget_below_the_number_of_delegates_starts_none`
`verified-by: bravebot_core::policy::a_total_budget_equal_to_the_number_of_delegates_gives_each_one_token`
`verified-by: bravebot_core::policy::a_private_total_budget_cannot_direct_a_delegate`
`verified-by: bravebot_core::policy::a_fallen_run_is_refused_before_a_calls_total_budget_is_read`
`verified-by: bravebot_agent::turn::a_total_budget_gives_each_delegate_of_a_fan_out_an_equal_share_and_says_so`
`verified-by: bravebot_agent::tools::tests::delegate_offers::a_lowered_bound_of_a_call_without_each_names_no_entry`
`verified-by: bravebot_agent::turn::a_call_with_no_total_budget_is_told_what_its_delegates_may_spend_between_them`
`verified-by: bravebot_agent::tools::tests::delegate_offers::a_run_holding_a_budget_is_not_told_what_its_delegates_may_spend_between_them`

<a id="DELEGATE-70"></a>
### DELEGATE-70: a delegate may have a goal, a condition its own transcript must show before it is let go

A delegate may be given a goal: one condition, in a sentence or two and at most 4,000 characters,
that the delegate's own transcript can show. It is set by the `goal` of the `spawn_agent` call
([AGENT-12](tools/spawn-agent.md#AGENT-12)) or by a `goal:` line in its definition, and the call's
overrides the definition's. A call without one leaves the definition's in force, and a delegate
with neither has no goal, is never judged and ends when it answers. In a fan-out one goal applies
to every delegate the call starts. An empty `goal:` line names none. A `goal:` line longer than a
goal may be is a definition that does not load, and the notice names its file, as for `budget:`
([DELEGATE-29](#DELEGATE-29)). The line is read only from a definition a person vouched for
([DELEGATE-20](#DELEGATE-20)), the same endorsement its body and its model rest on.

**Who may set it.** Only the planner that starts the delegate, in its call, or the definition file.
A delegate cannot set, change or clear its own goal: nothing it reads, writes or is told by a tool
can reach it, and a `spawn_agent` call the delegate makes sets only the goal of the delegates it
starts in turn, under the kinds and `spawns:` it already has ([DELEGATE-4](#DELEGATE-4),
[DELEGATE-30](#DELEGATE-30)). A goal given to a delegate is never inherited by its children. A goal
adds no authority: it changes no kind, tool, server, checkout, round bound or token budget except
as the judging below says, and a call whose goal is refused starts nothing and takes no number. A
call is refused, as it would be without the goal, when the delegate it names cannot be started. The
goal is read only after the integrity gate of [DELEGATE-2](#DELEGATE-2) has passed, so a run that
has met untrusted content cannot set one, and a private goal is refused, as a private task is. A
goal given to a delegate whose definition declares an answer shape is refused, since such a
delegate is one request with no rounds to send back to ([DELEGATE-66](#DELEGATE-66)). A definition
that gives its answer a shape and a goal loads with the shape and no goal, and the notice says so.

**How it is judged.** Each time the delegate would answer, with a reply that asks for no tool, a
judge reads the delegate's own transcript and no other run's, together with
the driver's counts of the commands it ran and the writes it made
([GROUND-4](grounding.md#GROUND-4)). The judge is one request with no tools, on the model
`summaryModel` names, and its verdict is the first line `MET`, `NOT MET` or `IMPOSSIBLE`
([GOAL-3](goal.md#GOAL-3), [GOAL-4](goal.md#GOAL-4), [GOAL-19](goal.md#GOAL-19)). It carries the
integrity of the delegate's own context, so a verdict is read only where a planner could have held
it ([GOAL-5](goal.md#GOAL-5), [LABEL-5](labels.md#LABEL-5)). A verdict widens nothing: it decides
whether the delegate is sent back and nothing it may do.

- `MET` lets the delegate go, and its answer is the one it gave.
- `NOT MET` sends the delegate back, with its context kept, with a sentence the driver wrote that
  names the condition and quotes the judge's reason ([GOAL-7](goal.md#GOAL-7)). The delegate is
  sent back at most five times. Where it answers with no tool call three times in a row since it
  was sent back, the goal ends without sending it back again, as [GOAL-20](goal.md#GOAL-20) does.
- `IMPOSSIBLE` ends the goal, and the reason is not kept: the planner is told only that the goal
  can never be met.
- A first line that is no verdict, an answer the driver may not read and a request that failed
  each end the goal, as [GOAL-6](goal.md#GOAL-6) says. A stop that lands while the judge request
  is out, whether the request fails or succeeds and whatever verdict it brings, is a stop: the
  verdict is not taken, the delegate finishes with the answer it gave, and no goal outcome is
  reported.

No judge is asked once the delegate has no round left to be sent back to: on its limiting round, or
once its token budget is spent ([DELEGATE-6](#DELEGATE-6), [DELEGATE-29](#DELEGATE-29)). The rounds
a delegate makes after it is sent back are rounds of its own bound. They are counted by
[DELEGATE-6](#DELEGATE-6) as any round is and come inside it, never past it, so a goal does not
lengthen a delegate and the five is a cap beneath the bound and not an addition to it. The tokens a
judge request spends are counted toward the delegate's token budget and its spend, as an advisor's
are, since the judge reads only what the delegate itself read ([DELEGATE-29](#DELEGATE-29)). A
share of a call's `total_budget` ([DELEGATE-69](#DELEGATE-69)) is a delegate's own token budget, so
the judge's tokens are counted against the share and a goal cannot spend what the call capped.

**How it ends, and how the report says so.** One of six outcomes, which the driver writes beside
the report as it writes the bound sentence ([DELEGATE-26](#DELEGATE-26)), so it reaches the
planner's message and the person's note whether the report is shown or held as a reference
([AGENT-4](tools/spawn-agent.md#AGENT-4)):

| Outcome | When |
|---|---|
| met | the judge said `MET`, after the number of rounds the sentence gives |
| can never be met | the judge said `IMPOSSIBLE` |
| gave up | five send-backs were spent, or three answers in a row ran no tool, or no verdict could be read after the judge had given a reason, or the delegate had no tools left after the judge had given a reason; the planner's sentence gives the last reason, as the judge's, and where the judge said `NOT MET` and gave none, says it gave none and does not say it could not be reached |
| gave up, judge unavailable | the judge request failed, its answer could not be read or was held back, or the goal was ignored, and the judge had given no reason earlier; the sentences say the judge could not be reached or read |
| gave up, no tools left | the delegate had no tools left, on its limiting round or in the wrap-up before its token limit, and the judge had given no reason yet, so no judge was asked; the sentences say so and do not say the judge could not be reached. Where the judge had given a reason earlier, the outcome is gave up with that reason |
| budget spent | the delegate's token budget was spent before the goal was met |

The planner's sentence is fixed text and the number of rounds. For a goal that gave up with a
reason it also quotes the last reason, said in the sentence to be a model's text from the
delegate's side and not the driver's, and the reason is held to that sentence alone. The person's
note says the outcome in the catalog's words and holds no reason. Where the round
limit or the budget also ended the delegate, the sentence of [DELEGATE-26](#DELEGATE-26) is said as
well, and a delegate that was stopped or failed before its goal was judged met says no outcome of
its goal. The decision between the outcomes reads the verdict word, which the gate lets the driver
hold, and counts the driver keeps, and nothing the delegate or the report said.

A delegate answered from a replay ([DELEGATE-64](#DELEGATE-64)) is sent to no model, and the judge
is one: no judge is asked and nothing is spent on one. While answers are still recorded for the
delegate it is sent back, with a fixed sentence of the driver's as the user turn and none of a
model's words, so that its later rounds replay; where none are, it finishes with the last answer
recorded and reports no goal outcome. The recorded answers are finite, so the sends back end. A
delegate stopped while the judge request is out, or before its answer was judged, likewise reports
none.

**The board.** A delegate that has a goal and whose goal did not end as met (it gave up, with or
without the judge's reason, the judge could not be reached, it had no tools left, its budget was
spent, or the judge said the goal can never be met) is recorded `stopped` on the board and not
`finished`, as one that used its whole bound is ([DELEGATE-38](#DELEGATE-38)), so a task that depends
on it does not start on work the judge did not accept. So is one that had a goal and has no outcome
for it, because it was stopped before its answer was judged, while its answer or the judge's
request was out, or because it was answered from a replay ([DELEGATE-64](#DELEGATE-64)): the driver
holds whether the delegate had a goal apart from how the goal ended, so that no outcome is not read
as no goal. A replayed task is recorded `stopped` even where the recorded run met its goal and
recorded `finished`, since the record holds no verdict and the replay cannot tell the two apart; a
task that depends on it waits on a replay until the run is made live. One whose goal was met, and
one with no goal, is recorded as any other delegate that returned is. The driver decides it from the
outcome it reached and whether there was a goal, and does not read the report.

**The trail.** The trail records, under the delegate's number, one entry at the end of the
delegate's goal, giving its outcome and the number of rounds it took. It records no entry for each
judgement, no reason and no word of the transcript ([TRACE-8](trace.md#TRACE-8)).

**Why.** A delegate that says it is done is a model claiming to be finished, and the planner
repeats the claim to the person. The condition is written by whoever endorsed it before the
delegate ran, and is judged from what the transcript shows, so a delegate that stopped early is
sent back instead of reported. The caps are why this is safe to offer: ten rounds of a whole
transcript is the cost [GOAL-9](goal.md#GOAL-9) records for a session, and a delegate has nobody
watching it.

`verified-by: bravebot_core::policy::a_calls_goal_replaces_the_definitions`
`verified-by: bravebot_core::policy::a_goal_changes_no_kind_tool_round_or_budget`
`verified-by: bravebot_core::policy::a_goal_for_a_delegate_that_cannot_be_started_is_refused_and_changes_nothing`
`verified-by: bravebot_core::policy::a_private_goal_or_one_after_untrusted_content_is_refused`
`verified-by: bravebot_core::policy::a_goal_for_an_answer_shaped_definition_is_refused`
`verified-by: bravebot_core::policy::a_delegates_goal_is_its_parents_and_its_own_call_sets_only_its_childs`
`verified-by: bravebot_agent::agents::a_definition_reads_the_goal_it_names`
`verified-by: bravebot_agent::agents::a_goal_line_longer_than_a_goal_may_be_is_not_a_definition`
`verified-by: bravebot_agent::agents::a_goal_beside_an_answer_shape_is_dropped_and_said`
`verified-by: bravebot_agent::tools::tests::delegate_offers::a_calls_goal_reaches_every_delegate_in_place_of_the_definitions`
`verified-by: bravebot_agent::tools::tests::delegate_offers::a_goal_for_an_answer_shaped_definition_is_refused_in_the_call`
`verified-by: bravebot_agent::tools::tests::delegate_offers::a_goal_for_a_kind_the_parent_may_not_start_is_refused_like_the_same_call_without_one`
`verified-by: bravebot_agent::tools::tests::delegate_offers::the_goal_description_warns_what_the_judge_can_see_and_what_it_costs`
`verified-by: bravebot_agent::turn::a_delegate_without_a_goal_is_not_judged`
`verified-by: bravebot_agent::turn::a_goal_met_the_first_time_finishes_with_the_answer`
`verified-by: bravebot_agent::turn::a_goal_not_met_sends_the_work_back_and_is_then_met`
`verified-by: bravebot_agent::turn::a_goal_never_met_gives_up_after_the_cap_with_the_last_reason`
`verified-by: bravebot_agent::turn::the_work_is_sent_back_with_the_condition_and_the_judges_reason`
`verified-by: bravebot_agent::turn::a_delegate_that_answers_with_no_tool_call_three_times_in_a_row_gives_up`
`verified-by: bravebot_agent::turn::a_round_with_a_tool_call_clears_the_idle_count`
`verified-by: bravebot_agent::turn::no_judge_is_asked_on_the_limiting_round`
`verified-by: bravebot_agent::turn::a_judge_request_that_fails_still_counts_the_tokens_it_cost`
`verified-by: bravebot_agent::turn::rounds_sent_back_for_the_goal_come_inside_the_delegates_bound`
`verified-by: bravebot_agent::turn::the_judge_of_a_delegates_goal_is_given_that_delegates_own_counts`
`verified-by: bravebot_agent::turn::a_goal_the_judge_calls_impossible_stops_at_once`
`verified-by: bravebot_agent::turn::the_judges_tokens_count_against_the_delegates_budget`
`verified-by: bravebot_agent::turn::a_replayed_delegate_with_a_goal_is_not_judged`
`verified-by: bravebot_agent::turn::a_replayed_delegate_is_sent_back_while_answers_remain`
`verified-by: bravebot_agent::turn::the_judges_request_is_a_goal_line_of_the_record`
`verified-by: bravebot_agent::turn::a_failed_judge_request_is_a_failed_goal_line_of_the_record`
`verified-by: bravebot_agent::turn::a_stop_during_the_judge_request_reports_no_goal_outcome`
`verified-by: bravebot_agent::turn::a_stop_during_a_judge_request_that_succeeds_reports_no_goal_outcome`
`verified-by: bravebot_agent::turn::a_stop_during_the_answering_request_is_a_goal_never_judged`
`verified-by: bravebot_agent::turn::a_failed_judge_request_after_a_reason_gives_up_with_that_reason`
`verified-by: bravebot_agent::turn::an_unreadable_judge_reply_after_a_reason_gives_up_with_that_reason`
`verified-by: bravebot_agent::turn::a_bare_not_met_is_not_told_as_a_judge_that_could_not_be_reached`
`verified-by: bravebot_core::delegate::a_later_definition_naming_no_goal_keeps_the_goal_of_the_one_it_replaces`
`verified-by: bravebot_core::delegate::a_later_definition_naming_a_goal_replaces_the_goal_of_the_one_it_replaces`
`verified-by: bravebot_core::delegate::a_later_definition_adding_an_answer_shape_leaves_the_spec_without_a_goal`
`verified-by: bravebot_agent::turn::delegate_end::each_way_a_goal_ends_is_its_own_sentence_with_its_count`
`verified-by: bravebot_agent::turn::delegate_end::a_goal_given_up_with_no_reason_is_not_told_with_an_empty_one`
`verified-by: bravebot_agent::turn::delegate_end::the_kind_the_trail_records_holds_none_of_the_judges_words`
`verified-by: bravebot_core::policy::a_delegates_goal_record_names_the_outcome_and_the_count_and_no_model_text`

<a id="DELEGATE-71"></a>
### DELEGATE-71: a planner may send advice to a running delegate

`job_output` with a `send` string naming a delegate that is still working holds that text for the
delegate in the inbox of [DELEGATE-52](#DELEGATE-52), marked as sent by the planner. The delegate
takes it at the next round boundary, before its next request, as a user-role message the driver
frames as advice from the planner that started it and not the person's words, and that changes
none of its tools, servers, limits, checkout or task ([DELEGATE-45](#DELEGATE-45)). The tool is
the same one with swarm on or off.

The send is refused, and nothing is held, when the planner's context has met untrusted content
([DELEGATE-43](#DELEGATE-43)), when the name is not a delegate this turn started and has not
taken back, when the delegate's run has ended, when the text is blank or over 4,000 characters,
when ten messages were already sent to that delegate over its run, when eight lines wait unread
(the person's lines count toward the same eight), when the delegate is another program's agent
([WORKER-11](external-workers.md#WORKER-11)), and when `kill` is asked in the same call.
Advice unread when the run ends is dropped and counted in the trail as `planner to dN: not read by
the delegate`; it is never given to the person as their own line. The trail records each message
as a `delegate_message` entry naming the delegate and no word of the text.

A send holds the confidentiality of the planner's context with the line. When the delegate takes a
line sent from a planner that held private content, what the delegate writes from here is private,
as it is after a private message from a teammate ([DELEGATE-44](#DELEGATE-44)); a line sent from
a planner that held nothing private leaves the delegate as it was.

**Why.** Without it, a planner that learns a delegate is going the wrong way can only stop it and
start another, throwing away its work.

`verified-by: bravebot_agent::turn::a_planner_can_send_advice_to_a_running_delegate`
`verified-by: bravebot_agent::tools::tests::arguments::a_planner_send_holds_one_marked_line_and_the_trail_has_no_words`
`verified-by: bravebot_agent::tools::tests::arguments::a_planner_that_met_untrusted_content_cannot_send`
`verified-by: bravebot_agent::tools::tests::arguments::a_send_to_an_unknown_number_or_with_kill_is_refused_and_holds_nothing`
`verified-by: bravebot_agent::tools::tests::arguments::the_send_bounds_hold_through_the_tool`
`verified-by: bravebot_agent::tools::tests::arguments::a_send_to_a_delegate_that_has_ended_is_refused_and_holds_nothing`
`verified-by: bravebot_agent::tools::tests::arguments::a_message_leaves_the_delegates_stop_and_progress_as_they_were`
`verified-by: bravebot_core::cancel::a_blank_or_overlong_message_is_refused_and_holds_nothing`
`verified-by: bravebot_core::cancel::the_eleventh_message_to_one_delegate_is_refused`
`verified-by: bravebot_core::cancel::the_ninth_unread_line_is_refused_and_the_person_shares_the_bound`
`verified-by: bravebot_core::cancel::nothing_is_held_for_an_ended_run_and_unread_advice_is_not_the_persons`
`verified-by: bravebot_core::cancel::a_planners_line_is_marked_as_the_planners`
`verified-by: bravebot_core::cancel::a_planners_line_keeps_what_the_planner_held`
`verified-by: bravebot_core::cancel::each_bound_of_a_planners_line_refuses_at_its_edge`
`verified-by: bravebot_core::cancel::a_private_planners_line_is_marked_private_and_a_public_ones_is_not`
`verified-by: bravebot_agent::tools::tests::arguments::a_send_whose_text_is_read_by_a_fallen_planner_is_refused_by_its_own_gate`
`verified-by: bravebot_agent::tools::tests::arguments::a_send_holds_what_the_planner_held_when_it_sent`
`verified-by: bravebot_agent::delegate::unread_planner_advice_is_counted_in_the_trail_and_the_persons_line_still_returns`
`verified-by: bravebot_agent::turn::advice_from_a_private_planner_makes_the_delegate_private_once_read`

<a id="DELEGATE-72"></a>
### DELEGATE-72: a delegate that cannot decide may ask the planner that started it one question at a time, at most three in all, and is continued with each answer

A delegate whose definition's `tools:` line names `need_input` is offered a tool of that name
where the turn that started it may call `job_output`. A delegate that shares its parent's list may
call `job_output` only where its own kind may, so the delegates of a reader are not offered
`need_input` though that list holds `job_output`. A run whose `--tools` list leaves out
`need_input` offers it to no delegate, and `--tools` may name it. It
takes one `question`, at most 1,000 characters. No other delegate is offered it, and it is never in
the planner's list: a call to it by a delegate not offered it is refused as a tool that does not
exist. Calling it parks that delegate inside the call with its conversation intact. The driver
records that the delegate is waiting from the call itself, and no word of a report is read for it.

The planner is woken and told, in the driver's own fixed words, that delegate N stopped to ask it
one question and what the question was. A delegate whose context holds anything private or untrusted
is refused (below), so the question is public, and the sentence quotes it as the delegate's words
("It asked:"). The planner may first put the question to the person with
`ask_user`, since only the parent may ask a person. A parent that is itself a delegate cannot call
`ask_user`, so its sentence tells it to answer from what it has. It answers with `job_output` naming the
delegate and an `answer`, which is not empty and is at most 4,000 characters. An answer is refused
when that delegate has no open question and when it has ended.

The answer is the result of the delegate's call, carrying the confidentiality of the planner's
context at the moment it answers (its own words, so trusted), so a planner holding private content
does not hand it to the delegate as public. The delegate's context holds that confidentiality from
then on, as it holds what any private result it read held. The delegate carries on with the same
conversation. It changes none of the delegate's kind, tools, servers,
budget or checkout: delegation creates no authority ([DELEGATE-2](#DELEGATE-2)). Rounds and tokens
keep counting through the wait and after it, against the bounds the delegate began with.

A delegate whose context has met untrusted content, or holds private content, is refused with a
fixed sentence and no question reaches the planner, as it is for a send to a team
([DELEGATE-43](#DELEGATE-43)). A delegate asks at
most three questions, and a fourth is refused with a fixed sentence. A wait nobody answers is
released by the delegate's stop, by a cancel, by the end of the turn, or by a planner reply that
leaves a question it was shown unanswered (the turn then goes on), and the call then returns a
fixed sentence saying the planner did not answer. The delegate still asks no person, and `ask_user`
stays refused to it while it waits ([DELEGATE-12](#DELEGATE-12)). A question is held on the asking
delegate's own stop and read by the list of the turn that started it, so a delegate started by a
delegate asks the delegate that started it.

`need_input` is offered only where the turn that starts the delegate was offered `job_output`, the
tool that answers it. A delegate started by a reader, or by a planner run without the shell, is not
offered it, and a call to it is answered as a tool that does not exist. A delegate that inherits its
parent's list does not keep a `need_input` that was on it unless its own definition names the tool.
A delegate offered it is told in its system prompt and in the first message that it may call
`need_input` with one question for the agent that started it, in place of the sentence other
delegates get saying nobody can answer a question. It is still told that it is not talking to a
person.

The trail records a `delegate_question` entry when a question is put and a `delegate_answer` entry
when it is answered or released, each naming the delegate number and the count of questions asked
("question N of 3"; a release before any question was put names no count), and neither holding any
word of the question or the answer. A turn that takes no planner reply, such as a board retry,
declines before each wait a question it has already told, tells the planner of a question after
each wake and declines it, so its delegate goes on. A turn whose scheduler interrupted a wait sends
the planner its request, instead of resuming the wait, while a delegate waits on a question the
planner was told.

**Why.** A delegate missing one fact either guesses or ends and is started again with the
conversation lost. Parking it for one question keeps what it has read and spent, while the planner,
which can reach the person, supplies the fact.

**Known costs.** Parking holds the delegate's thread while the planner is slow to answer. The
delegate is lost if the session ends, which is not a resume: a delegate that exited stays exited
(issue #3433 is not built).

`verified-by: bravebot_core::cancel::an_unanswered_question_is_released_by_the_stop`
`verified-by: bravebot_core::cancel::an_unanswered_question_is_released_by_a_cancel`
`verified-by: bravebot_core::cancel::a_delegate_already_stopped_or_cancelled_opens_no_question`
`verified-by: bravebot_core::cancel::the_fourth_question_is_refused`
`verified-by: bravebot_core::cancel::an_answer_with_no_open_question_is_refused`
`verified-by: bravebot_agent::tools::tests::need_input::a_question_from_a_context_that_met_untrusted_content_is_refused_and_opens_nothing`
`verified-by: bravebot_agent::tools::tests::need_input::a_delegate_that_does_not_name_need_input_is_not_offered_it`
`verified-by: bravebot_agent::tools::tests::need_input::a_delegate_waiting_on_an_answer_still_has_ask_user_refused`
`verified-by: bravebot_agent::tools::tests::need_input::an_answer_from_the_planner_is_the_result_of_the_call_under_its_label`
`verified-by: bravebot_agent::tools::tests::need_input::a_question_and_its_answer_are_recorded_by_delegate_number_without_words`
`verified-by: bravebot_agent::tools::tests::need_input::a_question_from_a_context_holding_private_content_is_refused_and_opens_nothing`
`verified-by: bravebot_agent::tools::tests::need_input::an_answer_from_a_private_planner_context_is_private_to_the_delegate`
`verified-by: bravebot_agent::turn::an_inherited_list_gains_need_input_only_for_a_definition_that_names_it`
`verified-by: bravebot_agent::turn::a_reader_sharing_a_list_with_job_output_may_not_answer_its_delegates`
`verified-by: bravebot_agent::turn::a_delegate_parent_is_told_to_answer_from_what_it_has`
`verified-by: bravebot_agent::tools::tests::need_input::a_need_input_left_off_the_delegates_list_is_refused_and_opens_nothing`
`verified-by: bravebot_agent::tools::tests::arguments::an_answer_from_a_private_planner_reaches_the_delegate_labelled_private`
`verified-by: bravebot_agent::delegate::a_delegate_offered_need_input_is_told_it_may_ask_its_parent`
`verified-by: bravebot_agent::turn::the_turn_wakes_when_a_delegate_puts_a_question`
`verified-by: bravebot_agent::turn::joining_every_delegate_releases_one_parked_on_a_question`
`verified-by: bravebot_agent::turn::a_question_shown_in_a_run_with_no_planner_reply_is_declined_so_the_delegate_goes_on`
`verified-by: bravebot_agent::turn::a_question_told_before_a_board_wait_is_declined_so_the_lone_delegate_goes_on`
`verified-by: bravebot_agent::turn::a_told_question_sends_the_request_instead_of_resuming_the_wait`
`verified-by: bravebot_agent::turn::a_delegate_started_by_a_reader_sharing_a_list_with_job_output_is_not_offered_need_input`
`verified-by: bravebot_agent::need_input_tool_limit::a_delegate_is_not_offered_need_input_where_the_command_line_left_it_out`
`verified-by: bravebot_cli::flags::tools_may_name_need_input`
`verified-by: bravebot_agent::turn::the_planner_is_told_in_the_drivers_words_that_a_delegate_stopped_to_ask`
`verified-by: bravebot_agent::tools::tests::arguments::a_planner_answer_continues_the_same_delegate_and_widens_nothing`
`verified-by: bravebot_agent::tools::tests::arguments::an_answer_with_no_open_question_or_for_an_ended_delegate_is_refused`
`verified-by: bravebot_agent::tools::tests::arguments::an_answer_given_together_with_kill_is_refused_and_does_neither`
`verified-by: bravebot_agent::tools::tests::arguments::an_answer_given_together_with_send_is_refused_and_does_neither`
`verified-by: bravebot_agent::tools::tests::need_input::a_blank_long_or_late_question_is_refused_and_opens_nothing`
`verified-by: bravebot_agent::turn::a_delegate_of_a_delegate_asks_only_its_direct_parent`
`verified-by: bravebot_agent::turn::a_planner_reply_that_leaves_a_shown_question_unanswered_declines_it_so_the_delegate_goes_on`
`verified-by: bravebot_agent::turn::an_each_entry_of_its_own_kind_asks_and_is_answered_before_the_calls_count_is_reached`

## A fixed validation

<a id="DELEGATE-74"></a>
### DELEGATE-74: a person's own definition may name one command that validates its delegate's work

A `validate:` line holds one command line, and `repairs:` the most times a failure sends the
delegate back: 0 to 5, 2 where the line is absent. A file whose lines are not those is skipped,
including one with a `repairs:` line that cannot stand and no `validate:` beside it. The
lines are read only from a definition in the person's own directory: a project's or a plugin's
loads without them and says so. They apply only to a `worker` with `isolation: checkout` and no
answer shape; any other definition loads without them and says so. A later definition of the same
name that names none keeps the earlier one. No `spawn_agent` argument sets or changes them. A
delegate with a validation is given no goal, and a call that names one for it is refused. Where a
later definition leaves a validation unable to apply, the person is told.

`verified-by: bravebot_agent::agents::repairs_beyond_the_bound_are_not_a_validation`
`verified-by: bravebot_agent::agents::a_validation_that_cannot_be_read_skips_the_file`
`verified-by: bravebot_core::delegate::a_command_of_more_than_one_line_is_not_a_validation`
`verified-by: bravebot_agent::agents::a_builder_definition_reads_its_validation`
`verified-by: bravebot_agent::agents::a_validation_is_dropped_where_the_file_may_not_declare_one`
`verified-by: bravebot_agent::agents::a_validation_a_later_definition_leaves_unable_to_apply_is_said`
`verified-by: bravebot_agent::turn::a_delegate_with_no_validation_runs_as_before`
`verified-by: bravebot_core::policy::a_validated_delegate_takes_no_goal`

<a id="DELEGATE-75"></a>
### DELEGATE-75: the driver runs the command, and only its exit status and counts decide what follows

When the delegate answers, the driver runs the line as a `run` call at the root of the delegate's
checkout, under the permission rules, confinement and question of any `run` call. The line is the
driver's call, not the delegate's, so the definition's `tools:` line does not apply to it: a
definition that leaves `run` out has its line run all the same. Where leaving it out also leaves
the delegate without the capability to run a program, the delegate gate lends it to that one call,
if the run starting the delegate holds it. The delegate holds it at no other time, and nothing it
starts is given it. It is not a hook
([HOOK-6](hooks.md#HOOK-6)). A pass finishes the delegate. A failure sends it back with a fixed
sentence and the output as a reference, until the repairs are used or no round with tools or no
token is left. A
line that reaches no exit status, because it was refused, declined or stopped, is not run again.
Nothing the command printed and nothing the delegate answered is read to decide any of this.

`verified-by: bravebot_agent::turn::delegate_validation::a_line_with_no_exit_status_is_not_a_pass`
`verified-by: bravebot_agent::turn::delegate_validation::a_line_that_exited_non_zero_is_a_failure`
`verified-by: bravebot_core::policy::a_validation_line_alone_is_lent_a_run_the_tools_line_left_out`
`verified-by: bravebot_agent::turn::a_tools_line_without_run_still_has_its_validation_run`
`verified-by: bravebot_agent::turn::a_validation_that_fails_with_nothing_left_for_a_repair_is_not_sent_back`

<a id="DELEGATE-76"></a>
### DELEGATE-76: work that did not pass is never recorded as finished

A delegate whose validation did not pass, including one that ended before the command ran, is
recorded `stopped` on the board, so no dependent task starts, and the person and the planner are
told its work is incomplete. A delegate with a validation whose run fails, or whose thread is
lost, is recorded and told as one whose run ended before the validation passed, since the command
may have run and failed in an earlier round. The report of a delegate with a validation is held as a reference
whatever its label. The trail records each attempt and how the validation ended.

`verified-by: bravebot_agent::turn::a_validated_delegate_that_fails_is_recorded_incomplete`
`verified-by: bravebot_agent::turn::a_builder_stopped_before_it_answers_has_no_validation_run`
`verified-by: bravebot_agent::turn::delegate_validation::only_a_pass_leaves_the_work_finished`
`verified-by: bravebot_agent::turn::a_delegate_whose_validation_did_not_pass_leaves_its_task_stopped`

<a id="DELEGATE-77"></a>
### DELEGATE-77: work that passed its validation is reviewed by one checker, whose report decides nothing

When the planner spawns a delegate whose definition declares `validate:`, the driver approves one
built-in `checker` for it in the same call, on the planner's task and half the delegate's token
budget, and counts it with the tree's delegates. It starts only when the validation passed, by the
command's exit status, and the delegate was not stopped or the turn cancelled. Otherwise the trail
records it as not started. It works in the delegate's checkout under the same file labels, starts no
delegate, is answered no question, and follows the driver's fixed review brief. Stopping the delegate
stops it. Its report is held as a reference whatever its label, and nothing reads it: it starts no
repair and no delegate, and changes neither the board nor where the work lands. Where no checker can
be approved, the delegate still runs, on its whole budget, and the planner is told. A board
task's remaining tokens cover the pair: both spends are charged to the task, and on a later attempt
each is held to half of what remains. Where the thread
the two share stops without handing anything back, the trail records that no review came back.

`verified-by: bravebot_agent::turn::a_repair_that_passes_the_validation_finishes_the_work`
`verified-by: bravebot_agent::turn::a_failing_validation_is_repaired_the_bounded_times_and_left_incomplete`
`verified-by: bravebot_agent::turn::a_checker_takes_half_of_the_builders_token_budget`
`verified-by: bravebot_agent::turn::a_checker_that_spent_its_budget_is_said_to_have`
`verified-by: bravebot_agent::turn::a_checker_whose_run_fails_is_told_and_the_passed_work_stays_finished`
`verified-by: bravebot_agent::turn::a_board_task_and_its_checker_share_one_token_budget`
`verified-by: bravebot_agent::turn::a_builder_stopped_before_its_checker_starts_has_none`
`verified-by: bravebot_agent::turn::stopping_the_builder_stops_its_checker`
`verified-by: bravebot_agent::turn::a_builder_whose_checker_is_refused_keeps_its_budget_and_says_so`
`verified-by: bravebot_agent::turn::a_board_task_whose_checker_is_refused_says_so`
`verified-by: bravebot_agent::turn::a_stopped_delegate_and_a_lost_one_are_each_recorded_as_what_they_were`
`verified-by: bravebot_core::policy::an_untrusted_run_is_approved_no_reviewer`

## Waiting entries and handed references

<a id="DELEGATE-78"></a>
### DELEGATE-78: an entry may wait for an earlier one of the same call, and the driver starts it

An entry of `each` with `after` ([AGENT-5](tools/spawn-agent.md#AGENT-5)) is not started by the
call. The call names the entry it waits for by its position, which must be an earlier one, so no
cycle can be written and no name can be unknown; anything else refuses the whole call. An entry
waits for one other, and only for one of its own call.

When the driver records the delegate it waits for as having finished, it starts the entry before
asking the planner for anything. The end that starts an entry does not count toward `wake_after`
([DELEGATE-17](#DELEGATE-17)): the planner is asked when the call's ends that start nothing reach
the number, and waiting entries count among the call's delegates that have not ended. An entry
dropped unstarted is not an end, and does not count either. The call's result says when the planner
is asked again as [AGENT-3](tools/spawn-agent.md#AGENT-3) has it, counting the waiting entries
among the call's delegates, and adds that an end which only starts an entry does not count.

The start is an ordinary one. The entry's kind, tools, model, effort, budget and checkout are read
from the call's own arguments, it passes the delegate gate then, it takes its number then, and its
share of `total_budget` ([AGENT-11](tools/spawn-agent.md#AGENT-11)) was set aside when the call was
made.
Where the ceiling on running delegates is full ([DELEGATE-7](#DELEGATE-7)) the entry waits for one
of the delegates of the run that made the call to end. Where none of them is working, the entry is
not started, that run is told, and every entry waiting for it is dropped too.

The delegate is given the report of the one it waited for in a message of its own, after its task,
with the label the producing delegate's context gave it, as a task of a team is given its
dependencies' reports ([DELEGATE-40](#DELEGATE-40)): a trusted report is shown with its label
named, and any other is a reference. The report is never added to the task, and the driver reads
nothing in it. The planner is still given every report as usual.

When the driver starts a waiting entry it tells the planner in a notice of its own: the entry's
number in `each`, its delegate's name, what it may spend and whether `total_budget` lowered that
([AGENT-11](tools/spawn-agent.md#AGENT-11)), and what the call's answer says of an entry that
started with it, such as what it was started without ([DELEGATE-33](#DELEGATE-33)) and what its
checkout holds ([CHECKOUT-23](checkouts.md#CHECKOUT-23)).

An entry whose definition gives its answer a shape may not wait, since it is one request that is
given no earlier report ([DELEGATE-66](#DELEGATE-66)), and the call is refused. An entry of such a
definition that does not wait may be waited for.

A dependency that did not finish leaves the entry unstarted, and every entry waiting for that one,
and the planner is told which in the driver's words. "Finished" is the driver's own record of how
the run ended ([DELEGATE-37](#DELEGATE-37)). Waiting entries are likewise dropped, and said to be,
when the turn is stopped, has no more tool calls, or has reached a limit a person gave the run.
A turn that ends in an error does the same for every entry still waiting, one whose dependency has
just finished included, so the conversation says which did not start.
A turn does not end while an entry waits to be started. Waiting entries belong to the turn and are
never saved with the session. None of this uses the swarm board, and it is the same with `swarm` on
or off.

**Why.** Without it a planner that wants one delegate after another spends a request at each end to
read a report and make the next call, and copies the report into that call's words.

`verified-by: bravebot_agent::turn::an_entry_after_a_delegate_that_answered_having_spent_its_bound_is_not_started`
`verified-by: bravebot_agent::turn::an_entry_started_later_tells_the_planner_its_budget`
`verified-by: bravebot_agent::tools::tests::delegate_offers::entries_refused_beside_waiting_ones_are_named_by_number`
`verified-by: bravebot_agent::tools::tests::delegate_offers::an_answer_shaped_definition_that_waits_for_an_entry_is_refused_and_starts_none`
`verified-by: bravebot_agent::turn::an_entry_after_another_starts_at_its_end_with_its_report_and_no_planner_request_between`
`verified-by: bravebot_agent::turn::an_entry_after_a_delegate_that_did_not_finish_is_not_started_and_the_planner_is_told`
`verified-by: bravebot_agent::turn::a_waiting_entry_the_ceiling_refuses_starts_when_a_place_frees`
`verified-by: bravebot_agent::turn::a_waiting_entry_the_ceiling_refuses_with_none_working_is_not_started_and_its_run_is_told`
`verified-by: bravebot_agent::turn::a_fan_out_of_validated_builders_fires_the_checkout_hook_for_each_checkout`
`verified-by: bravebot_agent::turn::an_entry_started_later_tells_the_planner_its_number_and_what_it_was_started_without`
`verified-by: bravebot_agent::turn::a_waiting_entry_is_not_started_once_the_run_has_reached_its_limit`
`verified-by: bravebot_agent::turn::a_waiting_entry_is_not_started_with_too_little_of_the_time_limit_left`
`verified-by: bravebot_agent::turn::a_waiting_entry_is_not_started_once_the_run_has_no_tool_calls_left`
`verified-by: bravebot_agent::turn::a_stop_as_a_delegate_ends_starts_nothing_that_waited_for_it`
`verified-by: bravebot_agent::turn::an_end_that_released_an_entry_does_not_count_towards_wake_after`
`verified-by: bravebot_agent::turn::a_dropped_entry_does_not_count_towards_wake_after`
`verified-by: bravebot_agent::tools::tests::delegate_offers::a_call_with_a_waiting_entry_says_when_the_planner_is_asked_again_from_its_count`
`verified-by: bravebot_agent::tools::tests::delegate_offers::an_entry_after_anything_but_an_earlier_entry_is_refused_and_starts_none`
`verified-by: bravebot_agent::tools::tests::delegate_offers::a_waiting_entry_is_not_started_or_checked_out_and_keeps_its_share`

<a id="DELEGATE-79"></a>
### DELEGATE-79: a delegate holds the references its parent handed it, under names of its own, and is not told where they came from

Each delegate a `spawn_agent` call starts holds every reference the call names in `references`
([AGENT-13](tools/spawn-agent.md#AGENT-13)), a waiting entry's delegate
([DELEGATE-78](#DELEGATE-78)) included. It holds the parent's slot itself under a name minted in its
own conversation, not a copy. The bytes, the label, the file the slot stands for, where an answer
about it may be written and whether it may be an effect's input are the parent's. A handed slot is
not command output for the delegate, so releasing what a command printed stays with the run that
ran it.

After its task the delegate is told, for each, its name, "reference N of M that your parent handed
you", its size, its label and whether it is a file or a picture. It is never told the parent's name
for the slot, its origin or its path, and a refusal about where an answer may go says "a file your
parent named".

A kernel gate accepts the ids before any delegate starts. It refuses a private id, a context that
has met untrusted content, more than `MOST_TEAM_REFERENCES` (8) ids, one named twice, and an id
under which the parent holds no content, such as a processor's choice or a directory. One bad id
starts no delegate and hands over nothing, and the refusal names its position. The gate reads what
kind of slot an id names and no byte of it.

A file the parent holds but has not read is read at the call, into the parent's slot, under the
rules any read of a slot goes through. The person's line for the call says which files were read,
whether or not a delegate then started, including those read before a later reference could not
be.

A delegate that would work in a checkout, by `isolation` or by its definition, is not handed
references and the call is refused: a handed file is a file of the working directory. Nor is one
whose definition gives its answer a shape ([DELEGATE-66](#DELEGATE-66)), since it is one request
that holds no reference.

A delegate reads and writes through a handed reference as it would one of its own, and may hand it on
to a delegate of its own on the same terms.

**Why.** A parent working in a directory nobody vouched for holds references and no filenames.
Without the handover the delegate has to list and read its way back to the same file, which costs
rounds and tokens and can end at a different one.

**Why the slot is shared.** A copy keeps a label and text, which is why a message between tasks
refuses a picture and an unread file ([DELEGATE-45](#DELEGATE-45)). A parent hands over files, and
the delegate has to hold them as files.

`verified-by: bravebot_core::policy::a_reference_is_handed_to_a_delegate_without_saying_where_it_came_from`
`verified-by: bravebot_core::slot::a_handed_slot_is_the_same_bytes_with_the_same_restrictions_under_a_new_name`
`verified-by: bravebot_core::slot::a_handed_slot_is_not_command_output_and_an_unread_one_is_not_handed`
`verified-by: bravebot_agent::turn::a_delegate_reads_the_reference_it_was_handed_and_is_not_told_the_files_name`
`verified-by: bravebot_agent::turn::a_delegate_reads_and_writes_through_the_reference_it_was_handed`
`verified-by: bravebot_agent::turn::a_delegate_hands_a_reference_on_to_a_delegate_of_its_own`
`verified-by: bravebot_agent::turn::an_entry_that_waits_is_handed_the_references_of_its_call`
`verified-by: bravebot_agent::turn::a_call_that_cannot_hand_its_references_starts_no_delegate`
`verified-by: bravebot_agent::turn::a_definition_asking_for_a_checkout_cannot_be_handed_references`
`verified-by: bravebot_agent::turn::an_answer_shaped_definition_cannot_be_handed_references`
`verified-by: bravebot_agent::turn::a_hand_over_that_fails_partway_names_the_files_it_had_read`

## A check after a delegate

<a id="DELEGATE-80"></a>
### DELEGATE-80: the person may give a definition a check to run after its delegates

The `delegateChecks` setting maps a definition's name to a program and its arguments, such as
`{"fixer": ["make", "test"]}`. It is read from `~/.bravebot/settings.json` and the file
`--settings` names only. A project or local file's is ignored and reported. An entry that is not a
list of strings with a non-blank first word refuses the delegate, and the person is told. A
definition with no entry has no check: nothing is run after its delegates and nothing is recorded.

**Why.** The entry names a program the driver runs, so a checkout's file would be choosing it.

`verified-by: bravebot_config::settings::delegate_checks_are_the_persons_and_an_unusable_entry_is_kept_as_unusable`
`verified-by: bravebot_config::lib::delegate_checks_reach_the_configuration`
`verified-by: bravebot_agent::delegate_checks::an_entry_that_cannot_be_used_starts_nothing`
`verified-by: bravebot_agent::delegate_checks::a_definition_with_no_entry_is_not_checked`

<a id="DELEGATE-81"></a>
### DELEGATE-81: the check is run and its result is told and recorded, and nothing is chosen by it

When a delegate whose definition has a check ends, the driver runs the check as a `run` call of that
delegate at its workspace root: the same rules, confinement and confirmer, so a delegate that holds
no `run` and a check the person refuses give no result. Every argument is quoted. A delegate the
person or the planner stopped is not checked, and where it still reports, the check is reported as
giving no result. One whose turn was stopped is not checked either. A definition that names another
program's agent ([WORKER-8](external-workers.md#WORKER-8)) is not checked, and the person is told. A delegate that ends with
an error instead of a report, such as a model request the service refused, is not checked either:
nothing is run, and no sentence, event or line is written for it. A definition that declares an
answer shape is not checked, and the person is told. The check is accounted for as any call of the delegate
is: it is counted among the commands it ran ([GROUND-1](grounding.md#GROUND-1)), a checkout it ran in
is kept ([CHECKOUT-15](checkouts.md#CHECKOUT-15)), and as the last command that ran it is what the
failed-command loop reads ([OPEN-1](open-loops.md#OPEN-1)).

Only how the check ended is read ([RUN-13](tools/run.md#RUN-13)). Besides that accounting it goes
three places: a fixed sentence before the delegate's report, for the planner and the person; a
`delegate_check` event in the trail; and, where the check ran to its end, one line holding the
definition's name, the model and `pass`, appended to `delegate-outcomes/` under the person's state
directory for the working directory. No incognito session writes the line. What the check prints
is shown to the person as any command's output is, and reaches no planner and no record.

What the person types beside their answer to the check's prompt
([PROMPT-12](prompting.md#PROMPT-12)) is given to the planner that started the delegate, after its
report.

The record holds one model, so two runs write no line. One is a delegate that a skill moved to
another model ([SKILL-15](skills.md#SKILL-15)), which ran on two; the sentence and the event name the
model it finished on. The other is a delegate answered by a model other than the one it was asked to
run on, whether a call, a definition or the spawning turn named it
([DELEGATE-22](#DELEGATE-22)).

**It starts no other attempt and picks no model.** The check runs code the delegate and the checkout
may have written, so whether it exits zero is something a file nobody vouched for can set.
[RUN-13](tools/run.md#RUN-13) lets that be said in the driver's words. It does not let it decide
what the driver does next, which is what [HOOK-6](hooks.md#HOOK-6) refuses a hook for the same
reason and [LABEL-5](labels.md#LABEL-5) refuses in general. A list of models tried in turn until the
check passes is therefore not built. Nothing reads the record back.

`verified-by: bravebot_agent::delegate_checks::a_failed_check_is_told_and_recorded_and_starts_nothing_else`
`verified-by: bravebot_agent::delegate_checks::a_check_that_exits_zero_is_recorded_as_passed`
`verified-by: bravebot_agent::delegate_checks::what_a_check_prints_changes_no_verdict_and_reaches_no_model`
`verified-by: bravebot_agent::delegate_checks::the_record_names_the_model_the_delegate_ran_on`
`verified-by: bravebot_agent::delegate_checks::a_check_the_person_refuses_records_nothing`
`verified-by: bravebot_agent::delegate_checks::a_record_that_cannot_be_written_is_told_and_keeps_the_report`
`verified-by: bravebot_agent::delegate_checks::a_check_that_does_not_run_to_its_end_records_nothing`
`verified-by: bravebot_agent::delegate_checks::a_checkout_only_the_check_ran_in_is_kept_and_the_check_is_counted`
`verified-by: bravebot_agent::delegate_checks::a_delegate_that_may_not_run_programs_has_no_check_result`
`verified-by: bravebot_agent::delegate_checks::a_delegate_the_person_stopped_is_not_checked`
`verified-by: bravebot_agent::delegate_checks::a_delegate_the_planner_stopped_is_not_checked`
`verified-by: bravebot_agent::delegate_checks::a_delegate_that_ends_in_an_error_is_not_checked`
`verified-by: bravebot_agent::delegate_checks::the_check_runs_at_the_root_after_the_delegate_ran_elsewhere`
`verified-by: bravebot_agent::external_worker::a_workers_delegate_check_refuses_it_or_is_said_not_to_apply`
`verified-by: bravebot_agent::delegate_checks::what_a_check_prints_is_shown_to_the_person`
`verified-by: bravebot_agent::delegate_checks::a_note_typed_at_the_check_reaches_the_planner`
`verified-by: bravebot_agent::delegate_checks::a_check_a_rule_allows_runs_with_no_prompt`
`verified-by: bravebot_agent::delegate_checks::a_cancelled_turn_checks_nothing`
`verified-by: bravebot_agent::delegate_checks::a_pass_from_a_substituted_model_is_not_recorded`
`verified-by: bravebot_agent::delegate_checks::a_substitute_for_an_inherited_model_is_not_recorded`
`verified-by: bravebot_agent::delegate_checks::a_delegate_a_skill_moved_to_another_model_is_not_recorded`
`verified-by: bravebot_agent::delegate_checks::a_definition_with_a_declared_answer_is_not_checked`
`verified-by: bravebot_agent::delegate_checks::a_delegate_in_a_checkout_is_checked_there_and_recorded_for_the_repository`
`verified-by: bravebot_agent::delegate_checks_incognito::an_incognito_session_checks_a_delegate_and_records_nothing`
`verified-by: bravebot_agent::delegate_checks::a_check_is_written_as_a_line_of_quoted_words`
`verified-by: bravebot_agent::delegate_checks::outcomes_recorded_at_once_are_all_kept`
`verified-by: bravebot_agent::delegate_checks::roots_whose_readable_names_collide_have_separate_records`
`verified-by: bravebot_agent::delegate_checks::a_root_that_is_not_utf8_has_a_record_apart_from_its_lossy_lookalike`
`verified-by: bravebot_agent::delegate_checks::the_record_is_readable_by_its_owner_only`

<a id="DELEGATE-82"></a>
### DELEGATE-82: the person may name an organization of delegates, and a run held to it starts no others

The `organizations` setting maps a name to `agents`, a list of delegate definitions and built-in
kinds, and an optional `maxRunning`, a whole number above zero. It is read from
`~/.bravebot/settings.json` and the file `--settings` names only. A project or local file's is
ignored and reported. `--organization <name>` holds a one-shot run to an entry
([CLI-49](cli.md#CLI-49)).

A held run, and every delegate of it, has only the listed definitions and kinds. A call naming
another is refused as a call naming no definition is. `maxRunning` lowers the number of delegates
that may run at once and never raises it. A name that is not defined, an entry that is not of the
shape above, a name that a record cannot hold (more characters than a word of
[CLI-49](cli.md#CLI-49) may have, or a control or invisible character), and a listed name that
matches no definition or kind the run's planner may start (a
`mode: primary` definition is one it may not, [ADDRESS-14](addressing-a-definition.md#ADDRESS-14))
are refused before any request is made. The last is not read as a shorter list, since the run would be recorded as an
organization it was not.

**Why.** A person comparing two arrangements of delegates needs each run to have used the one it is
labelled with. The list comes from the person's own files and narrows what the run already had, so
it grants nothing.

`verified-by: bravebot_config::settings::organizations_are_the_persons_and_an_unusable_entry_is_kept_as_unusable`
`verified-by: bravebot_agent::turn::an_organization_only_lowers_the_running_bound`
`verified-by: bravebot_agent::swarm_record::a_run_held_to_one_running_delegate_refuses_a_second_beside_it`
`verified-by: bravebot_agent::swarm_record::a_run_held_to_an_organization_starts_only_its_delegates_and_is_recorded`
`verified-by: bravebot_agent::swarm_record::a_delegate_of_a_held_run_is_refused_a_delegate_outside_the_organization`
`verified-by: bravebot_cli::organizations::a_run_that_cannot_be_held_to_its_organization_is_refused_before_any_request`

<a id="DELEGATE-83"></a>
### DELEGATE-83: a run held to an organization is recorded from its start

A held run writes a swarm run record ([DELEGATE-64](#DELEGATE-64)) whether or not swarm mode is on
and whether or not it starts a delegate. The record is made before the first request and holds an
`organization` line with the name the person typed, and a `request` or `spend` line under the
delegate `planner` for what the run itself spends. The run says the record's id, or that no record
could be written. An incognito session writes none.

Nothing reads the record while the run goes on, and no run selects an organization from a record.
[CLI-49](cli.md#CLI-49) prints a recommendation from what the person confirmed.

**Not built.** Running two organizations on one task at once, and choosing or retrying one by a
check's result, are not built. A check's exit status can be set by code a delegate or the checkout
wrote, and [HOOK-6](hooks.md#HOOK-6), [LABEL-5](labels.md#LABEL-5) and
[LOOP-19](loop.md#LOOP-19) refuse deciding what the driver does next from it
([DELEGATE-81](#DELEGATE-81)).

`verified-by: bravebot_agent::swarm_record::a_held_runs_check_of_a_server_list_is_a_request_line_under_planner`
`verified-by: bravebot_agent::swarm_record::a_run_held_to_an_organization_starts_only_its_delegates_and_is_recorded`
`verified-by: bravebot_agent::swarm_record::a_held_runs_own_processor_call_is_a_request_line_under_planner`
`verified-by: bravebot_agent::swarm_record::a_held_run_with_swarm_off_takes_no_replay`
`verified-by: bravebot_agent::organization_incognito::an_incognito_run_held_to_an_organization_writes_no_record`
`verified-by: bravebot_cli::organizations::two_organizations_are_recorded_and_compared_with_a_recommendation`

## Known costs

- **An entry that waits for an isolated worker does not see the worker's files.** Each checkout is
  made from the working directory, and a worker's changes stay in its own checkout until they are
  applied. The waiting delegate has the worker's report and not its files.

- **A goal is judged from the delegate's transcript and counts, not from the world.** The judge
  cannot run a command or open a file, so a condition the transcript can never show ("the code is
  clean") spends the delegate's send-backs and ends as gave up, and nothing tells such a condition
  from one that is only not met yet ([GOAL-9](goal.md#GOAL-9)). The call's description says so.
  A planner is told the last reason in the sentence beside the delegate's report, labelled as the
  judge's text from the delegate's side. The trail and the person's note never hold it, so a
  person is told that a delegate gave up and how many times it was sent back, and not why.

- **A definition is trusted exactly as far as a configuration file somebody pasted is.** That is
  the cost [SKILL-1](skills.md#SKILL-1) already records for skills, and it is larger here: a
  skill's body is guidance the turn may follow, while a definition's body is the whole of what a
  second planner is told it is. Read one before installing it. What a definition can never do is
  hold a capability, which is what keeps the cost to what a person told a delegate rather than
  what one may reach.

- **The set of characters that fold to a colon is written down rather than derived.** There are
  four, and normalising a name to find them would be a dependency for four code points. A
  character Unicode adds to that set later is one [DELEGATE-21](#DELEGATE-21) would not catch
  until the list is extended.

- **A definition selects a server by its alias, and an alias is a person's choice.** Two people
  who named one server differently need two lines, and a checked-in definition naming `weather`
  selects whatever server this machine's person called that. The name selects out of grants the
  person already made and adds none ([DELEGATE-24](#DELEGATE-24)), so what a mismatch costs is a
  delegate calling a server of that name the person reached, or none, and each call still passes
  the gates the turn's own would ([DELEGATE-10](#DELEGATE-10)).

- **A `skills:` line is split the way a `tools:` line is.** Commas and spaces separate names and a
  list's bullets are dropped, so a skill whose name holds a space cannot be named, and a YAML flow
  list (`[a, b]`) or a quoted entry arrives as names no skill goes by. Each is said as a name
  nothing found ([DELEGATE-23](#DELEGATE-23)), so what it costs is a line to rewrite rather than a
  delegate quietly told the wrong things. A name spelt like `commit-style` splits cleanly.

- **Another agent's bound does not carry over.** Claude Code writes it `maxTurns:` and opencode
  `steps:`, and each is a key this does not read, so a definition ported from either runs at its
  kind's own limit until somebody adds a `rounds:` line ([DELEGATE-6](#DELEGATE-6)). Reading them
  would give one number three names here, each meaning what another agent defines it to.

- **A definition's model is checked by using it.** Whether the endpoint serves a name is learned
  from its reply, so a definition naming one it does not serve has its delegate run on a substitute
  and the person hears so afterwards. Checking first would mean the driver holding the endpoint's
  roster, which only the interface fetches.

- **A delegate tells handed references apart by their order.** A handed reference carries no name,
  since the name it had may be a file's, so a task that hands over more than one has to say what each
  is for by its position ([DELEGATE-79](#DELEGATE-79)).

- **A reference from a sender that met untrusted content is accepted by a gate that accepts a
  fallen context.** The gate that accepts a reference for a tool refuses such a context, because
  which reference a fallen planner names is untrusted and must not decide anything. The gate that
  accepts a reference for a message accepts it ([DELEGATE-45](#DELEGATE-45)). An attacker who steers
  the sender can choose which of the sender's own slots is copied to a peer, how many of them (one
  to eight), and in what order, and nothing else. A message names at most `MOST_TEAM_REFERENCES`
  (8) slots, each once ([DELEGATE-46](#DELEGATE-46)), and a longer or repeating list is refused
  whole, so the repeats are not the sender's to choose and the count is bounded. The count is still
  the sender's choice, and the receiver's frame states it ([DELEGATE-44](#DELEGATE-44)). The
  copy keeps the slot's label, lands in the receiver's quarantine, and is never a destination, a
  path, a tool argument or a release. The receiver can only hand it to a processor. The cost is that
  a peer may be shown the name of a slot the attacker chose, and a processor the peer starts may read
  it. The callers of that gate are counted per file in the `guards` of
  [labels.md](labels.md).

- **A sender that met untrusted content chooses which declared task receives what it sends.** Its
  recipient is compared with the board's declared tasks and groups as a closed list
  ([DELEGATE-43](#DELEGATE-43)). An attacker who steers the sender can send a reference or a typed
  field to any declared task, and to no other. Which task it chose is one of at most 64 names, about
  six bits, carried with each message. Refusing every recipient from such a sender would leave it no
  peer to send to, which is the restriction this departs from.

- **A typed field from a sender that met untrusted content is released trusted.** Each field is read
  against the shape the board declares by the shape reader, and only the reader's text is released,
  trusted, at the confidentiality the sender's context held ([DELEGATE-43](#DELEGATE-43)). What an
  attacker buys is the choice among the values the shape allows: log2 of the number of outcomes per
  message, counted from the shape alone. A field declared as an id of 32 characters of the 64-letter
  id alphabet is 192 bits, enough to spell short words, so a board that declares an id field gives
  a steered sender that many bits of its own choosing in front of the receiving planner. The board
  is written by a context that had met nothing untrusted, so the attacker cannot widen a shape. This
  is the fifteenth entry of the Known costs in [labels.md](labels.md).

- **A person approving a write cannot see which delegate asked.** The confirmation shows the path
  and the diff, and does not say which of the runs in flight is asking. A person reading only the
  prompt is approving a change whose reason is one of several tasks they did not read. Definitions
  make this bite harder: three `reader`s with different definitions are three different jobs where
  they used to be three of the same.

- **A delegate's task is a guess about what it will need.** A delegate whose definition names
  `need_input` can put the planner one question and be continued with the answer
  ([DELEGATE-72](#DELEGATE-72)). Every other delegate cannot come back for more and cannot ask, so
  a task missing a detail is a delegate that reports having been unable to finish, and the round
  it spent is spent. A wider channel back to the planner is a conversation, and a conversation is
  the context this exists to avoid, which is why a delegate asks one question at a time and at
  most three in all.

- **Everything a delegate spent on something other than a request reads as the parent's own
  remainder.** [DELEGATE-18](#DELEGATE-18) charges its requests and nothing else, so a join spent
  running a build, waiting for somebody to answer a prompt, or between two of the delegate's own
  requests lands in the figure [sessions.md](sessions.md) leaves over. On a turn that ran no
  delegate that figure is the harness's own time and is read as such, and on one that delegated it
  is not. Charging the rest to the parent's tool or stalled figures would put seconds there that
  the parent did not spend there, which is the double count the partition exists to avoid.

- **The delegate's own time is said to the planner as a figure of its own.** The remainder above
  is not charged to the parent's tool or stalled figures. The planner is told how long each
  delegate ran in whole minutes ([DELEGATE-9](#DELEGATE-9)), and `/status` shows the remainder as a
  share of the session's time ([SESSION-12](sessions.md#SESSION-12)), so a turn that spent most of
  its time on a delegate's build reads as unaccounted for and the planner can tell which delegate
  it was.

- **An untrusted answer cannot be replayed with its words.** The swarm run record
  ([DELEGATE-64](#DELEGATE-64)) holds no content for an answer that is not trusted, so a replay
  gives that delegate an empty answer under the stored label. A run whose delegates read
  untrusted content therefore replays its counts and labels and not its results. Storing the words
  in the record would put untrusted bytes in a file a later run reads.

- **Delegates that end close together but not inside one poll wake the planner once each.**
  [DELEGATE-17](#DELEGATE-17) wakes the turn when a call reaches its `wake_after`, so a call left
  at the default of 1 costs a request per report even where the reports arrive a second apart. A
  window that held a wake for a short time to join the ends that follow was considered and is not
  built. It would be a timer the driver holds and would read no report, so it would not break the
  rule, but it delays every report by the window, including the one a planner was waiting on to
  act, and the planner that knows its reports are needed together can already say so with
  `wake_after`. The cost is left with the default.
